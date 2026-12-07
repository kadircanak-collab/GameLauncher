use crate::db::models::{ConnectedAccount, GameMetadata, NewGameInput, SyncSummary};
use crate::db::Database;
use crate::integrations::secrets::{
    get_secret, set_secret, KEY_EPIC_ACCESS_TOKEN, KEY_EPIC_REFRESH_TOKEN,
};
use chrono::Utc;
use reqwest::Client;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

const EPIC_BASIC_AUTH: &str =
    "Basic MzRhMDJjZjhmNDQxNGUyOWIxNTkyMTg3NmRhMzZmOWE6ZGFhZmJjY2M3Mzc3NDUwMzlkZmZlNTNkOTRmYzc2Y2Y=";

pub const EPIC_AUTH_URL: &str = "https://www.epicgames.com/id/login?redirectUrl=https%3A%2F%2Fwww.epicgames.com%2Fid%2Fapi%2Fredirect%3FclientId%3D34a02cf8f4414e29b15921876da36f9a%26responseType%3Dcode";

#[derive(Debug, Deserialize)]
struct EpicTokenResponse {
    access_token: String,
    refresh_token: String,
    account_id: String,
    #[serde(rename = "displayName")]
    display_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct EpicLibraryResponse {
    records: Vec<EpicLibraryRecord>,
    #[serde(rename = "responseMetadata")]
    response_metadata: Option<EpicResponseMeta>,
}

#[derive(Debug, Deserialize)]
struct EpicResponseMeta {
    #[serde(rename = "nextCursor")]
    next_cursor: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct EpicLibraryRecord {
    namespace: Option<String>,
    #[serde(rename = "catalogItemId")]
    catalog_item_id: Option<String>,
    #[serde(rename = "appName")]
    app_name: Option<String>,
    #[serde(rename = "sandboxName")]
    sandbox_name: Option<String>,
    #[serde(rename = "recordType")]
    record_type: Option<String>,
}

#[derive(Debug, Deserialize)]
struct EpicCatalogItem {
    title: Option<String>,
    description: Option<String>,
    developer: Option<String>,
    #[serde(rename = "keyImages")]
    key_images: Option<Vec<EpicKeyImage>>,
    categories: Option<Vec<EpicCategory>>,
    #[serde(rename = "mainGameItem")]
    main_game_item: Option<serde_json::Value>,
    #[serde(rename = "entitlementType")]
    entitlement_type: Option<String>,
    #[serde(rename = "itemType")]
    item_type: Option<String>,
}

#[derive(Debug, Deserialize)]
struct EpicKeyImage {
    #[serde(rename = "type")]
    image_type: Option<String>,
    url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct EpicCategory {
    path: String,
}

#[derive(Debug, Deserialize)]
struct EpicPlaytimeEntry {
    #[serde(rename = "artifactId")]
    artifact_id: String,
    #[serde(rename = "totalTime")]
    total_time: Option<i64>,
}

/// Exchanges an Epic OAuth authorization code (or refreshes an existing token),
/// resolves real official titles, cover art, splash art, developer, and descriptions
/// via Epic's Catalog Bulk API (filtering out DLCs, add-ons, soundtracks, and Unreal assets),
/// and purges stale uninstalled hex-ID/junk entries.
pub async fn connect_and_sync_epic(
    db: &Database,
    authorization_code: Option<String>,
) -> Result<SyncSummary, String> {
    let client = Client::builder()
        .user_agent("UELauncher/11.0.1-14907503+++Portal+Release-Live Windows/10.0.19041.1.256.64bit")
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;

    let token_resp: EpicTokenResponse =
        if let Some(raw_code) = authorization_code.filter(|c| !c.trim().is_empty()) {
            let code = extract_epic_code(&raw_code);
            let resp = client
                .post("https://account-public-service-prod03.ol.epicgames.com/account/api/oauth/token")
                .header("Authorization", EPIC_BASIC_AUTH)
                .form(&[
                    ("grant_type", "authorization_code"),
                    ("code", code.as_str()),
                    ("token_type", "eg1"),
                ])
                .send()
                .await
                .map_err(|e| format!("Epic OAuth isteği başarısız: {e}"))?;

            if !resp.status().is_success() {
                return Err(format!(
                    "Epic yetkilendirme kodu geçersiz veya süresi dolmuş (HTTP {}).",
                    resp.status()
                ));
            }
            resp.json()
                .await
                .map_err(|e| format!("Epic token okunamadı: {e}"))?
        } else {
            let refresh = get_secret(KEY_EPIC_REFRESH_TOKEN).ok_or_else(|| {
                "Epic hesabı bağlı değil. Lütfen 'Epic ile Güvenli Giriş' butonunu kullanın."
                    .to_string()
            })?;
            let resp = client
                .post("https://account-public-service-prod03.ol.epicgames.com/account/api/oauth/token")
                .header("Authorization", EPIC_BASIC_AUTH)
                .form(&[
                    ("grant_type", "refresh_token"),
                    ("refresh_token", refresh.as_str()),
                    ("token_type", "eg1"),
                ])
                .send()
                .await
                .map_err(|e| format!("Epic token yenileme başarısız: {e}"))?;

            if !resp.status().is_success() {
                return Err("Epic oturumu sona ermiş. Lütfen yeniden giriş yapın.".into());
            }
            resp.json()
                .await
                .map_err(|e| format!("Epic token okunamadı: {e}"))?
        };

    set_secret(KEY_EPIC_ACCESS_TOKEN, &token_resp.access_token)?;
    set_secret(KEY_EPIC_REFRESH_TOKEN, &token_resp.refresh_token)?;

    // 1. Collect all paginated library records (deduplicated by lowercase app_name)
    let mut cursor: Option<String> = None;
    let mut raw_records: Vec<EpicLibraryRecord> = Vec::new();
    let mut seen_apps: HashSet<String> = HashSet::new();

    for _ in 0..30 {
        let mut url =
            "https://library-service.live.use1a.on.epicgames.com/library/api/public/items?includeMetadata=true"
                .to_string();
        if let Some(ref c) = cursor {
            url.push_str("&cursor=");
            url.push_str(&urlencoding::encode(c));
        }

        let resp = client
            .get(&url)
            .bearer_auth(&token_resp.access_token)
            .send()
            .await
            .map_err(|e| format!("Epic kütüphanesi çekilemedi: {e}"))?;

        if !resp.status().is_success() {
            return Err(format!("Epic kütüphane API hatası (HTTP {}).", resp.status()));
        }

        let page: EpicLibraryResponse = resp
            .json()
            .await
            .map_err(|e| format!("Epic kütüphane yanıtı ayrıştırılamadı: {e}"))?;

        for rec in page.records {
            if rec.namespace.as_deref() == Some("ue") {
                continue;
            }
            if let Some(ref rt) = rec.record_type {
                if rt != "APPLICATION" {
                    continue;
                }
            }
            let Some(app_name) = rec.app_name.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            if !seen_apps.insert(app_name.to_lowercase()) {
                continue;
            }
            raw_records.push(rec);
        }

        cursor = page.response_metadata.and_then(|m| m.next_cursor);
        if cursor.is_none() {
            break;
        }
    }

    // 2. Group (namespace -> unique catalogItemIds) and batch-fetch official Epic Catalog metadata
    let mut ns_to_ids: HashMap<String, Vec<String>> = HashMap::new();
    for rec in &raw_records {
        if let (Some(ns), Some(cid)) = (&rec.namespace, &rec.catalog_item_id) {
            if !ns.is_empty() && !cid.is_empty() {
                let list = ns_to_ids.entry(ns.clone()).or_default();
                if !list.contains(cid) {
                    list.push(cid.clone());
                }
            }
        }
    }

    let (catalog_map, playtime_map) = tokio::join!(
        fetch_epic_catalog_bulk(&client, &token_resp.access_token, ns_to_ids),
        fetch_epic_playtimes(&client, &token_resp.access_token, &token_resp.account_id)
    );

    // 3. Upsert ONLY verified real base games with official titles + official Epic artwork & playtime
    let mut fetched = 0usize;
    let mut added = 0usize;
    let mut updated = 0usize;
    let mut kept_game_ids: HashSet<String> = HashSet::new();

    for rec in raw_records {
        let Some(app_name) = rec.app_name.filter(|s| !s.is_empty()) else {
            continue;
        };
        let ns = rec.namespace.unwrap_or_default();
        let cid = rec.catalog_item_id.unwrap_or_default();

        let catalog = catalog_map.get(&(ns.clone(), cid.clone()));

        // Filter out DLCs, add-ons, soundtracks, artbooks, engines, plugins, demos, and unconfirmed items
        match catalog {
            Some(item) => {
                if !is_epic_base_game(item) {
                    continue;
                }
            }
            None if !catalog_map.is_empty() => {
                // Catalog bulk lookup succeeded for the account, but this record has no valid
                // catalog entry (usually internal entitlement/bundle/beta artifact) -> skip it.
                continue;
            }
            None => {}
        }

        let title = match catalog.and_then(|c| c.title.as_deref()).map(str::trim) {
            Some(t) if !t.is_empty() && !looks_like_hex_hash(t) => clean_epic_title(t),
            _ => {
                // Skip unresolved hex hashes or generic "Live" sandbox names when catalog didn't confirm a game
                match rec.sandbox_name.as_deref().map(str::trim) {
                    Some(s)
                        if !s.is_empty()
                            && !s.eq_ignore_ascii_case("live")
                            && !s.to_lowercase().contains("production")
                            && !looks_like_hex_hash(s) =>
                    {
                        clean_epic_title(s)
                    }
                    _ => continue,
                }
            }
        };

        if is_non_game_title(&title) {
            continue;
        }

        let launch_uri = if !ns.is_empty() && !cid.is_empty() {
            Some(format!(
                "com.epicgames.launcher://apps/{ns}%3A{cid}%3A{app_name}?action=launch&silent=true"
            ))
        } else {
            Some(format!(
                "com.epicgames.launcher://apps/{app_name}?action=launch&silent=true"
            ))
        };

        let official_playtime = playtime_map.get(&app_name).copied().unwrap_or(0).max(0);

        let input = NewGameInput {
            title,
            source: "epic".into(),
            external_id: Some(app_name.clone()),
            install_path: None,
            executable_path: None,
            launch_uri,
            is_installed: false,
            disk_size_bytes: None,
            playtime_seconds: official_playtime,
            last_played_at: None,
        };

        if db.is_game_dismissed(&input).unwrap_or(false) {
            continue;
        }

        fetched += 1;
        let (game_id, inserted) = db.upsert_game(&input)?;
        kept_game_ids.insert(game_id.clone());

        // Apply Epic's authoritative official playtime directly
        if let Some(&secs) = playtime_map.get(&app_name) {
            let _ = db.apply_platform_playtime("epic", &app_name, secs, None);
        }

        if inserted {
            added += 1;
        } else {
            updated += 1;
        }

        // Immediately store Epic's official high-res Cover Art, Splash Art, Logo, Description & Developer!
        if let Some(item) = catalog {
            let (cover_url, hero_url, logo_url) = extract_epic_key_images(item.key_images.as_deref());
            let summary = item
                .description
                .as_deref()
                .map(str::trim)
                .filter(|s| s.len() > 10)
                .map(|s| s.to_string());
            let developer = item
                .developer
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string());

            if cover_url.is_some()
                || hero_url.is_some()
                || logo_url.is_some()
                || summary.is_some()
                || developer.is_some()
            {
                let _ = db.upsert_initial_metadata(
                    &game_id,
                    &GameMetadata {
                        cover_url,
                        hero_url,
                        logo_url,
                        summary,
                        developer,
                        ..Default::default()
                    },
                );
            }
        }
    }

