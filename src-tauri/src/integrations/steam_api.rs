use crate::db::models::{ConnectedAccount, GameMetadata, NewGameInput, SyncSummary};
use crate::db::Database;
use crate::integrations::secrets::{get_secret, set_secret, KEY_STEAM_API};
use chrono::{DateTime, Utc};
use regex::Regex;
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashSet;

#[derive(Debug, Deserialize)]
struct PlayerSummariesEnvelope {
    response: PlayerSummariesResp,
}

#[derive(Debug, Deserialize)]
struct PlayerSummariesResp {
    players: Vec<SteamPlayer>,
}

#[derive(Debug, Deserialize)]
struct SteamPlayer {
    steamid: String,
    personaname: String,
    avatarfull: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OwnedGamesEnvelope {
    response: OwnedGamesResp,
}

#[derive(Debug, Deserialize)]
struct OwnedGamesResp {
    games: Option<Vec<SteamOwnedGame>>,
}

#[derive(Debug, Deserialize)]
struct SteamOwnedGame {
    appid: u64,
    name: Option<String>,
    playtime_forever: Option<i64>,
    rtime_last_played: Option<i64>,
}

/// Syncs a Steam account using an OpenID-verified SteamID64 (zero API key required when
/// Steam Game Details privacy is set to Public), or falls back to the optional Steam Web API key
/// if saved in Windows Credential Manager.
pub async fn connect_and_sync_steam_openid(
    db: &Database,
    steam_id: String,
) -> Result<SyncSummary, String> {
    let sid = steam_id.trim().to_string();
    db.set_setting("steam_id", &sid)?;

    if let Some(key) = get_secret(KEY_STEAM_API) {
        return sync_steam_web_api(db, &key, &sid).await;
    }

    sync_steam_public_xml(db, sid).await
}

async fn sync_steam_public_xml(db: &Database, sid: String) -> Result<SyncSummary, String> {

    let client = Client::builder()
        .user_agent("GameLauncher/0.1")
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;

    // 1. Fetch profile display name & avatar from official Steam Community XML
    let profile_url = format!("https://steamcommunity.com/profiles/{sid}/?xml=1");
    let profile_xml = client
        .get(&profile_url)
        .send()
        .await
        .ok()
        .map(|r| r.text());
    let profile_text = match profile_xml {
        Some(fut) => fut.await.unwrap_or_default(),
        None => String::new(),
    };

    let display_name = extract_xml_tag(&profile_text, "steamID")
        .unwrap_or_else(|| format!("Steam ({sid})"));
    let avatar_url = extract_xml_tag(&profile_text, "avatarFull");

    // 2. Fetch ALL owned games (including uninstalled!) from official Steam Community games XML
    let games_url = format!("https://steamcommunity.com/profiles/{sid}/games?tab=all&xml=1");
    let resp = client
        .get(&games_url)
        .send()
        .await
        .map_err(|e| format!("Steam oyun listesi çekilemedi: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Steam topluluk yanıtı başarısız (HTTP {}).", resp.status()));
    }

    let xml = resp.text().await.map_err(|e| e.to_string())?;
    if xml.contains("<error>") || !xml.contains("<game>") {
        // Still record the OpenID connection so the user sees they are signed in
        let now = Utc::now().to_rfc3339();
        db.upsert_account(&ConnectedAccount {
            provider: "steam".into(),
            account_id: sid,
            display_name,
            avatar_url,
            connected_at: now.clone(),
            last_synced_at: None,
        })?;
        return Err(
            "Steam hesabın OpenID ile bağlandı ancak oyun listen gizli görünüyor. Yüklü olmayan oyunların çekilmesi için Steam → Profil → Gizlilik Ayarları'nda 'Oyun Detayları'nı Herkese Açık yapıp Senkronize Et'e tıkla."
                .into(),
        );
    }

    let game_re = Regex::new(r"(?s)<game>(.*?)</game>").unwrap();
    let mut fetched = 0usize;
    let mut added = 0usize;
    let mut updated = 0usize;
    let mut kept_ids = HashSet::new();

