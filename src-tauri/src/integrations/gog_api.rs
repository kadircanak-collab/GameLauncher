use crate::db::models::{ConnectedAccount, GameMetadata, NewGameInput, SyncSummary};
use crate::db::Database;
use crate::integrations::secrets::{
    get_secret, set_secret, KEY_GOG_ACCESS_TOKEN, KEY_GOG_REFRESH_TOKEN,
};
use chrono::Utc;
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashSet;

const GOG_CLIENT_ID: &str = "46899977096215655";
const GOG_CLIENT_SECRET: &str = "9d85c43b1482497dbbce61f6e4aa173a433796eeae2ca8c5f6129f2dc4de46d9";
const GOG_REDIRECT_URI: &str = "https://embed.gog.com/on_login_success?origin=client";

pub const GOG_AUTH_URL: &str = "https://auth.gog.com/auth?client_id=46899977096215655&redirect_uri=https%3A%2F%2Fembed.gog.com%2Fon_login_success%3Forigin%3Dclient&response_type=code&layout=client2";

#[derive(Debug, Deserialize)]
struct GogTokenResponse {
    access_token: String,
    refresh_token: String,
    user_id: String,
}

#[derive(Debug, Deserialize)]
struct GogUserData {
    username: Option<String>,
    avatar: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GogFilteredProducts {
    #[serde(rename = "totalPages")]
    total_pages: Option<u32>,
    products: Vec<GogProduct>,
}

#[derive(Debug, Deserialize)]
struct GogProduct {
    id: i64,
    title: String,
    image: Option<String>,
    #[serde(rename = "isGame")]
    is_game: Option<bool>,
    #[serde(rename = "isDlc")]
    is_dlc: Option<bool>,
}

pub async fn connect_and_sync_gog(
    db: &Database,
    code_or_url: Option<String>,
) -> Result<SyncSummary, String> {
    let client = Client::builder()
        .user_agent("GameLauncher/0.1")
        .build()
        .map_err(|e| e.to_string())?;

    let token_resp: GogTokenResponse = if let Some(raw) = code_or_url.filter(|s| !s.trim().is_empty()) {
        let code = extract_gog_code(&raw);
        let url = format!(
            "https://auth.gog.com/token?client_id={GOG_CLIENT_ID}&client_secret={GOG_CLIENT_SECRET}&grant_type=authorization_code&code={}&redirect_uri={}",
            urlencoding::encode(&code),
            urlencoding::encode(GOG_REDIRECT_URI)
        );
        let resp = client
            .get(&url)
            .send()
            .await
            .map_err(|e| format!("GOG OAuth isteği başarısız: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("GOG yetkilendirme kodu geçersiz (HTTP {}).", resp.status()));
        }
        resp.json().await.map_err(|e| format!("GOG token okunamadı: {e}"))?
    } else {
        let refresh = get_secret(KEY_GOG_REFRESH_TOKEN)
            .ok_or_else(|| "GOG hesabı bağlı değil. Lütfen yetkilendirme kodu ile bağlayın.".to_string())?;
        let url = format!(
            "https://auth.gog.com/token?client_id={GOG_CLIENT_ID}&client_secret={GOG_CLIENT_SECRET}&grant_type=refresh_token&refresh_token={}",
            urlencoding::encode(&refresh)
        );
        let resp = client
            .get(&url)
            .send()
            .await
            .map_err(|e| format!("GOG token yenileme başarısız: {e}"))?;
        if !resp.status().is_success() {
            return Err("GOG oturumu sona ermiş. Lütfen yeniden bağlayın.".into());
        }
        resp.json().await.map_err(|e| format!("GOG token okunamadı: {e}"))?
    };

    set_secret(KEY_GOG_ACCESS_TOKEN, &token_resp.access_token)?;
    set_secret(KEY_GOG_REFRESH_TOKEN, &token_resp.refresh_token)?;

    // Fetch display name
    let user_info: Option<GogUserData> = match client
        .get("https://embed.gog.com/userData.json")
        .bearer_auth(&token_resp.access_token)
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r.json::<GogUserData>().await.ok(),
        _ => None,
    };

    let galaxy_stats = crate::scanners::gog::read_gog_galaxy_playtimes_and_dates();

    let mut page = 1u32;
    let mut fetched = 0usize;
    let mut added = 0usize;
    let mut updated = 0usize;
    let mut kept_ids = HashSet::new();

    loop {
        let url = format!(
            "https://embed.gog.com/account/getFilteredProducts?mediaType=1&page={page}"
        );
        let resp = client
            .get(&url)
            .bearer_auth(&token_resp.access_token)
            .send()
            .await
            .map_err(|e| format!("GOG oyun listesi çekilemedi: {e}"))?;

        if !resp.status().is_success() {
            return Err(format!("GOG kütüphane API hatası (HTTP {}).", resp.status()));
        }

        let payload: GogFilteredProducts = resp
            .json()
            .await
            .map_err(|e| format!("GOG yanıtı okunamadı: {e}"))?;

        for prod in payload.products {
            if prod.is_game == Some(false) || prod.is_dlc == Some(true) {
                continue;
            }
            let title = prod
                .title
                .replace("&amp;", "&")
                .replace("&#039;", "'")
                .replace("&apos;", "'")
                .replace("&quot;", "\"")
                .replace('™', "")
                .replace('®', "")
                .trim()
                .to_string();
            let lower = title.to_lowercase();
            if title.is_empty()
                || lower.contains("goodie pack")
                || lower.contains("soundtrack")
                || lower.contains("artbook")
                || lower.contains("bonus content")
                || lower.contains("wallpapers")
                || lower.contains("season pass")
                || lower.contains("dedicated server")
                || lower.contains("test server")
                || lower.contains("modkit")
                || lower.contains("redkit")
                || lower.contains("playtest")
                || lower.ends_with(" demo")
                || lower.ends_with(" beta")
                || lower.ends_with(" ost")
            {
                continue;
            }

            let ext_id = prod.id.to_string();
            let (galaxy_secs, galaxy_last) = galaxy_stats
                .get(&ext_id)
                .cloned()
                .unwrap_or((0, None));
            let input = NewGameInput {
                title,
                source: "gog".into(),
                external_id: Some(ext_id.clone()),
                install_path: None,
                executable_path: None,
                launch_uri: Some(format!("goggalaxy://openGameView/{ext_id}")),
                is_installed: false,
                disk_size_bytes: None,
                playtime_seconds: galaxy_secs,
                last_played_at: if galaxy_secs > 0 { galaxy_last.clone() } else { None },
            };
            if db.is_game_dismissed(&input).unwrap_or(false) {
                continue;
            }

            fetched += 1;
            let (game_id, inserted) = db.upsert_game(&input)?;
            kept_ids.insert(game_id.clone());
            if galaxy_secs > 0 {
                let _ = db.apply_platform_playtime_max(
                    "gog",
                    &ext_id,
                    galaxy_secs,
                    galaxy_last.as_deref(),
                );
            }

            if inserted {
                added += 1;
            } else {
                updated += 1;
            }

            if let Some(img) = prod.image {
                let base = if img.starts_with("//") {
                    format!("https:{img}")
                } else if img.starts_with("http") {
                    img
                } else {
                    format!("https://{img}")
                };
                let cover_url = if base.ends_with(".jpg") || base.ends_with(".png") {
                    base.clone()
                } else {
                    format!("{base}_glx_vertical_cover.jpg")
                };
                let hero_url = if base.ends_with(".jpg") || base.ends_with(".png") {
                    None
                } else {
                    Some(format!("{base}_bg_crop_1680x655.jpg"))
                };
                let _ = db.upsert_initial_metadata(
                    &game_id,
                    &GameMetadata {
                        cover_url: Some(cover_url),
                        hero_url,
                        ..Default::default()
                    },
                );
            }
        }

        let total = payload.total_pages.unwrap_or(1);
        if page >= total || page >= 50 {
            break;
        }
        page += 1;
    }

    if fetched > 0 {
        let _ = db.purge_uninstalled_source_except("gog", &kept_ids);
    }

    let now = Utc::now().to_rfc3339();
    db.upsert_account(&ConnectedAccount {
        provider: "gog".into(),
        account_id: token_resp.user_id,
        display_name: user_info
            .as_ref()
            .and_then(|u| u.username.clone())
            .unwrap_or_else(|| "GOG Kullanıcısı".into()),
        avatar_url: user_info.and_then(|u| u.avatar),
        connected_at: now.clone(),
        last_synced_at: Some(now),
    })?;

    Ok(SyncSummary {
        provider: "gog".into(),
        games_fetched: fetched,
        games_added: added,
        games_updated: updated,
    })
}

fn extract_gog_code(input: &str) -> String {
    let trimmed = input.trim();
    if let Some(idx) = trimmed.find("code=") {
        let rest = &trimmed[idx + 5..];
        return rest.split('&').next().unwrap_or(rest).to_string();
    }
    trimmed.to_string()
}
