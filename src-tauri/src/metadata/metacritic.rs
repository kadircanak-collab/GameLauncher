use crate::db::models::{normalize_title, GameMetadata};
use crate::integrations::secrets::{get_secret, KEY_IGDB_CLIENT_ID, KEY_IGDB_CLIENT_SECRET};
use regex::Regex;
use reqwest::Client;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct SteamSearchResp {
    items: Option<Vec<SteamSearchItem>>,
}

#[derive(Debug, Deserialize)]
struct SteamSearchItem {
    id: u64,
    name: String,
}

#[derive(Debug, Deserialize)]
struct McAutosuggestResp {
    data: Option<McAutosuggestData>,
}

#[derive(Debug, Deserialize)]
struct McAutosuggestData {
    items: Option<Vec<McItem>>,
}

#[derive(Debug, Deserialize)]
struct McItem {
    title: Option<String>,
    #[serde(rename = "type")]
    item_type: Option<String>,
    slug: Option<String>,
    #[serde(rename = "criticScoreSummary")]
    critic_score_summary: Option<McScoreSummary>,
}

#[derive(Debug, Deserialize)]
struct McScoreSummary {
    score: Option<i32>,
}

#[derive(Debug, Deserialize)]
struct TwitchTokenResp {
    access_token: String,
}

#[derive(Debug, Deserialize)]
struct IgdbGame {
    id: i64,
    summary: Option<String>,
    aggregated_rating: Option<f64>,
    first_release_date: Option<i64>,
    genres: Option<Vec<IgdbNamed>>,
    cover: Option<IgdbImage>,
    artworks: Option<Vec<IgdbImage>>,
}

#[derive(Debug, Deserialize)]
struct IgdbNamed {
    name: String,
}

#[derive(Debug, Deserialize)]
struct IgdbImage {
    image_id: String,
}

#[derive(Debug, Default)]
pub struct MetacriticFetchResult {
    pub meta: GameMetadata,
    pub official_steam_name: Option<String>,
    pub resolved_steam_appid: Option<String>,
    pub cinematic_fallback_hero: Option<String>,
}

/// Fetches official Metacritic score & URL directly from Metacritic's backend API,
/// enriched with Steam Store details (description, genres, release date, developer,
/// fallback cover/splash art, and authoritative Steam Store title) and optional IGDB metadata.
pub async fn fetch_metacritic_and_details(
    client: &Client,
    title: &str,
    steam_appid: Option<&str>,
    year_hint: Option<i32>,
) -> Option<MetacriticFetchResult> {
    let mut meta = GameMetadata::default();
    let mut official_steam_name: Option<String> = None;
    let mut cinematic_fallback_hero: Option<String> = None;

    // 1. Fetch Steam Store details AND direct Metacritic backend concurrently
    let resolved_appid: Option<String> = match steam_appid {
        Some(id) => Some(id.to_string()),
        None => resolve_steam_appid(client, title, year_hint).await,
    };

    let (steam_res, direct_mc) = tokio::join!(
        async {
            if let Some(ref appid) = resolved_appid {
                fetch_steam_appdetails(client, appid).await
            } else {
                None
            }
        },
        fetch_metacritic_direct(client, title)
    );

    if let Some((sm, sname, _aid, fallback_hero)) = steam_res {
        meta = sm;
        cinematic_fallback_hero = fallback_hero;
        if steam_appid.is_some() {
            official_steam_name = sname;
        }
    }

    // Use direct Metacritic score when Steam didn't include one (e.g. CS2, ASTRONEER, League of Legends, RimWorld)
    if let Some((score, url)) = direct_mc {
        if meta.metacritic_score.is_none() {
            meta.metacritic_score = Some(score);
            meta.metacritic_url = Some(url);
        } else if meta.metacritic_url.is_none() {
            meta.metacritic_url = Some(url);
        }
    }

    // 2. Supplement with IGDB (if user configured free Twitch/IGDB credentials)
    if meta.metacritic_score.is_none() || meta.summary.is_none() || meta.cover_url.is_none() {
        if let Some(igdb) = fetch_igdb_metadata(client, title).await {
            meta.igdb_id = igdb.igdb_id;
            if meta.metacritic_score.is_none() {
                meta.metacritic_score = igdb.metacritic_score;
            }
            if meta.summary.is_none() {
                meta.summary = igdb.summary;
            }
            if meta.genres.is_empty() {
                meta.genres = igdb.genres;
            }
            if meta.release_date.is_none() {
                meta.release_date = igdb.release_date;
            }
            if meta.cover_url.is_none() {
                meta.cover_url = igdb.cover_url;
            }
            if meta.hero_url.is_none() {
                meta.hero_url = igdb.hero_url;
            }
        }
    }

    if meta.metacritic_score.is_some()
        || meta.summary.is_some()
        || meta.cover_url.is_some()
        || !meta.genres.is_empty()
        || official_steam_name.is_some()
    {
        Some(MetacriticFetchResult {
            meta,
            official_steam_name,
            resolved_steam_appid: resolved_appid,
            cinematic_fallback_hero,
        })
    } else {
        None
    }
}

