use crate::db::models::NewGameInput;
use crate::runtime::disk_size::compute_dir_size_bytes;
use crate::scanners::generic::list_available_drives;
use crate::scanners::DiscoveredGame;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[cfg(target_os = "windows")]
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
#[cfg(target_os = "windows")]
use winreg::RegKey;

/// Dedicated automatic scanner for Battlestate Games Launcher (`BsgLauncher`) titles:
/// - *Escape from Tarkov* (`EscapeFromTarkov.exe` / `EscapeFromTarkov_BE.exe`)
/// - *Escape from Tarkov: Arena* (`EscapeFromTarkovArena.exe` / `EscapeFromTarkovArena_BE.exe`)
///
/// Discovers installations via:
/// 1. `%APPDATA%\Battlestate Games\BsgLauncher\settings` JSON (`gameRootDir`, `arenaRootDir`, etc.)
/// 2. Windows Uninstall & `SOFTWARE\Battlestate Games` registry hives (HKLM/WOW6432Node/HKCU)
/// 3. Standard `Battlestate Games` / `Escape from Tarkov` / `EFT` directories across all drives
///
/// Launches cleanly through `BsgLauncher.exe` (required by BSG backend auth + BattlEye) while
/// recording the real game executable (`EscapeFromTarkov.exe`) so playtime tracking monitors
/// actual in-game time instead of the launcher window.
pub fn scan_bsg_games() -> Vec<DiscoveredGame> {
    scan_bsg_games_with_cache(&HashMap::new())
}

