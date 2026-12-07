pub mod artwork;
pub mod hltb;
pub mod metacritic;
pub mod steamgriddb;

use crate::db::models::{GameMetadata, GameRecord};
use crate::db::Database;
use artwork::ArtworkOption;
use reqwest::Client;
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::OnceLock;

const MAX_CACHED_IMAGE_BYTES: usize = 5_000_000;

/// Single shared HTTP client across all metadata enrichment requests (prevents
/// allocating a new rustls root cert store & connection pool per game!).
pub fn shared_http_client() -> Result<&'static Client, String> {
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

/// Searches zero-API-key public artwork sources (Steam, GOG, Microsoft Store, Wikipedia, plus
/// optional SteamGridDB) for the 1-click Visual Artwork & Edition Picker.
pub async fn search_artwork_for_query(
    query: &str,
    year_hint: Option<i32>,
) -> Result<Vec<ArtworkOption>, String> {
    let client = shared_http_client()?;
    Ok(artwork::search_artwork_options(client, query, year_hint).await)
}

/// Applies user-selected artwork (from URLs or local disk image files), caches it with a
/// cache-busting filename so the UI updates immediately, and locks it (`artwork_locked = 1`)
/// so future automatic enrichment never overwrites the user's choice.
#[allow(clippy::too_many_arguments)]
pub async fn apply_selected_artwork(
    db: &Database,
    game_id: &str,
    cover_url: Option<String>,
    hero_url: Option<String>,
    logo_url: Option<String>,
    cover_file_path: Option<String>,
    hero_file_path: Option<String>,
    lock: bool,
) -> Result<GameRecord, String> {
    let client = shared_http_client()?;

    let replace_cover = cover_url.is_some() || cover_file_path.is_some();
    let replace_hero = hero_url.is_some() || hero_file_path.is_some();
    let replace_logo = logo_url.is_some();

    let mut final_cover_url = cover_url.filter(|s| !s.trim().is_empty());
    let mut final_hero_url = hero_url.filter(|s| !s.trim().is_empty());
    let final_logo_url = logo_url.filter(|s| !s.trim().is_empty());

    let mut cover_local = None;
    let mut hero_local = None;
    let mut logo_local = None;

    if let Some(ref src_file) = cover_file_path {
        remove_old_cached_variants(&db.cache_dir, game_id, "cover");
        cover_local = copy_local_image_to_cache(&db.cache_dir, game_id, "cover", Path::new(src_file));
        final_cover_url = None;
    } else if let Some(ref url) = final_cover_url {
        remove_old_cached_variants(&db.cache_dir, game_id, "cover");
        cover_local = download_to_cache_hashed(client, &db.cache_dir, game_id, "cover", url).await;
    }

    if let Some(ref src_file) = hero_file_path {
        remove_old_cached_variants(&db.cache_dir, game_id, "hero");
        hero_local = copy_local_image_to_cache(&db.cache_dir, game_id, "hero", Path::new(src_file));
        final_hero_url = None;
    } else if let Some(ref url) = final_hero_url {
        remove_old_cached_variants(&db.cache_dir, game_id, "hero");
        hero_local = download_to_cache_hashed(client, &db.cache_dir, game_id, "hero", url).await;
    }

    if let Some(ref url) = final_logo_url {
        remove_old_cached_variants(&db.cache_dir, game_id, "logo");
        logo_local = download_to_cache_hashed(client, &db.cache_dir, game_id, "logo", url).await;
    }

    db.set_custom_artwork(
        game_id,
        final_cover_url,
        cover_local,
        final_hero_url,
        hero_local,
        final_logo_url,
        logo_local,
        replace_cover,
        replace_hero,
        replace_logo,
        lock,
    )?;

    db.get_game(game_id)?
        .ok_or_else(|| "Oyun görseli kaydedildikten sonra bulunamadı".to_string())
}

/// Enriches a single game with Cover Art, Splash Art (Hero), Logo,
/// Metacritic score, description/genres, and HowLongToBeat (Main, Extra, 100%) hours.
pub async fn enrich_game(db: &Database, game: &GameRecord) -> Result<GameRecord, String> {
    enrich_game_with_options(db, game, true).await
}

