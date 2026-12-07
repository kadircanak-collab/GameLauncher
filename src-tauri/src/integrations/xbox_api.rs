use crate::db::models::{normalize_title, ConnectedAccount, GameMetadata, NewGameInput, SyncSummary};
use crate::db::Database;
use crate::integrations::secrets::{
    get_secret, set_secret, KEY_XBOX_ACCESS_TOKEN, KEY_XBOX_REFRESH_TOKEN, KEY_XBOX_XSTS_JSON,
};
use chrono::Utc;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// Official xbox.com public OAuth2 client ID.
/// Microsoft's Store Collections API (`collections.mp.microsoft.com`) scopes responses per calling
/// client ID — xbox.com's client returns the user's true owned digital library, whereas older
/// legacy Xbox clients return empty collection lists.
pub const XBOX_CLIENT_ID: &str = "1f907974-e22b-4810-a9de-d9647380c97e";
pub const XBOX_SCOPE: &str = "XboxLive.signin offline_access";
const XBOX_DEVICE_CODE_URL: &str =
    "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode";
const XBOX_TOKEN_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
const XBOX_LIVE_RP: &str = "http://xboxlive.com";
const MARKETPLACE_RP: &str = "http://mp.microsoft.com/";
const COLLECTIONS_URL: &str = "https://collections.mp.microsoft.com/v7.0/collections/query";
const DISPLAY_CATALOG_URL: &str = "https://displaycatalog.mp.microsoft.com/v7.0/products";

#[derive(Debug, Clone, Deserialize)]
pub struct XboxDeviceCodeResponse {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: Option<String>,
    pub expires_in: Option<u64>,
    pub interval: Option<u64>,
}