    // 4. Clean up stale uninstalled Epic junk (old hex hashes, codenames, duplicates, DLCs)
    if fetched > 0 {
        let _ = db.purge_uninstalled_source_except("epic", &kept_game_ids);
    }

    let now = Utc::now().to_rfc3339();
    db.upsert_account(&ConnectedAccount {
        provider: "epic".into(),
        account_id: token_resp.account_id,
        display_name: token_resp
            .display_name
            .unwrap_or_else(|| "Epic Kullanıcısı".into()),
        avatar_url: None,
        connected_at: now.clone(),
        last_synced_at: Some(now),
    })?;

    Ok(SyncSummary {
        provider: "epic".into(),
        games_fetched: fetched,
        games_added: added,
        games_updated: updated,
    })
}

/// Lightweight official Epic Games playtime-only sync (does not re-fetch catalog or covers).
/// Uses Epic's official `library-service` Playtime Tracking API (`totalTime` in seconds).
pub async fn sync_epic_playtimes(db: &Database) -> Result<usize, String> {
    let Some(refresh) = get_secret(KEY_EPIC_REFRESH_TOKEN) else {
        return Ok(0);
    };

    let client = Client::builder()
        .user_agent("UELauncher/11.0.1-14907503+++Portal+Release-Live Windows/10.0.19041.1.256.64bit")
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;

    // Try existing access_token + stored account_id first to avoid unnecessary refresh calls
    let stored_account_id = db
        .list_accounts()
        .ok()
        .and_then(|list| list.into_iter().find(|a| a.provider == "epic"))
        .map(|a| a.account_id);

    let (access_token, account_id) = match (get_secret(KEY_EPIC_ACCESS_TOKEN), stored_account_id) {
        (Some(tok), Some(acc_id)) if !tok.is_empty() && !acc_id.is_empty() => {
            let probe = fetch_epic_playtimes(&client, &tok, &acc_id).await;
            if !probe.is_empty() {
                let mut updated = 0usize;
                for (artifact_id, secs) in probe {
                    if db.apply_platform_playtime("epic", &artifact_id, secs, None).unwrap_or(false)
                    {
                        updated += 1;
                    }
                }
                return Ok(updated);
            }
            refresh_epic_token_for_playtime(&client, &refresh).await?
        }
        _ => refresh_epic_token_for_playtime(&client, &refresh).await?,
    };

    let map = fetch_epic_playtimes(&client, &access_token, &account_id).await;
    let mut updated = 0usize;
    for (artifact_id, secs) in map {
        if db
            .apply_platform_playtime("epic", &artifact_id, secs, None)
            .unwrap_or(false)
        {
            updated += 1;
        }
    }
    Ok(updated)
}

async fn refresh_epic_token_for_playtime(
    client: &Client,
    refresh: &str,
) -> Result<(String, String), String> {
    let resp = client
        .post("https://account-public-service-prod03.ol.epicgames.com/account/api/oauth/token")
        .header("Authorization", EPIC_BASIC_AUTH)
        .form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh),
            ("token_type", "eg1"),
        ])
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Epic token refresh failed ({})", resp.status()));
    }
    let token_resp: EpicTokenResponse = resp.json().await.map_err(|e| e.to_string())?;
    let _ = set_secret(KEY_EPIC_ACCESS_TOKEN, &token_resp.access_token);
    let _ = set_secret(KEY_EPIC_REFRESH_TOKEN, &token_resp.refresh_token);
    Ok((token_resp.access_token, token_resp.account_id))
}

