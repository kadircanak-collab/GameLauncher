use crate::db::models::NewGameInput;
use crate::runtime::disk_size::compute_dir_size_bytes;
use crate::scanners::generic::{clean_folder_title, find_primary_executable_deep};
use crate::scanners::DiscoveredGame;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[cfg(target_os = "windows")]
use winreg::enums::HKEY_LOCAL_MACHINE;
#[cfg(target_os = "windows")]
use winreg::RegKey;

/// Dedicated scanner for Ubisoft Connect / Uplay installed games (including Ubisoft titles
/// purchased through Epic Games Store or Steam that install and launch via Ubisoft Connect).
pub fn scan_ubisoft_games() -> Vec<DiscoveredGame> {
    scan_ubisoft_games_with_cache(&HashMap::new())
}

pub fn scan_ubisoft_games_with_cache(known_sizes: &HashMap<String, i64>) -> Vec<DiscoveredGame> {
    let mut results = Vec::new();
    let mut seen_ids = HashSet::new();

    #[cfg(target_os = "windows")]
    {
        // Build lookup map of Uplay Uninstall display names & install locations: id -> (DisplayName, InstallLocation)
        let uninstall_info = read_uplay_uninstall_entries();

        // 1. Primary source: HKLM\SOFTWARE\(WOW6432Node\)Ubisoft\Launcher\Installs\<id>
        for reg_path in [
            r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs",
            r"SOFTWARE\Ubisoft\Launcher\Installs",
        ] {
            let Ok(root) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(reg_path) else {
                continue;
            };

            for subkey_name in root.enum_keys().flatten() {
                let uplay_id = subkey_name.trim().to_string();
                if uplay_id.is_empty() || !uplay_id.chars().all(|c| c.is_ascii_digit()) {
                    continue;
                }
                if !seen_ids.insert(uplay_id.clone()) {
                    continue;
                }

                let Ok(sub) = root.open_subkey(&subkey_name) else {
                    continue;
                };
                let raw_dir: String = match sub.get_value("InstallDir") {
                    Ok(p) => p,
                    Err(_) => continue,
                };
                let install_dir = normalize_windows_dir(&raw_dir);
                let install_path = PathBuf::from(&install_dir);
                if !install_path.is_dir() {
                    continue;
                }

                let title = uninstall_info
                    .get(&uplay_id)
                    .and_then(|(name, _)| name.clone())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| title_from_install_dir(&install_path));

                if let Some(game) = build_ubisoft_game(&uplay_id, title, &install_path, known_sizes)
                {
                    results.push(game);
                }
            }
        }

        // 2. Fallback: any `Uninstall\Uplay Install <id>` entry missing from `Installs`
        for (uplay_id, (name_opt, loc_opt)) in uninstall_info {
            if !seen_ids.insert(uplay_id.clone()) {
                continue;
            }
            let Some(raw_loc) = loc_opt else {
                continue;
            };
            let install_dir = normalize_windows_dir(&raw_loc);
            let install_path = PathBuf::from(&install_dir);
            if !install_path.is_dir() {
                continue;
            }
            let title = name_opt
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| title_from_install_dir(&install_path));

            if let Some(game) = build_ubisoft_game(&uplay_id, title, &install_path, known_sizes) {
                results.push(game);
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (known_sizes, &mut seen_ids);
    }

    results
}

#[cfg(target_os = "windows")]
fn read_uplay_uninstall_entries() -> HashMap<String, (Option<String>, Option<String>)> {
    let mut map = HashMap::new();
    for reg_path in [
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
    ] {
        let Ok(root) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(reg_path) else {
            continue;
        };
        for subkey_name in root.enum_keys().flatten() {
            let Some(id_raw) = subkey_name.strip_prefix("Uplay Install ") else {
                continue;
            };
            let id = id_raw.trim().to_string();
            if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let Ok(sub) = root.open_subkey(&subkey_name) else {
                continue;
            };
            let display_name = sub
                .get_value::<String, _>("DisplayName")
                .ok()
                .map(|s| clean_ubisoft_title(&s))
                .filter(|s| !s.is_empty());
            let install_loc = sub
                .get_value::<String, _>("InstallLocation")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());

            map.entry(id).or_insert((display_name, install_loc));
        }
    }
    map
}

fn build_ubisoft_game(
    uplay_id: &str,
    title: String,
    install_path: &Path,
    known_sizes: &HashMap<String, i64>,
) -> Option<DiscoveredGame> {
    // Skip Steam/Epic-installed Ubisoft games so their Steam/Epic launch URI is never hijacked
    let lower_path = install_path.to_string_lossy().to_lowercase();
    if lower_path.contains("\\steamapps\\common\\") || install_path.join(".egstore").is_dir() {
        return None;
    }

    let install_str = install_path.to_string_lossy().to_string();
    let cache_key = install_str.trim_end_matches(['\\', '/']).to_lowercase();
    let disk_size = known_sizes
        .get(&cache_key)
        .copied()
        .unwrap_or_else(|| compute_dir_size_bytes(install_path) as i64);
    let exe_path = find_primary_executable_deep(install_path)
        .map(|p| p.to_string_lossy().to_string());

    Some(DiscoveredGame {
        input: NewGameInput {
            title: clean_ubisoft_title(&title),
            source: "ubisoft".into(),
            external_id: Some(uplay_id.to_string()),
            install_path: Some(install_str),
            executable_path: exe_path,
            launch_uri: Some(format!("uplay://launch/{uplay_id}/0")),
            is_installed: true,
            disk_size_bytes: if disk_size > 0 { Some(disk_size) } else { None },
            playtime_seconds: 0,
            last_played_at: None,
        },
        initial_metadata: None,
    })
}

pub fn normalize_windows_dir(raw: &str) -> String {
    raw.trim()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_string()
}

fn title_from_install_dir(path: &Path) -> String {
    let raw = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Ubisoft Oyunu");
    clean_folder_title(raw)
}

pub fn clean_ubisoft_title(raw: &str) -> String {
    let cleaned = raw
        .trim()
        .replace('™', "")
        .replace('®', "")
        .replace("  ", " ")
        .trim()
        .to_string();
    if !cleaned.contains(' ') && cleaned.chars().filter(|c| c.is_uppercase()).count() >= 2 {
        crate::scanners::epic::beautify_folder_title(&cleaned)
    } else {
        cleaned
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_windows_dir_and_title() {
        assert_eq!(
            normalize_windows_dir(
                "C:/Program Files (x86)/Ubisoft/Ubisoft Game Launcher/games/Prince of Persia Warrior Within/"
            ),
            r"C:\Program Files (x86)\Ubisoft\Ubisoft Game Launcher\games\Prince of Persia Warrior Within"
        );
        assert_eq!(
            clean_ubisoft_title("Assassin's Creed® Valhalla™"),
            "Assassin's Creed Valhalla"
        );
    }
}
