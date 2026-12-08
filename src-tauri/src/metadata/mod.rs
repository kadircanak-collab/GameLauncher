pub mod artwork;
pub mod hltb;
pub mod metacritic;
pub mod steamgriddb;

use crate::db::models::{GameMetadata, GameRecord};
use crate::db::Database;
use artwork::ArtworkOption;
use reqwest::Client;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashSet;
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

/// Searches zero-API-key public artwork sources (Steam, Epic Store, GOG, Microsoft Store,
/// Wikipedia, plus optional SteamGridDB) for the 1-click Visual Artwork & Edition Picker.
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

/// Enriches a single game with verified finest Cover Art (2:3), Hero Banner (16:9 / ultrawide),
/// transparent PNG Logo, Metacritic score, description/genres, and HowLongToBeat hours.
pub async fn enrich_game(db: &Database, game: &GameRecord) -> Result<GameRecord, String> {
    enrich_game_with_options(db, game, true).await
}

/// Automatic "En Seçkin Fotoğraflar" Curated Enrichment Pipeline:
/// - Independently evaluates candidate Covers, Heroes, and Logos across Steam CDN, official Store
///   catalogs (Epic/Xbox/GOG), Epic Public GraphQL, Microsoft Store DisplayCatalog, GOG Catalog,
///   Wikipedia, and optional SteamGridDB.
/// - Inspects REAL PNG/JPEG/WebP pixel dimensions & aspect ratios in memory (rejects 404s,
///   blurry thumbnails, and wrong aspect ratios!) and caches the highest-quality verified photo
///   with a cache-busted filename.
/// - Strictly respects `artwork_locked` so user-picked covers/banners are NEVER overwritten.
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

    // 1. Fetch Steam/Metacritic/IGDB, optional SteamGridDB, and HLTB concurrently
    let (sgdb_res, mc_res, hltb_res) = tokio::join!(
        steamgriddb::fetch_steamgriddb_assets(client, &game.title, steam_appid, year_hint),
        metacritic::fetch_metacritic_and_details(client, &game.title, steam_appid, year_hint),
        hltb::fetch_hltb_hours(client, &game.title)
    );

    let mut merged = GameMetadata::default();
    let mut repaired_steam_title: Option<String> = None;
    let mut resolved_steam_appid: Option<String> = steam_appid.map(|s| s.to_string());
    let mut cinematic_fallback_hero: Option<String> = None;

    if let Some(mc_out) = mc_res {
        let mc = mc_out.meta;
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
        repaired_steam_title = mc_out.official_steam_name;
        if resolved_steam_appid.is_none() {
            resolved_steam_appid = mc_out.resolved_steam_appid;
        }
        cinematic_fallback_hero = mc_out.cinematic_fallback_hero;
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

    if let Some(ref sg) = sgdb_res {
        merged.steamgriddb_id = sg.steamgriddb_id;
    }

    if let Some(h) = hltb_res {
        merged.hltb_main_hours = h.main_hours;
        merged.hltb_extra_hours = h.extra_hours;
        merged.hltb_completionist_hours = h.completionist_hours;
    }

    // 2. Curated Automatic Best-of-Each-Slot Artwork Selection (when not user-locked)
    if !artwork_locked {
        let mut cover_candidates: Vec<String> = Vec::new();
        let mut hero_candidates: Vec<String> = Vec::new();
        let mut logo_candidates: Vec<String> = Vec::new();

        let push_unique = |list: &mut Vec<String>, opt: Option<String>| {
            if let Some(u) = opt.map(|s| s.trim().to_string()).filter(|s| s.starts_with("http")) {
                if !list.iter().any(|x| x.eq_ignore_ascii_case(&u)) {
                    list.push(u);
                }
            }
        };

        // Priority 1: Verified OFFICIAL publisher artwork already captured directly from
        // Epic / Xbox / GOG store APIs (NEVER re-accept legacy fan-made `steamgriddb.com` URLs here!)
        let is_store_authoritative = matches!(game.source.as_str(), "epic" | "xbox" | "gog");
        if is_store_authoritative {
            if game
                .metadata
                .cover_url
                .as_deref()
                .is_some_and(is_official_store_cdn_url)
            {
                push_unique(&mut cover_candidates, game.metadata.cover_url.clone());
            }
            if game
                .metadata
                .hero_url
                .as_deref()
                .is_some_and(is_official_store_cdn_url)
            {
                push_unique(&mut hero_candidates, game.metadata.hero_url.clone());
            }
            if game
                .metadata
                .logo_url
                .as_deref()
                .is_some_and(is_official_store_cdn_url)
            {
                push_unique(&mut logo_candidates, game.metadata.logo_url.clone());
            }
        }

        // Priority 2: Official Steam Publisher CDN (authentic 600x900 vertical box art,
        // 1920x620 / 3840x1240 widescreen hero banner, and official transparent PNG logo!)
        if let Some(ref aid) = resolved_steam_appid {
            push_unique(
                &mut cover_candidates,
                Some(format!(
                    "https://cdn.cloudflare.steamstatic.com/steam/apps/{aid}/library_600x900_2x.jpg"
                )),
            );
            push_unique(
                &mut cover_candidates,
                Some(format!(
                    "https://cdn.cloudflare.steamstatic.com/steam/apps/{aid}/library_600x900.jpg"
                )),
            );
            push_unique(
                &mut hero_candidates,
                Some(format!(
                    "https://cdn.cloudflare.steamstatic.com/steam/apps/{aid}/library_hero.jpg"
                )),
            );
            push_unique(&mut hero_candidates, cinematic_fallback_hero.clone());
            push_unique(
                &mut logo_candidates,
                Some(format!(
                    "https://cdn.cloudflare.steamstatic.com/steam/apps/{aid}/logo.png"
                )),
            );
        } else {
            push_unique(&mut cover_candidates, merged.cover_url.clone());
            push_unique(&mut hero_candidates, merged.hero_url.clone());
            push_unique(&mut logo_candidates, merged.logo_url.clone());
        }

        // Priority 3: Official Multi-Store Public Catalogs (Epic Store Public GraphQL, Microsoft
        // Store DisplayCatalog, GOG Catalog) for non-Steam / multiplatform titles (e.g., Alan Wake 2,
        // Minecraft, Riot, Battle.net, EA, Ubisoft, Battlestate, GOG, Xbox).
        let need_multi_source = resolved_steam_appid.is_none()
            || is_store_authoritative
            || cover_candidates.is_empty()
            || (cache_heavy_artwork && (hero_candidates.is_empty() || logo_candidates.is_empty()));

        if need_multi_source {
            let multi_opts = artwork::find_top_zero_api_artwork(client, &game.title, year_hint).await;
            for opt in multi_opts {
                // Keep official store catalogs ahead of community/Wikipedia fallbacks
                if opt.source != "SteamGridDB" && opt.source != "Wikipedia" {
                    push_unique(&mut cover_candidates, opt.cover_url);
                    push_unique(&mut hero_candidates, opt.hero_url);
                    push_unique(&mut logo_candidates, opt.logo_url);
                }
            }
        }

        // Priority 4: Optional SteamGridDB (`styles=official` first) as clean fallback for games
        // without official Steam/Epic/Xbox/GOG publisher assets (e.g. PES 2013, LoL, TFT, Tarkov, retro)
        if let Some(sg) = sgdb_res {
            push_unique(&mut cover_candidates, sg.cover_url);
            push_unique(&mut hero_candidates, sg.hero_url);
            push_unique(&mut logo_candidates, sg.logo_url);
        }

        // Priority 5: Steam widescreen fallback + Wikipedia fallback (last resort if no 2:3 poster exists)
        if let Some(ref aid) = resolved_steam_appid {
            push_unique(
                &mut hero_candidates,
                Some(format!(
                    "https://cdn.cloudflare.steamstatic.com/steam/apps/{aid}/capsule_616x353.jpg"
                )),
            );
            push_unique(
                &mut hero_candidates,
                Some(format!(
                    "https://cdn.cloudflare.steamstatic.com/steam/apps/{aid}/header.jpg"
                )),
            );
            push_unique(
                &mut cover_candidates,
                Some(format!(
                    "https://cdn.cloudflare.steamstatic.com/steam/apps/{aid}/header.jpg"
                )),
            );
        }
        if cover_candidates.is_empty() {
            let wiki_opts = artwork::find_top_zero_api_artwork(client, &game.title, year_hint).await;
            for opt in wiki_opts {
                push_unique(&mut cover_candidates, opt.cover_url);
                push_unique(&mut hero_candidates, opt.hero_url);
            }
        }

        // Select & verify the single finest Cover (2:3 portrait, high-res, HTTP 200)
        // and Hero + Logo in parallel!
        let (best_cover, best_hero, best_logo) = tokio::join!(
            select_and_cache_best_asset(
                client,
                &db.cache_dir,
                &game.id,
                AssetKind::Cover,
                &cover_candidates,
            ),
            async {
                if cache_heavy_artwork {
                    select_and_cache_best_asset(
                        client,
                        &db.cache_dir,
                        &game.id,
                        AssetKind::Hero,
                        &hero_candidates,
                    )
                    .await
                } else {
                    None
                }
            },
            async {
                if cache_heavy_artwork {
                    select_and_cache_best_asset(
                        client,
                        &db.cache_dir,
                        &game.id,
                        AssetKind::Logo,
                        &logo_candidates,
                    )
                    .await
                } else {
                    None
                }
            }
        );

        if let Some((url, local_path)) = best_cover {
            merged.cover_url = Some(url);
            merged.cover_local_path = Some(local_path);
        } else {
            merged.cover_url = cover_candidates.into_iter().next();
        }

        if let Some((url, local_path)) = best_hero {
            merged.hero_url = Some(url);
            merged.hero_local_path = Some(local_path);
        } else if !cache_heavy_artwork {
            merged.hero_url = hero_candidates.into_iter().next();
        } else {
            // Never save a broken 404 hero URL when we actively verified candidates
            merged.hero_url = None;
        }

        if let Some((url, local_path)) = best_logo {
            merged.logo_url = Some(url);
            merged.logo_local_path = Some(local_path);
        } else if !cache_heavy_artwork {
            merged.logo_url = logo_candidates.into_iter().next();
        } else {
            // Never save a broken 404 logo.png URL
            merged.logo_url = None;
        }
    }

    db.upsert_metadata(&game.id, &merged)?;

    db.get_game(&game.id)?
        .ok_or_else(|| "Oyun metadata güncellemesi sonrası bulunamadı".to_string())
}

