use crate::db::models::{ConnectedAccount, GameMetadata, NewGameInput, SyncSummary};
use crate::db::Database;
use crate::integrations::secrets::{
    get_secret, set_secret, KEY_XBOX_ACCESS_TOKEN, KEY_XBOX_REFRESH_TOKEN, KEY_XBOX_XSTS_JSON,
};
use chrono::Utc;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const XBOX_CLIENT_ID: &str = "38cd2fa8-66fd-4760-afb2-405eb65d5b0c";
const XBOX_REDIRECT_URI: &str = "https://login.live.com/oauth20_desktop.srf";
const XBOX_SCOPE: &str = "Xboxlive.signin Xboxlive.offline_access";

pub const XBOX_AUTH_URL: &str = "https://login.live.com/oauth20_authorize.srf?client_id=38cd2fa8-66fd-4760-afb2-405eb65d5b0c&response_type=code&approval_prompt=auto&scope=Xboxlive.signin%20Xboxlive.offline_access&redirect_uri=https%3A%2F%2Flogin.live.com%2Foauth20_desktop.srf";

#[derive(Debug, Deserialize)]
struct LiveTokenResponse {
    access_token: String,
    refresh_token: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct XstsSession {
    token: String,
    uhs: String,
    xid: String,
    gamertag: String,
}

#[derive(Debug, Deserialize)]
struct XblAuthResponse {
    #[serde(rename = "Token")]
    token: String,
    #[serde(rename = "DisplayClaims")]
    display_claims: Option<XblDisplayClaims>,
}

#[derive(Debug, Deserialize)]
struct XblDisplayClaims {
    xui: Option<Vec<XblXuiClaim>>,
}

#[derive(Debug, Deserialize)]
struct XblXuiClaim {
    uhs: Option<String>,
    xid: Option<String>,
    gtg: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TitleHistoryResponse {
    titles: Option<Vec<XboxTitleItem>>,
}

#[derive(Debug, Deserialize)]
struct XboxTitleItem {
    #[serde(rename = "titleId")]
    title_id: Option<String>,
    pfn: Option<String>,
    #[serde(rename = "type")]
    item_type: Option<String>,
    name: Option<String>,
    #[serde(rename = "displayImage")]
    display_image: Option<String>,
    devices: Option<Vec<String>>,
    detail: Option<XboxTitleDetail>,
    #[serde(rename = "titleHistory")]
    title_history: Option<XboxTitleHistory>,
}

#[derive(Debug, Deserialize)]
struct XboxTitleDetail {
    description: Option<String>,
    #[serde(rename = "developerName")]
    developer_name: Option<String>,
    #[serde(rename = "publisherName")]
    publisher_name: Option<String>,
    #[serde(rename = "releaseDate")]
    release_date: Option<String>,
}

#[derive(Debug, Deserialize)]
struct XboxTitleHistory {
    #[serde(rename = "lastTimePlayed")]
    last_time_played: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UserStatsResponse {
    statlistscollection: Option<Vec<StatListCollection>>,
}

#[derive(Debug, Deserialize)]
struct StatListCollection {
    stats: Option<Vec<UserStatEntry>>,
}

#[derive(Debug, Deserialize)]
struct UserStatEntry {
    titleid: Option<String>,
    value: Option<String>,
}

/// Connects to Microsoft / Xbox Live via Playnite's official OAuth2 -> XBL -> XSTS chain,
/// fetches the user's Xbox/PC Game Pass title history + official MinutesPlayed stats,
/// and syncs them cleanly into SQLite.
pub async fn connect_and_sync_xbox(
    db: &Database,
    authorization_code: Option<String>,
) -> Result<SyncSummary, String> {
    let client = Client::builder()
        .user_agent("GameLauncher/0.2")
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;

    let session = if let Some(code) = authorization_code.filter(|s| !s.trim().is_empty()) {
        let live = exchange_live_code(&client, code.trim()).await?;
        set_secret(KEY_XBOX_ACCESS_TOKEN, &live.access_token)?;
        if let Some(ref rt) = live.refresh_token {
            set_secret(KEY_XBOX_REFRESH_TOKEN, rt)?;
        }
        let xsts = authenticate_xsts(&client, &live.access_token).await?;
        if let Ok(json) = serde_json::to_string(&xsts) {
            let _ = set_secret(KEY_XBOX_XSTS_JSON, &json);
        }
        xsts
    } else {
        obtain_valid_xsts_session(&client).await?
    };

    // Fetch full TitleHub title history
    let titlehub_url = format!(
        "https://titlehub.xboxlive.com/users/xuid({})/titles/titlehistory/decoration/detail",
        session.xid
    );
    let resp = client
        .get(&titlehub_url)
        .header("x-xbl-contract-version", "2")
        .header("Authorization", format!("XBL3.0 x={};{}", session.uhs, session.token))
        .header("Accept-Language", "en-US")
        .send()
        .await
        .map_err(|e| format!("Xbox TitleHub isteği başarısız: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!(
            "Xbox kütüphanesi alınamadı (HTTP {}). Lütfen yeniden giriş yapın.",
            resp.status()
        ));
    }

