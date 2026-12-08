pub mod db;
pub mod integrations;
pub mod metadata;
pub mod runtime;
pub mod scanners;

use crate::db::models::{
    ConnectedAccount, GameRecord, NewGameInput, PlaySession, QuickSyncResult, RunningGameStatus,
    ScanCandidate, ScanSummary, SecretStatus, SyncSummary, UpdateGameInput, WindowBehaviorSettings,
};
use crate::db::Database;
use crate::integrations::secrets::{
    delete_secret, has_secret, set_secret, KEY_EA_ACCESS_TOKEN, KEY_EPIC_ACCESS_TOKEN,
    KEY_EPIC_REFRESH_TOKEN, KEY_GOG_ACCESS_TOKEN, KEY_GOG_REFRESH_TOKEN, KEY_IGDB_CLIENT_ID,
    KEY_IGDB_CLIENT_SECRET, KEY_ITCH_API_KEY, KEY_STEAMGRIDDB_API, KEY_STEAM_API,
    KEY_XBOX_ACCESS_TOKEN, KEY_XBOX_REFRESH_TOKEN, KEY_XBOX_XSTS_JSON,
};
use crate::runtime::disk_size::compute_dir_size_bytes;
use crate::runtime::launcher::{launch_game_process, open_folder_in_explorer};
use crate::runtime::tracker::PlaytimeTracker;
use crate::runtime::updater::{self, UpdateInfo};
use std::path::Path;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_opener::OpenerExt;

pub struct AppState {
    pub db: Arc<Database>,
    pub tracker: Arc<PlaytimeTracker>,
    pub just_updated_version: Mutex<Option<String>>,
    pub window_settings: RwLock<WindowBehaviorSettings>,
    pub restore_guard_until: Mutex<Instant>,
}

pub fn show_main_window(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(mut until) = state.restore_guard_until.lock() {
            *until = Instant::now() + Duration::from_millis(450);
        }
    }
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

#[tauri::command]
fn list_games(state: State<'_, AppState>, include_hidden: Option<bool>) -> Result<Vec<GameRecord>, String> {
    state.db.list_games(include_hidden.unwrap_or(false))
}

#[tauri::command]
fn get_game(state: State<'_, AppState>, game_id: String) -> Result<Option<GameRecord>, String> {
    state.db.get_game(&game_id)
}

#[tauri::command]
fn add_custom_game(
    state: State<'_, AppState>,
    title: String,
    executable_path: String,
    install_path: Option<String>,
) -> Result<GameRecord, String> {
    let exe = Path::new(&executable_path);
    let folder = install_path.unwrap_or_else(|| {
        exe.parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default()
    });
    let size = if !folder.is_empty() {
        Some(compute_dir_size_bytes(Path::new(&folder)) as i64)
    } else {
        None
    };

    let (id, _) = state.db.upsert_game(&NewGameInput {
        title,
        source: "custom".into(),
        external_id: None,
        install_path: if folder.is_empty() { None } else { Some(folder) },
        executable_path: Some(executable_path),
        launch_uri: None,
        is_installed: true,
        disk_size_bytes: size,
        playtime_seconds: 0,
        last_played_at: None,
    })?;

    state
        .db
        .get_game(&id)?
        .ok_or_else(|| "Eklenen oyun okunamadı".to_string())
}

#[tauri::command]
fn update_game(state: State<'_, AppState>, input: UpdateGameInput) -> Result<GameRecord, String> {
    state.db.update_game(&input)
}

#[tauri::command]
fn delete_game(state: State<'_, AppState>, game_id: String) -> Result<(), String> {
    state.db.delete_game(&game_id)
}

#[tauri::command]
fn clear_dismissed_games(state: State<'_, AppState>) -> Result<usize, String> {
    state.db.clear_dismissed_games()
}

#[tauri::command]
fn count_dismissed_games(state: State<'_, AppState>) -> Result<usize, String> {
    state.db.count_dismissed_games()
}

#[tauri::command]
fn list_drives() -> Vec<String> {
    scanners::generic::list_available_drives()
}

#[tauri::command]
async fn scan_local_games(
    state: State<'_, AppState>,
    include_third_party: bool,
    selected_drives: Option<Vec<String>>,
) -> Result<ScanSummary, String> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || {
        scanners::run_full_local_scan(&db, include_third_party, selected_drives)
    })
    .await
    .map_err(|e| format!("Tarama görevi hatası: {e}"))?
}