/// Fetches official Epic Games playtime totals (`artifactId -> totalTime` in seconds)
/// directly from Epic's `library-service` Playtime API.
async fn fetch_epic_playtimes(
    client: &Client,
    access_token: &str,
    account_id: &str,
) -> HashMap<String, i64> {
    let url = format!(
        "https://library-service.live.use1a.on.epicgames.com/library/api/public/playtime/account/{}/all",
        urlencoding::encode(account_id)
    );
    let resp = match client.get(&url).bearer_auth(access_token).send().await {
        Ok(r) if r.status().is_success() => r,
        _ => return HashMap::new(),
    };
    let Ok(entries) = resp.json::<Vec<EpicPlaytimeEntry>>().await else {
        return HashMap::new();
    };
    let mut map = HashMap::with_capacity(entries.len());
    for entry in entries {
        if let Some(secs) = entry.total_time {
            map.insert(entry.artifact_id, secs.max(0));
        }
    }
    map
}

/// Fetches official catalog items from Epic's Catalog Bulk API in parallel (8 concurrent batches).
async fn fetch_epic_catalog_bulk(
    client: &Client,
    access_token: &str,
    ns_to_ids: HashMap<String, Vec<String>>,
) -> HashMap<(String, String), EpicCatalogItem> {
    let mut requests: Vec<(String, Vec<String>)> = Vec::new();
    for (ns, ids) in ns_to_ids {
        for chunk in ids.chunks(40) {
            requests.push((ns.clone(), chunk.to_vec()));
        }
    }

    let mut out = HashMap::new();
    // Run batches in waves of 10 concurrent requests for fast, polite resolution
    for wave in requests.chunks(10) {
        let futs: Vec<_> = wave
            .iter()
            .map(|(ns, ids)| {
                let c = client.clone();
                let tok = access_token.to_string();
                let ns_owned = ns.clone();
                let ids_owned = ids.clone();
                async move {
                    let query_ids: String = ids_owned
                        .iter()
                        .map(|id| format!("id={}", urlencoding::encode(id)))
                        .collect::<Vec<_>>()
                        .join("&");
                    let url = format!(
                        "https://catalog-public-service-prod06.ol.epicgames.com/catalog/api/shared/namespace/{}/bulk/items?{}&includeDLCDetails=false&includeMainGameDetails=false&country=US&locale=en",
                        urlencoding::encode(&ns_owned),
                        query_ids
                    );
                    let resp = c.get(&url).bearer_auth(&tok).send().await.ok()?;
                    if !resp.status().is_success() {
                        return None;
                    }
                    let map: HashMap<String, EpicCatalogItem> = resp.json().await.ok()?;
                    Some((ns_owned, map))
                }
            })
            .collect();

        for res in futures_join_all(futs).await {
            if let Some((ns, map)) = res {
                for (cid, item) in map {
                    out.insert((ns.clone(), cid), item);
                }
            }
        }
    }

    out
}