    let history: TitleHistoryResponse = resp
        .json()
        .await
        .map_err(|e| format!("Xbox kütüphane yanıtı ayrıştırılamadı: {e}"))?;

    let titles: Vec<XboxTitleItem> = history
        .titles
        .unwrap_or_default()
        .into_iter()
        .filter(is_valid_xbox_game_title)
        .collect();

    // Fetch official MinutesPlayed in batches of 50
    let title_ids: Vec<String> = titles
        .iter()
        .filter_map(|t| t.title_id.clone())
        .collect();
    let minutes_map = fetch_xbox_minutes_played(&client, &session, &title_ids).await;

    let mut fetched = 0usize;
    let mut added = 0usize;
    let mut updated = 0usize;
    let mut kept_ids = HashSet::new();

    for item in titles {
        let Some(raw_name) = item.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let title = clean_xbox_title(raw_name);
        if is_xbox_non_game_title(&title) {
            continue;
        }

        let title_id = item.title_id.clone().unwrap_or_default();
        let pfn = item.pfn.clone().filter(|s| !s.trim().is_empty());
        // Match local installed Xbox external_id format (`Identity Name`, prefix before `_publisher`) when PFN exists
        let identity_prefix = pfn
            .as_deref()
            .map(|p| p.split('_').next().unwrap_or(p).to_string())
            .filter(|s| !s.is_empty());
        let ext_id = identity_prefix
            .clone()
            .or_else(|| if !title_id.is_empty() { Some(title_id.clone()) } else { None })
            .unwrap_or_else(|| title.to_lowercase());

        let playtime_secs = minutes_map
            .get(&title_id)
            .copied()
            .unwrap_or(0)
            .max(0)
            * 60;
        let last_played = if playtime_secs > 0 {
            item.title_history
                .and_then(|h| h.last_time_played)
                .filter(|s| !s.starts_with("0001-01-01"))
        } else {
            None
        };

        let launch_uri = pfn
            .as_deref()
            .map(|p| format!("ms-windows-store://pdp/?PFN={}", urlencoding::encode(p)))
            .or_else(|| Some("ms-xbox://".into()));

        let input = NewGameInput {
            title,
            source: "xbox".into(),
            external_id: Some(ext_id.clone()),
            install_path: None,
            executable_path: None,
            launch_uri,
            is_installed: false,
            disk_size_bytes: None,
            playtime_seconds: playtime_secs,
            last_played_at: last_played.clone(),
        };

        if db.is_game_dismissed(&input).unwrap_or(false) {
            continue;
        }

        fetched += 1;
        let (game_id, inserted) = db.upsert_game(&input)?;
        kept_ids.insert(game_id.clone());

        if playtime_secs > 0 {
            let _ = db.apply_platform_playtime(
                "xbox",
                &ext_id,
                playtime_secs,
                last_played.as_deref(),
            );
        }

        if inserted {
            added += 1;
        } else {
            updated += 1;
        }

        // Seed initial metadata (description, developer, release date, cover) without setting `updated_at`
        let detail = item.detail.as_ref();
        let cover_url = item
            .display_image
            .as_deref()
            .map(str::trim)
            .filter(|s| s.starts_with("http"))
            .map(|s| s.to_string());
        let summary = detail
            .and_then(|d| d.description.as_deref())
            .map(str::trim)
            .filter(|s| s.len() > 10)
            .map(|s| s.to_string());
        let developer = detail
            .and_then(|d| d.developer_name.as_deref().or(d.publisher_name.as_deref()))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        let release_date = detail
            .and_then(|d| d.release_date.as_deref())
            .map(|s| s.chars().take(10).collect::<String>())
            .filter(|s| s.len() == 10 && !s.starts_with("0001"));

        if cover_url.is_some() || summary.is_some() || developer.is_some() || release_date.is_some()
        {
            let _ = db.upsert_initial_metadata(
                &game_id,
                &GameMetadata {
                    cover_url,
                    summary,
                    developer,
                    release_date,
                    ..Default::default()
                },
            );
        }
    }

    if fetched > 0 {
        let _ = db.purge_uninstalled_source_except("xbox", &kept_ids);
    }

    let now = Utc::now().to_rfc3339();
    db.upsert_account(&ConnectedAccount {
        provider: "xbox".into(),
        account_id: session.xid,
        display_name: if session.gamertag.is_empty() {
            "Xbox Kullanıcısı".into()
        } else {
            session.gamertag
        },
        avatar_url: None,
        connected_at: now.clone(),
        last_synced_at: Some(now),
    })?;