#[derive(Copy, Clone)]
enum AssetKind {
    Cover,
    Hero,
    Logo,
}

impl AssetKind {
    fn tag(self) -> &'static str {
        match self {
            AssetKind::Cover => "cover",
            AssetKind::Hero => "hero",
            AssetKind::Logo => "logo",
        }
    }

    fn evaluate(self, bytes: &[u8]) -> Option<(i32, bool)> {
        match self {
            AssetKind::Cover => artwork::evaluate_cover_quality(bytes),
            AssetKind::Hero => artwork::evaluate_hero_quality(bytes),
            AssetKind::Logo => artwork::evaluate_logo_quality(bytes),
        }
    }
}

/// Evaluates up to 6 prioritized image URLs, verifies HTTP 200 + real pixel dimensions &
/// ideal aspect ratio, short-circuits immediately on the first AAA-grade match, and writes
/// the winning photo straight to `media_cache` with a cache-busting hash filename.
async fn select_and_cache_best_asset(
    client: &Client,
    cache_dir: &Path,
    game_id: &str,
    kind: AssetKind,
    candidates: &[String],
) -> Option<(String, String)> {
    let mut best: Option<(i32, String, Vec<u8>)> = None;
    let mut tried = HashSet::new();

    for url in candidates.iter().take(6) {
        if !tried.insert(url.to_lowercase()) {
            continue;
        }

        // Fast-path: if this exact hashed candidate is already cached and passes AAA quality, reuse it!
        let ext = detect_url_ext(url);
        let h = short_url_hash(url);
        let existing = cache_dir.join(format!("{game_id}_{}_{h}.{ext}", kind.tag()));
        if existing.is_file() {
            if let Ok(bytes) = fs::read(&existing) {
                if let Some((score, is_aaa)) = kind.evaluate(&bytes) {
                    if is_aaa {
                        return Some((url.clone(), existing.to_string_lossy().to_string()));
                    }
                    if best.as_ref().map(|(bs, _, _)| score > *bs).unwrap_or(true) {
                        best = Some((score, url.clone(), bytes));
                    }
                    continue;
                }
            }
        }

        let Some(bytes) = fetch_image_bytes(client, url).await else {
            continue;
        };
        let Some((score, is_aaa)) = kind.evaluate(&bytes) else {
            continue;
        };

        if is_aaa {
            // AAA-grade photo confirmed! Cache immediately and return without extra network calls.
            return write_verified_asset(cache_dir, game_id, kind, url, &bytes);
        }

        if best.as_ref().map(|(bs, _, _)| score > *bs).unwrap_or(true) {
            best = Some((score, url.clone(), bytes));
        }
    }

    let (_, win_url, win_bytes) = best?;
    write_verified_asset(cache_dir, game_id, kind, &win_url, &win_bytes)
}