async fn futures_join_all<F, T>(futs: Vec<F>) -> Vec<T>
where
    F: std::future::Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    let mut handles = Vec::with_capacity(futs.len());
    for f in futs {
        handles.push(tokio::spawn(f));
    }
    let mut results = Vec::with_capacity(handles.len());
    for h in handles {
        if let Ok(v) = h.await {
            results.push(v);
        }
    }
    results
}

fn is_epic_base_game(item: &EpicCatalogItem) -> bool {
    // DLC / add-on explicitly references a parent mainGameItem
    if item.main_game_item.is_some() {
        return false;
    }

    // Skip non-executable consumables / digital extras
    if let Some(ref et) = item.entitlement_type {
        if !et.eq_ignore_ascii_case("EXECUTABLE") && !et.eq_ignore_ascii_case("AUDIENCE") {
            return false;
        }
    }
    if let Some(ref it) = item.item_type {
        if it.eq_ignore_ascii_case("CONSUMABLE") || it.eq_ignore_ascii_case("DURABLE") {
            // Only reject durable if it isn't in games category
            let has_games_cat = item
                .categories
                .as_deref()
                .map(|cs| cs.iter().any(|c| c.path == "games"))
                .unwrap_or(false);
            if !has_games_cat {
                return false;
            }
        }
    }

    if let Some(ref cats) = item.categories {
        let paths: Vec<&str> = cats.iter().map(|c| c.path.as_str()).collect();
        if paths.iter().any(|p| {
            *p == "engines"
                || *p == "plugins"
                || *p == "addons"
                || *p == "addons/durable"
                || *p == "dlc"
                || *p == "testing"
                || *p == "digitalextras"
                || *p == "software"
                || *p == "tools"
                || *p == "games/demo"
                || *p == "games/beta"
                || p.starts_with("engines/")
                || p.starts_with("digitalextras/")
        }) {
            return false;
        }
        // Require at least "games" or "applications" (or empty categories for older catalog items)
        if !paths.is_empty() && !paths.iter().any(|p| *p == "games" || p.starts_with("games/")) {
            return false;
        }
    }

    true
}

