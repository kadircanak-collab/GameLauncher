use crate::db::models::NewGameInput;
use crate::runtime::disk_size::compute_dir_size_bytes;
use crate::scanners::generic::{
    clean_folder_title, find_primary_executable_deep, list_available_drives,
};
use crate::scanners::DiscoveredGame;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[cfg(target_os = "windows")]
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
#[cfg(target_os = "windows")]
use winreg::RegKey;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct EpicManifest {
    display_name: Option<String>,
    app_name: Option<String>,
    main_game_app_name: Option<String>,
    catalog_namespace: Option<String>,
    catalog_item_id: Option<String>,
    install_location: Option<String>,
    launch_executable: Option<String>,
    install_size: Option<i64>,
    #[serde(rename = "bIsIncompleteInstall")]
    is_incomplete: Option<bool>,
    app_categories: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LauncherInstalledFile {
    installation_list: Option<Vec<LauncherInstalledEntry>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LauncherInstalledEntry {
    install_location: Option<String>,
    namespace_id: Option<String>,
    item_id: Option<String>,
    app_name: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct EgStoreMancpn {
    app_name: Option<String>,
    catalog_namespace: Option<String>,
    catalog_item_id: Option<String>,
}

/// Official Epic Games Launcher v2 (`%LOCALAPPDATA%\com.epicgames.eglv2\installations.jsonl`)
/// append-only event log line. Replaying all lines in order gives the exact ground truth of
/// installed, incomplete, DLC (`parentInstallationId`), and uninstalled (`deleted: true`) items.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EglV2InstallLine {
    installation_id: Option<String>,
    deleted: Option<bool>,
    complete: Option<bool>,
    dir: Option<String>,
    namespace: Option<String>,
    item_id: Option<String>,
    artifact_id: Option<String>,
    parent_installation_id: Option<String>,
    launch_executable: Option<String>,
}

#[derive(Debug, Default)]
struct EpicHintCaches {
    /// installationId (uppercase) -> official DisplayName from `*.item`
    by_install_id: HashMap<String, String>,
    /// `namespace:itemId:artifactId` (lowercase) -> official title (`titleCache` / `DisplayName`)
    by_triple: HashMap<String, String>,
    /// appName / artifactId (lowercase) -> official DisplayName
    by_app_name: HashMap<String, String>,
    /// normalized install dir -> official DisplayName
    by_dir: HashMap<String, String>,
    /// `namespace:itemId:artifactId` (lowercase) -> ISO last played timestamp from EGL v2 `last-played.json`
    last_played_by_triple: HashMap<String, String>,
}

const SKIP_DRIVE_ROOTS: &[&str] = &[
    "windows",
    "programdata",
    "$recycle.bin",
    "system volume information",
    "recovery",
    "perflogs",
    "windowsapps",
    "wpsystem",
    "wudownloadcache",
    "users",
];

pub fn scan_epic_games() -> Vec<DiscoveredGame> {
    scan_epic_games_with_cache(&HashMap::new())
}

/// Industry-standard (Playnite / Heroic + Epic Games Launcher v2) Epic Games scanner:
/// 1. Authoritative Epic Launcher v2 `installations.jsonl` event-log replay (strictly filters
///    deleted, incomplete downloads, DLC `parentInstallationId`, and non-executable bonus packs).
/// 2. Authoritative Epic Launcher v1 `*.item` manifests (including `AppDataPath` from Windows Registry).
/// 3. Official `LauncherInstalled.dat` fallback.
/// 4. Strict `.egstore` fallback ONLY for unknown complete game directories that contain a real
///    playable `.exe` (never resurrects incomplete/deleted/bonus/EOS service folders).
pub fn scan_epic_games_with_cache(known_sizes: &HashMap<String, i64>) -> Vec<DiscoveredGame> {
    let mut seen_ids = HashSet::new();
    let mut seen_paths = HashSet::new();
    let mut rejected_paths = HashSet::new();
    let mut results = Vec::new();

    let (eglv2_dirs, v1_manifest_dirs) = discover_epic_data_dirs();
    let hints = load_epic_hint_caches(&eglv2_dirs, &v1_manifest_dirs);

    // 1. Authoritative Epic Games Launcher v2 (`com.epicgames.eglv2\installations.jsonl`)
    for eglv2_dir in &eglv2_dirs {
        let jsonl_path = eglv2_dir.join("installations.jsonl");
        let Ok(content) = fs::read_to_string(&jsonl_path) else {
            continue;
        };
        let (active_entries, dead_or_incomplete_dirs) = replay_eglv2_installations(&content);
        for bad_dir in dead_or_incomplete_dirs {
            rejected_paths.insert(bad_dir);
        }

        for entry in active_entries {
            if let Some(game) = build_eglv2_game(
                &entry,
                &hints,
                known_sizes,
                &mut seen_ids,
                &mut seen_paths,
                &mut rejected_paths,
            ) {
                results.push(game);
            }
        }
    }

    // 2. Authoritative Epic Games Launcher v1 (`*.item` manifests)
    for manifest_dir in &v1_manifest_dirs {
        if !manifest_dir.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(manifest_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("item") {
                continue;
            }
            let Ok(content) = fs::read_to_string(&path) else {
                continue;
            };
            if let Some(game) = parse_epic_manifest(&content) {
                let norm_path = normalize_path_key(game.input.install_path.as_deref().unwrap_or(""));
                if rejected_paths.contains(&norm_path) || seen_paths.contains(&norm_path) {
                    continue;
                }
                if let Some(ref ext_id) = game.input.external_id {
                    if seen_ids.insert(ext_id.to_lowercase()) {
                        if !norm_path.is_empty() {
                            seen_paths.insert(norm_path);
                        }
                        results.push(game);
                    }
                }
            }
        }
    }

    // 3. Official `LauncherInstalled.dat` (v1 fallback)
    let installed_dat = PathBuf::from(r"C:\ProgramData\Epic\UnrealEngineLauncher\LauncherInstalled.dat");
    if let Ok(content) = fs::read_to_string(&installed_dat) {
        if let Ok(parsed) = serde_json::from_str::<LauncherInstalledFile>(&content) {
            for entry in parsed.installation_list.unwrap_or_default() {
                let Some(loc) = entry.install_location.filter(|s| !s.trim().is_empty()) else {
                    continue;
                };
                let game_dir = PathBuf::from(loc.trim());
                if !game_dir.is_dir() {
                    continue;
                }
                if entry.namespace_id.as_deref() == Some("ue") {
                    continue;
                }
                if let Some(game) = discover_epic_dir(
                    &game_dir,
                    entry.app_name,
                    entry.namespace_id,
                    entry.item_id,
                    &hints,
                    known_sizes,
                    &mut seen_ids,
                    &mut seen_paths,
                    &rejected_paths,
                ) {
                    results.push(game);
                }
            }
        }
    }

    // 4. Strict `.egstore` discovery across drives + %USERPROFILE% ONLY for complete, playable
    //    custom-folder games not already tracked (or rejected as incomplete/deleted/bonus) above.
    let mut egstore_game_dirs: Vec<PathBuf> = Vec::new();

    if let Ok(user_profile) = std::env::var("USERPROFILE") {
        let up = PathBuf::from(&user_profile);
        for sub in ["Epic Games", "EpicGames", "Games", "Oyunlar"] {
            collect_egstore_dirs(&up.join(sub), 2, &mut egstore_game_dirs);
        }
    }

    for drive in list_available_drives() {
        let root = PathBuf::from(&drive);
        let Ok(top_entries) = fs::read_dir(&root) else {
            continue;
        };
        for entry in top_entries.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            let Some(name) = p.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let lower = name.to_lowercase();
            if lower.starts_with('.')
                || lower.starts_with('$')
                || SKIP_DRIVE_ROOTS.contains(&lower.as_str())
            {
                continue;
            }
            if p.join(".egstore").is_dir() {
                egstore_game_dirs.push(p);
                continue;
            }
            let depth = if matches!(
                lower.as_str(),
                "program files" | "program files (x86)" | "games" | "oyunlar"
            ) {
                2
            } else {
                1
            };
            collect_egstore_dirs(&p, depth, &mut egstore_game_dirs);
        }
    }

    for game_dir in egstore_game_dirs {
        if let Some(game) = discover_epic_dir(
            &game_dir,
            None,
            None,
            None,
            &hints,
            known_sizes,
            &mut seen_ids,
            &mut seen_paths,
            &rejected_paths,
        ) {
            results.push(game);
        }
    }

    results
}

fn discover_epic_data_dirs() -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut eglv2_dirs: Vec<PathBuf> = Vec::new();
    let mut v1_manifest_dirs: Vec<PathBuf> = Vec::new();

    let push_unique = |list: &mut Vec<PathBuf>, p: PathBuf| {
        if p.is_dir() && !list.iter().any(|x| x.to_string_lossy().eq_ignore_ascii_case(&p.to_string_lossy())) {
            list.push(p);
        }
    };

    // Standard paths
    push_unique(
        &mut v1_manifest_dirs,
        PathBuf::from(r"C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests"),
    );

    if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        let la = PathBuf::from(&local_app);
        push_unique(&mut eglv2_dirs, la.join("com.epicgames.eglv2"));
        push_unique(
            &mut v1_manifest_dirs,
            la.join("EpicGamesLauncher").join("Data").join("Manifests"),
        );
        push_unique(
            &mut v1_manifest_dirs,
            la.join("Epic Games")
                .join("Launcher")
                .join("Data")
                .join("Manifests"),
        );
    }

    // Playnite / Heroic method: read Registry `AppDataPath` for both HKLM (v1) and HKCU (v2!)
    #[cfg(target_os = "windows")]
    {
        for (hive, subkey) in [
            (
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\WOW6432Node\Epic Games\EpicGamesLauncher",
            ),
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\Epic Games\EpicGamesLauncher"),
            (HKEY_CURRENT_USER, r"SOFTWARE\Epic Games\EpicGamesLauncher"),
        ] {
            if let Ok(key) = RegKey::predef(hive).open_subkey(subkey) {
                if let Ok(app_data) = key.get_value::<String, _>("AppDataPath") {
                    let base = PathBuf::from(app_data.trim().trim_matches('"'));
                    if base.join("installations.jsonl").is_file() {
                        push_unique(&mut eglv2_dirs, base.clone());
                    }
                    push_unique(&mut v1_manifest_dirs, base.join("Manifests"));
                }
            }
        }
    }

    (eglv2_dirs, v1_manifest_dirs)
}