    for cap in game_re.captures_iter(&xml) {
        let block = &cap[1];
        let Some(appid) = extract_xml_tag(block, "appID") else {
            continue;
        };
        let Some(raw_title) = extract_xml_tag(block, "name") else {
            continue;
        };
        let title = decode_html_entities(&raw_title);
        if is_steam_non_game(&title) {
            continue;
        }
        let hours_on_record = extract_xml_tag(block, "hoursOnRecord")
            .and_then(|s| s.replace(',', "").parse::<f64>().ok())
            .unwrap_or(0.0);
        let playtime_seconds = (hours_on_record * 3600.0).round() as i64;

        let input = NewGameInput {
            title,
            source: "steam".into(),
            external_id: Some(appid.clone()),
            install_path: None,
            executable_path: None,
            launch_uri: Some(format!("steam://rungameid/{appid}")),
            is_installed: false,
            disk_size_bytes: None,
            playtime_seconds,
            last_played_at: None,
        };
        if db.is_game_dismissed(&input).unwrap_or(false) {
            continue;
        }

        fetched += 1;
        let (game_id, inserted) = db.upsert_game(&input)?;
        kept_ids.insert(game_id.clone());
        if playtime_seconds > 0 {
            let _ = db.apply_platform_playtime_max("steam", &appid, playtime_seconds, None);
        }

        if inserted {
            added += 1;
        } else {
            updated += 1;
        }

        let _ = db.upsert_initial_metadata(
            &game_id,
            &GameMetadata {
                cover_url: Some(format!(
                    "https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/library_600x900_2x.jpg"
                )),
                hero_url: Some(format!(
                    "https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/library_hero.jpg"
                )),
                logo_url: Some(format!(
                    "https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/logo.png"
                )),
                ..Default::default()
            },
        );
    }

    if fetched > 0 {
        let _ = db.purge_uninstalled_source_except("steam", &kept_ids);
    }

    let now = Utc::now().to_rfc3339();
    db.upsert_account(&ConnectedAccount {
        provider: "steam".into(),
        account_id: sid,
        display_name,
        avatar_url,
        connected_at: now.clone(),
        last_synced_at: Some(now),
    })?;

    Ok(SyncSummary {
        provider: "steam".into(),
        games_fetched: fetched,
        games_added: added,
        games_updated: updated,
    })
}

fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let pattern = format!(r"(?s)<{0}>\s*(?:<!\[CDATA\[(.*?)\]\]>|([^<]*))\s*</{0}>", regex::escape(tag));
    let re = Regex::new(&pattern).ok()?;
    let caps = re.captures(xml)?;
    let raw = caps.get(1).or_else(|| caps.get(2))?.as_str().trim();
    if raw.is_empty() {
        None
    } else {
        Some(raw.to_string())
    }
}

fn decode_html_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&#039;", "'")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace('™', "")
        .replace('®', "")
        .trim()
        .to_string()
}

fn is_steam_non_game(title: &str) -> bool {
    let lower = title.to_lowercase();
    lower.contains("dedicated server")
        || lower.contains("soundtrack")
        || lower.contains("artbook")
        || lower.contains("steamworks")
        || lower.starts_with("proton ")
        || lower.starts_with("steam linux runtime")
        || lower.ends_with(" sdk")
        || lower.ends_with(" ost")
        || lower.ends_with(" demo")
        || lower.ends_with(" playtest")
        || lower.ends_with(" beta")
        || lower.ends_with(" pts")
        || lower.contains("public test server")
        || lower.contains("public test")
        || lower.contains("benchmark")
        || lower.contains("mod tools")
        || lower.contains("creation kit")
        || lower.contains("level editor")
}

/// Optional Steam Web API sync (for users who choose to supply a Steam Web API key).
pub async fn connect_and_sync_steam(
    db: &Database,
    api_key: Option<String>,
    steam_id: Option<String>,
) -> Result<SyncSummary, String> {
    let sid = match steam_id {
        Some(id) if !id.trim().is_empty() => {
            let trimmed = id.trim().to_string();
            db.set_setting("steam_id", &trimmed)?;
            trimmed
        }
        _ => db
            .get_setting("steam_id")?
            .ok_or_else(|| "Steam hesabı bağlı değil. 'Steam ile Güvenli Giriş Yap' butonunu kullanın.".to_string())?,
    };

    let key = match api_key {
        Some(k) if !k.trim().is_empty() => {
            set_secret(KEY_STEAM_API, &k)?;
            k.trim().to_string()
        }
        _ => match get_secret(KEY_STEAM_API) {
            Some(k) => k,
            None => return sync_steam_public_xml(db, sid).await,
        },
    };

    sync_steam_web_api(db, &key, &sid).await
}

