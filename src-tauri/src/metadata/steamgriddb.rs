use crate::integrations::secrets::{get_secret, KEY_STEAMGRIDDB_API};
use crate::metadata::artwork::{score_artwork_candidate, ArtworkOption};
use chrono::{DateTime, Datelike, Utc};
use reqwest::Client;
use serde::Deserialize;

#[derive(Debug, Default)]
pub struct SteamGridDbAssets {
    pub steamgriddb_id: Option<i64>,
    pub cover_url: Option<String>,
    pub hero_url: Option<String>,
    pub logo_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SgdbResponse<T> {
    success: bool,
    data: Option<T>,
}

#[derive(Debug, Deserialize)]
struct SgdbGame {
    id: i64,
    #[serde(default)]
    name: String,
    release_date: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct SgdbAsset {
    url: String,
}

pub async fn fetch_steamgriddb_assets(
    client: &Client,
    title: &str,
    steam_appid: Option<&str>,
    year_hint: Option<i32>,
) -> Option<SteamGridDbAssets> {
    let api_key = get_secret(KEY_STEAMGRIDDB_API)?;

    // 1. Resolve SteamGridDB game ID (preferring exact Steam AppID, otherwise year/remake-ranked search)
    let sgdb_id: i64 = if let Some(appid) = steam_appid {
        let url = format!("https://www.steamgriddb.com/api/v2/games/steam/{appid}");
        let resp = client.get(&url).bearer_auth(&api_key).send().await.ok()?;
        if resp.status().is_success() {
            let parsed: SgdbResponse<SgdbGame> = resp.json().await.ok()?;
            parsed.data.map(|g| g.id)
        } else {
            None
        }
    } else {
        None
    }
    .or(search_sgdb_by_title(client, &api_key, title, year_hint).await)?;

    // 2. Fetch Cover (600x900, preferring official style first), Hero, and Transparent Logo in parallel
    let grid_official_url = format!(
        "https://www.steamgriddb.com/api/v2/grids/game/{sgdb_id}?dimensions=600x900&styles=official&types=static&nsfw=false&humor=false"
    );
    let grid_fallback_url = format!(
        "https://www.steamgriddb.com/api/v2/grids/game/{sgdb_id}?dimensions=600x900&styles=alternate&types=static&nsfw=false&humor=false"
    );
    let hero_url = format!(
        "https://www.steamgriddb.com/api/v2/heroes/game/{sgdb_id}?styles=alternate,blurred&types=static&nsfw=false&humor=false"
    );
    let logo_url = format!(
        "https://www.steamgriddb.com/api/v2/logos/game/{sgdb_id}?styles=official&types=static&nsfw=false&humor=false"
    );

    let (cover_off, cover_alt, hero, logo) = tokio::join!(
        fetch_first_asset(client, &api_key, &grid_official_url),
        fetch_first_asset(client, &api_key, &grid_fallback_url),
        fetch_first_asset(client, &api_key, &hero_url),
        fetch_first_asset(client, &api_key, &logo_url),
    );
    let cover = cover_off.or(cover_alt);

    Some(SteamGridDbAssets {
        steamgriddb_id: Some(sgdb_id),
        cover_url: cover,
        hero_url: hero,
        logo_url: logo,
    })
}

/// Optional SteamGridDB candidates for the visual Artwork Picker (returns empty if user has no key).
pub async fn search_steamgriddb_options(
    client: &Client,
    query: &str,
    year_hint: Option<i32>,
) -> Vec<ArtworkOption> {
    let Some(api_key) = get_secret(KEY_STEAMGRIDDB_API) else {
        return Vec::new();
    };
    let url = format!(
        "https://www.steamgriddb.com/api/v2/search/autocomplete/{}",
        urlencoding::encode(query)
    );
    let resp = match client.get(&url).bearer_auth(&api_key).send().await {
        Ok(r) if r.status().is_success() => r,
        _ => return Vec::new(),
    };
    let Ok(parsed) = resp.json::<SgdbResponse<Vec<SgdbGame>>>().await else {
        return Vec::new();
    };
    let Some(mut games) = parsed.data else {
        return Vec::new();
    };

    games.sort_by_key(|g| {
        let y = sgdb_release_year(g.release_date);
        -score_artwork_candidate(query, year_hint, &g.name, y, None)
    });

    let mut handles = Vec::new();
    for g in games.into_iter().take(3) {
        let c = client.clone();
        let key = api_key.clone();
        handles.push(tokio::spawn(async move {
            let gid = g.id;
            let year = sgdb_release_year(g.release_date);
            let grid_url = format!(
                "https://www.steamgriddb.com/api/v2/grids/game/{gid}?dimensions=600x900&types=static&nsfw=false&humor=false"
            );
            let hero_url = format!(
                "https://www.steamgriddb.com/api/v2/heroes/game/{gid}?types=static&nsfw=false&humor=false"
            );
            let logo_url = format!(
                "https://www.steamgriddb.com/api/v2/logos/game/{gid}?types=static&nsfw=false&humor=false"
            );
            let (cover, hero, logo) = tokio::join!(
                fetch_first_asset(&c, &key, &grid_url),
                fetch_first_asset(&c, &key, &hero_url),
                fetch_first_asset(&c, &key, &logo_url),
            );
            ArtworkOption {
                id: format!("sgdb:{gid}"),
                title: g.name,
                source: "SteamGridDB".into(),
                release_year: year,
                cover_url: cover,
                hero_url: hero,
                logo_url: logo,
                steam_appid: None,
            }
        }));
    }

    let mut out = Vec::new();
    for h in handles {
        if let Ok(opt) = h.await {
            if opt.cover_url.is_some() || opt.hero_url.is_some() {
                out.push(opt);
            }
        }
    }
    out
}

fn sgdb_release_year(ts: Option<i64>) -> Option<i32> {
    let t = ts?;
    if t <= 0 {
        return None;
    }
    DateTime::<Utc>::from_timestamp(t, 0).map(|dt| dt.year())
}

async fn search_sgdb_by_title(
    client: &Client,
    api_key: &str,
    title: &str,
    year_hint: Option<i32>,
) -> Option<i64> {
    let mut queries = vec![title.to_string()];
    if title.contains(' ') && title.split_whitespace().count() == 2 {
        queries.push(title.replace(' ', ""));
    }
    for q in queries {
        let url = format!(
            "https://www.steamgriddb.com/api/v2/search/autocomplete/{}",
            urlencoding::encode(&q)
        );
        let resp = match client.get(&url).bearer_auth(api_key).send().await {
            Ok(r) if r.status().is_success() => r,
            _ => continue,
        };
        let Ok(parsed) = resp.json::<SgdbResponse<Vec<SgdbGame>>>().await else {
            continue;
        };
        if parsed.success {
            if let Some(games) = parsed.data {
                let best = games
                    .into_iter()
                    .map(|g| {
                        let y = sgdb_release_year(g.release_date);
                        let score = score_artwork_candidate(title, year_hint, &g.name, y, None);
                        (score, g.id)
                    })
                    .filter(|(s, _)| *s >= 500)
                    .max_by_key(|(s, _)| *s);
                if let Some((_, id)) = best {
                    return Some(id);
                }
            }
        }
    }
    None
}

async fn fetch_first_asset(client: &Client, api_key: &str, url: &str) -> Option<String> {
    let resp = client.get(url).bearer_auth(api_key).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let parsed: SgdbResponse<Vec<SgdbAsset>> = resp.json().await.ok()?;
    if !parsed.success {
        return None;
    }
    parsed.data?.into_iter().next().map(|a| a.url)
}