    Ok(SyncSummary {
        provider: "xbox".into(),
        games_fetched: fetched,
        games_added: added,
        games_updated: updated,
    })
}

/// Lightweight Xbox Live playtime sync using stored refresh token (called by `sync_platform_playtimes`).
pub async fn sync_xbox_playtimes(db: &Database) -> Result<usize, String> {
    if get_secret(KEY_XBOX_REFRESH_TOKEN).is_none() && get_secret(KEY_XBOX_XSTS_JSON).is_none() {
        return Ok(0);
    }
    let summary = connect_and_sync_xbox(db, None).await?;
    Ok(summary.games_updated)
}

async fn obtain_valid_xsts_session(client: &Client) -> Result<XstsSession, String> {
    if let Some(raw_json) = get_secret(KEY_XBOX_XSTS_JSON) {
        if let Ok(session) = serde_json::from_str::<XstsSession>(&raw_json) {
            // Probe lightweight profile endpoint to see if XSTS token is still valid
            let probe = client
                .post("https://profile.xboxlive.com/users/batch/profile/settings")
                .header("x-xbl-contract-version", "2")
                .header(
                    "Authorization",
                    format!("XBL3.0 x={};{}", session.uhs, session.token),
                )
                .json(&serde_json::json!({
                    "settings": ["GameDisplayName"],
                    "userIds": [session.xid]
                }))
                .send()
                .await;
            if let Ok(r) = probe {
                if r.status().is_success() {
                    return Ok(session);
                }
            }
        }
    }

    let refresh = get_secret(KEY_XBOX_REFRESH_TOKEN).ok_or_else(|| {
        "Xbox hesabı bağlı değil. Lütfen 'Xbox ile Güvenli Giriş' butonunu kullanın.".to_string()
    })?;
    let live = refresh_live_token(client, &refresh).await?;
    set_secret(KEY_XBOX_ACCESS_TOKEN, &live.access_token)?;
    if let Some(ref rt) = live.refresh_token {
        set_secret(KEY_XBOX_REFRESH_TOKEN, rt)?;
    }
    let xsts = authenticate_xsts(client, &live.access_token).await?;
    if let Ok(json) = serde_json::to_string(&xsts) {
        let _ = set_secret(KEY_XBOX_XSTS_JSON, &json);
    }
    Ok(xsts)
}

async fn exchange_live_code(client: &Client, code: &str) -> Result<LiveTokenResponse, String> {
    let resp = client
        .post("https://login.live.com/oauth20_token.srf")
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("scope", XBOX_SCOPE),
            ("client_id", XBOX_CLIENT_ID),
            ("redirect_uri", XBOX_REDIRECT_URI),
        ])
        .send()
        .await
        .map_err(|e| format!("Microsoft OAuth isteği başarısız: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "Microsoft OAuth kodu doğrulanamadı (HTTP {}).",
            resp.status()
        ));
    }
    resp.json()
        .await
        .map_err(|e| format!("Microsoft OAuth yanıtı okunamadı: {e}"))
}

async fn refresh_live_token(client: &Client, refresh: &str) -> Result<LiveTokenResponse, String> {
    let resp = client
        .post("https://login.live.com/oauth20_token.srf")
        .form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh),
            ("scope", XBOX_SCOPE),
            ("client_id", XBOX_CLIENT_ID),
            ("redirect_uri", XBOX_REDIRECT_URI),
        ])
        .send()
        .await
        .map_err(|e| format!("Microsoft token yenileme başarısız: {e}"))?;
    if !resp.status().is_success() {
        return Err("Xbox oturumu sona ermiş. Lütfen yeniden giriş yapın.".into());
    }
    resp.json()
        .await
        .map_err(|e| format!("Microsoft token yanıtı okunamadı: {e}"))
}

