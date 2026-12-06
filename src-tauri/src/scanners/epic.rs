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
                    .trim_end_matches(['\\', '/'])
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

    // 2. Official Epic `LauncherInstalled.dat` (tracks EVERY installed Epic game regardless of custom folder!)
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
                    known_sizes,
                    &mut seen_ids,
                    &mut seen_paths,
                ) {
                    results.push(game);
                }
            }
        }
    }

    // 3. Universal `.egstore` discovery across ALL drives (depth 2) + %USERPROFILE%\Epic Games / EpicGames!
    //    Catches custom install folders like `E:\EpicGames\GodofWarRagnarok`, `D:\Oyunlar\...`, etc. in < 15ms.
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
            if lower.starts_with('.') || lower.starts_with('$') || SKIP_DRIVE_ROOTS.contains(&lower.as_str()) {
                continue;
            }
            if p.join(".egstore").is_dir() {
                egstore_game_dirs.push(p);
                continue;
            }
            // Check 1 level inside every top-level folder (e.g., E:\EpicGames\GodofWarRagnarok)
            // and 2 levels inside Program Files / Games / Oyunlar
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
            known_sizes,
            &mut seen_ids,
            &mut seen_paths,
        ) {
            results.push(game);
        }
    }

    results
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
            if name.starts_with('.') || name.starts_with('$') {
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

fn discover_epic_dir(
    game_dir: &Path,
    hint_app_name: Option<String>,
    hint_ns: Option<String>,
    hint_cid: Option<String>,
    known_sizes: &HashMap<String, i64>,
    seen_ids: &mut HashSet<String>,
    seen_paths: &mut HashSet<String>,
) -> Option<DiscoveredGame> {
    let norm_path = game_dir
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_lowercase();
    if seen_paths.contains(&norm_path) {
        return None;
    }

    let folder_name = game_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Epic Oyunu");
    if folder_name.starts_with("UE_")
        || folder_name.starts_with("UE4")
        || folder_name.eq_ignore_ascii_case("Launcher")
        || folder_name.eq_ignore_ascii_case("DirectXRedist")
    {
        return None;
    }

    let egstore = game_dir.join(".egstore");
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

    if !seen_ids.insert(ext_id.clone()) {
        return None;
    }
    seen_paths.insert(norm_path.clone());

    let title = read_launcher_config_name(game_dir)
        .unwrap_or_else(|| beautify_folder_title(folder_name));
    let exe_path = find_primary_executable_deep(game_dir).map(|p| p.to_string_lossy().to_string());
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
            executable_path: exe_path,
            launch_uri,
            is_installed: true,
            disk_size_bytes: if disk_size > 0 { Some(disk_size) } else { None },
            playtime_seconds: 0,
            last_played_at: None,
        },
        initial_metadata: None,
    })
}

/// Splits PascalCase/CamelCase run-together game folder names into readable titles
/// (e.g. `GodofWarRagnarok` -> `God of War Ragnarok`, `TheRoguePrinceOfPersia` -> `The Rogue Prince Of Persia`).
pub fn beautify_folder_title(raw: &str) -> String {
    let base = clean_folder_title(raw);
    let spaced = if base.contains(' ') {
        base
    } else {
        // Insert space before uppercase letters preceded by lowercase (or before digits preceded by letters)
        let mut out = String::with_capacity(base.len() + 8);
        let chars: Vec<char> = base.chars().collect();
        for (i, &ch) in chars.iter().enumerate() {
            if i > 0 {
                let prev = chars[i - 1];
                let next_is_lower = chars.get(i + 1).map(|c| c.is_lowercase()).unwrap_or(false);
                if (ch.is_uppercase() && (prev.is_lowercase() || (prev.is_uppercase() && next_is_lower)))
                    || (ch.is_ascii_digit() && prev.is_alphabetic())
                {
                    out.push(' ');
                }
            }
            out.push(ch);
        }
        out
    };
    // Fix common glued prepositions like "Godof War" -> "God of War"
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
    if !Path::new(&install_loc).is_dir() {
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

    #[test]
    fn test_beautify_folder_title() {
        assert_eq!(beautify_folder_title("GodofWarRagnarok"), "God of War Ragnarok");
        assert_eq!(
            beautify_folder_title("TheRoguePrinceOfPersia"),
            "The Rogue Prince Of Persia"
        );
        assert_eq!(beautify_folder_title("Cyberpunk2077"), "Cyberpunk 2077");
    }
}
