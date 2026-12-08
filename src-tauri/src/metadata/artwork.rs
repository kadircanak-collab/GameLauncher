use crate::db::models::{normalize_title, GameRecord};
use crate::metadata::steamgriddb;
use chrono::{DateTime, Datelike, Utc};
use regex::Regex;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtworkOption {
    pub id: String,
    pub title: String,
    pub source: String,
    pub release_year: Option<i32>,
    pub cover_url: Option<String>,
    pub hero_url: Option<String>,
    pub logo_url: Option<String>,
    pub steam_appid: Option<String>,
}

/// Infers the most likely release year of a game from:
/// 1. Explicit year in its title (e.g. `Resident Evil 4 (2023)`, `DOOM 2016`),
/// 2. Stored `metadata.release_date`,
/// 3. Windows PE COFF header compile timestamp (or file modification time) of its main `.exe`.
///
/// This reliably distinguishes remakes (e.g. `Dead Space` 2023 vs 2008, `Resident Evil 4` 2023 vs 2005,
/// `Silent Hill 2` 2024 vs 2001) with zero user configuration!
pub fn infer_game_release_year(game: &GameRecord) -> Option<i32> {
    if let Some(y) = extract_year_from_text(&game.title) {
        return Some(y);
    }
    if let Some(ref rd) = game.metadata.release_date {
        if let Some(y) = extract_year_from_text(rd) {
            return Some(y);
        }
    }
    if let Some(ref exe) = game.executable_path {
        if let Some(y) = read_pe_or_file_year(Path::new(exe)) {
            return Some(y);
        }
    }
    None
}

pub fn extract_year_from_text(text: &str) -> Option<i32> {
    let re = Regex::new(r"\b(19[89]\d|20[0-3]\d)\b").ok()?;
    let mut best: Option<i32> = None;
    for cap in re.captures_iter(text) {
        if let Ok(y) = cap[1].parse::<i32>() {
            // Avoid mistaking "Cyberpunk 2077" (already excluded by regex <= 2039) or "2042"
            let current = Utc::now().year() + 1;
            if (1985..=current).contains(&y) {
                best = Some(y);
            }
        }
    }
    best
}

/// Reads the PE COFF `TimeDateStamp` (offset `e_lfanew + 8`) from a Windows `.exe` binary
/// in < 0.1 ms, falling back to file modification timestamp if reproducible/zeroed.
pub fn read_pe_or_file_year(exe_path: &Path) -> Option<i32> {
    if !exe_path.is_file() {
        return None;
    }
    let current_year = Utc::now().year() + 1;

    if let Ok(mut f) = File::open(exe_path) {
        let mut buf = vec![0u8; 4096];
        if let Ok(n) = f.read(&mut buf) {
            if n >= 64 && &buf[0..2] == b"MZ" {
                let pe_off = u32::from_le_bytes([buf[60], buf[61], buf[62], buf[63]]) as usize;
                if pe_off + 12 <= n && &buf[pe_off..pe_off + 4] == b"PE\0\0" {
                    let ts = u32::from_le_bytes([
                        buf[pe_off + 8],
                        buf[pe_off + 9],
                        buf[pe_off + 10],
                        buf[pe_off + 11],
                    ]) as i64;
                    if ts > 788_918_400 {
                        // >= 1995-01-01
                        if let Some(dt) = DateTime::<Utc>::from_timestamp(ts, 0) {
                            let y = dt.year();
                            if (1995..=current_year).contains(&y) {
                                return Some(y);
                            }
                        }
                    }
                }
            }
        }
    }

    if let Ok(meta) = std::fs::metadata(exe_path) {
        if let Ok(modified) = meta.modified() {
            let dt: DateTime<Utc> = modified.into();
            let y = dt.year();
            if (1995..=current_year).contains(&y) {
                return Some(y);
            }
        }
    }

    None
}

