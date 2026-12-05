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
struct EgStoreMancpn {
    app_name: Option<String>,
    catalog_namespace: Option<String>,
    catalog_item_id: Option<String>,
}

pub fn scan_epic_games() -> Vec<DiscoveredGame> {
    scan_epic_games_with_cache(&HashMap::new())
}

pub fn scan_epic_games_with_cache(known_sizes: &HashMap<String, i64>) -> Vec<DiscoveredGame> {
    let mut seen_ids = HashSet::new();
    let mut seen_paths = HashSet::new();
    let mut results = Vec::new();

    // 1. Official Epic Manifests (*.item) across ProgramData & LocalAppData
    let mut manifest_dirs = vec![PathBuf::from(
        r"C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests",
    )];
    if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        manifest_dirs.push(
            PathBuf::from(&local_app)
                .join("EpicGamesLauncher")
                .join("Data")
                .join("Manifests"),
        );
        manifest_dirs.push(
            PathBuf::from(&local_app)
                .join("Epic Games")
                .join("Launcher")
                .join("Data")
                .join("Manifests"),
        );
    }

    for manifest_dir in manifest_dirs {
        if !manifest_dir.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(&manifest_dir) else {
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
                let norm_path = game
                    .input
                    .install_path
                    .as_deref()
                    .unwrap_or("")
                    .to_lowercase();
                if let Some(ref ext_id) = game.input.external_id {
                    if seen_ids.insert(ext_id.clone()) {
                        if !norm_path.is_empty() {
                            seen_paths.insert(norm_path);
                        }
                        results.push(game);
                    }
                }
            }
        }
    }

    // 2. Fallback & user-mode Epic installs: scan Epic Games folders across all drives + %USERPROFILE%
    //    Every Epic Games install folder contains a hidden `.egstore` directory!
    let mut epic_roots: Vec<PathBuf> = Vec::new();
    if let Ok(user_profile) = std::env::var("USERPROFILE") {
        epic_roots.push(PathBuf::from(&user_profile).join("Epic Games"));
    }
    for drive in list_available_drives() {
        let root = PathBuf::from(&drive);
        epic_roots.push(root.join("Program Files").join("Epic Games"));
        epic_roots.push(root.join("Program Files (x86)").join("Epic Games"));
        epic_roots.push(root.join("Epic Games"));
        epic_roots.push(root.join("Games").join("Epic Games"));
        epic_roots.push(root.join("Oyunlar").join("Epic Games"));
    }

    for epic_root in epic_roots {
        if !epic_root.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(&epic_root) else {
            continue;
        };
        for entry in entries.flatten() {
            let game_dir = entry.path();
            if !game_dir.is_dir() {
                continue;
            }
            let norm_path = game_dir.to_string_lossy().to_lowercase();
            if seen_paths.contains(&norm_path) {
                continue;
            }
            let egstore = game_dir.join(".egstore");
            if !egstore.is_dir() {
                continue;
            }

            let folder_name = game_dir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Epic Oyunu");
            // Skip Unreal Engine editor installs (UE_5.x)
            if folder_name.starts_with("UE_") || folder_name.starts_with("UE4") {
                continue;
            }

            let mancpn = read_egstore_mancpn(&egstore);
            let ext_id = mancpn
                .as_ref()
                .and_then(|m| m.app_name.clone())
                .unwrap_or_else(|| folder_name.to_lowercase());

            if !seen_ids.insert(ext_id.clone()) {
                continue;
            }
            let cached_key = norm_path.trim_end_matches(['\\', '/']).to_string();
            seen_paths.insert(norm_path);

            let title = read_launcher_config_name(&game_dir)
                .unwrap_or_else(|| clean_folder_title(folder_name));
            let exe_path = find_primary_executable_deep(&game_dir)
                .map(|p| p.to_string_lossy().to_string());
            let disk_size = known_sizes
                .get(&cached_key)
                .copied()
                .unwrap_or_else(|| compute_dir_size_bytes(&game_dir) as i64);

            let launch_uri = match mancpn {
                Some(EgStoreMancpn {
                    catalog_namespace: Some(ns),
                    catalog_item_id: Some(cid),
                    app_name: Some(app),
                }) => Some(format!(
                    "com.epicgames.launcher://apps/{ns}%3A{cid}%3A{app}?action=launch&silent=true"
                )),
                _ => None,
            };

            results.push(DiscoveredGame {
                input: NewGameInput {
                    title,
                    source: "epic".into(),
                    external_id: Some(ext_id),
                    install_path: Some(game_dir.to_string_lossy().to_string()),
                    executable_path: exe_path,
                    launch_uri,
                    is_installed: true,
                    disk_size_bytes: if disk_size > 0 { Some(disk_size) } else { None },
                    playtime_seconds: 0,
                    last_played_at: None,
                },
                initial_metadata: None,
            });
        }
    }

    results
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
        Some(name.to_string())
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
        if cats
            .iter()
            .any(|c| c == "engines" || c == "plugins" || c == "editors")
        {
            return None;
        }
    }

    let title = m.display_name.unwrap_or_else(|| app_name.clone());
    let install_loc = m.install_location?;
    if !Path::new(&install_loc).exists() {
        return None;
    }

    let exe_path = m.launch_executable.and_then(|rel| {
        if rel.is_empty() {
            None
        } else {
            Some(
                Path::new(&install_loc)
                    .join(rel)
                    .to_string_lossy()
                    .to_string(),
            )
        }
    });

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
}
