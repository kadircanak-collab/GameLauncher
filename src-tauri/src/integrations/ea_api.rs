use crate::db::models::{ConnectedAccount, NewGameInput, SyncSummary};
use crate::db::Database;
use crate::integrations::secrets::{get_secret, set_secret, KEY_EA_ACCESS_TOKEN};
use chrono::Utc;
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashSet;

pub const EA_LOGIN_URL: &str = "https://www.ea.com/login";
pub const EA_TOKEN_URL: &str = "https://accounts.ea.com/connect/auth?client_id=ORIGIN_JS_SDK&response_type=token&redirect_uri=nucleus:rest&prompt=none";

#[derive(Debug, Deserialize)]
struct EaPidMeResp {
    pid: Option<EaPidInfo>,
}

#[derive(Debug, Deserialize)]
struct EaPidInfo {
    #[serde(rename = "pidId")]
    pid_id: Option<serde_json::Value>,
    email: Option<String>,
}

#[derive(Debug, Deserialize)]
struct EaPersonasResp {
    personas: Option<EaPersonasInner>,
}

#[derive(Debug, Deserialize)]
struct EaPersonasInner {
    persona: Option<Vec<EaPersona>>,
}

#[derive(Debug, Deserialize)]
struct EaPersona {
    #[serde(rename = "displayName")]
    display_name: Option<String>,
    name: Option<String>,
}

#[derive(Debug, Clone)]
struct EaOwnedGame {
    offer_id: String,
    title: String,
    playtime_secs: i64,
}

/// Connects to EA App using the OAuth Bearer token captured from EA's official login portal,
/// fetches the user's EA ID + owned PC games via EA's modern Juno GraphQL API (with graceful
/// fallback to simpler GraphQL & Origin consolidated entitlements), and syncs them into SQLite.
pub async fn connect_and_sync_ea(
    db: &Database,
    access_token_opt: Option<String>,
) -> Result<SyncSummary, String> {
    let token = match access_token_opt.filter(|s| !s.trim().is_empty()) {
        Some(t) => {
            let trimmed = t.trim().to_string();
            set_secret(KEY_EA_ACCESS_TOKEN, &trimmed)?;
            trimmed
        }
        None => get_secret(KEY_EA_ACCESS_TOKEN).ok_or_else(|| {
            "EA hesabı bağlı değil veya oturum süresi dolmuş. Lütfen 'EA ile Güvenli Giriş' butonunu kullanın.".to_string()
        })?,
    };

    let client = Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;

    // 1. Fetch EA user profile (PID + EA ID display name)
    let (pid_id, display_name) = fetch_ea_identity(&client, &token).await?;

    // 2. Fetch owned EA-native PC games via modern EA App Juno GraphQL (falling back cleanly to Origin API)
    let (owned, query_succeeded) = match fetch_ea_juno_owned_games(&client, &token).await {
        Ok(list) => (list, true),
        Err(_) => match fetch_ea_origin_entitlements(&client, &token, &pid_id).await {
            Ok(list) => (list, true),
            Err(_) => (Vec::new(), false),
        },
    };

    let mut fetched = 0usize;
    let mut added = 0usize;
    let mut updated = 0usize;
    let mut kept_ids = HashSet::new();
    let mut seen_slugs = HashSet::new();

    for item in owned {
        let title = clean_ea_title(&item.title);
        if title.is_empty() || is_ea_non_game_title(&title) {
            continue;
        }
        let dedup_key = title.to_lowercase();
        if !seen_slugs.insert(dedup_key) {
            continue;
        }

        // Skip uninstalled EA ghosts if this exact title is already installed on another store (Steam/Epic/Xbox)
        let norm_title = crate::db::models::normalize_title(&title);
        if db
            .has_installed_title_on_other_source("ea", &norm_title)
            .unwrap_or(false)
        {
            continue;
        }

        let launch_uri = if !item.offer_id.is_empty() && item.offer_id.contains('.') {
            Some(format!("origin2://game/launch/?offerIds={}", item.offer_id))
        } else {
            Some("ea://".into())
        };

        let input = NewGameInput {
            title,
            source: "ea".into(),
            external_id: Some(item.offer_id.clone()),
            install_path: None,
            executable_path: None,
            launch_uri,
            is_installed: false,
            disk_size_bytes: None,
            playtime_seconds: item.playtime_secs.max(0),
            last_played_at: None,
        };

        if db.is_game_dismissed(&input).unwrap_or(false) {
            continue;
        }

        fetched += 1;
        let (game_id, inserted) = db.upsert_game(&input)?;
        kept_ids.insert(game_id);

        if item.playtime_secs > 0 {
            let _ = db.apply_platform_playtime_max("ea", &item.offer_id, item.playtime_secs, None);
        }

        if inserted {
            added += 1;
        } else {
            updated += 1;
        }
    }

    if query_succeeded {
        let _ = db.purge_uninstalled_source_except("ea", &kept_ids);
    }

    let now = Utc::now().to_rfc3339();
    db.upsert_account(&ConnectedAccount {
        provider: "ea".into(),
        account_id: pid_id,
        display_name,
        avatar_url: None,
        connected_at: now.clone(),
        last_synced_at: Some(now),
    })?;

    Ok(SyncSummary {
        provider: "ea".into(),
        games_fetched: fetched,
        games_added: added,
        games_updated: updated,
    })
}