fn extract_epic_key_images(
    images: Option<&[EpicKeyImage]>,
) -> (Option<String>, Option<String>, Option<String>) {
    let Some(list) = images else {
        return (None, None, None);
    };

    let find_by_types = |preferred: &[&str]| -> Option<String> {
        for pref in preferred {
            if let Some(img) = list
                .iter()
                .find(|i| i.image_type.as_deref() == Some(*pref) && i.url.is_some())
            {
                return img.url.clone();
            }
        }
        None
    };

    let cover = find_by_types(&[
        "DieselGameBoxTall",
        "OfferImageTall",
        "Thumbnail",
        "DieselStoreFrontTall",
    ]);
    let hero = find_by_types(&[
        "DieselGameBox",
        "DieselGameBoxWide",
        "OfferImageWide",
        "DieselStoreFrontWide",
        "FeaturedMedia",
    ]);
    let logo = find_by_types(&["DieselGameBoxLogo", "ProductLogo"]);

    (cover, hero, logo)
}

fn looks_like_hex_hash(s: &str) -> bool {
    let trimmed = s.trim();
    trimmed.len() >= 24 && trimmed.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

fn is_non_game_title(title: &str) -> bool {
    let lower = title.to_lowercase();
    lower.contains("soundtrack")
        || lower.contains("artbook")
        || lower.contains("art book")
        || lower.contains("mod kit")
        || lower.contains("modkit")
        || lower.contains("dedicated server")
        || lower.contains("digital extras")
        || lower.contains("bonus content")
        || lower.contains("experimental")
        || lower.contains("(beta)")
        || lower.contains("open beta")
        || lower.contains("closed beta")
        || lower.contains("playtest")
        || lower.ends_with(" demo")
        || lower.ends_with(" trial")
        || lower.ends_with(" pts")
        || lower.ends_with(" sdk")
        || lower.ends_with(" ost")
        || lower.contains("public test")
}

fn clean_epic_title(raw: &str) -> String {
    raw.trim()
        .replace('™', "")
        .replace('®', "")
        .replace("  ", " ")
        .trim()
        .to_string()
}

/// Accepts either a raw authorizationCode or the full JSON pasted from Epic's redirect page.
fn extract_epic_code(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.starts_with('{') {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
            if let Some(code) = val.get("authorizationCode").and_then(|v| v.as_str()) {
                return code.to_string();
            }
        }
    }
    trimmed.trim_matches('"').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hex_hash_and_non_game_filters() {
        assert!(looks_like_hex_hash("002b00085aeb49b1a3f3c42e3f918f2f"));
        assert!(!looks_like_hex_hash("Cyberpunk 2077"));
        assert!(is_non_game_title("Cyberpunk 2077 Original Soundtrack"));
        assert!(is_non_game_title("ARK Mod Kit"));
        assert!(!is_non_game_title("Mortal Shell"));
    }

    #[test]
    fn test_extract_epic_key_images() {
        let imgs = vec![
            EpicKeyImage {
                image_type: Some("DieselGameBox".into()),
                url: Some("https://cdn.epic.com/hero.jpg".into()),
            },
            EpicKeyImage {
                image_type: Some("DieselGameBoxTall".into()),
                url: Some("https://cdn.epic.com/cover.jpg".into()),
            },
            EpicKeyImage {
                image_type: Some("DieselGameBoxLogo".into()),
                url: Some("https://cdn.epic.com/logo.png".into()),
            },
        ];
        let (cover, hero, logo) = extract_epic_key_images(Some(&imgs));
        assert_eq!(cover.as_deref(), Some("https://cdn.epic.com/cover.jpg"));
        assert_eq!(hero.as_deref(), Some("https://cdn.epic.com/hero.jpg"));
        assert_eq!(logo.as_deref(), Some("https://cdn.epic.com/logo.png"));
    }
}