/// Scores a candidate title/year against the requested query & optional year hint,
/// strongly preferring matching remake/edition tokens and closest release year.
pub fn score_artwork_candidate(
    query: &str,
    target_year: Option<i32>,
    cand_title: &str,
    cand_year: Option<i32>,
    steam_appid: Option<u64>,
) -> i32 {
    let target_norm = normalize_title(query);
    let cand_norm = normalize_title(cand_title);
    if target_norm.is_empty() || cand_norm.is_empty() {
        return 0;
    }

    let target_compact = target_norm.replace(' ', "");
    let cand_compact = cand_norm.replace(' ', "");

    let mut score = if cand_norm == target_norm || cand_compact == target_compact {
        1000
    } else if cand_norm.starts_with(&target_norm) || target_norm.starts_with(&cand_norm) {
        let diff = (cand_norm.len() as i32 - target_norm.len() as i32).abs();
        (860 - diff * 12).max(500)
    } else {
        let t_words: Vec<&str> = target_norm.split_whitespace().collect();
        let c_words: Vec<&str> = cand_norm.split_whitespace().collect();
        let common = t_words.iter().filter(|w| c_words.contains(w)).count();
        let max_len = t_words.len().max(c_words.len()).max(1);
        ((common * 750) / max_len) as i32
    };

    let q_lower = query.to_lowercase();
    let c_lower = cand_title.to_lowercase();

    // Penalize non-game extras/soundtracks/demos unless explicitly searched
    for junk in [
        "soundtrack",
        "artbook",
        "season pass",
        "demo",
        "trailer",
        "dedicated server",
        "upgrade pack",
    ] {
        if c_lower.contains(junk) && !q_lower.contains(junk) {
            score -= 450;
        }
    }

    // Edition / Remake keyword alignment
    for token in [
        "remake",
        "remastered",
        "reload",
        "retold",
        "definitive",
        "redux",
        "arena",
    ] {
        let q_has = q_lower.contains(token);
        let c_has = c_lower.contains(token);
        if q_has && c_has {
            score += 140;
        } else if q_has && !c_has {
            score -= 180;
        } else if !q_has && c_has && token == "arena" {
            // Don't match "Escape from Tarkov: Arena" when looking for base "Escape from Tarkov"
            score -= 220;
        }
    }

    // Release-year disambiguation (e.g., Resident Evil 4 2023 vs 2005, Dead Space 2023 vs 2008)
    match (target_year, cand_year) {
        (Some(ty), Some(cy)) => {
            let diff = (cy - ty).abs();
            if diff <= 1 {
                score += 220;
            } else if diff <= 3 {
                score += 110;
            } else if diff >= 8 {
                score -= 200;
            } else {
                score -= diff * 15;
            }
        }
        (None, Some(cy)) => {
            // When no year is known and two titles tie (e.g. searching "Dead Space"),
            // favor the newer/modern release over a 2000s original.
            score += ((cy - 1995).clamp(0, 35)) * 4;
        }
        (None, None) => {
            if let Some(appid) = steam_appid {
                if appid >= 1_000_000 {
                    score += 50;
                } else if appid >= 500_000 {
                    score += 25;
                }
            }
        }
        _ => {}
    }

    score
}

/// Searches 4 zero-API-key public artwork sources concurrently (Steam Store, GOG Catalog,
/// Microsoft Store DisplayCatalog, Wikipedia) + optional SteamGridDB if configured,
/// returning ranked visual candidates for both automatic fallback and the 1-click Artwork Picker.
pub async fn search_artwork_options(
    client: &Client,
    query: &str,
    year_hint: Option<i32>,
) -> Vec<ArtworkOption> {
    let clean_query = query.trim();
    if clean_query.len() < 2 {
        return Vec::new();
    }
    let effective_year = year_hint.or_else(|| extract_year_from_text(clean_query));

    let (steam_opts, epic_opts, gog_opts, ms_opts, wiki_opts, sgdb_opts) = tokio::join!(
        search_steam_artwork_options(client, clean_query),
        search_epic_public_artwork_options(client, clean_query),
        search_gog_artwork_options(client, clean_query),
        search_msstore_artwork_options(client, clean_query),
        search_wikipedia_artwork_options(client, clean_query),
        steamgriddb::search_steamgriddb_options(client, clean_query, effective_year),
    );

    let mut combined: Vec<(i32, ArtworkOption)> = Vec::new();
    let mut seen_covers = HashSet::new();

    let all = steam_opts
        .into_iter()
        .chain(epic_opts.into_iter())
        .chain(gog_opts.into_iter())
        .chain(ms_opts.into_iter())
        .chain(sgdb_opts.into_iter())
        .chain(wiki_opts.into_iter());

    for opt in all {
        if opt.cover_url.is_none() && opt.hero_url.is_none() {
            continue;
        }
        let dedup_key = opt
            .cover_url
            .clone()
            .or_else(|| opt.hero_url.clone())
            .unwrap_or_default()
            .to_lowercase();
        if !seen_covers.insert(dedup_key) {
            continue;
        }

        let appid_num = opt.steam_appid.as_deref().and_then(|s| s.parse::<u64>().ok());
        let mut s = score_artwork_candidate(
            clean_query,
            effective_year,
            &opt.title,
            opt.release_year,
            appid_num,
        );

        // Prefer complete sets (vertical cover + hero banner) over cover-only Wikipedia thumbnails
        if opt.cover_url.is_some() && opt.hero_url.is_some() {
            s += 75;
        }
        if opt.logo_url.is_some() {
            s += 25;
        }
        if opt.source == "Wikipedia" {
            s -= 90;
        }

        if s >= 350 {
            combined.push((s, opt));
        }
    }

    combined.sort_by(|a, b| b.0.cmp(&a.0));
    combined.into_iter().take(16).map(|(_, o)| o).collect()
}

