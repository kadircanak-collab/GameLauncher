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

    let (steam_opts, gog_opts, ms_opts, wiki_opts, sgdb_opts) = tokio::join!(
        search_steam_artwork_options(client, clean_query),
        search_gog_artwork_options(client, clean_query),
        search_msstore_artwork_options(client, clean_query),
        search_wikipedia_artwork_options(client, clean_query),
        steamgriddb::search_steamgriddb_options(client, clean_query, effective_year),
    );

    let mut combined: Vec<(i32, ArtworkOption)> = Vec::new();
    let mut seen_covers = HashSet::new();

    let all = steam_opts
        .into_iter()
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

/// Finds the single best zero-API-key artwork match for automatic enrichment of non-Steam titles
/// (e.g., Escape from Tarkov, Valorant, League of Legends, Battle.net, EA, Ubisoft, custom games).
pub async fn find_best_zero_api_artwork(
    client: &Client,
    title: &str,
    year_hint: Option<i32>,
) -> Option<ArtworkOption> {
    let options = search_artwork_options(client, title, year_hint).await;
    options.into_iter().next()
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
}