async fn fetch_ea_identity(client: &Client, token: &str) -> Result<(String, String), String> {
    let resp = client
        .get("https://gateway.ea.com/proxy/identity/pids/me")
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| format!("EA kimlik doğrulama hatası: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!(
            "EA oturumu geçersiz veya süresi dolmuş (HTTP {}). Lütfen yeniden giriş yapın.",
            resp.status()
        ));
    }

    let parsed: EaPidMeResp = resp
        .json()
        .await
        .map_err(|e| format!("EA profil yanıtı okunamadı: {e}"))?;
    let pid = parsed
        .pid
        .ok_or_else(|| "EA hesap kimliği bulunamadı.".to_string())?;
    let pid_id = match pid.pid_id {
        Some(serde_json::Value::Number(n)) => n.to_string(),
        Some(serde_json::Value::String(s)) => s,
        _ => return Err("EA kullanıcı ID alınamadı.".into()),
    };

    // Fetch public EA ID display name
    let persona_url = format!(
        "https://gateway.ea.com/proxy/identity/pids/{pid_id}/personas?namespaceName=cem_ea_id"
    );
    let display_name = match client
        .get(&persona_url)
        .bearer_auth(token)
        .header("X-Expand-Results", "true")
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r
            .json::<EaPersonasResp>()
            .await
            .ok()
            .and_then(|p| p.personas)
            .and_then(|p| p.persona)
            .and_then(|mut list| list.drain(..).next())
            .and_then(|p| p.display_name.or(p.name))
            .filter(|s| !s.trim().is_empty()),
        _ => None,
    }
    .or_else(|| {
        pid.email
            .as_deref()
            .and_then(|e| e.split('@').next())
            .map(|s| s.to_string())
    })
    .unwrap_or_else(|| "EA Kullanıcısı".into());

    Ok((pid_id, display_name))
}