/// Finds the top matching zero-API-key artwork options for automatic curated selection
/// (so we can independently pick the finest verified Cover, Hero, and Logo across sources!).
pub async fn find_top_zero_api_artwork(
    client: &Client,
    title: &str,
    year_hint: Option<i32>,
) -> Vec<ArtworkOption> {
    let options = search_artwork_options(client, title, year_hint).await;
    options.into_iter().take(6).collect()
}

/// Fast, zero-dependency pure-Rust image header dimension parser for PNG, JPEG, and WebP.
/// Lets the automatic selector verify true resolution & ideal aspect ratio (2:3 cover vs 16:9 hero)
/// before accepting any artwork URL!
pub fn inspect_image_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    // 1. PNG: 8-byte signature + IHDR chunk (width at 16..20, height at 20..24)
    if bytes.len() >= 24 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        if w > 0 && h > 0 {
            return Some((w, h));
        }
    }

    // 2. WebP: RIFF....WEBP + VP8 / VP8L / VP8X
    if bytes.len() >= 30 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        let chunk = &bytes[12..16];
        if chunk == b"VP8X" && bytes.len() >= 30 {
            let w = 1 + (bytes[24] as u32 | ((bytes[25] as u32) << 8) | ((bytes[26] as u32) << 16));
            let h = 1 + (bytes[27] as u32 | ((bytes[28] as u32) << 8) | ((bytes[29] as u32) << 16));
            if w > 0 && h > 0 {
                return Some((w, h));
            }
        } else if chunk == b"VP8L" && bytes.len() >= 25 && bytes[20] == 0x2F {
            let bits = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
            let w = (bits & 0x3FFF) + 1;
            let h = ((bits >> 14) & 0x3FFF) + 1;
            if w > 0 && h > 0 {
                return Some((w, h));
            }
        } else if chunk == b"VP8 " && bytes.len() >= 30 && bytes[23] == 0x9D && bytes[24] == 0x01 && bytes[25] == 0x2A {
            let w = (u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3FFF) as u32;
            let h = (u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3FFF) as u32;
            if w > 0 && h > 0 {
                return Some((w, h));
            }
        }
    }

    // 3. JPEG: SOI (FF D8) -> scan for SOF0..SOF3 / SOF5..SOF7 / SOF9..SOF11 / SOF13..SOF15
    if bytes.len() >= 12 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        let mut i = 2usize;
        while i + 9 < bytes.len() {
            if bytes[i] != 0xFF {
                i += 1;
                continue;
            }
            while i < bytes.len() && bytes[i] == 0xFF {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            let marker = bytes[i];
            i += 1;
            if marker == 0xD8 || marker == 0xD9 || marker == 0x01 || (0xD0..=0xD7).contains(&marker)
            {
                continue;
            }
            if i + 2 > bytes.len() {
                break;
            }
            let seg_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
            if seg_len < 2 || i + seg_len > bytes.len() {
                break;
            }
            let is_sof = matches!(
                marker,
                0xC0 | 0xC1 | 0xC2 | 0xC3 | 0xC5 | 0xC6 | 0xC7 | 0xC9 | 0xCA | 0xCB | 0xCD | 0xCE | 0xCF
            );
            if is_sof && seg_len >= 7 {
                let h = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]) as u32;
                let w = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
                if w > 0 && h > 0 {
                    return Some((w, h));
                }
            }
            i += seg_len;
        }
    }

    None
}