/// Queries Metacritic's official autosuggest API and picks the closest exact game title match
/// (avoiding spin-offs like "Wild Rift" or "Console Edition" when the exact base game exists).
async fn fetch_metacritic_direct(client: &Client, title: &str) -> Option<(i32, String)> {
    let mut queries = vec![title.to_string()];
    let compact = title.replace(' ', "");
    if title.contains(' ') && title.split_whitespace().count() == 2 {
        queries.push(compact);
    }

    let target_norm = normalize_title(title);
    let target_compact = target_norm.replace(' ', "");

    for q in queries {
        let url = format!(
            "https://backend.metacritic.com/finder/metacritic/autosuggest/{}",
            urlencoding::encode(&q)
        );
        let resp = match client
            .get(&url)
            .header("Accept", "application/json")
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => r,
            _ => continue,
        };

        let Ok(parsed) = resp.json::<McAutosuggestResp>().await else {
            continue;
        };
        let Some(items) = parsed.data.and_then(|d| d.items) else {
            continue;
        };

        let mut best: Option<(i32, i32, String)> = None;
        for item in items {
            if item.item_type.as_deref() != Some("game-title") {
                continue;
            }
            let Some(score) = item
                .critic_score_summary
                .and_then(|s| s.score)
                .filter(|&sc| sc > 0)
            else {
                continue;
            };
            let Some(item_title) = item.title else {
                continue;
            };
            let cand_norm = normalize_title(&item_title);
            let cand_compact = cand_norm.replace(' ', "");

            let rank = if cand_norm == target_norm || cand_compact == target_compact {
                1000
            } else if cand_norm.starts_with(&target_norm) || target_norm.starts_with(&cand_norm) {
                let diff = (cand_norm.len() as i32 - target_norm.len() as i32).abs();
                let mut penalty = diff * 10;
                // Slightly penalize console/mobile spin-offs when looking for PC base game
                if cand_norm.contains("console")
                    || cand_norm.contains("wild rift")
                    || cand_norm.contains("pocket")
                {
                    penalty += 150;
                }
                (850 - penalty).max(0)
            } else {
                let t_words: Vec<&str> = target_norm.split_whitespace().collect();
                let c_words: Vec<&str> = cand_norm.split_whitespace().collect();
                let common = t_words.iter().filter(|w| c_words.contains(w)).count();
                let max_len = t_words.len().max(c_words.len()).max(1);
                ((common * 700) / max_len) as i32
            };

            if rank >= 600 {
                let mc_url = item
                    .slug
                    .map(|s| format!("https://www.metacritic.com/game/{s}/"))
                    .unwrap_or_else(|| {
                        format!(
                            "https://www.metacritic.com/search/{}/",
                            urlencoding::encode(title)
                        )
                    });
                if best.as_ref().map(|(br, _, _)| rank > *br).unwrap_or(true) {
                    best = Some((rank, score, mc_url));
                }
            }
        }

        if let Some((_, score, url)) = best {
            return Some((score, url));
        }
    }

    None
}