async fn sync_steam_web_api(db: &Database, key: &str, sid: &str) -> Result<SyncSummary, String> {

    let client = Client::builder()
        .user_agent("GameLauncher/0.1")
        .build()
        .map_err(|e| e.to_string())?;

    let summary_url = format!(
        "https://api.steampowered.com/ISteamUser/GetPlayerSummaries/v0002/?key={}&steamids={}",
        urlencoding::encode(key),
        urlencoding::encode(sid)
    );
    let profile_resp = client
        .get(&summary_url)
        .send()
        .await
        .map_err(|e| format!("Steam API bağlantı hatası: {e}"))?;

    if !profile_resp.status().is_success() {
        return Err(format!(
            "Steam API anahtarı veya SteamID geçersiz (HTTP {}).",
            profile_resp.status()
        ));
    }

    let profile_data: PlayerSummariesEnvelope = profile_resp
        .json()
        .await
        .map_err(|e| format!("Steam profil yanıtı okunamadı: {e}"))?;

    let player = profile_data
        .response
        .players
        .into_iter()
        .next()
        .ok_or_else(|| "Bu SteamID64 için profil bulunamadı.".to_string())?;

    let owned_url = format!(
        "https://api.steampowered.com/IPlayerService/GetOwnedGames/v0001/?key={}&steamid={}&include_appinfo=1&include_played_free_games=1&format=json",
        urlencoding::encode(key),
        urlencoding::encode(sid)
    );
    let owned_resp = client
        .get(&owned_url)
        .send()
        .await
        .map_err(|e| format!("Steam oyun listesi çekilemedi: {e}"))?;

    if !owned_resp.status().is_success() {
        return Err(format!("Steam oyun listesi alınamadı (HTTP {}).", owned_resp.status()));
    }

    let owned_data: OwnedGamesEnvelope = owned_resp
        .json()
        .await
        .map_err(|e| format!("Steam oyun listesi ayrıştırılamadı: {e}"))?;

    let games = owned_data.response.games.unwrap_or_default();
    if games.is_empty() {
        return Err("Steam kütüphanesi boş döndü. Steam Gizlilik Ayarlarında 'Oyun Detayları'nın herkese açık olduğundan emin olun.".into());
    }

    let mut fetched = 0usize;
    let mut added = 0usize;
    let mut updated = 0usize;
    let mut kept_ids = HashSet::new();

    for g in games {
        let Some(raw_title) = g.name.filter(|n| !n.trim().is_empty()) else {
            continue;
        };
        let title = decode_html_entities(&raw_title);
        if is_steam_non_game(&title) {
            continue;
        }
        let appid = g.appid.to_string();
        let playtime_seconds = g.playtime_forever.unwrap_or(0).max(0) * 60;
        let last_played_at = if playtime_seconds > 0 {
            g.rtime_last_played
                .filter(|&ts| ts > 0)
                .and_then(|ts| DateTime::<Utc>::from_timestamp(ts, 0))
                .map(|dt| dt.to_rfc3339())
        } else {
            None
        };

        let input = NewGameInput {
            title,
            source: "steam".into(),
            external_id: Some(appid.clone()),
            install_path: None,
            executable_path: None,
            launch_uri: Some(format!("steam://rungameid/{appid}")),
            is_installed: false,
            disk_size_bytes: None,
            playtime_seconds,
            last_played_at: last_played_at.clone(),
        };
        if db.is_game_dismissed(&input).unwrap_or(false) {
            continue;
        }

        fetched += 1;
        let (game_id, inserted) = db.upsert_game(&input)?;
        kept_ids.insert(game_id.clone());
        if playtime_seconds > 0 {
            let _ = db.apply_platform_playtime_max(
                "steam",
                &appid,
                playtime_seconds,
                last_played_at.as_deref(),
            );
        }

        if inserted {
            added += 1;
        } else {
            updated += 1;
        }

        let _ = db.upsert_initial_metadata(
            &game_id,
            &GameMetadata {
                cover_url: Some(format!(
                    "https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/library_600x900_2x.jpg"
                )),
                hero_url: Some(format!(
                    "https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/library_hero.jpg"
                )),
                logo_url: Some(format!(
                    "https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/logo.png"
                )),
                ..Default::default()
            },
        );
    }

    if fetched > 0 {
        let _ = db.purge_uninstalled_source_except("steam", &kept_ids);
    }

    let now = Utc::now().to_rfc3339();
    db.upsert_account(&ConnectedAccount {
        provider: "steam".into(),
        account_id: player.steamid,
        display_name: player.personaname,
        avatar_url: player.avatarfull,
        connected_at: now.clone(),
        last_synced_at: Some(now),
    })?;

    Ok(SyncSummary {
        provider: "steam".into(),
        games_fetched: fetched,
        games_added: added,
        games_updated: updated,
    })
}