async fn authenticate_xsts(client: &Client, access_token: &str) -> Result<XstsSession, String> {
    // Step 1: XBL User Authenticate
    let xbl_resp = client
        .post("https://user.auth.xboxlive.com/user/authenticate")
        .header("x-xbl-contract-version", "1")
        .json(&serde_json::json!({
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT",
            "Properties": {
                "AuthMethod": "RPS",
                "SiteName": "user.auth.xboxlive.com",
                "RpsTicket": format!("d={access_token}")
            }
        }))
        .send()
        .await
        .map_err(|e| format!("Xbox Live kimlik doğrulaması başarısız: {e}"))?;
    if !xbl_resp.status().is_success() {
        return Err(format!(
            "Xbox Live token alınamadı (HTTP {}).",
            xbl_resp.status()
        ));
    }
    let xbl: XblAuthResponse = xbl_resp
        .json()
        .await
        .map_err(|e| format!("Xbox Live yanıtı ayrıştırılamadı: {e}"))?;

    // Step 2: XSTS Authorize
    let xsts_resp = client
        .post("https://xsts.auth.xboxlive.com/xsts/authorize")
        .header("x-xbl-contract-version", "1")
        .json(&serde_json::json!({
            "RelyingParty": "http://xboxlive.com",
            "TokenType": "JWT",
            "Properties": {
                "SandboxId": "RETAIL",
                "UserTokens": [xbl.token]
            }
        }))
        .send()
        .await
        .map_err(|e| format!("Xbox XSTS yetkilendirmesi başarısız: {e}"))?;
    if !xsts_resp.status().is_success() {
        return Err(format!(
            "Xbox XSTS token alınamadı (HTTP {}). Bu Microsoft hesabında Xbox profili olmayabilir.",
            xsts_resp.status()
        ));
    }
    let xsts: XblAuthResponse = xsts_resp
        .json()
        .await
        .map_err(|e| format!("Xbox XSTS yanıtı ayrıştırılamadı: {e}"))?;

    let claim = xsts
        .display_claims
        .and_then(|c| c.xui)
        .and_then(|mut list| list.drain(..).next())
        .ok_or_else(|| "Xbox XSTS profil bilgileri alınamadı.".to_string())?;

    let uhs = claim
        .uhs
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Xbox kullanıcı özeti (uhs) bulunamadı.".to_string())?;
    let xid = claim
        .xid
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Xbox XUID bilgisi bulunamadı.".to_string())?;
    let gamertag = claim.gtg.unwrap_or_default();

    Ok(XstsSession {
        token: xsts.token,
        uhs,
        xid,
        gamertag,
    })
}

async fn fetch_xbox_minutes_played(
    client: &Client,
    session: &XstsSession,
    title_ids: &[String],
) -> HashMap<String, i64> {
    let mut map = HashMap::new();
    for chunk in title_ids.chunks(50) {
        let stats: Vec<serde_json::Value> = chunk
            .iter()
            .map(|tid| serde_json::json!({ "name": "MinutesPlayed", "titleid": tid }))
            .collect();
        let body = serde_json::json!({
            "arrangebyfield": "xuid",
            "stats": stats,
            "xuids": [session.xid]
        });
        let resp = match client
            .post("https://userstats.xboxlive.com/batch")
            .header("x-xbl-contract-version", "2")
            .header(
                "Authorization",
                format!("XBL3.0 x={};{}", session.uhs, session.token),
            )
            .header("Accept-Language", "en-US")
            .json(&body)
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => r,
            _ => continue,
        };
        if let Ok(parsed) = resp.json::<UserStatsResponse>().await {
            if let Some(first) = parsed.statlistscollection.and_then(|mut c| c.drain(..).next()) {
                for entry in first.stats.unwrap_or_default() {
                    if let (Some(tid), Some(val_str)) = (entry.titleid, entry.value) {
                        if let Ok(mins) = val_str.trim().parse::<i64>() {
                            if mins > 0 {
                                map.insert(tid, mins);
                            }
                        }
                    }
                }
            }
        }
    }
    map
}

fn is_valid_xbox_game_title(item: &XboxTitleItem) -> bool {
    if let Some(ref t) = item.item_type {
        if !t.eq_ignore_ascii_case("Game") {
            return false;
        }
    }
    // Prefer PC / Win32 / Xbox Play Anywhere titles when device list is present;
    // still allow titles with empty devices so nothing valid is dropped.
    if let Some(ref devs) = item.devices {
        if !devs.is_empty() {
            let has_pc_or_xbox = devs.iter().any(|d| {
                matches!(
                    d.as_str(),
                    "PC" | "Win32" | "XboxOne" | "XboxSeries" | "Xbox360"
                )
            });
            if !has_pc_or_xbox {
                return false;
            }
        }
    }
    true
}

fn is_xbox_non_game_title(title: &str) -> bool {
    let lower = title.to_lowercase();
    lower.is_empty()
        || lower == "xbox"
        || lower.contains("xbox app")
        || lower.contains("microsoft store")
        || lower.contains("gaming services")
        || lower.contains("soundtrack")
        || lower.contains("artbook")
}

fn clean_xbox_title(raw: &str) -> String {
    raw.trim()
        .replace('™', "")
        .replace('®', "")
        .replace("  ", " ")
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clean_xbox_title_and_filter() {
        assert_eq!(clean_xbox_title("Forza Horizon 5™"), "Forza Horizon 5");
        assert!(is_xbox_non_game_title("Xbox App"));
        assert!(!is_xbox_non_game_title("Age of Mythology: Retold"));
    }
}