async fn resolve_steam_appid(
    client: &Client,
    title: &str,
    year_hint: Option<i32>,
) -> Option<String> {
    let mut queries = vec![title.to_string()];
    if title.contains(' ') && title.split_whitespace().count() == 2 {
        queries.push(title.replace(' ', ""));
    }

    let target_norm = normalize_title(title);
    if target_norm.len() < 2 {
        return None;
    }

    for q in queries {
        let url = format!(
            "https://store.steampowered.com/api/storesearch/?term={}&l=english&cc=US",
            urlencoding::encode(&q)
        );
        let resp = match client.get(&url).send().await {
            Ok(r) if r.status().is_success() => r,
            _ => continue,
        };
        let Ok(parsed) = resp.json::<SteamSearchResp>().await else {
            continue;
        };
        let Some(items) = parsed.items else {
            continue;
        };

        // Pre-filter strong title matches first
        let mut contenders: Vec<(i32, SteamSearchItem)> = items
            .into_iter()
            .map(|item| {
                let title_year = crate::metadata::artwork::extract_year_from_text(&item.name);
                let base_score = crate::metadata::artwork::score_artwork_candidate(
                    title,
                    year_hint,
                    &item.name,
                    title_year,
                    Some(item.id),
                );
                (base_score, item)
            })
            .filter(|(s, _)| *s >= 720)
            .collect();

        if contenders.is_empty() {
            continue;
        }

        contenders.sort_by(|a, b| b.0.cmp(&a.0));

        // When multiple Steam entries match closely (e.g. `Resident Evil 4` 2005 vs 2023 remake,
        // `Dead Space` 2008 vs 2023 remake), inspect their real Steam release years concurrently!
        let top_n = contenders.len().min(3);
        if top_n >= 2 {
            let mut handles = Vec::with_capacity(top_n);
            for (_, item) in contenders.into_iter().take(top_n) {
                let c = client.clone();
                let t = title.to_string();
                handles.push(tokio::spawn(async move {
                    let year = crate::metadata::artwork::fetch_steam_release_year(&c, item.id)
                        .await
                        .or_else(|| crate::metadata::artwork::extract_year_from_text(&item.name));
                    let final_score = crate::metadata::artwork::score_artwork_candidate(
                        &t,
                        year_hint,
                        &item.name,
                        year,
                        Some(item.id),
                    );
                    (final_score, item.id)
                }));
            }
            let mut best: Option<(i32, u64)> = None;
            for h in handles {
                if let Ok((sc, id)) = h.await {
                    if best.map(|(bs, _)| sc > bs).unwrap_or(true) {
                        best = Some((sc, id));
                    }
                }
            }
            if let Some((_, id)) = best {
                return Some(id.to_string());
            }
        } else {
            return Some(contenders[0].1.id.to_string());
        }
    }

    None
}