/// Enriches a game using our 3-layer zero-API-key, year/remake-aware artwork pipeline:
/// - Layer 1: Respects `artwork_locked` and preserves verified store covers (Steam/Epic/Xbox/GOG).
/// - Layer 2: Uses PE compile year / release year to prevent remake vs original mismatches.
/// - Layer 3: Falls back to free multi-source catalogs (GOG/Microsoft Store/Wikipedia) for
///   non-Steam exclusives like Escape from Tarkov, Valorant, League of Legends, Battle.net, etc.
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

    let year_hint = artwork::infer_game_release_year(game);
    let artwork_locked = game.metadata.artwork_locked;

    // Fetch SteamGridDB (optional if user set a key), Metacritic/Steam/IGDB, and HLTB concurrently
    let (sgdb_res, mc_res, hltb_res) = tokio::join!(
        steamgriddb::fetch_steamgriddb_assets(client, &game.title, steam_appid, year_hint),
        metacritic::fetch_metacritic_and_details(client, &game.title, steam_appid, year_hint),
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

    // Layer 1 protection: if Epic / Xbox / GOG already provided an official store cover URL,
    // keep that exact edition's cover instead of letting a title-guessed Steam match override it!
    let has_authoritative_store_cover =
        matches!(game.source.as_str(), "epic" | "xbox" | "gog") && game.metadata.cover_url.is_some();
    if has_authoritative_store_cover {
        merged.cover_url = game.metadata.cover_url.clone();
    }
    let has_authoritative_store_hero =
        matches!(game.source.as_str(), "epic" | "xbox" | "gog") && game.metadata.hero_url.is_some();
    if has_authoritative_store_hero {
        merged.hero_url = game.metadata.hero_url.clone();
    }

    // Automatically repair Steam placeholder or raw-folder titles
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

    // Optional SteamGridDB override (when user has configured a key and artwork isn't locked)
    if !artwork_locked {
        if let Some(sg) = sgdb_res {
            merged.steamgriddb_id = sg.steamgriddb_id;
            if sg.cover_url.is_some() && !has_authoritative_store_cover {
                merged.cover_url = sg.cover_url;
            }
            if sg.hero_url.is_some() && !has_authoritative_store_hero {
                merged.hero_url = sg.hero_url;
            }
            if sg.logo_url.is_some() {
                merged.logo_url = sg.logo_url;
            }
        }
    }

    // Layer 3 zero-API-key fallback for non-Steam exclusives (Escape from Tarkov, Valorant, LoL,
    // Battle.net, EA, Ubisoft, custom games) when cover or hero is still missing!
    if !artwork_locked
        && (merged.cover_url.is_none() && game.metadata.cover_url.is_none()
            || (merged.hero_url.is_none() && game.metadata.hero_url.is_none()))
    {
        if let Some(best) = artwork::find_best_zero_api_artwork(client, &game.title, year_hint).await
        {
            if merged.cover_url.is_none() && game.metadata.cover_url.is_none() {
                merged.cover_url = best.cover_url;
            }
            if merged.hero_url.is_none() && game.metadata.hero_url.is_none() {
                merged.hero_url = best.hero_url;
            }
            if merged.logo_url.is_none() && game.metadata.logo_url.is_none() {
                merged.logo_url = best.logo_url;
            }
        }
    }

    if let Some(h) = hltb_res {
        merged.hltb_main_hours = h.main_hours;
        merged.hltb_extra_hours = h.extra_hours;
        merged.hltb_completionist_hours = h.completionist_hours;
    }

    // Cache cover locally (and hero/logo for installed or explicitly opened games)
    if !artwork_locked {
        let effective_cover = merged.cover_url.clone().or_else(|| game.metadata.cover_url.clone());
        let effective_hero = merged.hero_url.clone().or_else(|| game.metadata.hero_url.clone());
        let effective_logo = merged.logo_url.clone().or_else(|| game.metadata.logo_url.clone());

        if let Some(ref url) = effective_cover {
            merged.cover_local_path =
                download_to_cache(client, &db.cache_dir, &game.id, "cover", url).await;
        }
        if cache_heavy_artwork {
            if let Some(ref url) = effective_hero {
                merged.hero_local_path =
                    download_to_cache(client, &db.cache_dir, &game.id, "hero", url).await;
            }
            if let Some(ref url) = effective_logo {
                merged.logo_local_path =
                    download_to_cache(client, &db.cache_dir, &game.id, "logo", url).await;
            }
        }
    }

    db.upsert_metadata(&game.id, &merged)?;

    db.get_game(&game.id)?
        .ok_or_else(|| "Oyun metadata güncellemesi sonrası bulunamadı".to_string())
}

fn short_url_hash(s: &str) -> String {
    let mut hasher = DefaultHasher::new();
    s.hash(&mut hasher);
    format!("{:08x}", (hasher.finish() & 0xffff_ffff) as u32)
}

fn remove_old_cached_variants(cache_dir: &Path, game_id: &str, kind: &str) {
    let prefix = format!("{game_id}_{kind}");
    if let Ok(entries) = fs::read_dir(cache_dir) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                if name.starts_with(&prefix) {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
    }
}

fn copy_local_image_to_cache(
    cache_dir: &Path,
    game_id: &str,
    kind: &str,
    src: &Path,
) -> Option<String> {
    if !src.is_file() {
        return None;
    }
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_lowercase())
        .filter(|e| matches!(e.as_str(), "png" | "jpg" | "jpeg" | "webp"))
        .unwrap_or_else(|| "jpg".into());
    let stamp = chrono::Utc::now().timestamp_millis();
    let target = cache_dir.join(format!("{game_id}_{kind}_{stamp}.{ext}"));
    fs::copy(src, &target).ok()?;
    Some(target.to_string_lossy().to_string())
}

async fn download_to_cache_hashed(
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
    let h = short_url_hash(url);
    let target = cache_dir.join(format!("{game_id}_{kind}_{h}.{ext}"));
    download_url_to_path(client, url, &target).await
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

    download_url_to_path(client, url, &target).await
}

async fn download_url_to_path(client: &Client, url: &str, target: &Path) -> Option<String> {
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

    fs::write(target, &bytes).ok()?;
    Some(target.to_string_lossy().to_string())
}