#[tauri::command]
async fn quick_sync_new_games(state: State<'_, AppState>) -> Result<QuickSyncResult, String> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || scanners::run_incremental_manifest_sync(&db))
        .await
        .map_err(|e| format!("Hızlı senkronizasyon hatası: {e}"))?
}

#[tauri::command]
fn list_scan_candidates(
    state: State<'_, AppState>,
    status_filter: Option<String>,
) -> Result<Vec<ScanCandidate>, String> {
    state.db.list_scan_candidates(status_filter.as_deref())
}

#[tauri::command]
fn approve_scan_candidate(
    state: State<'_, AppState>,
    candidate_id: String,
    custom_title: Option<String>,
) -> Result<GameRecord, String> {
    let cand = state
        .db
        .set_candidate_status(&candidate_id, "approved")?
        .ok_or_else(|| "Tarama adayı bulunamadı".to_string())?;

    let title = custom_title
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(cand.detected_title);

    let (id, _) = state.db.upsert_game(&NewGameInput {
        title,
        source: "custom".into(),
        external_id: None,
        install_path: Some(cand.folder_path),
        executable_path: Some(cand.executable_path),
        launch_uri: None,
        is_installed: true,
        disk_size_bytes: if cand.disk_size_bytes > 0 {
            Some(cand.disk_size_bytes)
        } else {
            None
        },
        playtime_seconds: 0,
        last_played_at: None,
    })?;

    state
        .db
        .get_game(&id)?
        .ok_or_else(|| "Onaylanan oyun okunamadı".to_string())
}

#[tauri::command]
fn ignore_scan_candidate(state: State<'_, AppState>, candidate_id: String) -> Result<(), String> {
    state.db.set_candidate_status(&candidate_id, "ignored")?;
    Ok(())
}

#[tauri::command]
async fn launch_game(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
) -> Result<RunningGameStatus, String> {
    let game = state
        .db
        .get_game(&game_id)?
        .ok_or_else(|| "Oyun bulunamadı".to_string())?;

    if !game.is_installed {
        return Err("Bu oyun bilgisayarda yüklü değil. Kurmak için mağaza/yükle seçeneğini kullanın.".into());
    }

    let app_for_launch = app.clone();
    let game_for_launch = game.clone();
    let pid = tokio::task::spawn_blocking(move || launch_game_process(&app_for_launch, &game_for_launch))
        .await
        .map_err(|e| format!("Başlatma görevi hatası: {e}"))??;

    // For Steam, Epic, and GOG, official playtime comes directly from those platforms (never local guesswork!)
    let record_local_playtime = !matches!(game.source.as_str(), "steam" | "epic" | "gog");

    state.tracker.start_tracking(
        app.clone(),
        Arc::clone(&state.db),
        game.id.clone(),
        game.title.clone(),
        pid,
        game.executable_path.clone(),
        game.install_path.clone(),
        record_local_playtime,
    );

    // Minimize or hide GameLauncher smoothly when a game launches so WebView2 releases GPU/fullscreen focus
    // (prevents D3D12/Vulkan black-screen contention on hybrid GPUs and reduces RAM/GPU usage).
    if let Some(win) = app.get_webview_window("main") {
        let minimize_to_tray = state
            .window_settings
            .read()
            .map(|s| s.minimize_to_tray)
            .unwrap_or(false);
        if minimize_to_tray {
            let _ = win.hide();
        } else {
            let _ = win.minimize();
        }
    }

    state
        .tracker
        .current_status()
        .ok_or_else(|| "Oyun oturumu başlatılamadı".to_string())
}