/// Evaluates how well an image fits a 2:3 vertical game poster slot.
/// Returns `None` if the image is broken/tiny; returns `(score, is_aaa_grade)`.
pub fn evaluate_cover_quality(bytes: &[u8]) -> Option<(i32, bool)> {
    let (w, h) = inspect_image_dimensions(bytes)?;
    if w < 180 || h < 200 {
        return None;
    }
    let ratio = w as f32 / h as f32;
    let mut score = 0i32;

    // Ideal vertical 2:3 game poster (e.g., 600x900, 1200x1600, 400x600)
    let is_ideal_portrait = (0.55..=0.82).contains(&ratio);
    if is_ideal_portrait {
        score += 450;
    } else if (0.45..=1.05).contains(&ratio) {
        score += 220;
    } else {
        // Horizontal image as cover fallback -> heavy penalty so vertical posters always win!
        score -= 220;
    }

    // Crisp resolution bonus
    if w >= 600 && h >= 850 {
        score += 220;
    } else if w >= 400 && h >= 550 {
        score += 130;
    } else if w >= 280 {
        score += 60;
    }

    let is_aaa = is_ideal_portrait && w >= 550 && h >= 800;
    Some((score, is_aaa))
}

/// Evaluates how well an image fits a widescreen cinematic Hero / Splash Art banner.
/// Returns `None` if too small or broken; returns `(score, is_aaa_grade)`.
pub fn evaluate_hero_quality(bytes: &[u8]) -> Option<(i32, bool)> {
    let (w, h) = inspect_image_dimensions(bytes)?;
    if w < 460 || h < 200 {
        return None;
    }
    let ratio = w as f32 / h as f32;
    let mut score = 0i32;

    // Ideal widescreen (16:9 = 1.78, Steam library_hero = 3.10)
    let is_ideal_wide = (1.45..=3.6).contains(&ratio);
    if is_ideal_wide {
        score += 450;
    } else if (1.15..=4.2).contains(&ratio) {
        score += 180;
    } else {
        // Reject portrait images for hero banner if anything wide exists
        score -= 350;
    }

    if w >= 1600 {
        score += 260;
    } else if w >= 1000 {
        score += 180;
    } else if w >= 720 {
        score += 90;
    }

    let is_aaa = is_ideal_wide && w >= 1200 && h >= 400;
    Some((score, is_aaa))
}

/// Evaluates whether an image is a crisp transparent PNG logo.
pub fn evaluate_logo_quality(bytes: &[u8]) -> Option<(i32, bool)> {
    // Strictly require PNG for transparent game logos
    if bytes.len() < 24 || &bytes[0..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let (w, h) = inspect_image_dimensions(bytes)?;
    if w < 120 || h < 40 {
        return None;
    }
    let ratio = w as f32 / h as f32;
    let mut score = 200i32;
    if ratio >= 0.9 {
        score += 150;
    }
    if w >= 400 {
        score += 150;
    } else if w >= 220 {
        score += 80;
    }
    let is_aaa = w >= 260 && ratio >= 0.9;
    Some((score, is_aaa))
}

// ---------------------------------------------------------------------------
// 1. Steam Store Public Search + Release Year Resolution (Zero API Key)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct SteamSearchEnvelope {
    items: Option<Vec<SteamSearchHit>>,
}

#[derive(Debug, Deserialize)]
struct SteamSearchHit {
    id: u64,
    name: String,
    tiny_image: Option<String>,
}