pub fn scan_bsg_games_with_cache(known_sizes: &HashMap<String, i64>) -> Vec<DiscoveredGame> {
    let bsg_launcher_exe = find_bsg_launcher_exe();
    let mut candidate_dirs: Vec<PathBuf> = Vec::new();

    // 1. `%APPDATA%\Battlestate Games\BsgLauncher\settings` (and `settings.json`)
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let bsg_cfg_dir = PathBuf::from(appdata)
            .join("Battlestate Games")
            .join("BsgLauncher");
        for name in ["settings", "settings.json"] {
            let path = bsg_cfg_dir.join(name);
            if let Ok(text) = fs::read_to_string(&path) {
                for dir in extract_bsg_settings_paths(&text) {
                    if dir.is_dir() {
                        candidate_dirs.push(dir);
                    }
                }
            }
        }
    }

    // 2. Windows Registry (Uninstall keys + SOFTWARE\Battlestate Games)
    #[cfg(target_os = "windows")]
    {
        for (hive, subkey) in [
            (
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
            ),
            (
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            ),
            (
                HKEY_CURRENT_USER,
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            ),
        ] {
            if let Ok(root) = RegKey::predef(hive).open_subkey(subkey) {
                for key_name in root.enum_keys().flatten() {
                    let Ok(sub) = root.open_subkey(&key_name) else {
                        continue;
                    };
                    let display_name = sub.get_value::<String, _>("DisplayName").unwrap_or_default();
                    let publisher = sub.get_value::<String, _>("Publisher").unwrap_or_default();
                    let key_lower = key_name.to_lowercase();
                    let name_lower = display_name.to_lowercase();
                    let pub_lower = publisher.to_lowercase();

                    let is_bsg = key_lower.contains("escapefromtarkov")
                        || key_lower.contains("tarkov")
                        || name_lower.contains("escape from tarkov")
                        || pub_lower.contains("battlestate games");
                    if !is_bsg {
                        continue;
                    }

                    if let Ok(loc) = sub.get_value::<String, _>("InstallLocation") {
                        let p = PathBuf::from(loc.trim().trim_matches('"'));
                        if p.is_dir() {
                            candidate_dirs.push(p);
                        }
                    }
                    if let Ok(icon) = sub.get_value::<String, _>("DisplayIcon") {
                        let clean = icon
                            .split(',')
                            .next()
                            .unwrap_or("")
                            .trim()
                            .trim_matches('"');
                        if let Some(parent) = Path::new(clean).parent() {
                            if parent.is_dir() {
                                candidate_dirs.push(parent.to_path_buf());
                            }
                        }
                    }
                }
            }
        }

        for (hive, subkey) in [
            (HKEY_CURRENT_USER, r"SOFTWARE\Battlestate Games"),
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\Battlestate Games"),
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Battlestate Games"),
        ] {
            if let Ok(root) = RegKey::predef(hive).open_subkey(subkey) {
                for key_name in root.enum_keys().flatten() {
                    let Ok(sub) = root.open_subkey(&key_name) else {
                        continue;
                    };
                    for val_name in ["InstallLocation", "InstallDir", "Install Dir", "gameRootDir"] {
                        if let Ok(raw) = sub.get_value::<String, _>(val_name) {
                            let p = PathBuf::from(raw.trim().trim_matches('"'));
                            if p.is_dir() {
                                candidate_dirs.push(p);
                            }
                        }
                    }
                }
            }
        }
    }

    // 3. Scan standard Battlestate Games & EFT folders across ALL drives
    for drive in list_available_drives() {
        let root = PathBuf::from(&drive);
        for bsg_container in [
            root.join("Battlestate Games"),
            root.join("Games").join("Battlestate Games"),
            root.join("Oyunlar").join("Battlestate Games"),
            root.join("Program Files").join("Battlestate Games"),
            root.join("Program Files (x86)").join("Battlestate Games"),
        ] {
            if !bsg_container.is_dir() {
                continue;
            }
            if let Ok(entries) = fs::read_dir(&bsg_container) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        candidate_dirs.push(p);
                    }
                }
            }
        }

        for direct in [
            root.join("Escape from Tarkov"),
            root.join("EFT"),
            root.join("EFT (live)"),
            root.join("Escape from Tarkov Arena"),
            root.join("EFT Arena"),
            root.join("Games").join("Escape from Tarkov"),
            root.join("Games").join("EFT"),
            root.join("Games").join("Escape from Tarkov Arena"),
            root.join("Oyunlar").join("Escape from Tarkov"),
            root.join("Oyunlar").join("EFT"),
        ] {
            if direct.is_dir() {
                candidate_dirs.push(direct);
            }
        }
    }

    // If `BsgLauncher.exe` is in `<Parent>\BsgLauncher\BsgLauncher.exe`, also inspect siblings in `<Parent>`
    if let Some(ref launcher) = bsg_launcher_exe {
        if let Some(parent) = Path::new(launcher).parent().and_then(|p| p.parent()) {
            if let Ok(entries) = fs::read_dir(parent) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        candidate_dirs.push(p);
                    }
                }
            }
        }
    }

    let mut results = Vec::new();
    let mut seen_ids = HashSet::new();
    let mut seen_paths = HashSet::new();

    for dir in candidate_dirs {
        // Also inspect immediate `live` / `EFT` / `EFT (live)` subfolder if user pointed root at parent
        let mut to_check = vec![dir.clone()];
        for sub in ["live", "EFT", "EFT (live)", "Escape from Tarkov", "Arena"] {
            let child = dir.join(sub);
            if child.is_dir() {
                to_check.push(child);
            }
        }

        for check_dir in to_check {
            let norm_path = check_dir
                .to_string_lossy()
                .replace('/', "\\")
                .trim_end_matches('\\')
                .to_lowercase();
            if norm_path.is_empty() || !seen_paths.insert(norm_path.clone()) {
                continue;
            }

            let Some((ext_id, title, exe_path)) = detect_bsg_game_in_dir(&check_dir) else {
                continue;
            };
            if !seen_ids.insert(ext_id.to_string()) {
                continue;
            }

            let launch_uri = bsg_launcher_exe.as_ref().map(|launcher| {
                format!(
                    "bsg-launch://{ext_id}?exe={}",
                    urlencoding::encode(launcher)
                )
            });

            let disk_size = known_sizes
                .get(&norm_path)
                .copied()
                .unwrap_or_else(|| compute_dir_size_bytes(&check_dir) as i64);

            results.push(DiscoveredGame {
                input: NewGameInput {
                    title: title.to_string(),
                    source: "bsg".into(),
                    external_id: Some(ext_id.to_string()),
                    install_path: Some(check_dir.to_string_lossy().to_string()),
                    executable_path: Some(exe_path.to_string_lossy().to_string()),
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

/// Inspects a single directory for verified Battlestate Games executables.
/// Requires the real game binary (`EscapeFromTarkov.exe` or `EscapeFromTarkovArena.exe`) to exist
/// on disk so uninstalled/orphaned registry entries are never reported.
pub fn detect_bsg_game_in_dir(dir: &Path) -> Option<(&'static str, &'static str, PathBuf)> {
    let arena_exe = dir.join("EscapeFromTarkovArena.exe");
    let arena_be = dir.join("EscapeFromTarkovArena_BE.exe");
    if arena_exe.is_file() {
        return Some(("arena", "Escape from Tarkov: Arena", arena_exe));
    }
    if arena_be.is_file() {
        return Some(("arena", "Escape from Tarkov: Arena", arena_be));
    }

    let eft_exe = dir.join("EscapeFromTarkov.exe");
    let eft_be = dir.join("EscapeFromTarkov_BE.exe");
    if eft_exe.is_file() {
        return Some(("eft", "Escape from Tarkov", eft_exe));
    }
    if eft_be.is_file() {
        return Some(("eft", "Escape from Tarkov", eft_be));
    }

    None
}

/// Finds `BsgLauncher.exe` via Windows Registry or standard drive paths.
pub fn find_bsg_launcher_exe() -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        for (hive, subkey) in [
            (
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
            ),
            (
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            ),
            (
                HKEY_CURRENT_USER,
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            ),
        ] {
            if let Ok(root) = RegKey::predef(hive).open_subkey(subkey) {
                for key_name in root.enum_keys().flatten() {
                    let Ok(sub) = root.open_subkey(&key_name) else {
                        continue;
                    };
                    let display_name = sub.get_value::<String, _>("DisplayName").unwrap_or_default();
                    let kl = key_name.to_lowercase();
                    let dl = display_name.to_lowercase();
                    let is_launcher = kl.contains("bsglauncher")
                        || kl.contains("b0fda062-7581-4d67-b085-c4e7c358037f")
                        || dl.contains("bsglauncher")
                        || dl.contains("battlestate games launcher");
                    if !is_launcher {
                        continue;
                    }

                    if let Ok(loc) = sub.get_value::<String, _>("InstallLocation") {
                        let candidate = PathBuf::from(loc.trim().trim_matches('"')).join("BsgLauncher.exe");
                        if candidate.is_file() {
                            return Some(candidate.to_string_lossy().to_string());
                        }
                    }
                    if let Ok(icon) = sub.get_value::<String, _>("DisplayIcon") {
                        let clean = icon
                            .split(',')
                            .next()
                            .unwrap_or("")
                            .trim()
                            .trim_matches('"');
                        let p = Path::new(clean);
                        if p.is_file()
                            && p.file_name()
                                .and_then(|s| s.to_str())
                                .is_some_and(|n| n.eq_ignore_ascii_case("BsgLauncher.exe"))
                        {
                            return Some(p.to_string_lossy().to_string());
                        }
                    }
                }
            }
        }
    }

    for drive in list_available_drives() {
        let root = PathBuf::from(&drive);
        for candidate in [
            root.join("Battlestate Games")
                .join("BsgLauncher")
                .join("BsgLauncher.exe"),
            root.join("Games")
                .join("Battlestate Games")
                .join("BsgLauncher")
                .join("BsgLauncher.exe"),
            root.join("Oyunlar")
                .join("Battlestate Games")
                .join("BsgLauncher")
                .join("BsgLauncher.exe"),
            root.join("Program Files")
                .join("Battlestate Games")
                .join("BsgLauncher")
                .join("BsgLauncher.exe"),
            root.join("Program Files (x86)")
                .join("Battlestate Games")
                .join("BsgLauncher")
                .join("BsgLauncher.exe"),
        ] {
            if candidate.is_file() {
                return Some(candidate.to_string_lossy().to_string());
            }
        }
    }

    None
}

/// Parses `%APPDATA%\Battlestate Games\BsgLauncher\settings` JSON (supporting both flat root
/// objects and nested `settings` / `games` maps across all BSG Launcher versions) and returns
/// all configured game directory paths.
pub fn extract_bsg_settings_paths(json_text: &str) -> Vec<PathBuf> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json_text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    collect_bsg_paths_recursive(&val, &mut out);
    out
}

fn collect_bsg_paths_recursive(val: &serde_json::Value, out: &mut Vec<PathBuf>) {
    match val {
        serde_json::Value::Object(map) => {
            for (k, v) in map {
                let kl = k.to_lowercase();
                if let Some(s) = v.as_str() {
                    let trimmed = s.trim();
                    let is_path_key = kl.contains("rootdir")
                        || kl.contains("gamedir")
                        || kl.contains("installdir")
                        || kl.contains("installpath")
                        || kl == "gamepath"
                        || kl == "arenapath"
                        || kl == "path";
                    if is_path_key && trimmed.len() >= 3 && trimmed.as_bytes()[1] == b':' {
                        out.push(PathBuf::from(trimmed.replace('/', "\\")));
                    }
                } else {
                    collect_bsg_paths_recursive(v, out);
                }
            }
        }
        serde_json::Value::Array(arr) => {
            for item in arr {
                collect_bsg_paths_recursive(item, out);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_bsg_settings_paths_flat_and_nested() {
        let sample = r#"{
            "gameRootDir": "D:\\Games\\Battlestate Games\\EFT",
            "settings": {
                "arenaRootDir": "E:/Battlestate Games/Escape from Tarkov Arena",
                "language": "en"
            },
            "games": {
                "eft": { "gameDir": "C:\\Battlestate Games\\Escape from Tarkov" }
            }
        }"#;
        let paths = extract_bsg_settings_paths(sample);
        assert_eq!(paths.len(), 3);
        assert!(paths
            .iter()
            .any(|p| p.to_string_lossy().contains("Escape from Tarkov Arena")));
        assert!(paths.iter().any(|p| p.to_string_lossy().ends_with("EFT")));
    }

    #[test]
    fn test_detect_eft_and_arena_in_temp_dir() {
        let base = std::env::temp_dir().join(format!("gl_bsg_test_{}", uuid::Uuid::new_v4()));
        let eft_dir = base.join("EFT");
        let arena_dir = base.join("Arena");
        let empty_dir = base.join("Empty");
        fs::create_dir_all(&eft_dir).unwrap();
        fs::create_dir_all(&arena_dir).unwrap();
        fs::create_dir_all(&empty_dir).unwrap();

        fs::write(eft_dir.join("EscapeFromTarkov.exe"), b"MZ").unwrap();
        fs::write(arena_dir.join("EscapeFromTarkovArena.exe"), b"MZ").unwrap();

        let (id1, title1, exe1) = detect_bsg_game_in_dir(&eft_dir).unwrap();
        assert_eq!(id1, "eft");
        assert_eq!(title1, "Escape from Tarkov");
        assert!(exe1.ends_with("EscapeFromTarkov.exe"));

        let (id2, title2, exe2) = detect_bsg_game_in_dir(&arena_dir).unwrap();
        assert_eq!(id2, "arena");
        assert_eq!(title2, "Escape from Tarkov: Arena");
        assert!(exe2.ends_with("EscapeFromTarkovArena.exe"));

        assert!(detect_bsg_game_in_dir(&empty_dir).is_none());

        let _ = fs::remove_dir_all(&base);
    }
}