/// Opens an uninstalled game's platform store/install URI cleanly via ShellExecuteW
/// WITHOUT starting a play session or marking the game as played!
#[tauri::command]
fn open_game_store_page(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
) -> Result<(), String> {
    let game = state
        .db
        .get_game(&game_id)?
        .ok_or_else(|| "Oyun bulunamadı".to_string())?;

    let uri = if game.source == "steam" {
        if let Some(ref ext_id) = game.external_id {
            format!("steam://install/{ext_id}")
        } else {
            game.launch_uri
                .ok_or_else(|| "Bu oyun için mağaza bağlantısı bulunamadı.".to_string())?
        }
    } else if game.source == "ubisoft" {
        if let Some(ref ext_id) = game.external_id {
            format!("uplay://install/{ext_id}")
        } else {
            game.launch_uri
                .ok_or_else(|| "Bu oyun için mağaza bağlantısı bulunamadı.".to_string())?
        }
    } else if game.source == "xbox" {
        match game.launch_uri.as_deref().map(str::trim) {
            Some(u) if u.starts_with("ms-windows-store://") || u.starts_with("https://") => {
                u.to_string()
            }
            _ => format!(
                "ms-windows-store://search/?query={}",
                urlencoding::encode(&game.title)
            ),
        }
    } else {
        game.launch_uri
            .ok_or_else(|| "Bu oyun için mağaza bağlantısı bulunamadı.".to_string())?
    };

    app.opener()
        .open_url(&uri, None::<&str>)
        .map_err(|e| format!("Platform sayfası açılamadı ({uri}): {e}"))
}

/// Syncs official playtimes directly from Steam (`localconfig.vdf`), GOG (`galaxy-2.0.db`),
/// and Epic Games' official Playtime Tracking API, and strips bogus < 60s "played" flags.
#[tauri::command]
async fn sync_platform_playtimes(state: State<'_, AppState>) -> Result<usize, String> {
    let db = Arc::clone(&state.db);

    // 1. Offline instant sync from local Steam localconfig.vdf + GOG galaxy-2.0.db + false-played cleanup
    let local_updated = tokio::task::spawn_blocking(move || -> usize {
        let mut count = 0usize;
        let _ = db.sanitize_false_playtime_records();

        for (appid, (secs, last_played)) in scanners::steam::read_all_local_steam_playtimes() {
            if db
                .apply_platform_playtime("steam", &appid, secs, last_played.as_deref())
                .unwrap_or(false)
            {
                count += 1;
            }
        }

        for (gog_id, (secs, last_played)) in scanners::gog::read_gog_galaxy_playtimes_and_dates() {
            if db
                .apply_platform_playtime("gog", &gog_id, secs, last_played.as_deref())
                .unwrap_or(false)
            {
                count += 1;
            }
        }

        count
    })
    .await
    .unwrap_or(0);

    // 2. Official Epic Games & Xbox Live Playtime API sync (when accounts are connected)
    let (epic_res, xbox_res) = tokio::join!(
        integrations::epic_api::sync_epic_playtimes(&state.db),
        integrations::xbox_api::sync_xbox_playtimes(&state.db),
    );
    let epic_updated = epic_res.unwrap_or(0);
    let xbox_updated = xbox_res.unwrap_or(0);

    Ok(local_updated + epic_updated + xbox_updated)
}

#[tauri::command]
fn stop_tracking_game(state: State<'_, AppState>) -> Result<(), String> {
    state.tracker.stop_tracking(&state.db)
}

#[tauri::command]
fn get_running_game(state: State<'_, AppState>) -> Option<RunningGameStatus> {
    state.tracker.current_status()
}

#[tauri::command]
fn list_play_sessions(state: State<'_, AppState>, game_id: String) -> Result<Vec<PlaySession>, String> {
    state.db.list_play_sessions(&game_id)
}

#[tauri::command]
fn open_game_folder(state: State<'_, AppState>, game_id: String) -> Result<(), String> {
    let game = state
        .db
        .get_game(&game_id)?
        .ok_or_else(|| "Oyun bulunamadı".to_string())?;
    let path = game
        .install_path
        .ok_or_else(|| "Bu oyun için kurulum klasörü kayıtlı değil".to_string())?;
    open_folder_in_explorer(&path)
}