async fn search_steam_artwork_options(client: &Client, query: &str) -> Vec<ArtworkOption> {
    let url = format!(
        "https://store.steampowered.com/api/storesearch/?term={}&l=english&cc=US",
        urlencoding::encode(query)
    );
    let resp = match client.get(&url).send().await {
        Ok(r) if r.status().is_success() => r,
        _ => return Vec::new(),
    };
    let Ok(parsed) = resp.json::<SteamSearchEnvelope>().await else {
        return Vec::new();
    };
    let hits: Vec<SteamSearchHit> = parsed.items.unwrap_or_default().into_iter().take(6).collect();
    if hits.is_empty() {
        return Vec::new();
    }

    // Fetch exact release year for top 5 Steam candidates concurrently so remakes & originals
    // display their exact year badge (e.g. 2023 vs 2005) and score accurately!
    let mut handles = Vec::with_capacity(hits.len());
    for hit in hits {
        let c = client.clone();
        handles.push(tokio::spawn(async move {
            let year = fetch_steam_release_year(&c, hit.id)
                .await
                .or_else(|| extract_year_from_text(&hit.name));
            let appid = hit.id.to_string();
            let cover_url = Some(format!(
                "https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/library_600x900_2x.jpg"
            ));
            let hero_url = Some(format!(
                "https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/library_hero.jpg"
            ));
            let logo_url = Some(format!(
                "https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/logo.png"
            ));
            let _ = hit.tiny_image;
            ArtworkOption {
                id: format!("steam:{appid}"),
                title: hit.name,
                source: "Steam".into(),
                release_year: year,
                cover_url,
                hero_url,
                logo_url,
                steam_appid: Some(appid),
            }
        }));
    }

    let mut out = Vec::new();
    for h in handles {
        if let Ok(opt) = h.await {
            out.push(opt);
        }
    }
    out
}

pub async fn fetch_steam_release_year(client: &Client, appid: u64) -> Option<i32> {
    let url = format!(
        "https://store.steampowered.com/api/appdetails?appids={appid}&filters=release_date&l=english"
    );
    let resp = client.get(&url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let root: serde_json::Value = resp.json().await.ok()?;
    let date_str = root
        .get(appid.to_string())?
        .get("data")?
        .get("release_date")?
        .get("date")?
        .as_str()?;
    extract_year_from_text(date_str)
}

// ---------------------------------------------------------------------------
// 1b. Epic Games Store Public GraphQL Catalog (Zero API Key — Ultra High-Res Key Art!)
// ---------------------------------------------------------------------------

async fn search_epic_public_artwork_options(client: &Client, query: &str) -> Vec<ArtworkOption> {
    let gql = r#"
        query searchStoreQuery($keywords: String!, $count: Int) {
            Catalog {
                searchStore(keywords: $keywords, count: $count, category: "games/edition/base|bundles/games") {
                    elements {
                        id
                        title
                        effectiveDate
                        keyImages {
                            type
                            url
                        }
                    }
                }
            }
        }
    "#;
    let body = serde_json::json!({
        "query": gql,
        "variables": { "keywords": query, "count": 5 }
    });
    let resp = match client
        .post("https://graphql.epicgames.com/graphql")
        .header("Content-Type", "application/json")
        .json(&body)
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r,
        _ => return Vec::new(),
    };
    let Ok(val) = resp.json::<serde_json::Value>().await else {
        return Vec::new();
    };

    let Some(elements) = val
        .get("data")
        .and_then(|d| d.get("Catalog"))
        .and_then(|c| c.get("searchStore"))
        .and_then(|s| s.get("elements"))
        .and_then(|e| e.as_array())
    else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for el in elements {
        let Some(title) = el.get("title").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let id = el.get("id").and_then(|v| v.as_str()).unwrap_or(title);
        let year = el
            .get("effectiveDate")
            .and_then(|v| v.as_str())
            .and_then(extract_year_from_text)
            .or_else(|| extract_year_from_text(title));
        let images = el.get("keyImages").and_then(|v| v.as_array());
        let pick = |types: &[&str]| -> Option<String> {
            let arr = images?;
            for t in types {
                if let Some(u) = arr.iter().find_map(|img| {
                    if img.get("type").and_then(|v| v.as_str()) == Some(*t) {
                        img.get("url")
                            .and_then(|v| v.as_str())
                            .filter(|s| s.starts_with("http"))
                            .map(|s| s.to_string())
                    } else {
                        None
                    }
                }) {
                    return Some(u);
                }
            }
            None
        };

        let cover_url = pick(&["OfferImageTall", "DieselGameBoxTall", "Thumbnail"]);
        let hero_url = pick(&["OfferImageWide", "DieselGameBoxWide", "DieselGameBox"]);
        let logo_url = pick(&["DieselGameBoxLogo", "ProductLogo"]);
        if cover_url.is_none() && hero_url.is_none() {
            continue;
        }
        out.push(ArtworkOption {
            id: format!("epicpub:{id}"),
            title: title.to_string(),
            source: "Epic Store".into(),
            release_year: year,
            cover_url,
            hero_url,
            logo_url,
            steam_appid: None,
        });
    }
    out
}