fn load_epic_hint_caches(eglv2_dirs: &[PathBuf], v1_manifest_dirs: &[PathBuf]) -> EpicHintCaches {
    let mut hints = EpicHintCaches::default();

    // 1. Load official `DisplayName` from v1 `Manifests/*.item` AND v2 `import-scan/v1-items/*.item`
    let mut item_dirs: Vec<PathBuf> = v1_manifest_dirs.to_vec();
    for d in eglv2_dirs {
        let v1_imported = d.join("import-scan").join("v1-items");
        if v1_imported.is_dir() {
            item_dirs.push(v1_imported);
        }
    }

    for dir in item_dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|s| s.to_str()) != Some("item") {
                continue;
            }
            let Ok(text) = fs::read_to_string(&p) else {
                continue;
            };
            let Ok(m) = serde_json::from_str::<EpicManifest>(&text) else {
                continue;
            };
            let Some(display) = m.display_name.as_deref().map(clean_epic_display_name).filter(|s| !s.is_empty()) else {
                continue;
            };
            if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                hints
                    .by_install_id
                    .entry(stem.to_uppercase())
                    .or_insert_with(|| display.clone());
            }
            if let Some(ref app) = m.app_name {
                if !app.is_empty() {
                    hints
                        .by_app_name
                        .entry(app.to_lowercase())
                        .or_insert_with(|| display.clone());
                }
            }
            if let (Some(ns), Some(cid), Some(app)) =
                (&m.catalog_namespace, &m.catalog_item_id, &m.app_name)
            {
                let triple = format!("{ns}:{cid}:{app}").to_lowercase();
                hints.by_triple.entry(triple).or_insert_with(|| display.clone());
            }
            if let Some(ref loc) = m.install_location {
                let norm = normalize_path_key(loc);
                if !norm.is_empty() {
                    hints.by_dir.entry(norm).or_insert_with(|| display.clone());
                }
            }
        }
    }

    // 2. Load EGL v2 `download/history.json` (`titleCache`) and `last-played.json`
    for d in eglv2_dirs {
        let hist_path = d.join("download").join("history.json");
        if let Ok(text) = fs::read_to_string(&hist_path) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(obj) = val.as_object() {
                    for (_acc, arr) in obj {
                        if let Some(items) = arr.as_array() {
                            for item in items {
                                let key = item.get("key").and_then(|v| v.as_str());
                                let title = item
                                    .get("titleCache")
                                    .and_then(|v| v.as_str())
                                    .map(clean_epic_display_name)
                                    .filter(|s| !s.is_empty());
                                if let (Some(k), Some(t)) = (key, title) {
                                    let k_low = k.to_lowercase();
                                    hints.by_triple.entry(k_low.clone()).or_insert_with(|| t.clone());
                                    if let Some(art) = k_low.rsplit(':').next() {
                                        if !art.is_empty() {
                                            hints.by_app_name.entry(art.to_string()).or_insert(t);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        let lp_path = d.join("last-played.json");
        if let Ok(text) = fs::read_to_string(&lp_path) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(obj) = val.as_object() {
                    for (_acc, map_val) in obj {
                        if let Some(games_map) = map_val.as_object() {
                            for (k, ts_val) in games_map {
                                if let Some(ts) = ts_val.as_str().filter(|s| !s.trim().is_empty()) {
                                    let k_low = k.to_lowercase();
                                    hints
                                        .last_played_by_triple
                                        .entry(k_low)
                                        .and_modify(|existing| {
                                            if ts > existing.as_str() {
                                                *existing = ts.to_string();
                                            }
                                        })
                                        .or_insert_with(|| ts.to_string());
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    hints
}

/// Replays Epic Games Launcher v2 `installations.jsonl` in exact chronological order.
/// Returns `(active_complete_base_entries, rejected_normalized_dirs)`.
fn replay_eglv2_installations(content: &str) -> (Vec<EglV2InstallLine>, HashSet<String>) {
    let mut state: HashMap<String, EglV2InstallLine> = HashMap::new();
    let mut ever_seen_dirs: HashMap<String, String> = HashMap::new();

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(entry) = serde_json::from_str::<EglV2InstallLine>(trimmed) else {
            continue;
        };
        let Some(ref iid) = entry.installation_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let key = iid.to_uppercase();
        if let Some(ref d) = entry.dir {
            let norm = normalize_path_key(d);
            if !norm.is_empty() {
                ever_seen_dirs.insert(key.clone(), norm);
            }
        }
        if entry.deleted.unwrap_or(false) {
            state.remove(&key);
        } else {
            state.insert(key, entry);
        }
    }

    let mut active = Vec::new();
    let mut active_dirs: HashSet<String> = HashSet::new();
    let mut rejected_dirs: HashSet<String> = HashSet::new();

    for (_id, entry) in state {
        let norm_dir = normalize_path_key(entry.dir.as_deref().unwrap_or(""));
        let is_complete = entry.complete.unwrap_or(false);
        let is_dlc = entry
            .parent_installation_id
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        let is_ue = entry.namespace.as_deref() == Some("ue");

        if !is_complete || is_dlc || is_ue {
            if !norm_dir.is_empty() && !is_dlc {
                rejected_dirs.insert(norm_dir);
            }
            continue;
        }
        if !norm_dir.is_empty() {
            active_dirs.insert(norm_dir);
        }
        active.push(entry);
    }

    // Any directory that was deleted from installations.jsonl (and not re-installed) is rejected
    for (_id, d) in ever_seen_dirs {
        if !active_dirs.contains(&d) {
            rejected_dirs.insert(d);
        }
    }

    (active, rejected_dirs)
}

fn build_eglv2_game(
    entry: &EglV2InstallLine,
    hints: &EpicHintCaches,
    known_sizes: &HashMap<String, i64>,
    seen_ids: &mut HashSet<String>,
    seen_paths: &mut HashSet<String>,
    rejected_paths: &mut HashSet<String>,
) -> Option<DiscoveredGame> {
    let raw_dir = entry.dir.as_deref()?.trim();
    let game_dir = PathBuf::from(raw_dir);
    let norm_path = normalize_path_key(raw_dir);
    if norm_path.is_empty() || !game_dir.is_dir() {
        return None;
    }

    let folder_name = game_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    if is_epic_non_game_name(folder_name) || is_epic_non_game_dir(&game_dir) {
        rejected_paths.insert(norm_path);
        return None;
    }

    // Check launchExecutable: reject non-game bonus packs (e.g. `here.bat` with no real `.exe`)
    let launch_exe_rel = entry.launch_executable.as_deref().unwrap_or("").trim();
    let resolved_launch_exe = if !launch_exe_rel.is_empty() {
        let p = game_dir.join(launch_exe_rel);
        let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
        if p.is_file() && ext == "exe" && !is_non_game_epic_exe(&p) {
            Some(p)
        } else {
            None
        }
    } else {
        None
    };

    let primary_exe = resolved_launch_exe
        .or_else(|| find_primary_executable_deep(&game_dir).filter(|p| !is_non_game_epic_exe(p)));

    // Strictly require a real playable `.exe`! Rejects bonus content (`here.bat`, artbooks, OSTs)
    // and empty/broken install folders cleanly.
    let Some(exe_pb) = primary_exe else {
        rejected_paths.insert(norm_path);
        return None;
    };

    let ns = entry.namespace.as_deref().unwrap_or("").trim().to_string();
    let cid = entry.item_id.as_deref().unwrap_or("").trim().to_string();
    let app_name = entry.artifact_id.as_deref().unwrap_or("").trim().to_string();
    let ext_id = if !app_name.is_empty() {
        app_name.clone()
    } else {
        folder_name.to_lowercase()
    };

    let triple_key = format!("{ns}:{cid}:{app_name}").to_lowercase();
    let install_id_key = entry
        .installation_id
        .as_deref()
        .map(|s| s.trim().to_uppercase())
        .unwrap_or_default();

    // Resolve official title in strict authoritative order:
    // 1. Official `.item` manifest (`DisplayName` e.g. "God of War Ragnarök")
    // 2. EGL v2 `download/history.json` (`titleCache` e.g. "Alan Wake 2")
    // 3. `launcher-configuration.json` inside the game folder
    // 4. Clean beautified folder name
    let title = hints
        .by_install_id
        .get(&install_id_key)
        .or_else(|| hints.by_triple.get(&triple_key))
        .or_else(|| hints.by_app_name.get(&app_name.to_lowercase()))
        .or_else(|| hints.by_dir.get(&norm_path))
        .cloned()
        .or_else(|| read_launcher_config_name(&game_dir))
        .unwrap_or_else(|| beautify_folder_title(folder_name));

    if is_epic_non_game_name(&title) {
        rejected_paths.insert(norm_path);
        return None;
    }

    if !seen_paths.insert(norm_path.clone()) || !seen_ids.insert(ext_id.to_lowercase()) {
        return None;
    }

    let launch_uri = if !ns.is_empty() && !cid.is_empty() && !app_name.is_empty() {
        Some(format!(
            "com.epicgames.launcher://apps/{ns}%3A{cid}%3A{app_name}?action=launch&silent=true"
        ))
    } else if !app_name.is_empty() {
        Some(format!(
            "com.epicgames.launcher://apps/{app_name}?action=launch&silent=true"
        ))
    } else {
        None
    };

    let disk_size = known_sizes
        .get(&norm_path)
        .copied()
        .unwrap_or_else(|| compute_dir_size_bytes(&game_dir) as i64);

    // Note: keep last_played_at only if we know user played (Playtime API sets playtime_seconds)
    let _ = hints.last_played_by_triple.get(&triple_key);

    Some(DiscoveredGame {
        input: NewGameInput {
            title,
            source: "epic".into(),
            external_id: Some(ext_id),
            install_path: Some(game_dir.to_string_lossy().to_string()),
            executable_path: Some(exe_pb.to_string_lossy().to_string()),
            launch_uri,
            is_installed: true,
            disk_size_bytes: if disk_size > 0 { Some(disk_size) } else { None },
            playtime_seconds: 0,
            last_played_at: None,
        },
        initial_metadata: None,
    })
}

fn collect_egstore_dirs(parent: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth == 0 || !parent.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_dir() {
            continue;
        }
        if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
            if name.starts_with('.') || name.starts_with('$') || is_epic_non_game_name(name) {
                continue;
            }
        }
        if p.join(".egstore").is_dir() {
            out.push(p);
        } else if depth > 1 {
            collect_egstore_dirs(&p, depth - 1, out);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn discover_epic_dir(
    game_dir: &Path,
    hint_app_name: Option<String>,
    hint_ns: Option<String>,
    hint_cid: Option<String>,
    hints: &EpicHintCaches,
    known_sizes: &HashMap<String, i64>,
    seen_ids: &mut HashSet<String>,
    seen_paths: &mut HashSet<String>,
    rejected_paths: &HashSet<String>,
) -> Option<DiscoveredGame> {
    let norm_path = normalize_path_key(&game_dir.to_string_lossy());
    if norm_path.is_empty() || seen_paths.contains(&norm_path) || rejected_paths.contains(&norm_path)
    {
        return None;
    }

    let folder_name = game_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Epic Oyunu");
    if is_epic_non_game_name(folder_name) || is_epic_non_game_dir(game_dir) {
        return None;
    }

    let egstore = game_dir.join(".egstore");
    if egstore.is_dir() && is_egstore_pending_only(&egstore) {
        // Incomplete/canceled Epic download folder (only `.egstore\Pending`, no installed manifest)
        return None;
    }

    // Strictly require a real playable `.exe`! Eliminates bonus content, empty folders, and EOS overlays.
    let exe_pb = find_primary_executable_deep(game_dir).filter(|p| !is_non_game_epic_exe(p))?;

    let mancpn = if egstore.is_dir() {
        read_egstore_mancpn(&egstore)
    } else {
        None
    };

    let app_name = mancpn
        .as_ref()
        .and_then(|m| m.app_name.clone())
        .or(hint_app_name);
    let ns = mancpn
        .as_ref()
        .and_then(|m| m.catalog_namespace.clone())
        .or(hint_ns);
    let cid = mancpn
        .as_ref()
        .and_then(|m| m.catalog_item_id.clone())
        .or(hint_cid);

    let ext_id = app_name
        .clone()
        .unwrap_or_else(|| folder_name.to_lowercase());

    let triple_key = match (&ns, &cid, &app_name) {
        (Some(n), Some(c), Some(a)) => Some(format!("{n}:{c}:{a}").to_lowercase()),
        _ => None,
    };

    let title = triple_key
        .as_deref()
        .and_then(|k| hints.by_triple.get(k))
        .or_else(|| {
            app_name
                .as_deref()
                .and_then(|a| hints.by_app_name.get(&a.to_lowercase()))
        })
        .or_else(|| hints.by_dir.get(&norm_path))
        .cloned()
        .or_else(|| read_launcher_config_name(game_dir))
        .unwrap_or_else(|| beautify_folder_title(folder_name));

    if is_epic_non_game_name(&title) {
        return None;
    }

    if !seen_ids.insert(ext_id.to_lowercase()) {
        return None;
    }
    seen_paths.insert(norm_path.clone());

    let disk_size = known_sizes
        .get(&norm_path)
        .copied()
        .unwrap_or_else(|| compute_dir_size_bytes(game_dir) as i64);

    let launch_uri = match (ns, cid, app_name) {
        (Some(n), Some(c), Some(a)) if !n.is_empty() && !c.is_empty() && !a.is_empty() => {
            Some(format!(
                "com.epicgames.launcher://apps/{n}%3A{c}%3A{a}?action=launch&silent=true"
            ))
        }
        (_, _, Some(a)) if !a.is_empty() => Some(format!(
            "com.epicgames.launcher://apps/{a}?action=launch&silent=true"
        )),
        _ => None,
    };

    Some(DiscoveredGame {
        input: NewGameInput {
            title,
            source: "epic".into(),
            external_id: Some(ext_id),
            install_path: Some(game_dir.to_string_lossy().to_string()),
            executable_path: Some(exe_pb.to_string_lossy().to_string()),
            launch_uri,
            is_installed: true,
            disk_size_bytes: if disk_size > 0 { Some(disk_size) } else { None },
            playtime_seconds: 0,
            last_played_at: None,
        },
        initial_metadata: None,
    })
}

fn is_egstore_pending_only(egstore_dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(egstore_dir) else {
        return false;
    };
    let mut has_installed_manifest = false;
    let mut has_pending = false;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() {
            if let Some(ext) = p.extension().and_then(|s| s.to_str()) {
                if ext.eq_ignore_ascii_case("manifest") || ext.eq_ignore_ascii_case("mancpn") {
                    has_installed_manifest = true;
                }
            }
        } else if p.is_dir()
            && p.file_name()
                .and_then(|s| s.to_str())
                .map(|n| n.eq_ignore_ascii_case("Pending"))
                .unwrap_or(false)
        {
            has_pending = true;
        }
    }
    has_pending && !has_installed_manifest
}

pub fn is_epic_non_game_name(name: &str) -> bool {
    let lower = name.trim().to_lowercase();
    let compact = lower.replace([' ', '_', '-'], "");
    lower.is_empty()
        || lower.starts_with("ue_")
        || lower.starts_with("ue4")
        || lower.starts_with("ue5")
        || lower == "launcher"
        || lower == "portal"
        || lower == "directxredist"
        || lower == "epic online services"
        || compact == "epiconlineservices"
        || lower.contains("epic online services")
        || lower.contains("epic games launcher")
        || lower.contains("unreal engine")
        || compact.contains("bonuscontent")
        || lower.contains("bonus content")
        || lower.contains("digital extras")
        || lower.contains("soundtrack")
        || lower.contains("artbook")
        || lower.contains("art book")
        || lower.contains("mod kit")
        || compact.contains("modkit")
        || lower.contains("dedicated server")
        || lower.ends_with(" ost")
        || lower.ends_with(" sdk")
}

fn is_epic_non_game_dir(dir: &Path) -> bool {
    let norm = dir.to_string_lossy().to_lowercase();
    if norm.contains("\\epic online services")
        || norm.contains("\\epic games\\launcher")
        || norm.contains("\\directxredist")
    {
        return true;
    }
    // Bonus-content-only packs (like CP2077BonusContent: guides/soundtrack/wallpapers + here.bat)
    dir.join("here.bat").is_file() && dir.join("soundtrack").is_dir() && dir.join("wallpapers").is_dir()
}

fn is_non_game_epic_exe(exe: &Path) -> bool {
    let lower = exe
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    lower.contains("eosoverlay")
        || lower.contains("epicgameslauncher")
        || lower.contains("unrealversionselector")
        || lower.contains("crashreport")
        || lower.contains("crs-handler")
        || lower.contains("crs-uploader")
}

fn normalize_path_key(raw: &str) -> String {
    raw.trim()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

fn clean_epic_display_name(raw: &str) -> String {
    raw.trim()
        .replace('™', "")
        .replace('®', "")
        .replace("  ", " ")
        .trim()
        .to_string()
}

/// Splits PascalCase/CamelCase run-together game folder names into readable titles
/// (e.g. `GodofWarRagnarok` -> `God of War Ragnarok`, `TheRoguePrinceOfPersia` -> `The Rogue Prince Of Persia`).
pub fn beautify_folder_title(raw: &str) -> String {
    let base = clean_folder_title(raw);
    let spaced = if base.contains(' ') {
        base
    } else {
        let mut out = String::with_capacity(base.len() + 8);
        let chars: Vec<char> = base.chars().collect();
        for (i, &ch) in chars.iter().enumerate() {
            if i > 0 {
                let prev = chars[i - 1];
                let next_is_lower = chars.get(i + 1).map(|c| c.is_lowercase()).unwrap_or(false);
                if (ch.is_uppercase()
                    && (prev.is_lowercase() || (prev.is_uppercase() && next_is_lower)))
                    || (ch.is_ascii_digit() && prev.is_alphabetic())
                {
                    out.push(' ');
                }
            }
            out.push(ch);
        }
        out
    };
    spaced
        .replace("Godof ", "God of ")
        .replace("Princeof ", "Prince of ")
        .replace("Worldof ", "World of ")
        .replace("Callof ", "Call of ")
        .replace("Ageof ", "Age of ")
        .replace("Leagueof ", "League of ")
        .trim()
        .to_string()
}

fn read_egstore_mancpn(egstore_dir: &Path) -> Option<EgStoreMancpn> {
    let entries = fs::read_dir(egstore_dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().and_then(|s| s.to_str()) == Some("mancpn") {
            if let Ok(text) = fs::read_to_string(&p) {
                if let Ok(parsed) = serde_json::from_str::<EgStoreMancpn>(&text) {
                    return Some(parsed);
                }
            }
        }
    }
    None
}

fn read_launcher_config_name(game_dir: &Path) -> Option<String> {
    let cfg = game_dir.join("launcher-configuration.json");
    let text = fs::read_to_string(&cfg).ok()?;
    let val: serde_json::Value = serde_json::from_str(&text).ok()?;
    let name = val
        .get("gameProductName")
        .or_else(|| val.get("productName"))
        .or_else(|| val.get("name"))
        .and_then(|v| v.as_str())?
        .trim();
    if name.len() >= 2 {
        Some(clean_epic_display_name(name))
    } else {
        None
    }
}

pub fn parse_epic_manifest(json_str: &str) -> Option<DiscoveredGame> {
    let m: EpicManifest = serde_json::from_str(json_str).ok()?;
    if m.is_incomplete.unwrap_or(false) {
        return None;
    }

    let app_name = m.app_name?;
    if let Some(ref main_app) = m.main_game_app_name {
        if !main_app.is_empty() && main_app != &app_name {
            return None;
        }
    }

    if let Some(ref cats) = m.app_categories {
        if cats.iter().any(|c| {
            matches!(
                c.as_str(),
                "engines" | "plugins" | "editors" | "addons" | "dlc"
            )
        }) {
            return None;
        }
    }

    let title = clean_epic_display_name(&m.display_name.unwrap_or_else(|| app_name.clone()));
    if is_epic_non_game_name(&title) {
        return None;
    }

    let install_loc = m.install_location?;
    let install_path = Path::new(&install_loc);
    if !install_path.is_dir() || is_epic_non_game_dir(install_path) {
        return None;
    }

    let exe_path = m
        .launch_executable
        .and_then(|rel| {
            let rel = rel.trim();
            if rel.is_empty() {
                None
            } else {
                let p = install_path.join(rel);
                if p.extension()
                    .and_then(|s| s.to_str())
                    .map(|e| e.eq_ignore_ascii_case("exe"))
                    .unwrap_or(false)
                    && p.is_file()
                    && !is_non_game_epic_exe(&p)
                {
                    Some(p.to_string_lossy().to_string())
                } else {
                    None
                }
            }
        })
        .or_else(|| {
            find_primary_executable_deep(install_path)
                .filter(|p| !is_non_game_epic_exe(p))
                .map(|p| p.to_string_lossy().to_string())
        });

    exe_path.as_ref()?;

    let launch_uri = match (m.catalog_namespace, m.catalog_item_id) {
        (Some(ns), Some(item_id)) => Some(format!(
            "com.epicgames.launcher://apps/{ns}%3A{item_id}%3A{app_name}?action=launch&silent=true"
        )),
        _ => Some(format!(
            "com.epicgames.launcher://apps/{app_name}?action=launch&silent=true"
        )),
    };

    Some(DiscoveredGame {
        input: NewGameInput {
            title,
            source: "epic".into(),
            external_id: Some(app_name),
            install_path: Some(install_loc),
            executable_path: exe_path,
            launch_uri,
            is_installed: true,
            disk_size_bytes: m.install_size.filter(|&v| v > 0),
            playtime_seconds: 0,
            last_played_at: None,
        },
        initial_metadata: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_skips_unreal_engine_editor() {
        let sample = r#"{
            "DisplayName": "Unreal Engine 5.4",
            "AppName": "UE_5.4",
            "InstallLocation": "C:\\UE_5.4",
            "AppCategories": ["engines"]
        }"#;
        assert!(parse_epic_manifest(sample).is_none());
    }

    #[test]
    fn test_rejects_epic_online_services_and_bonus_content() {
        assert!(is_epic_non_game_name("Epic Online Services"));
        assert!(is_epic_non_game_name("CP2077BonusContent"));
        assert!(is_epic_non_game_name("CP 2077Bonus Content"));
        assert!(is_epic_non_game_name("Cyberpunk 2077 Original Soundtrack"));
        assert!(!is_epic_non_game_name("God of War Ragnarök"));
        assert!(!is_epic_non_game_name("Alan Wake 2"));
    }

    #[test]
    fn test_replay_eglv2_installations_filters_deleted_incomplete_and_dlc() {
        let jsonl = r#"
{"version":1,"entries":5}
{"installationId":"AAA","complete":true,"dir":"E:\\EpicGames\\GodofWarRagnarok","namespace":"ns1","itemId":"it1","artifactId":"art1","launchExecutable":"GoWR.exe"}
{"installationId":"BBB","complete":false,"dir":"C:\\Program Files\\Epic Games\\CallofCthulhuLb158","namespace":"ns2","itemId":"it2","artifactId":"art2","launchExecutable":"CallOfCthulhu.exe"}
{"installationId":"CCC","complete":true,"dir":"E:\\EpicGames\\Cyberpunk2077","parentInstallationId":"DDD","namespace":"ns3","itemId":"it3","artifactId":"art3","launchExecutable":""}
{"installationId":"EEE","complete":true,"dir":"D:\\Epic Games\\RAGE2","namespace":"ns4","itemId":"it4","artifactId":"art4","launchExecutable":"RAGE2.exe"}
{"installationId":"EEE","deleted":true}
"#;
        let (active, rejected) = replay_eglv2_installations(jsonl);
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].installation_id.as_deref(), Some("AAA"));
        assert!(rejected.contains(r"c:\program files\epic games\callofcthulhulb158"));
        assert!(rejected.contains(r"d:\epic games\rage2"));
        assert!(!rejected.contains(r"e:\epicgames\godofwarragnarok"));
    }

    #[test]
    fn test_beautify_folder_title() {
        assert_eq!(
            beautify_folder_title("GodofWarRagnarok"),
            "God of War Ragnarok"
        );
        assert_eq!(
            beautify_folder_title("TheRoguePrinceOfPersia"),
            "The Rogue Prince Of Persia"
        );
        assert_eq!(beautify_folder_title("Cyberpunk2077"), "Cyberpunk 2077");
    }
}
