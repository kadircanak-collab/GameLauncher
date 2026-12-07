use crate::db::models::NewGameInput;
use crate::runtime::disk_size::compute_dir_size_bytes;
use crate::scanners::generic::{clean_folder_title, find_primary_executable_deep, list_available_drives};
use crate::scanners::DiscoveredGame;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

#[cfg(target_os = "windows")]
use winreg::enums::HKEY_LOCAL_MACHINE;
#[cfg(target_os = "windows")]
use winreg::RegKey;

/// Dedicated scanner for EA App / Origin games.
/// Checks Windows Uninstall registry (`Electronic Arts`), EA registry roots, and
/// `__Installer\installerdata.xml` across all drives so custom EA install folders are always found.
pub fn scan_ea_games() -> Vec<DiscoveredGame> {
    scan_ea_games_with_cache(&HashMap::new())
}

pub fn scan_ea_games_with_cache(known_sizes: &HashMap<String, i64>) -> Vec<DiscoveredGame> {
    let mut results = Vec::new();
    let mut seen_paths = HashSet::new();
    let mut seen_ids = HashSet::new();

    let mut candidate_dirs: Vec<(PathBuf, Option<String>)> = Vec::new();

    // 1. Windows Registry (Uninstall + EA Games / Electronic Arts / Respawn / BioWare)
    #[cfg(target_os = "windows")]
    {
        for uninstall_root in [
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        ] {
            if let Ok(root) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(uninstall_root) {
                for key_name in root.enum_keys().flatten() {
                    let Ok(sub) = root.open_subkey(&key_name) else {
                        continue;
                    };
                    let publisher = sub.get_value::<String, _>("Publisher").unwrap_or_default();
                    let display_name = sub.get_value::<String, _>("DisplayName").unwrap_or_default();
                    let install_loc = sub
                        .get_value::<String, _>("InstallLocation")
                        .unwrap_or_default();
                    if install_loc.trim().is_empty() || is_ea_non_game(&display_name) {
                        continue;
                    }
                    let path = PathBuf::from(install_loc.trim().trim_matches('"'));
                    let is_ea_pub = publisher.to_lowercase().contains("electronic arts");
                    let has_ea_xml = path.join("__Installer").join("installerdata.xml").is_file();
                    if (is_ea_pub || has_ea_xml) && path.is_dir() {
                        let name_opt = if display_name.trim().is_empty() {
                            None
                        } else {
                            Some(display_name.trim().to_string())
                        };
                        candidate_dirs.push((path, name_opt));
                    }
                }
            }
        }

        for ea_reg in [
            r"SOFTWARE\EA Games",
            r"SOFTWARE\WOW6432Node\EA Games",
            r"SOFTWARE\Electronic Arts",
            r"SOFTWARE\WOW6432Node\Electronic Arts",
            r"SOFTWARE\Respawn",
            r"SOFTWARE\BioWare",
        ] {
            if let Ok(root) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(ea_reg) {
                for key_name in root.enum_keys().flatten() {
                    if is_ea_non_game(&key_name) {
                        continue;
                    }
                    let Ok(sub) = root.open_subkey(&key_name) else {
                        continue;
                    };
                    let raw_dir = sub
                        .get_value::<String, _>("Install Dir")
                        .or_else(|_| sub.get_value::<String, _>("InstallLocation"))
                        .or_else(|_| sub.get_value::<String, _>("InstallDir"));
                    if let Ok(dir) = raw_dir {
                        let path = PathBuf::from(dir.trim().trim_matches('"'));
                        if path.is_dir() {
                            candidate_dirs.push((path, Some(key_name)));
                        }
                    }
                }
            }
        }
    }

    // 2. Scan EA Games / Origin Games folders across ALL drives (catches custom E:\EA Games etc.)
    for drive in list_available_drives() {
        let root = PathBuf::from(&drive);
        for folder in [
            root.join("EA Games"),
            root.join("Origin Games"),
            root.join("Program Files").join("EA Games"),
            root.join("Program Files (x86)").join("Origin Games"),
            root.join("Games").join("EA Games"),
            root.join("Oyunlar").join("EA Games"),
        ] {
            if !folder.is_dir() {
                continue;
            }
            if let Ok(entries) = fs::read_dir(&folder) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        candidate_dirs.push((p, None));
                    }
                }
            }
        }
    }

    for (dir, reg_title) in candidate_dirs {
        let norm_path = dir
            .to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase();
        if norm_path.is_empty() || !seen_paths.insert(norm_path.clone()) {
            continue;
        }

        // Never hijack EA games owned/installed via Steam or Epic Games Store
        if norm_path.contains("\\steamapps\\common\\") || dir.join(".egstore").is_dir() {
            continue;
        }

        let xml_path = dir.join("__Installer").join("installerdata.xml");
        let xml_content = fs::read_to_string(&xml_path).ok();

        // If discovered via folder scan without registry confirmation, require installerdata.xml or a real game exe
        let exe_path = find_primary_executable_deep(&dir).map(|p| p.to_string_lossy().to_string());
        if xml_content.is_none() && reg_title.is_none() && exe_path.is_none() {
            continue;
        }

        let content_id = xml_content.as_deref().and_then(parse_ea_content_id);
        let xml_title = xml_content.as_deref().and_then(parse_ea_game_title);
        let folder_name = dir
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("EA Oyunu");

        let title = xml_title
            .or(reg_title)
            .unwrap_or_else(|| clean_folder_title(folder_name));
        let clean_title = clean_ea_title(&title);
        if clean_title.is_empty() || is_ea_non_game(&clean_title) {
            continue;
        }

        let ext_id = content_id
            .clone()
            .unwrap_or_else(|| clean_title.to_lowercase());
        if !seen_ids.insert(ext_id.clone()) {
            continue;
        }

        let launch_uri = content_id.map(|cid| format!("origin2://game/launch/?offerIds={cid}"));
        let disk_size = known_sizes
            .get(&norm_path)
            .copied()
            .unwrap_or_else(|| compute_dir_size_bytes(&dir) as i64);

        results.push(DiscoveredGame {
            input: NewGameInput {
                title: clean_title,
                source: "ea".into(),
                external_id: Some(ext_id),
                install_path: Some(dir.to_string_lossy().to_string()),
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

    results
}

pub fn parse_ea_content_id(xml: &str) -> Option<String> {
    let re = Regex::new(r"(?s)<contentID>\s*([^<\s]+)\s*</contentID>").ok()?;
    let id = re.captures(xml)?.get(1)?.as_str().trim();
    if id.is_empty() {
        None
    } else {
        Some(id.to_string())
    }
}

pub fn parse_ea_game_title(xml: &str) -> Option<String> {
    // Prefer en_US title, fallback to first gameTitle
    let en_re = Regex::new(r#"(?s)<gameTitle[^>]*locale\s*=\s*"en_US"[^>]*>\s*([^<]+?)\s*</gameTitle>"#).ok()?;
    if let Some(m) = en_re.captures(xml).and_then(|c| c.get(1)) {
        let t = m.as_str().trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    let any_re = Regex::new(r"(?s)<gameTitle[^>]*>\s*([^<]+?)\s*</gameTitle>").ok()?;
    let t = any_re.captures(xml)?.get(1)?.as_str().trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

fn is_ea_non_game(name: &str) -> bool {
    let lower = name.trim().to_lowercase();
    lower.is_empty()
        || lower == "ea app"
        || lower == "ea desktop"
        || lower == "origin"
        || lower.contains("ea anticheat")
        || lower.contains("ea background")
        || lower.contains("prerequisite")
        || lower.contains("redistributable")
}

fn clean_ea_title(raw: &str) -> String {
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
    fn test_parse_ea_installer_xml() {
        let xml = r#"
        <DiPManifest>
            <contentIDs>
                <contentID>Origin.OFR.50.0004628</contentID>
            </contentIDs>
            <gameTitles>
                <gameTitle locale="fr_FR">Star Wars Jedi: Fallen Order</gameTitle>
                <gameTitle locale="en_US">STAR WARS Jedi: Fallen Order™</gameTitle>
            </gameTitles>
        </DiPManifest>
        "#;
        assert_eq!(
            parse_ea_content_id(xml).as_deref(),
            Some("Origin.OFR.50.0004628")
        );
        assert_eq!(
            clean_ea_title(&parse_ea_game_title(xml).unwrap()),
            "STAR WARS Jedi: Fallen Order"
        );
    }
}