impl XboxDeviceCodeResponse {
    pub fn link_with_code(&self) -> String {
        let base = self
            .verification_uri
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("https://www.microsoft.com/link");
        format!("{base}?otc={}", urlencoding::encode(&self.user_code))
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct XboxOAuthTokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MsTokenPollResponse {
    access_token: Option<String>,
    refresh_token: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct XstsTokenData {
    token: String,
    uhs: String,
    xid: String,
    gamertag: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct XstsDualSession {
    auth_v2: bool,
    xbox_live: XstsTokenData,
    marketplace: XstsTokenData,
}

#[derive(Debug, Deserialize)]
struct XblAuthResponse {
    #[serde(rename = "Token")]
    token: String,
    #[serde(rename = "DisplayClaims")]
    display_claims: Option<XblDisplayClaims>,
}

#[derive(Debug, Deserialize)]
struct XblDisplayClaims {
    xui: Option<Vec<XblXuiClaim>>,
}

#[derive(Debug, Deserialize)]
struct XblXuiClaim {
    uhs: Option<String>,
    xid: Option<String>,
    gtg: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CollectionItem {
    product_id: Option<String>,
    product_kind: Option<String>,
    status: Option<String>,
    is_trial: Option<bool>,
    sku_type: Option<String>,
    licensing_required: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CollectionsQueryResponse {
    items: Option<Vec<CollectionItem>>,
    continuation_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CatalogResponse {
    #[serde(rename = "Products")]
    products: Option<Vec<CatalogProduct>>,
}

#[derive(Debug, Clone, Deserialize)]
struct CatalogProduct {
    #[serde(rename = "ProductId")]
    product_id: Option<String>,
    #[serde(rename = "ProductKind")]
    product_kind: Option<String>,
    #[serde(rename = "LocalizedProperties")]
    localized_properties: Option<Vec<CatalogLocalizedProp>>,
    #[serde(rename = "MarketProperties")]
    market_properties: Option<Vec<CatalogMarketProp>>,
    #[serde(rename = "Properties")]
    properties: Option<CatalogProductProps>,
    #[serde(rename = "DisplaySkuAvailabilities")]
    display_sku_availabilities: Option<Vec<CatalogSkuAvailability>>,
}

#[derive(Debug, Clone, Deserialize)]
struct CatalogLocalizedProp {
    #[serde(rename = "ProductTitle")]
    product_title: Option<String>,
    #[serde(rename = "DeveloperName")]
    developer_name: Option<String>,
    #[serde(rename = "PublisherName")]
    publisher_name: Option<String>,
    #[serde(rename = "ShortDescription")]
    short_description: Option<String>,
    #[serde(rename = "ProductDescription")]
    product_description: Option<String>,
    #[serde(rename = "Images")]
    images: Option<Vec<CatalogImage>>,
}

#[derive(Debug, Clone, Deserialize)]
struct CatalogImage {
    #[serde(rename = "ImagePurpose")]
    image_purpose: Option<String>,
    #[serde(rename = "Uri")]
    uri: Option<String>,
    #[serde(rename = "Width")]
    width: Option<i32>,
}

#[derive(Debug, Clone, Deserialize)]
struct CatalogMarketProp {
    #[serde(rename = "OriginalReleaseDate")]
    original_release_date: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct CatalogProductProps {
    #[serde(rename = "PackageFamilyName")]
    package_family_name: Option<String>,
    #[serde(rename = "IsDemo")]
    is_demo: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
struct CatalogSkuAvailability {
    #[serde(rename = "Sku")]
    sku: Option<CatalogSku>,
}

#[derive(Debug, Clone, Deserialize)]
struct CatalogSku {
    #[serde(rename = "Properties")]
    properties: Option<CatalogSkuProps>,
}

#[derive(Debug, Clone, Deserialize)]
struct CatalogSkuProps {
    #[serde(rename = "XboxXPA")]
    xbox_xpa: Option<bool>,
    #[serde(rename = "Packages")]
    packages: Option<Vec<CatalogPackage>>,
    #[serde(rename = "BundledSkus")]
    bundled_skus: Option<Vec<CatalogBundledSku>>,
}

#[derive(Debug, Clone, Deserialize)]
struct CatalogPackage {
    #[serde(rename = "PackageFamilyName")]
    package_family_name: Option<String>,
    #[serde(rename = "PlatformDependencies")]
    platform_dependencies: Option<Vec<CatalogPlatformDep>>,
}

#[derive(Debug, Clone, Deserialize)]
struct CatalogPlatformDep {
    #[serde(rename = "PlatformName")]
    platform_name: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct CatalogBundledSku {
    #[serde(rename = "BigId")]
    big_id: Option<String>,
}

impl CatalogProduct {
    fn localized(&self) -> Option<&CatalogLocalizedProp> {
        self.localized_properties.as_deref()?.first()
    }

    fn title(&self) -> Option<&str> {
        self.localized()?.product_title.as_deref().map(str::trim).filter(|s| !s.is_empty())
    }

    fn sku_props(&self) -> impl Iterator<Item = &CatalogSkuProps> {
        self.display_sku_availabilities
            .iter()
            .flatten()
            .filter_map(|a| a.sku.as_ref()?.properties.as_ref())
    }

    fn packages(&self) -> impl Iterator<Item = &CatalogPackage> {
        self.sku_props().flat_map(|s| s.packages.iter().flatten())
    }

    fn has_packages(&self) -> bool {
        self.packages().next().is_some()
    }

    fn is_play_anywhere(&self) -> bool {
        self.sku_props().any(|s| s.xbox_xpa == Some(true))
    }

    fn is_demo(&self) -> bool {
        self.properties.as_ref().and_then(|p| p.is_demo) == Some(true)
    }

    /// Returns the PC Package Family Name (`Windows.Desktop` / `Windows.Universal`), or `None`
    /// if this product is console-only (`Windows.Xbox` without Play Anywhere).
    fn pc_package_family_name(&self) -> Option<String> {
        for pkg in self.packages() {
            let Some(pfn) = pkg.package_family_name.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            let is_pc = pkg.platform_dependencies.as_deref().is_some_and(|deps| {
                deps.iter().any(|d| {
                    d.platform_name.as_deref().is_some_and(|n| {
                        n.eq_ignore_ascii_case("Windows.Desktop")
                            || n.eq_ignore_ascii_case("Windows.Universal")
                    })
                })
            });
            if is_pc {
                return Some(pfn.to_string());
            }
        }

        // Some Xbox Play Anywhere games list only Xbox packages on SKUs while carrying the PC PFN
        // on the product properties node.
        if self.is_play_anywhere() {
            if let Some(pfn) = self
                .properties
                .as_ref()
                .and_then(|p| p.package_family_name.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return Some(pfn.to_string());
            }
        }

        None
    }

    fn bundled_ids(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for sku in self.sku_props() {
            for b in sku.bundled_skus.iter().flatten() {
                if let Some(id) = b.big_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    let up = id.to_ascii_uppercase();
                    if seen.insert(up.clone()) {
                        out.push(up);
                    }
                }
            }
        }
        out
    }

    fn best_image_url(&self, purposes: &[&str]) -> Option<String> {
        let images = self.localized()?.images.as_deref()?;
        for purpose in purposes {
            let best = images
                .iter()
                .filter(|img| {
                    img.image_purpose
                        .as_deref()
                        .is_some_and(|p| p.eq_ignore_ascii_case(purpose))
                        && img.uri.as_deref().is_some_and(|u| !u.trim().is_empty())
                })
                .max_by_key(|img| img.width.unwrap_or(0));
            if let Some(uri) = best.and_then(|i| i.uri.as_deref()).map(str::trim) {
                if uri.starts_with("//") {
                    return Some(format!("https:{uri}"));
                }
                if uri.starts_with("http") {
                    return Some(uri.to_string());
                }
            }
        }
        None
    }
}

#[derive(Debug, Deserialize)]
struct TitleHistoryResponse {
    titles: Option<Vec<XboxTitleHistoryItem>>,
}

#[derive(Debug, Deserialize)]
struct XboxTitleHistoryItem {
    #[serde(rename = "titleId")]
    title_id: Option<String>,
    pfn: Option<String>,
    #[serde(rename = "titleHistory")]
    title_history: Option<XboxTitleHistoryMeta>,
}

#[derive(Debug, Deserialize)]
struct XboxTitleHistoryMeta {
    #[serde(rename = "lastTimePlayed")]
    last_time_played: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UserStatsResponse {
    statlistscollection: Option<Vec<StatListCollection>>,
}

#[derive(Debug, Deserialize)]
struct StatListCollection {
    stats: Option<Vec<UserStatEntry>>,
}

#[derive(Debug, Deserialize)]
struct UserStatEntry {
    titleid: Option<String>,
    value: Option<String>,
}

/// Starts Microsoft's official OAuth 2.0 Device Code flow using xbox.com's public client ID.
pub async fn start_xbox_device_code(client: &Client) -> Result<XboxDeviceCodeResponse, String> {
    let resp = client
        .post(XBOX_DEVICE_CODE_URL)
        .form(&[("client_id", XBOX_CLIENT_ID), ("scope", XBOX_SCOPE)])
        .send()
        .await
        .map_err(|e| format!("Microsoft cihaz kodu başlatılamadı: {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!(
            "Microsoft cihaz kodu isteğini reddetti (HTTP {status}): {body}"
        ));
    }

    resp.json::<XboxDeviceCodeResponse>()
        .await
        .map_err(|e| format!("Microsoft cihaz kodu yanıtı okunamadı: {e}"))
}

/// Polls Microsoft's token endpoint until the user finishes signing in inside the WebView popup.
pub async fn poll_xbox_device_code(
    client: &Client,
    dc: &XboxDeviceCodeResponse,
) -> Result<XboxOAuthTokens, String> {
    let mut interval_secs = dc.interval.unwrap_or(5).max(3);
    let max_secs = dc.expires_in.unwrap_or(300).min(300);
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(max_secs);

    while tokio::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_secs(interval_secs)).await;

        let resp = match client
            .post(XBOX_TOKEN_URL)
            .form(&[
                ("client_id", XBOX_CLIENT_ID),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ("device_code", dc.device_code.as_str()),
            ])
            .send()
            .await
        {
            Ok(r) => r,
            Err(_) => continue,
        };

        let Ok(parsed) = resp.json::<MsTokenPollResponse>().await else {
            continue;
        };

        if let Some(access_token) = parsed.access_token.filter(|s| !s.is_empty()) {
            return Ok(XboxOAuthTokens {
                access_token,
                refresh_token: parsed.refresh_token.filter(|s| !s.is_empty()),
            });
        }

        match parsed.error.as_deref() {
            Some("authorization_pending") => continue,
            Some("slow_down") => {
                interval_secs = (interval_secs + 5).min(20);
                continue;
            }
            Some("authorization_declined") | Some("access_denied") => {
                return Err("Microsoft / Xbox girişi reddedildi.".into());
            }
            Some("expired_token") => {
                return Err("Xbox giriş kodu zaman aşımına uğradı. Lütfen tekrar deneyin.".into());
            }
            Some(err) => {
                let desc = parsed.error_description.unwrap_or_default();
                return Err(format!("Microsoft giriş hatası ({err}): {desc}"));
            }
            None => continue,
        }
    }

    Err("Xbox giriş süresi doldu.".into())
}

/// Connects and syncs ONLY permanently owned PC Xbox / Microsoft Store games using the
/// official Microsoft Store Collections API (`collections.mp.microsoft.com/v7.0/collections/query`)
/// + DisplayCatalog API (`displaycatalog.mp.microsoft.com/v7.0/products`).
///
/// Unlike legacy TitleHub `titlehistory` syncs, this NEVER imports previously-played expired
/// Game Pass titles, Free Play Days titles, trials, or Game Bar Win32 telemetry!
pub async fn connect_and_sync_xbox_with_tokens(
    db: &Database,
    tokens: XboxOAuthTokens,
) -> Result<SyncSummary, String> {
    let client = Client::builder()
        .user_agent("GameLauncher/0.2")
        .timeout(std::time::Duration::from_secs(25))
        .build()
        .map_err(|e| e.to_string())?;

    set_secret(KEY_XBOX_ACCESS_TOKEN, &tokens.access_token)?;
    if let Some(ref rt) = tokens.refresh_token {
        set_secret(KEY_XBOX_REFRESH_TOKEN, rt)?;
    }

    let dual = authenticate_dual_xsts(&client, &tokens.access_token).await?;
    if let Ok(json) = serde_json::to_string(&dual) {
        let _ = set_secret(KEY_XBOX_XSTS_JSON, &json);
    }

    sync_owned_xbox_library(db, &client, &dual).await
}

/// Re-syncs the connected Xbox account using the saved v2 Collections-capable refresh token.
/// If the user still holds an older legacy token (`v0.2.10` or earlier), returns a sentinel
/// `XBOX_REAUTH_REQUIRED:` error so the UI automatically opens the one-click Microsoft login popup.
pub async fn connect_and_sync_xbox(
    db: &Database,
    _authorization_code: Option<String>,
) -> Result<SyncSummary, String> {
    let client = Client::builder()
        .user_agent("GameLauncher/0.2")
        .timeout(std::time::Duration::from_secs(25))
        .build()
        .map_err(|e| e.to_string())?;

    let dual = obtain_valid_dual_session(&client).await?;
    sync_owned_xbox_library(db, &client, &dual).await
}

async fn sync_owned_xbox_library(
    db: &Database,
    client: &Client,
    dual: &XstsDualSession,
) -> Result<SyncSummary, String> {
    // 1. Fetch ALL Microsoft Store collection entitlements for this account
    let collection_items = fetch_owned_collection(client, &dual.marketplace, &dual.xbox_live.xid).await?;

    // 2. Keep ONLY permanently owned active full games (no subscriptions, trials, DLCs, or Gold-gated grants)
    let mut owned_product_ids: Vec<String> = Vec::new();
    let mut seen_pids = HashSet::new();
    for item in &collection_items {
        if is_truly_owned_collection_item(item) {
            if let Some(pid) = item.product_id.as_deref().map(str::trim) {
                let up = pid.to_ascii_uppercase();
                if seen_pids.insert(up.clone()) {
                    owned_product_ids.push(up);
                }
            }
        }
    }

    // 3. Resolve Store metadata, PC packages, and Play Anywhere flags from DisplayCatalog
    let mut catalog = fetch_display_catalog(client, &owned_product_ids, "US", "en-US,neutral").await?;

    // Fallback to TR market for any regional product IDs absent from US catalog
    let missing_us: Vec<String> = owned_product_ids
        .iter()
        .filter(|id| !catalog.contains_key(*id))
        .cloned()
        .collect();
    if !missing_us.is_empty() {
        if let Ok(tr_map) = fetch_display_catalog(client, &missing_us, "TR", "en-US,tr-TR,neutral").await {
            for (k, v) in tr_map {
                catalog.entry(k).or_insert(v);
            }
        }
    }

    // 4. Expand owned bundles (e.g., "Forza Horizon 5 Standard Edition" bundle -> base PC game)
    let bundle_part_ids: Vec<String> = catalog
        .values()
        .filter(|p| p.pc_package_family_name().is_none() && !p.has_packages())
        .flat_map(|p| p.bundled_ids())
        .filter(|id| !catalog.contains_key(id))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    if !bundle_part_ids.is_empty() {
        if let Ok(parts) = fetch_display_catalog(client, &bundle_part_ids, "US", "en-US,neutral").await {
            for (k, v) in parts {
                catalog.entry(k).or_insert(v);
            }
        }
    }

    // 5. Extract verified PC-playable owned games deduplicated by Package Family Name
    let mut pc_owned_by_pfn: HashMap<String, (String, CatalogProduct)> = HashMap::new();
    for pid in &owned_product_ids {
        let Some(product) = catalog.get(pid) else {
            continue;
        };
        if product.is_demo() || product.title().is_some_and(is_xbox_non_game_title) {
            continue;
        }

        let mut candidates: Vec<&CatalogProduct> = Vec::new();
        if product.pc_package_family_name().is_some() {
            candidates.push(product);
        } else {
            for part_id in product.bundled_ids() {
                if let Some(part) = catalog.get(&part_id) {
                    if part.product_kind.as_deref() == Some("Game")
                        && part.pc_package_family_name().is_some()
                        && !part.is_demo()
                        && !part.title().is_some_and(is_xbox_non_game_title)
                    {
                        candidates.push(part);
                    }
                }
            }
        }

        for pc in candidates {
            let Some(pfn) = pc.pc_package_family_name() else {
                continue;
            };
            let Some((id_part, pub_part)) = pfn.rsplit_once('_') else {
                continue;
            };
            if id_part.is_empty() || pub_part.len() < 8 || is_xbox_system_identity(id_part) {
                continue;
            }
            let key = pfn.to_lowercase();
            pc_owned_by_pfn.entry(key).or_insert_with(|| (pfn, pc.clone()));
        }
    }

    // 6. Optional read-only playtime enrichment from TitleHub + UserStats (NEVER adds non-owned games!)
    let pfn_playtimes = fetch_playtimes_by_pfn(client, &dual.xbox_live).await;

    let mut fetched = 0usize;
    let mut added = 0usize;
    let mut updated = 0usize;
    let mut kept_ids = HashSet::new();
    let mut seen_keys = HashSet::new();

    for (pfn_lower, (pfn, product)) in pc_owned_by_pfn {
        let Some(raw_title) = product.title() else {
            continue;
        };
        let title = clean_xbox_title(raw_title);
        if is_xbox_non_game_title(&title) {
            continue;
        }

        let Some((identity_name, _)) = pfn.rsplit_once('_') else {
            continue;
        };
        let ext_id = identity_name.to_string();
        let norm_title = normalize_title(&title);

        if !seen_keys.insert(ext_id.to_lowercase()) || !seen_keys.insert(format!("t:{norm_title}")) {
            continue;
        }

        // Skip uninstalled Xbox duplicate if this exact title is ALREADY installed on Steam/Epic/etc.
        if db
            .has_installed_title_on_other_source("xbox", &norm_title)
            .unwrap_or(false)
        {
            continue;
        }

        let (playtime_secs, last_played) = pfn_playtimes
            .get(&pfn_lower)
            .cloned()
            .unwrap_or((0, None));

        let product_id = product
            .product_id
            .as_deref()
            .map(str::trim)
            .filter(|s| s.len() == 12 && s.chars().all(|c| c.is_ascii_alphanumeric()));

        let launch_uri = product_id
            .map(|pid| format!("ms-windows-store://pdp/?ProductId={}", urlencoding::encode(pid)))
            .or_else(|| Some(format!("ms-windows-store://pdp/?PFN={}", urlencoding::encode(&pfn))));

        let input = NewGameInput {
            title,
            source: "xbox".into(),
            external_id: Some(ext_id),
            install_path: None,
            executable_path: None,
            launch_uri,
            is_installed: false,
            disk_size_bytes: None,
            playtime_seconds: playtime_secs,
            last_played_at: last_played,
        };

        if db.is_game_dismissed(&input).unwrap_or(false) {
            continue;
        }

        fetched += 1;
        let (game_id, inserted) = db.upsert_game(&input)?;
        kept_ids.insert(game_id.clone());

        if inserted {
            added += 1;
        } else {
            updated += 1;
        }

        let loc = product.localized();
        let cover_url = product.best_image_url(&["Poster", "BoxArt", "BrandedKeyArt"]);
        let hero_url = product.best_image_url(&["SuperHeroArt", "TitledHeroArt"]);
        let logo_url = product.best_image_url(&["Logo"]);
        let summary = loc
            .and_then(|l| l.short_description.as_deref().or(l.product_description.as_deref()))
            .map(str::trim)
            .filter(|s| s.len() > 10)
            .map(|s| s.to_string());
        let developer = loc
            .and_then(|l| l.developer_name.as_deref().or(l.publisher_name.as_deref()))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        let release_date = product
            .market_properties
            .as_deref()
            .and_then(|m| m.first())
            .and_then(|m| m.original_release_date.as_deref())
            .map(|s| s.chars().take(10).collect::<String>())
            .filter(|s| s.len() == 10 && !s.starts_with("0001") && !s.starts_with("1970"));

        if cover_url.is_some()
            || hero_url.is_some()
            || logo_url.is_some()
            || summary.is_some()
            || developer.is_some()
            || release_date.is_some()
        {
            let _ = db.upsert_initial_metadata(
                &game_id,
                &GameMetadata {
                    cover_url,
                    hero_url,
                    logo_url,
                    summary,
                    developer,
                    release_date,
                    ..Default::default()
                },
            );
        }
    }

    // 7. Purge ALL previously-played uninstalled Game Pass / non-owned Xbox rows!
    let _ = db.purge_uninstalled_source_except("xbox", &kept_ids);

    let now = Utc::now().to_rfc3339();
    db.upsert_account(&ConnectedAccount {
        provider: "xbox".into(),
        account_id: dual.xbox_live.xid.clone(),
        display_name: if dual.xbox_live.gamertag.is_empty() {
            "Xbox Kullanıcısı".into()
        } else {
            dual.xbox_live.gamertag.clone()
        },
        avatar_url: None,
        connected_at: now.clone(),
        last_synced_at: Some(now),
    })?;

    Ok(SyncSummary {
        provider: "xbox".into(),
        games_fetched: fetched,
        games_added: added,
        games_updated: updated,
    })
}

/// Lightweight Xbox Live playtime-only sync (does NOT add or purge games).
pub async fn sync_xbox_playtimes(db: &Database) -> Result<usize, String> {
    if get_secret(KEY_XBOX_REFRESH_TOKEN).is_none() && get_secret(KEY_XBOX_XSTS_JSON).is_none() {
        return Ok(0);
    }
    let client = Client::builder()
        .user_agent("GameLauncher/0.2")
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;

    let Ok(dual) = obtain_valid_dual_session(&client).await else {
        return Ok(0);
    };

    let pfn_playtimes = fetch_playtimes_by_pfn(&client, &dual.xbox_live).await;
    let mut updated = 0usize;
    for (pfn_lower, (secs, last_played)) in pfn_playtimes {
        if secs <= 0 {
            continue;
        }
        let Some((identity_name, _)) = pfn_lower.rsplit_once('_') else {
            continue;
        };
        if db
            .apply_platform_playtime_max("xbox", identity_name, secs, last_played.as_deref())
            .unwrap_or(false)
        {
            updated += 1;
        }
    }
    Ok(updated)
}

async fn obtain_valid_dual_session(client: &Client) -> Result<XstsDualSession, String> {
    let stored_is_v2 = get_secret(KEY_XBOX_XSTS_JSON)
        .and_then(|raw| serde_json::from_str::<XstsDualSession>(&raw).ok())
        .map(|s| s.auth_v2)
        .unwrap_or(false);

    if !stored_is_v2 {
        return Err(
            "XBOX_REAUTH_REQUIRED: Yalnızca sahip olduğun Xbox oyunlarını çekmek için tek seferlik yeniden giriş gerekiyor."
                .into(),
        );
    }

    let refresh = get_secret(KEY_XBOX_REFRESH_TOKEN).ok_or_else(|| {
        "XBOX_REAUTH_REQUIRED: Xbox oturumu bulunamadı. Lütfen yeniden giriş yapın.".to_string()
    })?;

    let tokens = refresh_v2_token(client, &refresh).await?;
    set_secret(KEY_XBOX_ACCESS_TOKEN, &tokens.access_token)?;
    if let Some(ref rt) = tokens.refresh_token {
        set_secret(KEY_XBOX_REFRESH_TOKEN, rt)?;
    }

    let dual = authenticate_dual_xsts(client, &tokens.access_token).await?;
    if let Ok(json) = serde_json::to_string(&dual) {
        let _ = set_secret(KEY_XBOX_XSTS_JSON, &json);
    }
    Ok(dual)
}

async fn refresh_v2_token(client: &Client, refresh: &str) -> Result<XboxOAuthTokens, String> {
    let resp = client
        .post(XBOX_TOKEN_URL)
        .form(&[
            ("client_id", XBOX_CLIENT_ID),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh),
            ("scope", XBOX_SCOPE),
        ])
        .send()
        .await
        .map_err(|e| format!("Microsoft token yenileme başarısız: {e}"))?;

    let parsed: MsTokenPollResponse = resp
        .json()
        .await
        .map_err(|e| format!("Microsoft token yanıtı okunamadı: {e}"))?;

    if let Some(access_token) = parsed.access_token.filter(|s| !s.is_empty()) {
        return Ok(XboxOAuthTokens {
            access_token,
            refresh_token: parsed.refresh_token.filter(|s| !s.is_empty()),
        });
    }

    Err(
        "XBOX_REAUTH_REQUIRED: Xbox oturumu sona ermiş. Lütfen yeniden giriş yapın.".into(),
    )
}

async fn authenticate_dual_xsts(
    client: &Client,
    access_token: &str,
) -> Result<XstsDualSession, String> {
    let xbl_resp = client
        .post("https://user.auth.xboxlive.com/user/authenticate")
        .header("x-xbl-contract-version", "1")
        .header("Accept", "application/json")
        .json(&serde_json::json!({
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT",
            "Properties": {
                "AuthMethod": "RPS",
                "SiteName": "user.auth.xboxlive.com",
                "RpsTicket": format!("d={access_token}")
            }
        }))
        .send()
        .await
        .map_err(|e| format!("Xbox Live kimlik doğrulaması başarısız: {e}"))?;
    if !xbl_resp.status().is_success() {
        return Err(format!(
            "Xbox Live token alınamadı (HTTP {}).",
            xbl_resp.status()
        ));
    }
    let xbl: XblAuthResponse = xbl_resp
        .json()
        .await
        .map_err(|e| format!("Xbox Live yanıtı ayrıştırılamadı: {e}"))?;

    let xbox_live = authorize_xsts_for_rp(client, &xbl.token, XBOX_LIVE_RP).await?;
    let marketplace = authorize_xsts_for_rp(client, &xbl.token, MARKETPLACE_RP).await?;

    Ok(XstsDualSession {
        auth_v2: true,
        xbox_live,
        marketplace,
    })
}

async fn authorize_xsts_for_rp(
    client: &Client,
    user_token: &str,
    relying_party: &str,
) -> Result<XstsTokenData, String> {
    let resp = client
        .post("https://xsts.auth.xboxlive.com/xsts/authorize")
        .header("x-xbl-contract-version", "1")
        .header("Accept", "application/json")
        .json(&serde_json::json!({
            "RelyingParty": relying_party,
            "TokenType": "JWT",
            "Properties": {
                "SandboxId": "RETAIL",
                "UserTokens": [user_token]
            }
        }))
        .send()
        .await
        .map_err(|e| format!("Xbox XSTS yetkilendirmesi başarısız ({relying_party}): {e}"))?;

    if !resp.status().is_success() {
        return Err(format!(
            "Xbox XSTS token alınamadı ({relying_party}, HTTP {}). Bu Microsoft hesabında Xbox profili olmayabilir.",
            resp.status()
        ));
    }

    let xsts: XblAuthResponse = resp
        .json()
        .await
        .map_err(|e| format!("Xbox XSTS yanıtı ayrıştırılamadı: {e}"))?;

    let claim = xsts
        .display_claims
        .and_then(|c| c.xui)
        .and_then(|mut list| list.drain(..).next())
        .ok_or_else(|| "Xbox XSTS profil bilgileri alınamadı.".to_string())?;

    let uhs = claim
        .uhs
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Xbox kullanıcı özeti (uhs) bulunamadı.".to_string())?;
    let xid = claim.xid.unwrap_or_default();
    let gamertag = claim.gtg.unwrap_or_default();

    Ok(XstsTokenData {
        token: xsts.token,
        uhs,
        xid,
        gamertag,
    })
}

async fn fetch_owned_collection(
    client: &Client,
    mp_token: &XstsTokenData,
    xuid: &str,
) -> Result<Vec<CollectionItem>, String> {
    let mut body = serde_json::json!({
        "maxPageSize": 1000,
        "excludeDuplicates": true,
        "market": "US",
        "validityType": "All",
        "beneficiaries": [{
            "identityType": "xuid",
            "identityValue": xuid,
            "localTicketReference": "gamelauncher"
        }]
    });

    let auth_header = format!("XBL3.0 x={};{}", mp_token.uhs, mp_token.token);
    let mut all_items = Vec::new();

    for page in 1..=50 {
        let ms_cv = format!("{}.0", Uuid::new_v4().simple().to_string().to_uppercase());
        let resp = client
            .post(COLLECTIONS_URL)
            .header("Authorization", &auth_header)
            .header("MS-CV", ms_cv)
            .header("Content-Type", "application/json")
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("Microsoft Store koleksiyon isteği başarısız: {e}"))?;

        if !resp.status().is_success() {
            return Err(format!(
                "Microsoft Store sahiplik listesi alınamadı (HTTP {}, sayfa {page}).",
                resp.status()
            ));
        }

        let parsed: CollectionsQueryResponse = resp
            .json()
            .await
            .map_err(|e| format!("Microsoft Store koleksiyon yanıtı okunamadı: {e}"))?;

        let items = parsed.items.unwrap_or_default();
        let count = items.len();
        all_items.extend(items);

        match parsed.continuation_token.filter(|t| !t.is_empty()) {
            Some(tok) if count > 0 => {
                body["continuationToken"] = serde_json::Value::String(tok);
            }
            _ => break,
        }
    }

    Ok(all_items)
}

async fn fetch_display_catalog(
    client: &Client,
    product_ids: &[String],
    market: &str,
    languages: &str,
) -> Result<HashMap<String, CatalogProduct>, String> {
    let mut out = HashMap::new();
    let unique: Vec<String> = product_ids
        .iter()
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    for chunk in unique.chunks(20) {
        let url = format!(
            "{DISPLAY_CATALOG_URL}?bigIds={}&market={market}&languages={languages}",
            chunk.join(",")
        );
        let resp = match client.get(&url).send().await {
            Ok(r) if r.status().is_success() => r,
            _ => continue,
        };
        if let Ok(data) = resp.json::<CatalogResponse>().await {
            for prod in data.products.unwrap_or_default() {
                if let Some(pid) = prod.product_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    out.insert(pid.to_ascii_uppercase(), prod);
                }
            }
        }
    }

    Ok(out)
}

/// Fetches playtime seconds & last-played ISO timestamp keyed by lowercase PFN.
/// Strictly used to enrich already-owned games — NEVER used to discover library games!
async fn fetch_playtimes_by_pfn(
    client: &Client,
    xbl: &XstsTokenData,
) -> HashMap<String, (i64, Option<String>)> {
    let mut out = HashMap::new();
    if xbl.xid.is_empty() {
        return out;
    }

    let url = format!(
        "https://titlehub.xboxlive.com/users/xuid({})/titles/titlehistory/decoration/detail",
        xbl.xid
    );
    let auth = format!("XBL3.0 x={};{}", xbl.uhs, xbl.token);
    let resp = match client
        .get(&url)
        .header("x-xbl-contract-version", "2")
        .header("Authorization", &auth)
        .header("Accept-Language", "en-US")
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r,
        _ => return out,
    };

    let Ok(history) = resp.json::<TitleHistoryResponse>().await else {
        return out;
    };
    let items: Vec<XboxTitleHistoryItem> = history
        .titles
        .unwrap_or_default()
        .into_iter()
        .filter(|t| t.pfn.as_deref().is_some_and(|p| p.contains('_')))
        .collect();

    let title_ids: Vec<String> = items.iter().filter_map(|t| t.title_id.clone()).collect();
    let minutes_map = fetch_xbox_minutes_played(client, xbl, &title_ids).await;

    for item in items {
        let Some(pfn) = item.pfn.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let tid = item.title_id.unwrap_or_default();
        let secs = minutes_map.get(&tid).copied().unwrap_or(0).max(0) * 60;
        let last = if secs > 0 {
            item.title_history
                .and_then(|h| h.last_time_played)
                .filter(|s| !s.starts_with("0001-01-01"))
        } else {
            None
        };
        if secs > 0 {
            out.insert(pfn.to_lowercase(), (secs, last));
        }
    }

    out
}

async fn fetch_xbox_minutes_played(
    client: &Client,
    xbl: &XstsTokenData,
    title_ids: &[String],
) -> HashMap<String, i64> {
    let mut map = HashMap::new();
    let auth = format!("XBL3.0 x={};{}", xbl.uhs, xbl.token);
    for chunk in title_ids.chunks(50) {
        let stats: Vec<serde_json::Value> = chunk
            .iter()
            .map(|tid| serde_json::json!({ "name": "MinutesPlayed", "titleid": tid }))
            .collect();
        let body = serde_json::json!({
            "arrangebyfield": "xuid",
            "stats": stats,
            "xuids": [xbl.xid]
        });
        let resp = match client
            .post("https://userstats.xboxlive.com/batch")
            .header("x-xbl-contract-version", "2")
            .header("Authorization", &auth)
            .header("Accept-Language", "en-US")
            .json(&body)
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => r,
            _ => continue,
        };
        if let Ok(parsed) = resp.json::<UserStatsResponse>().await {
            if let Some(first) = parsed.statlistscollection.and_then(|mut c| c.drain(..).next()) {
                for entry in first.stats.unwrap_or_default() {
                    if let (Some(tid), Some(val_str)) = (entry.titleid, entry.value) {
                        if let Ok(mins) = val_str.trim().parse::<i64>() {
                            if mins > 0 {
                                map.insert(tid, mins);
                            }
                        }
                    }
                }
            }
        }
    }
    map
}

/// Strictly classifies whether a Microsoft Store collection entitlement represents a permanently
/// owned full game (NOT a subscription like Game Pass, NOT a trial, NOT Games with Gold, NOT DLC).
fn is_truly_owned_collection_item(item: &CollectionItem) -> bool {
    let Some(pid) = item.product_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    // CFQ7TTC0* are subscription products (Game Pass, EA Play, Xbox Live Gold)
    if pid.to_ascii_uppercase().starts_with("CFQ7TTC0") {
        return false;
    }
    if item.product_kind.as_deref() != Some("Game") {
        return false;
    }
    if item.status.as_deref() != Some("Active") {
        return false;
    }
    if item.is_trial == Some(true) {
        return false;
    }
    if item
        .sku_type
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case("Trial"))
    {
        return false;
    }
    // `licensingRequired == true` marks Games with Gold / subscription-gated grants, not owned copies
    if item.licensing_required == Some(true) {
        return false;
    }
    true
}

pub fn is_xbox_system_identity(identity: &str) -> bool {
    let lower = identity.trim().to_lowercase();
    matches!(
        lower.as_str(),
        "microsoft.gamingapp"
            | "microsoft.gamingservices"
            | "microsoft.xboxapp"
            | "microsoft.xboxgamingoverlay"
            | "microsoft.xboxidentityprovider"
            | "microsoft.xboxspeechtotextoverlay"
            | "microsoft.xbox.tcui"
            | "microsoft.windowsstore"
            | "microsoft.storepurchaseapp"
            | "microsoft.xboxdevices"
            | "microsoft.xboxconsolecompanion"
            | "microsoft.xboxavatareditor"
            | "microsoft.microsoftsolitairecollection"
            | "microsoft.4297127d64ec6" // Minecraft Launcher (real game is Microsoft.MinecraftUWP)
    )
}

fn is_xbox_non_game_title(title: &str) -> bool {
    let lower = title.to_lowercase();
    lower.is_empty()
        || lower == "xbox"
        || lower == "minecraft launcher"
        || lower == "microsoft solitaire collection"
        || lower.contains("xbox app")
        || lower.contains("xbox console companion")
        || lower.contains("xbox accessories")
        || lower.contains("xbox insider hub")
        || lower.contains("xbox game bar")
        || lower.contains("microsoft store")
        || lower.contains("gaming services")
        || lower.contains("dolby access")
        || lower.contains("soundtrack")
        || lower.contains("artbook")
        || lower.contains("season pass")
        || lower.contains("expansion pass")
        || lower.contains("friend's pass")
        || lower.contains("friends pass")
        || lower.contains("add-on")
        || lower.contains("addon")
        || lower.contains("deluxe upgrade")
        || lower.contains("dedicated server")
        || lower.contains("test server")
        || lower.contains("public test")
        || lower.contains("technical preview")
        || lower.contains("technical test")
        || lower.contains("tech test")
        || lower.contains("open beta")
        || lower.contains("closed beta")
        || lower.contains("playtest")
        || lower.contains("server slam")
        || lower.ends_with(" demo")
        || lower.ends_with("(demo)")
        || lower.ends_with(" beta")
        || lower.ends_with("(beta)")
        || lower.ends_with(" trial")
        || lower.ends_with(" insider")
        || lower.ends_with(" preview")
        || lower.ends_with(" pts")
        || lower.ends_with(" dlc")
}

pub fn clean_xbox_title(raw: &str) -> String {
    let mut s = raw
        .replace('™', "")
        .replace('®', "")
        .replace('©', "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    let suffixes = [
        " (PC)",
        " - PC",
        " (Windows)",
        " (Windows 10)",
        " - Windows 10",
        " for Windows 10",
        " for Windows",
        " Windows 10 Edition",
        " Windows Edition",
        " (Xbox Play Anywhere)",
        " - PC Edition",
    ];
    loop {
        let lower = s.to_lowercase();
        let mut stripped = false;
        for suf in suffixes {
            if lower.ends_with(&suf.to_lowercase()) && s.len() > suf.len() + 2 {
                s.truncate(s.len() - suf.len());
                s = s.trim().to_string();
                stripped = true;
                break;
            }
        }
        if !stripped {
            break;
        }
    }

    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clean_xbox_title_and_filter() {
        assert_eq!(clean_xbox_title("Forza Horizon 5™ (PC)"), "Forza Horizon 5");
        assert_eq!(
            clean_xbox_title("Hollow Knight for Windows 10"),
            "Hollow Knight"
        );
        assert!(is_xbox_non_game_title("Xbox App"));
        assert!(is_xbox_non_game_title("Minecraft Launcher"));
        assert!(is_xbox_non_game_title("Microsoft Solitaire Collection"));
        assert!(is_xbox_non_game_title("Forza Motorsport Open Beta"));
        assert!(!is_xbox_non_game_title("Age of Mythology: Retold"));
    }

    #[test]
    fn test_classify_only_permanently_owned_active_games() {
        let owned = CollectionItem {
            product_id: Some("9NBLGGH2JHXJ".into()),
            product_kind: Some("Game".into()),
            status: Some("Active".into()),
            is_trial: Some(false),
            sku_type: Some("Full".into()),
            licensing_required: Some(false),
        };
        assert!(is_truly_owned_collection_item(&owned));

        // Game Pass subscription product ID (CFQ7TTC0*) -> REJECTED
        let game_pass = CollectionItem {
            product_id: Some("CFQ7TTC0KGQ8".into()),
            product_kind: Some("Game".into()),
            status: Some("Active".into()),
            is_trial: Some(false),
            sku_type: Some("Full".into()),
            licensing_required: Some(false),
        };
        assert!(!is_truly_owned_collection_item(&game_pass));

        // Games with Gold (licensingRequired = true) -> REJECTED
        let gold = CollectionItem {
            product_id: Some("9NBLGGH43KZB".into()),
            product_kind: Some("Game".into()),
            status: Some("Active".into()),
            is_trial: Some(false),
            sku_type: Some("Full".into()),
            licensing_required: Some(true),
        };
        assert!(!is_truly_owned_collection_item(&gold));

        // Expired / Trial / DLC -> REJECTED
        let expired = CollectionItem {
            product_id: Some("9N8CD0XZKLP4".into()),
            product_kind: Some("Game".into()),
            status: Some("Expired".into()),
            is_trial: Some(false),
            sku_type: Some("Full".into()),
            licensing_required: Some(false),
        };
        assert!(!is_truly_owned_collection_item(&expired));

        let trial = CollectionItem {
            product_id: Some("9N8CD0XZKLP4".into()),
            product_kind: Some("Game".into()),
            status: Some("Active".into()),
            is_trial: Some(true),
            sku_type: Some("Trial".into()),
            licensing_required: Some(false),
        };
        assert!(!is_truly_owned_collection_item(&trial));
    }

    #[test]
    fn test_catalog_product_pc_vs_console_and_play_anywhere() {
        let play_anywhere_json = r#"{
          "ProductId": "9N647K4PK0KV",
          "ProductKind": "Game",
          "LocalizedProperties": [{ "ProductTitle": "HITMAN 3" }],
          "Properties": { "PackageFamilyName": "IOInteractiveAS.HITMAN3-BaseGame_6h0y724g59e1w" },
          "DisplaySkuAvailabilities": [{ "Sku": { "Properties": {
            "XboxXPA": true,
            "Packages": [{ "PackageFamilyName": "", "PlatformDependencies": [{ "PlatformName": "Windows.Xbox" }] }]
          } } }]
        }"#;
        let xpa: CatalogProduct = serde_json::from_str(play_anywhere_json).unwrap();
        assert_eq!(
            xpa.pc_package_family_name().as_deref(),
            Some("IOInteractiveAS.HITMAN3-BaseGame_6h0y724g59e1w")
        );

        let console_only_json = r#"{
          "ProductId": "BZ6W9LRPC26W",
          "ProductKind": "Game",
          "LocalizedProperties": [{ "ProductTitle": "Control" }],
          "Properties": { "PackageFamilyName": "505GAMESS.P.A.ControlPCGP_tefn33qh9azfc" },
          "DisplaySkuAvailabilities": [{ "Sku": { "Properties": {
            "XboxXPA": false,
            "Packages": [{ "PackageFamilyName": "", "PlatformDependencies": [{ "PlatformName": "Windows.Xbox" }] }]
          } } }]
        }"#;
        let console: CatalogProduct = serde_json::from_str(console_only_json).unwrap();
        assert!(console.pc_package_family_name().is_none());
    }
}