// ---------------------------------------------------------------------------
// 2. GOG Public Catalog API (Zero API Key)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct GogCatalogResp {
    products: Option<Vec<GogCatalogProduct>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GogCatalogProduct {
    id: Option<String>,
    title: Option<String>,
    release_date: Option<String>,
    cover_vertical: Option<String>,
    cover_horizontal: Option<String>,
}

async fn search_gog_artwork_options(client: &Client, query: &str) -> Vec<ArtworkOption> {
    let url = format!(
        "https://catalog.gog.com/v1/catalog?query={}&limit=6&productType=in:game&locale=en-US",
        urlencoding::encode(query)
    );
    let resp = match client.get(&url).send().await {
        Ok(r) if r.status().is_success() => r,
        _ => return Vec::new(),
    };
    let Ok(parsed) = resp.json::<GogCatalogResp>().await else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for prod in parsed.products.unwrap_or_default() {
        let Some(title) = prod.title.filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        let year = prod
            .release_date
            .as_deref()
            .and_then(extract_year_from_text)
            .or_else(|| extract_year_from_text(&title));
        let cover_url = prod
            .cover_vertical
            .filter(|s| s.starts_with("http"));
        let hero_url = prod
            .cover_horizontal
            .filter(|s| s.starts_with("http"));
        if cover_url.is_none() && hero_url.is_none() {
            continue;
        }
        let pid = prod.id.unwrap_or_else(|| title.to_lowercase());
        out.push(ArtworkOption {
            id: format!("gog:{pid}"),
            title,
            source: "GOG".into(),
            release_year: year,
            cover_url,
            hero_url,
            logo_url: None,
            steam_appid: None,
        });
    }
    out
}

// ---------------------------------------------------------------------------
// 3. Microsoft Store Public Autosuggest + DisplayCatalog (Zero API Key)
// ---------------------------------------------------------------------------