async fn fetch_ea_juno_owned_games(
    client: &Client,
    token: &str,
) -> Result<Vec<EaOwnedGame>, String> {
    // Strictly request ONLY native EA storefront entitlements (never STEAM / EPIC linked games)
    // and avoid invalid nested fields like `recentGames` inside `ownedGameProducts` that cause GraphQL rejection.
    let queries = [
        r#"query GetOwnedGames { me { ownedGameProducts(storefronts: [EA]) { items { originOfferId product { id name gameSlug baseItem { gameType } } } } } }"#,
        r#"query GetOwnedGames { me { ownedGameProducts(storefronts: [EA]) { items { originOfferId product { id name gameSlug } } } } }"#,
        r#"query GetOwnedGames { me { ownedGameProducts(storefronts: [EA]) { originOfferId name gameSlug } } }"#,
    ];

    let mut any_valid_response = false;

    for query in queries {
        let resp = match client
            .post("https://service-aggregation-layer.juno.ea.com/graphql")
            .bearer_auth(token)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .json(&serde_json::json!({ "query": query }))
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => r,
            _ => continue,
        };

        let Ok(val) = resp.json::<serde_json::Value>().await else {
            continue;
        };

        // If GraphQL returned schema/field errors AND no `data.me.ownedGameProducts`, try next query shape
        let has_errors = val
            .get("errors")
            .and_then(|e| e.as_array())
            .map(|a| !a.is_empty())
            .unwrap_or(false);
        let has_owned_node = val
            .get("data")
            .and_then(|d| d.get("me"))
            .and_then(|m| m.get("ownedGameProducts"))
            .map(|n| !n.is_null())
            .unwrap_or(false);

        if has_errors && !has_owned_node {
            continue;
        }
        if has_owned_node {
            any_valid_response = true;
            let games = extract_juno_games_from_json(&val);
            if !games.is_empty() {
                return Ok(games);
            }
        }
    }

    if any_valid_response {
        // Juno succeeded cleanly and user genuinely has 0 EA-storefront games
        return Ok(Vec::new());
    }

    Err("Juno GraphQL sonuç döndürmedi".into())
}

