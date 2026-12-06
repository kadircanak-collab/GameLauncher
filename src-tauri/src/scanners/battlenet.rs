use crate::db::models::NewGameInput;
use crate::runtime::disk_size::compute_dir_size_bytes;
use crate::scanners::generic::find_primary_executable_deep;
use crate::scanners::DiscoveredGame;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[cfg(target_os = "windows")]
use winreg::enums::HKEY_LOCAL_MACHINE;
#[cfg(target_os = "windows")]
use winreg::RegKey;

/// Dedicated scanner for Blizzard Battle.net games (Overwatch 2, Diablo IV, World of Warcraft,
/// Call of Duty, The Outer Worlds 2, StarCraft II, Hearthstone, etc.).
/// Reads official Windows Uninstall entries registered by Battle.net Agent (`Blizzard Uninstaller.exe --uid=<uid>`).
pub fn scan_battlenet_games() -> Vec<DiscoveredGame> {
    scan_battlenet_games_with_cache(&HashMap::new())
}

pub fn scan_battlenet_games_with_cache(known_sizes: &HashMap<String, i64>) -> Vec<DiscoveredGame> {
    let mut results = Vec::new();
    let mut seen_ids = HashSet::new();
    let mut seen_paths = HashSet::new();

    #[cfg(target_os = "windows")]
    {
        let bnet_launcher_exe = detect_battlenet_launcher_exe();

        for reg_path in [
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        ] {
            let Ok(root) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(reg_path) else {
                continue;
            };

            for subkey_name in root.enum_keys().flatten() {
                if subkey_name.eq_ignore_ascii_case("Battle.net") {
                    continue;
                }
                let Ok(sub) = root.open_subkey(&subkey_name) else {
                    continue;
                };
                let publisher = sub.get_value::<String, _>("Publisher").unwrap_or_default();
                let uninstall_str = sub
                    .get_value::<String, _>("UninstallString")
                    .unwrap_or_default();
                let display_name = sub
                    .get_value::<String, _>("DisplayName")
                    .unwrap_or_else(|_| subkey_name.clone());

                let is_blizzard = publisher.to_lowercase().contains("blizzard")
                    || uninstall_str.to_lowercase().contains("blizzard uninstaller")
                    || uninstall_str.to_lowercase().contains("battle.net\\agent");

                if !is_blizzard || is_battlenet_non_game(&display_name) {
                    continue;
                }

                let Ok(raw_loc) = sub.get_value::<String, _>("InstallLocation") else {
                    continue;
                };
                let install_loc = raw_loc.trim().trim_matches('"').trim_end_matches(['\\', '/']).to_string();
                let install_path = PathBuf::from(&install_loc);
                if install_loc.is_empty() || !install_path.is_dir() {
                    continue;
                }

                let norm_path = install_loc.to_lowercase();
                if !seen_paths.insert(norm_path.clone()) {
                    continue;
                }

                let uid = extract_blizzard_uid(&uninstall_str)
                    .unwrap_or_else(|| subkey_name.to_lowercase());
                if !seen_ids.insert(uid.clone()) {
                    continue;
                }

                let exe_path = find_primary_executable_deep(&install_path)
                    .map(|p| p.to_string_lossy().to_string());
                let disk_size = known_sizes
                    .get(&norm_path)
                    .copied()
                    .unwrap_or_else(|| compute_dir_size_bytes(&install_path) as i64);

                // Custom launch URI handled cleanly by `launcher.rs` via Battle.net.exe --exec="launch <uid>"
                let launch_uri = match &bnet_launcher_exe {
                    Some(bnet_exe) => Some(format!(
                        "battlenet-launch://{uid}?exe={}",
                        urlencoding::encode(bnet_exe)
                    )),
                    None => Some(format!("battlenet://{uid}")),
                };

                results.push(DiscoveredGame {
                    input: NewGameInput {
                        title: clean_blizzard_title(&display_name),
                        source: "battlenet".into(),
                        external_id: Some(uid),
                        install_path: Some(install_loc),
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
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (known_sizes, &mut seen_ids, &mut seen_paths);
    }

    results
}

#[cfg(target_os = "windows")]
fn detect_battlenet_launcher_exe() -> Option<String> {
    for reg_path in [
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Battle.net",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Battle.net",
    ] {
        if let Ok(key) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(reg_path) {
            if let Ok(loc) = key.get_value::<String, _>("InstallLocation") {
                let candidate = Path::new(loc.trim().trim_matches('"')).join("Battle.net.exe");
                if candidate.exists() {
                    return Some(candidate.to_string_lossy().to_string());
                }
            }
        }
    }

    for fallback in [
        r"C:\Program Files (x86)\Battle.net\Battle.net.exe",
        r"C:\Program Files\Battle.net\Battle.net.exe",
    ] {
        if Path::new(fallback).exists() {
            return Some(fallback.to_string());
        }
    }
    None
}

pub fn extract_blizzard_uid(uninstall_str: &str) -> Option<String> {
    let re = Regex::new(r#"(?i)--uid=([a-z0-9_.-]+)"#).ok()?;
    re.captures(uninstall_str)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string())
        .filter(|s| !s.is_empty())
}

fn is_battlenet_non_game(name: &str) -> bool {
    let lower = name.trim().to_lowercase();
    lower.is_empty() || lower == "battle.net" || lower.contains("battle.net launcher")
}

fn clean_blizzard_title(raw: &str) -> String {
    raw.trim()
        .replace('™', "")
        .replace('®', "")
        .replace("  ", " ")
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_blizzard_uid() {
        let sample = r#""C:\ProgramData\Battle.net\Agent\Blizzard Uninstaller.exe" --lang=enUS --uid=ark --displayname="The Outer Worlds 2""#;
        assert_eq!(extract_blizzard_uid(sample).as_deref(), Some("ark"));
    }
}
