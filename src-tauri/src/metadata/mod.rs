pub mod hltb;
pub mod metacritic;
pub mod steamgriddb;

use crate::db::models::{GameMetadata, GameRecord};
use crate::db::Database;
use reqwest::Client;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

const MAX_CACHED_IMAGE_BYTES: usize = 3_500_000;

/// Single shared HTTP client across all metadata enrichment requests (prevents
/// allocating a new rustls root cert store & connection pool per game!).
fn shared_http_client() -> Result<&'static Client, String> {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    if let Some(c) = CLIENT.get() {
        return Ok(c);
    }
    let built = Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .timeout(std::time::Duration::from_secs(15))
        .pool_max_idle_per_host(4)
        .build()
        .map_err(|e| e.to_string())?;
    let _ = CLIENT.set(built);
    CLIENT
        .get()
        .ok_or_else(|| "HTTP istemcisi başlatılamadı".to_string())
}

/// Enriches a single game with Cover Art, Splash Art (Hero), Logo,
/// Metacritic score, description/genres, and HowLongToBeat (Main, Extra, 100%) hours.
pub async fn enrich_game(db: &Database, game: &GameRecord) -> Result<GameRecord, String> {
    enrich_game_with_options(db, game, true).await
}

/// Enriches a game, optionally skipping local disk download of heavy Hero/Logo banners
/// for uninstalled cloud games during batch enrichment (downloaded on-demand when opened).
pub async fn enrich_game_with_options(
    db: &Database,
    game: &GameRecord,
    cache_heavy_artwork: bool,
) -> Result<GameRecord, String> {
    let client = shared_http_client()?;

    let steam_appid = if game.source == "steam" {
        game.external_id.as_deref()
    } else {
        None
    };

    // Fetch SteamGridDB, Metacritic/Store/IGDB, and HowLongToBeat concurrently
    let (sgdb_res, mc_res, hltb_res) = tokio::join!(
        steamgriddb::fetch_steamgriddb_assets(client, &game.title, steam_appid),
        metacritic::fetch_metacritic_and_details(client, &game.title, steam_appid),
        hltb::fetch_hltb_hours(client, &game.title)
    );

    let mut merged = GameMetadata::default();
    let mut repaired_steam_title: Option<String> = None;

    if let Some((mc, official_steam_name)) = mc_res {
        merged.igdb_id = mc.igdb_id;
        merged.metacritic_score = mc.metacritic_score;
        merged.metacritic_url = mc.metacritic_url;
        merged.summary = mc.summary;
        merged.genres = mc.genres;
        merged.release_date = mc.release_date;
        merged.developer = mc.developer;
        merged.estimated_size_bytes = mc.estimated_size_bytes;
        merged.cover_url = mc.cover_url;
        merged.hero_url = mc.hero_url;
        merged.logo_url = mc.logo_url;
        repaired_steam_title = official_steam_name;
    }

    // Automatically repair Steam placeholder or raw-folder titles (e.g. `appid_221380` / `Age 2 HD` -> `Age of Empires II (2013)`)
    if game.source == "steam" {
        if let Some(ref official) = repaired_steam_title {
            let folder_fallback = game
                .install_path
                .as_deref()
                .and_then(|p| Path::new(p).file_name())
                .and_then(|s| s.to_str())
                .map(crate::scanners::epic::beautify_folder_title);
            let is_placeholder = crate::scanners::steam::is_steam_placeholder_title(&game.title)
                || folder_fallback
                    .as_deref()
                    .map(|f| f.eq_ignore_ascii_case(&game.title))
                    .unwrap_or(false);
            if is_placeholder && !official.eq_ignore_ascii_case(&game.title) {
                let _ = db.update_game_title(&game.id, official);
            }
        }
    }

    // Prefer SteamGridDB artwork if available (highest visual fidelity for launchers)
    if let Some(sg) = sgdb_res {
        merged.steamgriddb_id = sg.steamgriddb_id;
        if sg.cover_url.is_some() {
            merged.cover_url = sg.cover_url;
        }
        if sg.hero_url.is_some() {
            merged.hero_url = sg.hero_url;
        }
        if sg.logo_url.is_some() {
            merged.logo_url = sg.logo_url;
        }
    }

    if let Some(h) = hltb_res {
        merged.hltb_main_hours = h.main_hours;
        merged.hltb_extra_hours = h.extra_hours;
        merged.hltb_completionist_hours = h.completionist_hours;
    }

    // Cache cover locally (and hero/logo for installed or explicitly opened games)
    let effective_cover = merged.cover_url.clone().or_else(|| game.metadata.cover_url.clone());
    let effective_hero = merged.hero_url.clone().or_else(|| game.metadata.hero_url.clone());
    let effective_logo = merged.logo_url.clone().or_else(|| game.metadata.logo_url.clone());

    if let Some(ref url) = effective_cover {
        merged.cover_local_path = download_to_cache(client, &db.cache_dir, &game.id, "cover", url).await;
    }
    if cache_heavy_artwork {
        if let Some(ref url) = effective_hero {
            merged.hero_local_path = download_to_cache(client, &db.cache_dir, &game.id, "hero", url).await;
        }
        if let Some(ref url) = effective_logo {
            merged.logo_local_path = download_to_cache(client, &db.cache_dir, &game.id, "logo", url).await;
        }
    }

    db.upsert_metadata(&game.id, &merged)?;

    db.get_game(&game.id)?
        .ok_or_else(|| "Oyun metadata güncellemesi sonrası bulunamadı".to_string())
}

async fn download_to_cache(
    client: &Client,
    cache_dir: &Path,
    game_id: &str,
    kind: &str,
    url: &str,
) -> Option<String> {
    let ext = if url.to_lowercase().contains(".png") {
        "png"
    } else if url.to_lowercase().contains(".webp") {
        "webp"
    } else {
        "jpg"
    };

    let target = cache_dir.join(format!("{game_id}_{kind}.{ext}"));
    if target.exists() && target.metadata().map(|m| m.len() > 512).unwrap_or(false) {
        return Some(target.to_string_lossy().to_string());
    }

    let resp = client.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    if let Some(len) = resp.content_length() {
        if len as usize > MAX_CACHED_IMAGE_BYTES {
            return None;
        }
    }
    let bytes = resp.bytes().await.ok()?;
    if bytes.len() < 512 || bytes.len() > MAX_CACHED_IMAGE_BYTES {
        return None;
    }

    fs::write(&target, &bytes).ok()?;
    Some(target.to_string_lossy().to_string())
}
