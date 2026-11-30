use crate::integrations::secrets::{get_secret, KEY_STEAMGRIDDB_API};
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
}

#[derive(Debug, Deserialize)]
struct SgdbAsset {
    url: String,
}

pub async fn fetch_steamgriddb_assets(
    client: &Client,
    title: &str,
    steam_appid: Option<&str>,
) -> Option<SteamGridDbAssets> {
    let api_key = get_secret(KEY_STEAMGRIDDB_API)?;

    // 1. Resolve SteamGridDB game ID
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
    .or(search_sgdb_by_title(client, &api_key, title).await)?;

    // 2. Fetch Cover (600x900), Hero (Splash Art), and Transparent Logo in parallel
    let grid_url = format!(
        "https://www.steamgriddb.com/api/v2/grids/game/{sgdb_id}?dimensions=600x900&types=static&nsfw=false&humor=false"
    );
    let hero_url = format!(
        "https://www.steamgriddb.com/api/v2/heroes/game/{sgdb_id}?types=static&nsfw=false&humor=false"
    );
    let logo_url = format!(
        "https://www.steamgriddb.com/api/v2/logos/game/{sgdb_id}?types=static&nsfw=false&humor=false"
    );

    let (cover, hero, logo) = tokio::join!(
        fetch_first_asset(client, &api_key, &grid_url),
        fetch_first_asset(client, &api_key, &hero_url),
        fetch_first_asset(client, &api_key, &logo_url),
    );

    Some(SteamGridDbAssets {
        steamgriddb_id: Some(sgdb_id),
        cover_url: cover,
        hero_url: hero,
        logo_url: logo,
    })
}

async fn search_sgdb_by_title(client: &Client, api_key: &str, title: &str) -> Option<i64> {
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
            if let Some(id) = parsed.data.and_then(|d| d.into_iter().next()).map(|g| g.id) {
                return Some(id);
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
