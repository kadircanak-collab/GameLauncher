use crate::db::models::{ConnectedAccount, GameMetadata, NewGameInput, SyncSummary};
use crate::db::Database;
use crate::integrations::secrets::{get_secret, set_secret, KEY_ITCH_API_KEY};
use chrono::Utc;
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashSet;

#[derive(Debug, Deserialize)]
struct ItchMeResp {
    user: Option<ItchUser>,
}

#[derive(Debug, Deserialize)]
struct ItchUser {
    id: i64,
    username: Option<String>,
    display_name: Option<String>,
    cover_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ItchOwnedKeysResp {
    owned_keys: Option<Vec<ItchOwnedKey>>,
}

#[derive(Debug, Deserialize)]
struct ItchOwnedKey {
    game: Option<ItchGame>,
}

#[derive(Debug, Deserialize)]
struct ItchGame {
    id: i64,
    title: String,
    url: Option<String>,
    short_text: Option<String>,
    cover_url: Option<String>,
    classification: Option<String>,
    published_at: Option<String>,
    user: Option<ItchGameAuthor>,
}

#[derive(Debug, Deserialize)]
struct ItchGameAuthor {
    display_name: Option<String>,
    username: Option<String>,
}

/// Official itch.io REST API library sync (`/api/1/{key}/me` + `/my-owned-keys?page=N`).
/// Stores the user's itch.io API key encrypted inside Windows Credential Manager (DPAPI).
pub async fn connect_and_sync_itch(
    db: &Database,
    api_key_input: Option<String>,
) -> Result<SyncSummary, String> {
    let api_key = match api_key_input.filter(|s| !s.trim().is_empty()) {
        Some(k) => {
            let trimmed = k.trim().to_string();
            set_secret(KEY_ITCH_API_KEY, &trimmed)?;
            trimmed
        }
        None => get_secret(KEY_ITCH_API_KEY).ok_or_else(|| {
            "itch.io API anahtarı kayıtlı değil. Lütfen itch.io/user/settings/api-keys sayfasından anahtarınızı girin.".to_string()
        })?,
    };

    let client = Client::builder()
        .user_agent("GameLauncher/0.2")
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;

    let me_url = format!("https://itch.io/api/1/{}/me", urlencoding::encode(&api_key));
    let me_resp = client
        .get(&me_url)
        .send()
        .await
        .map_err(|e| format!("itch.io bağlantı hatası: {e}"))?;
    if !me_resp.status().is_success() {
        return Err(format!(
            "itch.io API anahtarı geçersiz (HTTP {}).",
            me_resp.status()
        ));
    }
    let me_data: ItchMeResp = me_resp
        .json()
        .await
        .map_err(|e| format!("itch.io profil yanıtı okunamadı: {e}"))?;
    let user = me_data
        .user
        .ok_or_else(|| "itch.io kullanıcı bilgisi alınamadı.".to_string())?;

    let mut fetched = 0usize;
    let mut added = 0usize;
    let mut updated = 0usize;
    let mut kept_ids = HashSet::new();

    for page in 1u32..=30 {
        let keys_url = format!(
            "https://itch.io/api/1/{}/my-owned-keys?page={page}",
            urlencoding::encode(&api_key)
        );
        let resp = client
            .get(&keys_url)
            .send()
            .await
            .map_err(|e| format!("itch.io oyun listesi çekilemedi: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("itch.io kütüphane hatası (HTTP {}).", resp.status()));
        }
        let payload: ItchOwnedKeysResp = resp
            .json()
            .await
            .map_err(|e| format!("itch.io yanıtı ayrıştırılamadı: {e}"))?;
        let keys = payload.owned_keys.unwrap_or_default();
        if keys.is_empty() {
            break;
        }

        for entry in keys {
            let Some(game) = entry.game else {
                continue;
            };
            if let Some(ref cls) = game.classification {
                if !cls.eq_ignore_ascii_case("game") {
                    continue;
                }
            }
            let title = game.title.trim().to_string();
            if title.is_empty() {
                continue;
            }
            let ext_id = game.id.to_string();
            let input = NewGameInput {
                title,
                source: "itch".into(),
                external_id: Some(ext_id),
                install_path: None,
                executable_path: None,
                launch_uri: game.url.clone(),
                is_installed: false,
                disk_size_bytes: None,
                playtime_seconds: 0,
                last_played_at: None,
            };
            if db.is_game_dismissed(&input).unwrap_or(false) {
                continue;
            }

            fetched += 1;
            let (game_id, inserted) = db.upsert_game(&input)?;
            kept_ids.insert(game_id.clone());
            if inserted {
                added += 1;
            } else {
                updated += 1;
            }

            let developer = game
                .user
                .and_then(|u| u.display_name.or(u.username))
                .filter(|s| !s.trim().is_empty());
            let release_date = game
                .published_at
                .as_deref()
                .map(|s| s.chars().take(10).collect::<String>())
                .filter(|s| s.len() == 10);
            if game.cover_url.is_some()
                || game.short_text.is_some()
                || developer.is_some()
                || release_date.is_some()
            {
                let _ = db.upsert_initial_metadata(
                    &game_id,
                    &GameMetadata {
                        cover_url: game.cover_url,
                        summary: game.short_text,
                        developer,
                        release_date,
                        ..Default::default()
                    },
                );
            }
        }
    }

    if fetched > 0 {
        let _ = db.purge_uninstalled_source_except("itch", &kept_ids);
    }

    let now = Utc::now().to_rfc3339();
    let display_name = user
        .display_name
        .filter(|s| !s.trim().is_empty())
        .or(user.username)
        .unwrap_or_else(|| "itch.io Kullanıcısı".into());
    db.upsert_account(&ConnectedAccount {
        provider: "itch".into(),
        account_id: user.id.to_string(),
        display_name,
        avatar_url: user.cover_url,
        connected_at: now.clone(),
        last_synced_at: Some(now),
    })?;

    Ok(SyncSummary {
        provider: "itch".into(),
        games_fetched: fetched,
        games_added: added,
        games_updated: updated,
    })
}