#[tauri::command]
async fn recalculate_disk_size(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<i64, String> {
    let game = state
        .db
        .get_game(&game_id)?
        .ok_or_else(|| "Oyun bulunamadı".to_string())?;
    let path = game
        .install_path
        .ok_or_else(|| "Kurulum klasörü yok".to_string())?;

    let bytes = tokio::task::spawn_blocking(move || compute_dir_size_bytes(Path::new(&path)) as i64)
        .await
        .map_err(|e| e.to_string())?;

    state.db.update_disk_size(&game_id, bytes)?;
    Ok(bytes)
}

#[tauri::command]
async fn enrich_game_metadata(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
) -> Result<GameRecord, String> {
    let game = state
        .db
        .get_game(&game_id)?
        .ok_or_else(|| "Oyun bulunamadı".to_string())?;
    let updated = metadata::enrich_game(&state.db, &game).await?;
    let _ = app.emit("game-metadata-updated", &updated);
    Ok(updated)
}

#[tauri::command]
async fn search_game_artwork(
    query: String,
    year_hint: Option<i32>,
) -> Result<Vec<metadata::artwork::ArtworkOption>, String> {
    metadata::search_artwork_for_query(&query, year_hint).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn apply_game_artwork(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
    cover_url: Option<String>,
    hero_url: Option<String>,
    logo_url: Option<String>,
    cover_file_path: Option<String>,
    hero_file_path: Option<String>,
    lock: Option<bool>,
) -> Result<GameRecord, String> {
    let updated = metadata::apply_selected_artwork(
        &state.db,
        &game_id,
        cover_url,
        hero_url,
        logo_url,
        cover_file_path,
        hero_file_path,
        lock.unwrap_or(true),
    )
    .await?;
    let _ = app.emit("game-metadata-updated", &updated);
    Ok(updated)
}

#[tauri::command]
async fn unlock_and_refresh_artwork(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
) -> Result<GameRecord, String> {
    state.db.set_artwork_locked(&game_id, false)?;
    let game = state
        .db
        .get_game(&game_id)?
        .ok_or_else(|| "Oyun bulunamadı".to_string())?;
    let updated = metadata::enrich_game(&state.db, &game).await?;
    let _ = app.emit("game-metadata-updated", &updated);
    Ok(updated)
}

#[tauri::command]
async fn enrich_missing_metadata(
    app: AppHandle,
    state: State<'_, AppState>,
    limit: Option<usize>,
    force_artwork: Option<bool>,
    only_ids: Option<Vec<String>>,
) -> Result<usize, String> {
    let games = state.db.list_games(false)?;
    let force_art = force_artwork.unwrap_or(false);
    let max_count = limit.unwrap_or(if force_art { 1000 } else { 400 });
    let id_filter: Option<std::collections::HashSet<String>> =
        only_ids.map(|v| v.into_iter().collect());

    // One-time automatic migration: upgrade legacy unlocked fan-art `steamgriddb.com` rows
    // to official publisher artwork (Steam CDN / Epic / Microsoft Store / GOG)!
    let needs_official_migration = state
        .db
        .get_setting("artwork_official_v1")
        .ok()
        .flatten()
        .as_deref()
        != Some("done");

    let mut targets: Vec<GameRecord> = games
        .into_iter()
        .filter(|g| {
            if let Some(ref ids) = id_filter {
                if !ids.contains(&g.id) {
                    return false;
                }
            }
            if force_art {
                return !g.metadata.artwork_locked;
            }
            let never_enriched = g.metadata.updated_at.is_none();
            let missing_cached_cover = !g.metadata.artwork_locked
                && g.metadata
                    .cover_local_path
                    .as_deref()
                    .map(|p| !Path::new(p).is_file())
                    .unwrap_or(true);
            let missing_installed_hero = g.is_installed
                && !g.metadata.artwork_locked
                && g.metadata
                    .hero_local_path
                    .as_deref()
                    .map(|p| !Path::new(p).is_file())
                    .unwrap_or(true);
            let legacy_fanart = needs_official_migration
                && !g.metadata.artwork_locked
                && g.metadata
                    .cover_url
                    .as_deref()
                    .is_some_and(|u| u.to_lowercase().contains("steamgriddb.com"));
            never_enriched || missing_cached_cover || missing_installed_hero || legacy_fanart
        })
        .collect();

    // Always upgrade installed & favorite games first so the active view updates immediately
    targets.sort_by(|a, b| {
        b.is_installed
            .cmp(&a.is_installed)
            .then_with(|| b.favorite.cmp(&a.favorite))
    });
    targets.truncate(max_count);

    // Run 5 concurrent enrichment workers so upgrading hundreds of games finishes quickly
    let mut updated = 0usize;
    for chunk in targets.chunks(5) {
        let mut handles = Vec::with_capacity(chunk.len());
        for game in chunk {
            let db_ref = Arc::clone(&state.db);
            let app_ref = app.clone();
            let game_owned = game.clone();
            let cache_heavy = game.is_installed;
            handles.push(tokio::spawn(async move {
                if let Ok(enriched) =
                    metadata::enrich_game_with_options(&db_ref, &game_owned, cache_heavy).await
                {
                    let _ = app_ref.emit("game-metadata-updated", &enriched);
                    return true;
                }
                false
            }));
        }
        for h in handles {
            if matches!(h.await, Ok(true)) {
                updated += 1;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    }

    if needs_official_migration && id_filter.is_none() {
        let _ = state.db.set_setting("artwork_official_v1", "done");
    }

    Ok(updated)
}

#[tauri::command]
fn get_secret_status(state: State<'_, AppState>) -> Result<SecretStatus, String> {
    let steam_id = state.db.get_setting("steam_id")?;
    Ok(SecretStatus {
        steam_api_key: has_secret(KEY_STEAM_API),
        steam_id,
        steamgriddb_api_key: has_secret(KEY_STEAMGRIDDB_API),
        igdb_client_id: has_secret(KEY_IGDB_CLIENT_ID),
        igdb_client_secret: has_secret(KEY_IGDB_CLIENT_SECRET),
        epic_connected: has_secret(KEY_EPIC_REFRESH_TOKEN),
        gog_connected: has_secret(KEY_GOG_REFRESH_TOKEN),
        xbox_connected: has_secret(KEY_XBOX_REFRESH_TOKEN) || has_secret(KEY_XBOX_XSTS_JSON),
        ea_connected: has_secret(KEY_EA_ACCESS_TOKEN),
        itch_connected: has_secret(KEY_ITCH_API_KEY),
    })
}

#[tauri::command]
fn save_api_keys(
    steamgriddb_api_key: Option<String>,
    igdb_client_id: Option<String>,
    igdb_client_secret: Option<String>,
) -> Result<(), String> {
    if let Some(k) = steamgriddb_api_key {
        set_secret(KEY_STEAMGRIDDB_API, &k)?;
    }
    if let Some(id) = igdb_client_id {
        set_secret(KEY_IGDB_CLIENT_ID, &id)?;
    }
    if let Some(sec) = igdb_client_secret {
        set_secret(KEY_IGDB_CLIENT_SECRET, &sec)?;
    }
    Ok(())
}

#[tauri::command]
fn list_accounts(state: State<'_, AppState>) -> Result<Vec<ConnectedAccount>, String> {
    state.db.list_accounts()
}

#[tauri::command]
fn disconnect_account(state: State<'_, AppState>, provider: String) -> Result<(), String> {
    match provider.as_str() {
        "steam" => delete_secret(KEY_STEAM_API),
        "epic" => {
            delete_secret(KEY_EPIC_ACCESS_TOKEN);
            delete_secret(KEY_EPIC_REFRESH_TOKEN);
        }
        "gog" => {
            delete_secret(KEY_GOG_ACCESS_TOKEN);
            delete_secret(KEY_GOG_REFRESH_TOKEN);
        }
        "xbox" => {
            delete_secret(KEY_XBOX_ACCESS_TOKEN);
            delete_secret(KEY_XBOX_REFRESH_TOKEN);
            delete_secret(KEY_XBOX_XSTS_JSON);
        }
        "ea" => delete_secret(KEY_EA_ACCESS_TOKEN),
        "itch" => delete_secret(KEY_ITCH_API_KEY),
        _ => {}
    }
    let _ = state
        .db
        .purge_uninstalled_source_except(&provider, &std::collections::HashSet::new());
    state.db.remove_account(&provider)
}

#[tauri::command]
async fn login_steam_openid(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SyncSummary, String> {
    let steam_id = integrations::oauth_window::run_steam_openid_popup(app).await?;
    integrations::steam_api::connect_and_sync_steam_openid(&state.db, steam_id).await
}

#[tauri::command]
async fn connect_sync_steam(
    state: State<'_, AppState>,
    api_key: Option<String>,
    steam_id: Option<String>,
) -> Result<SyncSummary, String> {
    integrations::steam_api::connect_and_sync_steam(&state.db, api_key, steam_id).await
}

#[tauri::command]
async fn login_epic_oauth(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SyncSummary, String> {
    let code = integrations::oauth_window::run_epic_oauth_popup(app).await?;
    integrations::epic_api::connect_and_sync_epic(&state.db, Some(code)).await
}

#[tauri::command]
fn get_epic_auth_url() -> String {
    integrations::epic_api::EPIC_AUTH_URL.to_string()
}

#[tauri::command]
async fn connect_sync_epic(
    state: State<'_, AppState>,
    authorization_code: Option<String>,
) -> Result<SyncSummary, String> {
    integrations::epic_api::connect_and_sync_epic(&state.db, authorization_code).await
}

#[tauri::command]
async fn login_gog_oauth(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SyncSummary, String> {
    let code = integrations::oauth_window::run_gog_oauth_popup(app).await?;
    integrations::gog_api::connect_and_sync_gog(&state.db, Some(code)).await
}

#[tauri::command]
fn get_gog_auth_url() -> String {
    integrations::gog_api::GOG_AUTH_URL.to_string()
}

#[tauri::command]
async fn connect_sync_gog(
    state: State<'_, AppState>,
    code_or_url: Option<String>,
) -> Result<SyncSummary, String> {
    integrations::gog_api::connect_and_sync_gog(&state.db, code_or_url).await
}

#[tauri::command]
async fn login_xbox_oauth(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SyncSummary, String> {
    let tokens = integrations::oauth_window::run_xbox_oauth_popup(app).await?;
    integrations::xbox_api::connect_and_sync_xbox_with_tokens(&state.db, tokens).await
}

#[tauri::command]
async fn connect_sync_xbox(
    state: State<'_, AppState>,
    authorization_code: Option<String>,
) -> Result<SyncSummary, String> {
    integrations::xbox_api::connect_and_sync_xbox(&state.db, authorization_code).await
}

#[tauri::command]
async fn login_ea_oauth(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SyncSummary, String> {
    let token = integrations::oauth_window::run_ea_oauth_popup(app).await?;
    integrations::ea_api::connect_and_sync_ea(&state.db, Some(token)).await
}

#[tauri::command]
async fn connect_sync_ea(
    state: State<'_, AppState>,
    access_token: Option<String>,
) -> Result<SyncSummary, String> {
    integrations::ea_api::connect_and_sync_ea(&state.db, access_token).await
}

#[tauri::command]
async fn connect_sync_ubisoft(state: State<'_, AppState>) -> Result<SyncSummary, String> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || integrations::ubisoft_api::connect_and_sync_ubisoft(&db))
        .await
        .map_err(|e| format!("Ubisoft senkronizasyon görevi hatası: {e}"))?
}

#[tauri::command]
async fn login_battlenet_oauth(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SyncSummary, String> {
    let payload = integrations::oauth_window::run_battlenet_oauth_popup(app).await?;
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || {
        integrations::battlenet_api::sync_battlenet_from_payload(&db, payload)
    })
    .await
    .map_err(|e| format!("Battle.net senkronizasyon görevi hatası: {e}"))?
}

#[tauri::command]
async fn connect_sync_itch(
    state: State<'_, AppState>,
    api_key: Option<String>,
) -> Result<SyncSummary, String> {
    integrations::itch_api::connect_and_sync_itch(&state.db, api_key).await
}

#[tauri::command]
async fn check_for_updates() -> Result<UpdateInfo, String> {
    updater::check_for_updates().await
}

#[tauri::command]
async fn install_app_update(
    app: AppHandle,
    installer_url: String,
    installer_name: String,
    checksum_url: Option<String>,
    binary_url: Option<String>,
    binary_name: Option<String>,
    latest_version: Option<String>,
) -> Result<(), String> {
    updater::download_and_install_update(
        app,
        installer_url,
        installer_name,
        checksum_url,
        binary_url,
        binary_name,
        latest_version,
    )
    .await
}

#[tauri::command]
fn get_just_updated_version(state: State<'_, AppState>) -> Option<String> {
    state
        .just_updated_version
        .lock()
        .ok()
        .and_then(|mut g| g.take())
}

#[tauri::command]
fn get_window_behavior_settings(
    state: State<'_, AppState>,
) -> Result<WindowBehaviorSettings, String> {
    if let Ok(guard) = state.window_settings.read() {
        return Ok(guard.clone());
    }
    state.db.get_window_behavior_settings()
}

#[tauri::command]
fn save_window_behavior_settings(
    state: State<'_, AppState>,
    settings: WindowBehaviorSettings,
) -> Result<WindowBehaviorSettings, String> {
    let saved = state.db.save_window_behavior_settings(&settings)?;
    if let Ok(mut guard) = state.window_settings.write() {
        *guard = saved.clone();
    }
    Ok(saved)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Handle --wait-pid & cleanup .old.exe BEFORE single-instance mutex initializes!
    let just_updated = updater::handle_post_update_startup();

    // Keep WebView2 ultra-lightweight on Windows (caps V8 heap, single renderer process, bounded cache)
    #[cfg(target_os = "windows")]
    {
        if std::env::var_os("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").is_none() {
            std::env::set_var(
                "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
                "--js-flags=--max-old-space-size=128 --renderer-process-limit=1 --disk-cache-size=33554432 --media-cache-size=8388608 --disable-background-networking",
            );
        }
    }

    let database = Database::init().expect("SQLite veritabanı başlatılamadı");
    let initial_window_settings = database
        .get_window_behavior_settings()
        .unwrap_or_default();
    let state = AppState {
        db: Arc::new(database),
        tracker: Arc::new(PlaytimeTracker::new()),
        just_updated_version: Mutex::new(just_updated),
        window_settings: RwLock::new(initial_window_settings),
        restore_guard_until: Mutex::new(Instant::now() + Duration::from_millis(1200)),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            // If user clicks GameLauncher while it's already open or in tray, wake & focus it instead of launching a 2nd process!
            show_main_window(app);
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(state)
        .setup(|app| {
            // Lightweight system tray so GameLauncher can stay asleep while gaming or minimized/closed to tray
            let show_item = MenuItem::with_id(app, "show", "GameLauncher'ı Göster", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Çıkış", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &quit_item])?;

            let mut tray = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("GameLauncher")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        show_main_window(app);
                    }
                    "quit" => {
                        if let Some(st) = app.try_state::<AppState>() {
                            let _ = st.tracker.stop_tracking(&st.db);
                        }
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            let _ = tray.build(app);

            // Always open cleanly maximized (centered restore fallback for high-DPI displays)
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.center();
                let _ = win.maximize();
                let _ = win.show();
                let _ = win.unminimize();
                let _ = win.set_focus();
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            // Only apply tray hide/close rules to the primary launcher window (never OAuth popups!)
            if window.label() != "main" {
                return;
            }
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    let state = window.state::<AppState>();
                    let close_action = state
                        .window_settings
                        .read()
                        .map(|s| s.close_action.clone())
                        .unwrap_or_else(|_| "exit".to_string());
                    if close_action == "tray" {
                        let _ = window.hide();
                        api.prevent_close();
                    } else {
                        let _ = state.tracker.stop_tracking(&state.db);
                        window.app_handle().exit(0);
                    }
                }
                WindowEvent::Resized(size) => {
                    let state = window.state::<AppState>();
                    let minimize_to_tray = state
                        .window_settings
                        .read()
                        .map(|s| s.minimize_to_tray)
                        .unwrap_or(false);
                    if !minimize_to_tray {
                        return;
                    }
                    let in_restore_guard = state
                        .restore_guard_until
                        .lock()
                        .map(|until| Instant::now() < *until)
                        .unwrap_or(false);
                    if in_restore_guard {
                        return;
                    }
                    let is_minimized = (size.width == 0 && size.height == 0)
                        || window.is_minimized().unwrap_or(false);
                    if is_minimized && window.is_visible().unwrap_or(false) {
                        let _ = window.hide();
                    }
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            list_games,
            get_game,
            add_custom_game,
            update_game,
            delete_game,
            clear_dismissed_games,
            count_dismissed_games,
            list_drives,
            scan_local_games,
            quick_sync_new_games,
            list_scan_candidates,
            approve_scan_candidate,
            ignore_scan_candidate,
            launch_game,
            open_game_store_page,
            sync_platform_playtimes,
            stop_tracking_game,
            get_running_game,
            list_play_sessions,
            open_game_folder,
            recalculate_disk_size,
            enrich_game_metadata,
            search_game_artwork,
            apply_game_artwork,
            unlock_and_refresh_artwork,
            enrich_missing_metadata,
            get_secret_status,
            save_api_keys,
            list_accounts,
            disconnect_account,
            login_steam_openid,
            connect_sync_steam,
            login_epic_oauth,
            get_epic_auth_url,
            connect_sync_epic,
            login_gog_oauth,
            get_gog_auth_url,
            connect_sync_gog,
            login_xbox_oauth,
            connect_sync_xbox,
            login_ea_oauth,
            connect_sync_ea,
            connect_sync_ubisoft,
            login_battlenet_oauth,
            connect_sync_itch,
            check_for_updates,
            install_app_update,
            get_just_updated_version,
            get_window_behavior_settings,
            save_window_behavior_settings,
        ])
        .run(tauri::generate_context!())
        .expect("GameLauncher başlatılırken hata oluştu");
}
