use crate::db::models::normalize_title;
use reqwest::Client;
use serde::Deserialize;
use serde_json::json;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Default)]
pub struct HltbResult {
    pub main_hours: Option<f64>,
    pub extra_hours: Option<f64>,
    pub completionist_hours: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct HltbInitResponse {
    token: Option<String>,
    #[serde(rename = "hpKey")]
    hp_key: Option<String>,
    #[serde(rename = "hpVal")]
    hp_val: Option<String>,
}

#[derive(Debug, Deserialize)]
struct HltbSearchResponse {
    data: Option<Vec<HltbEntry>>,
}

#[derive(Debug, Deserialize)]
struct HltbEntry {
    game_name: String,
    comp_main: Option<i64>,
    comp_plus: Option<i64>,
    comp_100: Option<i64>,
}

/// Fetches Main Story, Main + Extras, and Completionist (%100) hours from HowLongToBeat
/// using the live `/api/search/site/init` -> `x-auth-token` -> `POST /api/search/site` protocol.
pub async fn fetch_hltb_hours(client: &Client, title: &str) -> Option<HltbResult> {
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);

    // 1. Obtain short-lived search auth token from HLTB init endpoint
    let init_url = format!("https://howlongtobeat.com/api/search/site/init?t={now_ms}");
    let init_resp = client
        .get(&init_url)
        .header("Referer", "https://howlongtobeat.com/")
        .header("Origin", "https://howlongtobeat.com")
        .send()
        .await
        .ok()?;

    if !init_resp.status().is_success() {
        return None;
    }

    let init_data: HltbInitResponse = init_resp.json().await.ok()?;
    let token = init_data.token?;

    // Build candidate search queries (original + spaceless compact variant for e.g. "Rim World" -> "RimWorld")
    let mut queries: Vec<Vec<String>> = Vec::new();
    let base_terms: Vec<String> = title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect();
    if base_terms.is_empty() {
        return None;
    }
    queries.push(base_terms.clone());
    if base_terms.len() == 2 {
        queries.push(vec![base_terms.join("")]);
    }

    let target_norm = normalize_title(title);
    let target_compact = target_norm.replace(' ', "");

    for terms in queries {
        let payload = json!({
            "searchType": "games",
            "searchTerms": terms,
            "searchPage": 1,
            "size": 10,
            "searchOptions": {
                "games": {
                    "userId": 0,
                    "platform": "",
                    "sortCategory": "popular",
                    "rangeCategory": "main",
                    "rangeTime": { "min": null, "max": null },
                    "gameplay": { "perspective": "", "flow": "", "genre": "", "difficulty": "" },
                    "rangeYear": { "min": "", "max": "" },
                    "modifier": ""
                },
                "users": { "sortCategory": "postcount" },
                "lists": { "sortCategory": "follows" },
                "filter": "",
                "sort": 0,
                "randomizer": 0
            },
            "useCache": true
        });

        let mut req = client
            .post("https://howlongtobeat.com/api/search/site")
            .header("Referer", "https://howlongtobeat.com/")
            .header("Origin", "https://howlongtobeat.com")
            .header("Content-Type", "application/json")
            .header("x-auth-token", &token);

        if let (Some(ref k), Some(ref v)) = (&init_data.hp_key, &init_data.hp_val) {
            if !k.is_empty() && !v.is_empty() {
                req = req.header("x-hp-key", k).header("x-hp-val", v);
            }
        }

        let resp = match req.json(&payload).send().await {
            Ok(r) if r.status().is_success() => r,
            _ => continue,
        };

        let Ok(parsed) = resp.json::<HltbSearchResponse>().await else {
            continue;
        };
        let Some(items) = parsed.data else {
            continue;
        };
        if items.is_empty() {
            continue;
        }

        let best = items
            .into_iter()
            .filter_map(|item| {
                let sim = title_similarity(
                    &target_norm,
                    &target_compact,
                    &normalize_title(&item.game_name),
                );
                if sim >= 200 {
                    Some((sim, item))
                } else {
                    None
                }
            })
            .max_by_key(|(sim, _)| *sim)
            .map(|(_, item)| item);

        if let Some(matched) = best {
            return Some(HltbResult {
                main_hours: secs_to_hours(matched.comp_main),
                extra_hours: secs_to_hours(matched.comp_plus),
                completionist_hours: secs_to_hours(matched.comp_100),
            });
        }
    }

    None
}

fn secs_to_hours(secs: Option<i64>) -> Option<f64> {
    let s = secs?;
    if s <= 0 {
        return None;
    }
    let hours = (s as f64) / 3600.0;
    Some((hours * 10.0).round() / 10.0)
}

fn title_similarity(target_norm: &str, target_compact: &str, cand_norm: &str) -> i32 {
    let cand_compact = cand_norm.replace(' ', "");
    if target_norm == cand_norm || target_compact == cand_compact {
        return 1000;
    }
    if cand_norm.starts_with(target_norm) || target_norm.starts_with(cand_norm) {
        let diff = (cand_norm.len() as i32 - target_norm.len() as i32).abs();
        return (750 - diff * 5).max(300);
    }
    let a_words: Vec<&str> = target_norm.split_whitespace().collect();
    let b_words: Vec<&str> = cand_norm.split_whitespace().collect();
    let overlap = a_words.iter().filter(|w| b_words.contains(w)).count() as i32;
    let total = a_words.len().max(b_words.len()).max(1) as i32;
    (overlap * 600) / total
}