fn write_verified_asset(
    cache_dir: &Path,
    game_id: &str,
    kind: AssetKind,
    url: &str,
    bytes: &[u8],
) -> Option<(String, String)> {
    let ext = detect_bytes_ext(bytes, url);
    let h = short_url_hash(url);
    let target = cache_dir.join(format!("{game_id}_{}_{h}.{ext}", kind.tag()));

    // Clean up older/lower-quality variants for this slot (preserving `target` if already written)
    let prefix = format!("{game_id}_{}", kind.tag());
    if let Ok(entries) = fs::read_dir(cache_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p != target {
                if let Some(name) = entry.file_name().to_str() {
                    if name.starts_with(&prefix) {
                        let _ = fs::remove_file(&p);
                    }
                }
            }
        }
    }

    if !target.exists() {
        fs::write(&target, bytes).ok()?;
    }
    Some((url.to_string(), target.to_string_lossy().to_string()))
}

fn detect_url_ext(url: &str) -> &'static str {
    let l = url.to_lowercase();
    if l.contains(".png") {
        "png"
    } else if l.contains(".webp") {
        "webp"
    } else {
        "jpg"
    }
}

fn detect_bytes_ext(bytes: &[u8], url: &str) -> &'static str {
    if bytes.len() >= 8 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
        "png"
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "webp"
    } else if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        "jpg"
    } else {
        detect_url_ext(url)
    }
}

async fn fetch_image_bytes(client: &Client, url: &str) -> Option<Vec<u8>> {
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
    Some(bytes.to_vec())
}

fn is_official_store_cdn_url(url: &str) -> bool {
    let lower = url.to_lowercase();
    lower.contains("steamstatic.com")
        || lower.contains("akamaihd.net/steam")
        || lower.contains("epicgames.com")
        || lower.contains("store-images.s-microsoft.com")
        || lower.contains("gog-statics.com")
        || lower.contains("gog.com")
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
    let bytes = fetch_image_bytes(client, url).await?;
    let ext = detect_bytes_ext(&bytes, url);
    let h = short_url_hash(url);
    let target = cache_dir.join(format!("{game_id}_{kind}_{h}.{ext}"));
    fs::write(&target, &bytes).ok()?;
    Some(target.to_string_lossy().to_string())
}