async fn search_msstore_artwork_options(client: &Client, query: &str) -> Vec<ArtworkOption> {
    let suggest_url = format!(
        "https://www.microsoft.com/msstoreapiprod/api/autosuggest?market=en-us&clientId=7F27B536-CF6B-4C65-8638-A0F8CBDFCA65&sources=DCatAll-Products&counts=6&query={}",
        urlencoding::encode(query)
    );
    let resp = match client.get(&suggest_url).send().await {
        Ok(r) if r.status().is_success() => r,
        _ => return Vec::new(),
    };
    let Ok(val) = resp.json::<serde_json::Value>().await else {
        return Vec::new();
    };

    let mut big_ids = Vec::new();
    if let Some(sets) = val.get("ResultSets").and_then(|v| v.as_array()) {
        for set in sets {
            if let Some(suggests) = set.get("Suggests").and_then(|v| v.as_array()) {
                for s in suggests {
                    if let Some(pid) = s
                        .get("Metas")
                        .and_then(|m| m.as_array())
                        .and_then(|arr| {
                            arr.iter().find_map(|item| {
                                if item.get("Key").and_then(|k| k.as_str()) == Some("BigCatalogId") {
                                    item.get("Value").and_then(|v| v.as_str())
                                } else {
                                    None
                                }
                            })
                        })
                    {
                        let up = pid.trim().to_ascii_uppercase();
                        if up.len() == 12 && !big_ids.contains(&up) {
                            big_ids.push(up);
                        }
                    }
                }
            }
        }
    }

    if big_ids.is_empty() {
        return Vec::new();
    }

    let catalog_url = format!(
        "https://displaycatalog.mp.microsoft.com/v7.0/products?bigIds={}&market=US&languages=en-US,neutral",
        big_ids.join(",")
    );
    let cat_resp = match client.get(&catalog_url).send().await {
        Ok(r) if r.status().is_success() => r,
        _ => return Vec::new(),
    };
    let Ok(cat_val) = cat_resp.json::<serde_json::Value>().await else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for prod in cat_val
        .get("Products")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
    {
        if prod.get("ProductKind").and_then(|v| v.as_str()) != Some("Game") {
            continue;
        }
        let pid = prod
            .get("ProductId")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let loc = prod
            .get("LocalizedProperties")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first());
        let Some(title) = loc
            .and_then(|l| l.get("ProductTitle"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let year = prod
            .get("MarketProperties")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|m| m.get("OriginalReleaseDate"))
            .and_then(|v| v.as_str())
            .and_then(extract_year_from_text)
            .or_else(|| extract_year_from_text(title));

        let images = loc
            .and_then(|l| l.get("Images"))
            .and_then(|v| v.as_array());
        let pick_img = |purposes: &[&str]| -> Option<String> {
            let arr = images?;
            for purpose in purposes {
                let best = arr
                    .iter()
                    .filter(|img| {
                        img.get("ImagePurpose")
                            .and_then(|v| v.as_str())
                            .is_some_and(|p| p.eq_ignore_ascii_case(purpose))
                    })
                    .max_by_key(|img| img.get("Width").and_then(|v| v.as_i64()).unwrap_or(0));
                if let Some(uri) = best.and_then(|i| i.get("Uri")).and_then(|v| v.as_str()) {
                    let u = uri.trim();
                    if u.starts_with("//") {
                        return Some(format!("https:{u}"));
                    }
                    if u.starts_with("http") {
                        return Some(u.to_string());
                    }
                }
            }
            None
        };

        let cover_url = pick_img(&["Poster", "BoxArt", "BrandedKeyArt"]);
        let hero_url = pick_img(&["SuperHeroArt", "TitledHeroArt"]);
        let logo_url = pick_img(&["Logo"]);

        if cover_url.is_none() && hero_url.is_none() {
            continue;
        }

        out.push(ArtworkOption {
            id: format!("msstore:{pid}"),
            title: title.to_string(),
            source: "Microsoft Store".into(),
            release_year: year,
            cover_url,
            hero_url,
            logo_url,
            steam_appid: None,
        });
    }

    out
}

// ---------------------------------------------------------------------------
// 4. Wikipedia / Wikimedia Public API (Zero API Key — PC Exclusives like Tarkov/LoL/Valorant)
// ---------------------------------------------------------------------------