async fn fetch_steam_appdetails(
    client: &Client,
    appid: &str,
) -> Option<(GameMetadata, Option<String>, Option<String>, Option<String>)> {
    let url = format!("https://store.steampowered.com/api/appdetails?appids={appid}&l=english");
    let resp = client.get(&url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }

    let root: serde_json::Value = resp.json().await.ok()?;
    let entry = root.get(appid)?;
    if !entry.get("success").and_then(|v| v.as_bool()).unwrap_or(false) {
        return None;
    }
    let data = entry.get("data")?;

    let official_name = data
        .get("name")
        .and_then(|v| v.as_str())
        .map(crate::scanners::steam::clean_steam_title)
        .filter(|s| !s.is_empty() && !crate::scanners::steam::is_steam_placeholder_title(s));

    let metacritic_score = data
        .get("metacritic")
        .and_then(|m| m.get("score"))
        .and_then(|v| v.as_i64())
        .map(|v| v as i32);
    let metacritic_url = data
        .get("metacritic")
        .and_then(|m| m.get("url"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let summary = data
        .get("short_description")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let genres = data
        .get("genres")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|g| {
                    g.get("description")
                        .and_then(|d| d.as_str())
                        .map(|s| s.to_string())
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let release_date = data
        .get("release_date")
        .and_then(|r| r.get("date"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let developer = data
        .get("developers")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let estimated_size_bytes = data.get("pc_requirements").and_then(|pc| {
        let rec = pc.get("recommended").and_then(|v| v.as_str()).unwrap_or("");
        let min = pc.get("minimum").and_then(|v| v.as_str()).unwrap_or("");
        parse_required_storage_bytes(rec).or_else(|| parse_required_storage_bytes(min))
    });

    // Extract cinematic high-res fallback wallpaper (background_raw or first full screenshot)
    // in case an older Steam game lacks `library_hero.jpg`.
    let cinematic_fallback_hero = data
        .get("background_raw")
        .and_then(|v| v.as_str())
        .filter(|s| s.starts_with("http"))
        .map(|s| s.to_string())
        .or_else(|| {
            data.get("screenshots")
                .and_then(|v| v.as_array())
                .and_then(|arr| arr.first())
                .and_then(|s| s.get("path_full"))
                .and_then(|v| v.as_str())
                .filter(|s| s.starts_with("http"))
                .map(|s| s.to_string())
        });

    Some((
        GameMetadata {
            metacritic_score,
            metacritic_url,
            summary,
            genres,
            release_date,
            developer,
            estimated_size_bytes,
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
        official_name,
        Some(appid.to_string()),
        cinematic_fallback_hero,
    ))
}

/// Parses required install storage (e.g. "Storage: 70 GB available space" or "4500 MB")
/// from PC system requirements HTML into bytes.
pub fn parse_required_storage_bytes(html: &str) -> Option<i64> {
    if html.is_empty() {
        return None;
    }
    let re = Regex::new(
        r"(?i)(?:Storage|Hard\s*Drive|Disk\s*Space)[^0-9]{0,50}(\d+(?:[.,]\d+)?)\s*(TB|GB|MB)",
    )
    .ok()?;
    let caps = re.captures(html)?;
    let num: f64 = caps.get(1)?.as_str().replace(',', ".").parse().ok()?;
    if num <= 0.0 {
        return None;
    }
    let unit = caps.get(2)?.as_str().to_uppercase();
    let multiplier: f64 = match unit.as_str() {
        "TB" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        "GB" => 1024.0 * 1024.0 * 1024.0,
        "MB" => 1024.0 * 1024.0,
        _ => return None,
    };
    Some((num * multiplier).round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_required_storage_bytes() {
        let html_gb = "<li><strong>Storage:</strong> 70 GB available space</li>";
        let html_mb = "<li><strong>Hard Drive:</strong> 4500 MB free space</li>";
        let html_dec = "<li><strong>Disk Space:</strong> 1.5 GB available</li>";
        assert_eq!(
            parse_required_storage_bytes(html_gb),
            Some(70 * 1024 * 1024 * 1024)
        );
        assert_eq!(
            parse_required_storage_bytes(html_mb),
            Some(4500 * 1024 * 1024)
        );
        assert_eq!(
            parse_required_storage_bytes(html_dec),
            Some((1.5 * 1024.0 * 1024.0 * 1024.0) as i64)
        );
    }
}

async fn fetch_igdb_metadata(client: &Client, title: &str) -> Option<GameMetadata> {
    let client_id = get_secret(KEY_IGDB_CLIENT_ID)?;
    let client_secret = get_secret(KEY_IGDB_CLIENT_SECRET)?;

    let token_url = format!(
        "https://id.twitch.tv/oauth2/token?client_id={}&client_secret={}&grant_type=client_credentials",
        urlencoding::encode(&client_id),
        urlencoding::encode(&client_secret)
    );
    let token_resp = client.post(&token_url).send().await.ok()?;
    if !token_resp.status().is_success() {
        return None;
    }
    let token: TwitchTokenResp = token_resp.json().await.ok()?;

    let safe_title = title.replace('"', "");
    let query = format!(
        r#"search "{safe_title}"; fields id,summary,aggregated_rating,first_release_date,genres.name,cover.image_id,artworks.image_id; limit 1;"#
    );

    let resp = client
        .post("https://api.igdb.com/v4/games")
        .header("Client-ID", &client_id)
        .bearer_auth(&token.access_token)
        .body(query)
        .send()
        .await
        .ok()?;

    if !resp.status().is_success() {
        return None;
    }

    let games: Vec<IgdbGame> = resp.json().await.ok()?;
    let g = games.into_iter().next()?;

    let release_date = g.first_release_date.and_then(|ts| {
        chrono::DateTime::<chrono::Utc>::from_timestamp(ts, 0)
            .map(|dt| dt.format("%Y-%m-%d").to_string())
    });

    Some(GameMetadata {
        igdb_id: Some(g.id),
        metacritic_score: g.aggregated_rating.map(|r| r.round() as i32),
        summary: g.summary,
        genres: g
            .genres
            .unwrap_or_default()
            .into_iter()
            .map(|n| n.name)
            .collect(),
        release_date,
        cover_url: g.cover.map(|c| {
            format!(
                "https://images.igdb.com/igdb/image/upload/t_cover_big_2x/{}.jpg",
                c.image_id
            )
        }),
        hero_url: g
            .artworks
            .and_then(|mut a| a.drain(..).next())
            .map(|a| {
                format!(
                    "https://images.igdb.com/igdb/image/upload/t_1080p/{}.jpg",
                    a.image_id
                )
            }),
        ..Default::default()
    })
}