fn extract_juno_games_from_json(val: &serde_json::Value) -> Vec<EaOwnedGame> {
    let mut out = Vec::new();
    let owned_node = val
        .get("data")
        .and_then(|d| d.get("me"))
        .and_then(|m| m.get("ownedGameProducts"));

    let items_arr = owned_node.and_then(|n| {
        n.get("items")
            .and_then(|i| i.as_array())
            .or_else(|| n.as_array())
    });

    let Some(arr) = items_arr else {
        return out;
    };

    for item in arr {
        let prod = item.get("product").unwrap_or(item);
        // Reject DLC / Expansion / Trial / Currency items when `baseItem.gameType` is provided
        if let Some(game_type) = prod
            .get("baseItem")
            .and_then(|b| b.get("gameType"))
            .and_then(|v| v.as_str())
        {
            let gt = game_type.to_uppercase();
            if !gt.is_empty() && gt != "BASE_GAME" && gt != "FULL_GAME" && gt != "GAME" {
                continue;
            }
        }

        let title = prod
            .get("name")
            .or_else(|| prod.get("title"))
            .or_else(|| item.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if title.is_empty() {
            continue;
        }
        let offer_id = item
            .get("originOfferId")
            .or_else(|| prod.get("originOfferId"))
            .or_else(|| prod.get("gameSlug"))
            .or_else(|| item.get("gameSlug"))
            .or_else(|| prod.get("id"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();

        // Reject Steam/Epic linked offer IDs if any slip through
        let offer_lower = offer_id.to_lowercase();
        if offer_lower.contains("steam") || offer_lower.contains("epic") {
            continue;
        }

        let playtime_secs = item
            .get("recentGames")
            .and_then(|rg| {
                rg.get("totalPlayTimeSeconds")
                    .or_else(|| {
                        rg.as_array()
                            .and_then(|a| a.first())
                            .and_then(|x| x.get("totalPlayTimeSeconds"))
                    })
            })
            .and_then(|v| v.as_i64())
            .unwrap_or(0);

        out.push(EaOwnedGame {
            offer_id: if offer_id.is_empty() {
                title.to_lowercase()
            } else {
                offer_id
            },
            title,
            playtime_secs,
        });
    }

    out
}

async fn fetch_ea_origin_entitlements(
    client: &Client,
    token: &str,
    pid_id: &str,
) -> Result<Vec<EaOwnedGame>, String> {
    let url = format!(
        "https://api1.origin.com/ecommerce2/consolidatedentitlements/{pid_id}?machine_hash=1"
    );
    let resp = client
        .get(&url)
        .header("authtoken", token)
        .header("accept", "application/vnd.origin.v3+json; x-cache/force-write")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Origin entitlements HTTP {}", resp.status()));
    }
    let val: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    if let Some(arr) = val.get("entitlements").and_then(|v| v.as_array()) {
        for ent in arr {
            let status = ent.get("status").and_then(|v| v.as_str()).unwrap_or("");
            if !status.is_empty() && !status.eq_ignore_ascii_case("ACTIVE") {
                continue;
            }
            let offer_type = ent
                .get("offerType")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if !offer_type.eq_ignore_ascii_case("basegame") {
                continue;
            }
            let offer_id = ent
                .get("offerId")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if offer_id.is_empty() {
                continue;
            }
            // Exclude Steam / Epic third-party entitlements recorded in EA's entitlement store
            let source_hint = format!(
                "{} {} {}",
                ent.get("entitlementSource").and_then(|v| v.as_str()).unwrap_or(""),
                ent.get("entitlementTag").and_then(|v| v.as_str()).unwrap_or(""),
                offer_id
            )
            .to_lowercase();
            if source_hint.contains("steam") || source_hint.contains("epic") {
                continue;
            }

            // Resolve official display title from EA's public catalog endpoint first, fallback to slug
            let official_title = fetch_origin_public_offer_title(client, &offer_id).await;
            let title = official_title.unwrap_or_else(|| {
                let offer_path = ent
                    .get("offerPath")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                offer_path
                    .split('/')
                    .find(|seg| !seg.trim().is_empty())
                    .map(|seg| {
                        seg.split('-')
                            .map(|w| {
                                let mut c = w.chars();
                                match c.next() {
                                    None => String::new(),
                                    Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                                }
                            })
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default()
            });

            if !title.is_empty() {
                out.push(EaOwnedGame {
                    offer_id,
                    title,
                    playtime_secs: 0,
                });
            }
        }
    }
    Ok(out)
}

async fn fetch_origin_public_offer_title(client: &Client, offer_id: &str) -> Option<String> {
    let url = format!(
        "https://api1.origin.com/ecommerce2/public/{}/en_US",
        urlencoding::encode(offer_id)
    );
    let resp = client.get(&url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: serde_json::Value = resp.json().await.ok()?;
    val.get("i18n")
        .and_then(|i| i.get("displayName"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

fn clean_ea_title(raw: &str) -> String {
    raw.trim()
        .replace('™', "")
        .replace('®', "")
        .replace("  ", " ")
        .trim()
        .to_string()
}

fn is_ea_non_game_title(title: &str) -> bool {
    let lower = title.to_lowercase();
    lower.is_empty()
        || lower.contains("soundtrack")
        || lower.contains("artbook")
        || lower.contains("digital deluxe upgrade")
        || lower.contains("dlc")
        || lower.contains("trial")
        || lower.contains("demo")
        || lower.contains("closed beta")
        || lower.contains("open beta")
        || lower.contains("playtest")
        || lower.contains("season pass")
        || lower.contains("expansion pack")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_juno_games_shapes_and_filters() {
        let sample = serde_json::json!({
            "data": {
                "me": {
                    "ownedGameProducts": {
                        "items": [
                            {
                                "originOfferId": "Origin.OFR.50.0004628",
                                "product": {
                                    "name": "STAR WARS Jedi: Fallen Order™",
                                    "gameSlug": "star-wars-jedi-fallen-order",
                                    "baseItem": { "gameType": "BASE_GAME" }
                                }
                            },
                            {
                                "originOfferId": "Origin.OFR.50.9999999",
                                "product": {
                                    "name": "STAR WARS Jedi: Fallen Order Deluxe Upgrade",
                                    "gameSlug": "swjfo-dlc",
                                    "baseItem": { "gameType": "EXPANSION" }
                                }
                            },
                            {
                                "originOfferId": "Origin.OFR.50.STEAM.1234",
                                "product": {
                                    "name": "It Takes Two (Steam)",
                                    "gameSlug": "it-takes-two",
                                    "baseItem": { "gameType": "BASE_GAME" }
                                }
                            }
                        ]
                    }
                }
            }
        });
        let games = extract_juno_games_from_json(&sample);
        assert_eq!(games.len(), 1);
        assert_eq!(clean_ea_title(&games[0].title), "STAR WARS Jedi: Fallen Order");
        assert_eq!(games[0].offer_id, "Origin.OFR.50.0004628");
    }
}