async fn search_wikipedia_artwork_options(client: &Client, query: &str) -> Vec<ArtworkOption> {
    let search_term = format!("{query} video game");
    let url = format!(
        "https://en.wikipedia.org/w/api.php?action=query&generator=search&gsrsearch={}&gsrlimit=4&prop=pageimages|extracts&piprop=original|thumbnail&pithumbsize=800&exintro=1&explaintext=1&exsentences=2&format=json",
        urlencoding::encode(&search_term)
    );
    let resp = match client.get(&url).send().await {
        Ok(r) if r.status().is_success() => r,
        _ => return Vec::new(),
    };
    let Ok(val) = resp.json::<serde_json::Value>().await else {
        return Vec::new();
    };

    let Some(pages) = val
        .get("query")
        .and_then(|q| q.get("pages"))
        .and_then(|p| p.as_object())
    else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for (page_id, page) in pages {
        let Some(raw_title) = page.get("title").and_then(|v| v.as_str()) else {
            continue;
        };
        let extract = page.get("extract").and_then(|v| v.as_str()).unwrap_or("");
        let lower_ex = extract.to_lowercase();
        let lower_t = raw_title.to_lowercase();
        if !lower_ex.contains("video game")
            && !lower_ex.contains("shooter")
            && !lower_ex.contains("rpg")
            && !lower_ex.contains("battle royale")
            && !lower_t.contains("video game")
        {
            continue;
        }

        let img_url = page
            .get("original")
            .and_then(|o| o.get("source"))
            .or_else(|| page.get("thumbnail").and_then(|t| t.get("source")))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| s.starts_with("http") && !s.to_lowercase().ends_with(".svg"));

        let Some(cover) = img_url else {
            continue;
        };

        let clean_title = raw_title
            .replace(" (video game)", "")
            .replace(" (game)", "")
            .trim()
            .to_string();
        let year = extract_year_from_text(raw_title).or_else(|| extract_year_from_text(extract));

        out.push(ArtworkOption {
            id: format!("wiki:{page_id}"),
            title: clean_title,
            source: "Wikipedia".into(),
            release_year: year,
            cover_url: Some(cover.to_string()),
            hero_url: None,
            logo_url: None,
            steam_appid: None,
        });
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_remake_vs_original_year_scoring() {
        // When exe compile year is 2023, Resident Evil 4 (2023) MUST strongly beat 2005 original!
        let s_2023 = score_artwork_candidate(
            "Resident Evil 4",
            Some(2023),
            "Resident Evil 4",
            Some(2023),
            Some(2050650),
        );
        let s_2005 = score_artwork_candidate(
            "Resident Evil 4",
            Some(2023),
            "Resident Evil 4 (2005)",
            Some(2005),
            Some(254700),
        );
        assert!(s_2023 > s_2005 + 250);

        // Conversely, if user has the 2005 binary, 2005 MUST beat 2023!
        let old_2005 = score_artwork_candidate(
            "Resident Evil 4",
            Some(2005),
            "Resident Evil 4 (2005)",
            Some(2005),
            Some(254700),
        );
        let old_2023 = score_artwork_candidate(
            "Resident Evil 4",
            Some(2005),
            "Resident Evil 4",
            Some(2023),
            Some(2050650),
        );
        assert!(old_2005 > old_2023 + 200);

        // Without a year hint, newer remake beats older original on exact title tie
        let no_hint_new = score_artwork_candidate(
            "Dead Space",
            None,
            "Dead Space",
            Some(2023),
            Some(1693980),
        );
        let no_hint_old = score_artwork_candidate(
            "Dead Space",
            None,
            "Dead Space (2008)",
            Some(2008),
            Some(17470),
        );
        assert!(no_hint_new > no_hint_old);
    }

    #[test]
    fn test_read_pe_compile_timestamp() {
        // Craft a minimal valid PE header with TimeDateStamp = 2023-03-24 (1679616000)
        let tmp = std::env::temp_dir().join(format!("gl_pe_test_{}.exe", uuid::Uuid::new_v4()));
        let mut bytes = vec![0u8; 256];
        bytes[0] = b'M';
        bytes[1] = b'Z';
        bytes[60..64].copy_from_slice(&128u32.to_le_bytes());
        bytes[128..132].copy_from_slice(b"PE\0\0");
        bytes[136..140].copy_from_slice(&1_679_616_000u32.to_le_bytes());
        std::fs::write(&tmp, &bytes).unwrap();

        assert_eq!(read_pe_or_file_year(&tmp), Some(2023));
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn test_inspect_image_dimensions_and_quality_scoring() {
        // Minimal PNG header: 600x900 vertical 2:3 poster -> AAA cover!
        let mut png_cover = Vec::new();
        png_cover.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        png_cover.extend_from_slice(&13u32.to_be_bytes());
        png_cover.extend_from_slice(b"IHDR");
        png_cover.extend_from_slice(&600u32.to_be_bytes());
        png_cover.extend_from_slice(&900u32.to_be_bytes());
        assert_eq!(inspect_image_dimensions(&png_cover), Some((600, 900)));
        let (cover_score, is_aaa_cover) = evaluate_cover_quality(&png_cover).unwrap();
        assert!(is_aaa_cover);
        assert!(cover_score >= 600);

        // Minimal PNG header: 1920x620 widescreen banner -> AAA hero, NOT ideal cover!
        let mut png_hero = Vec::new();
        png_hero.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        png_hero.extend_from_slice(&13u32.to_be_bytes());
        png_hero.extend_from_slice(b"IHDR");
        png_hero.extend_from_slice(&1920u32.to_be_bytes());
        png_hero.extend_from_slice(&620u32.to_be_bytes());
        let (hero_score, is_aaa_hero) = evaluate_hero_quality(&png_hero).unwrap();
        assert!(is_aaa_hero);
        assert!(hero_score >= 650);
        let (wide_as_cover, wide_is_aaa) = evaluate_cover_quality(&png_hero).unwrap();
        assert!(!wide_is_aaa);
        assert!(cover_score > wide_as_cover + 400);
    }
}
