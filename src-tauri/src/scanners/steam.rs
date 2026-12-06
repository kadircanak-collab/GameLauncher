use crate::db::models::{GameMetadata, NewGameInput};
use crate::scanners::DiscoveredGame;
use chrono::{DateTime, Utc};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[cfg(target_os = "windows")]
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
#[cfg(target_os = "windows")]
use winreg::RegKey;

/// Non-game Steam tools/runtimes that should never pollute the game library
const IGNORED_STEAM_APPIDS: &[&str] = &[
    "228980",  // Steamworks Common Redistributables
    "1070560", // Steam Linux Runtime
    "1391110", // Steam Linux Runtime - Soldier
    "1628350", // Steam Linux Runtime - Sniper
    "1493710", // Proton Experimental
    "250820",  // SteamVR
];

pub fn scan_steam_games() -> Vec<DiscoveredGame> {
    let Some(steam_root) = detect_steam_root() else {
        return Vec::new();
    };

    let local_playtimes = read_local_steam_playtimes(&steam_root);
    let library_dirs = parse_library_folders(&steam_root);
    let mut seen_appids = HashSet::new();
    let mut results = Vec::new();

    for lib_dir in library_dirs {
        let steamapps = lib_dir.join("steamapps");
        if !steamapps.exists() {
            continue;
        }
        let Ok(entries) = fs::read_dir(&steamapps) else {
            continue;
        };

        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if !name.starts_with("appmanifest_") || !name.ends_with(".acf") {
                continue;
            }
            if let Ok(content) = fs::read_to_string(&path) {
                if let Some(mut game) = parse_acf_manifest(&content, &steamapps) {
                    // Verify the actual game install folder exists on disk (skip stale leftover .acf files)
                    let folder_ok = game
                        .input
                        .install_path
                        .as_deref()
                        .map(|p| Path::new(p).is_dir())
                        .unwrap_or(false);
                    if !folder_ok {
                        continue;
                    }

                    if let Some(ref ext_id) = game.input.external_id {
                        if let Some((secs, last_played)) = local_playtimes.get(ext_id) {
                            game.input.playtime_seconds = *secs;
                            if *secs > 0 {
                                if last_played.is_some() {
                                    game.input.last_played_at = last_played.clone();
                                }
                            } else {
                                game.input.last_played_at = None;
                            }
                        } else if game.input.playtime_seconds == 0 {
                            // Do not mark as "played" from .acf LastPlayed if Steam shows 0 playtime
                            game.input.last_played_at = None;
                        }

                        if seen_appids.insert(ext_id.clone()) {
                            results.push(game);
                        }
                    }
                }
            }
        }
    }

    results
}

/// Reads official Steam playtime (seconds) and last-played ISO timestamp for EVERY Steam game
/// directly from Steam's local `userdata\*\config\localconfig.vdf` (instant & offline).
pub fn read_all_local_steam_playtimes() -> HashMap<String, (i64, Option<String>)> {
    let Some(steam_root) = detect_steam_root() else {
        return HashMap::new();
    };
    read_local_steam_playtimes(&steam_root)
}

fn read_local_steam_playtimes(steam_root: &Path) -> HashMap<String, (i64, Option<String>)> {
    let mut map: HashMap<String, (i64, Option<String>)> = HashMap::new();
    let userdata = steam_root.join("userdata");
    let Ok(users) = fs::read_dir(&userdata) else {
        return map;
    };

    for entry in users.flatten() {
        let cfg = entry.path().join("config").join("localconfig.vdf");
        if !cfg.is_file() {
            continue;
        }
        let Ok(content) = fs::read_to_string(&cfg) else {
            continue;
        };
        for (appid, (secs, last)) in parse_localconfig_playtimes(&content) {
            map.entry(appid)
                .and_modify(|existing| {
                    if secs > existing.0 {
                        existing.0 = secs;
                    }
                    if let Some(ref l) = last {
                        if existing.1.as_deref().map(|e| l.as_str() > e).unwrap_or(true) {
                            existing.1 = Some(l.clone());
                        }
                    }
                })
                .or_insert((secs, last));
        }
    }

    map
}

/// Parses Steam `localconfig.vdf` `"apps"` blocks to extract official `"Playtime"` (minutes)
/// and `"LastPlayed"` (Unix timestamp) for every AppID without external dependencies.
pub fn parse_localconfig_playtimes(content: &str) -> HashMap<String, (i64, Option<String>)> {
    let mut out = HashMap::new();
    let appid_re = Regex::new(r#"^\s*"(\d{2,10})"\s*$"#).unwrap();
    let kv_re = Regex::new(r#"(?i)^\s*"(Playtime|LastPlayed)"\s+"(\d+)""#).unwrap();

    let mut lines = content.lines().peekable();
    while let Some(line) = lines.next() {
        let Some(cap) = appid_re.captures(line) else {
            continue;
        };
        let appid = cap[1].to_string();

        // Check that the next non-empty line opens a block `{`
        let mut opened = false;
        while let Some(peek) = lines.peek() {
            let trimmed = peek.trim();
            if trimmed.is_empty() {
                lines.next();
                continue;
            }
            if trimmed == "{" {
                lines.next();
                opened = true;
            }
            break;
        }
        if !opened {
            continue;
        }

        let mut depth: i32 = 1;
        let mut playtime_mins: Option<i64> = None;
        let mut last_played_ts: Option<i64> = None;

        while let Some(inner) = lines.next() {
            let trimmed = inner.trim();
            if trimmed == "{" {
                depth += 1;
                continue;
            }
            if trimmed == "}" {
                depth -= 1;
                if depth <= 0 {
                    break;
                }
                continue;
            }
            if depth == 1 {
                if let Some(kv) = kv_re.captures(inner) {
                    let key = kv[1].to_lowercase();
                    if let Ok(val) = kv[2].parse::<i64>() {
                        if key == "playtime" {
                            playtime_mins = Some(val.max(0));
                        } else if key == "lastplayed" && val > 0 {
                            last_played_ts = Some(val);
                        }
                    }
                }
            }
        }

        if let Some(mins) = playtime_mins {
            let secs = mins * 60;
            let last_iso = if secs > 0 {
                last_played_ts
                    .and_then(|ts| DateTime::<Utc>::from_timestamp(ts, 0))
                    .map(|dt| dt.to_rfc3339())
            } else {
                None
            };
            out.insert(appid, (secs, last_iso));
        }
    }

    out
}

fn detect_steam_root() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        if let Ok(hkcu) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Valve\Steam") {
            if let Ok(path) = hkcu.get_value::<String, _>("SteamPath") {
                let pb = PathBuf::from(path.replace('/', "\\"));
                if pb.exists() {
                    return Some(pb);
                }
            }
        }
        if let Ok(hklm) =
            RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\WOW6432Node\Valve\Steam")
        {
            if let Ok(path) = hklm.get_value::<String, _>("InstallPath") {
                let pb = PathBuf::from(path);
                if pb.exists() {
                    return Some(pb);
                }
            }
        }
    }

    for fallback in [
        r"C:\Program Files (x86)\Steam",
        r"C:\Program Files\Steam",
        r"D:\Steam",
        r"E:\Steam",
    ] {
        let pb = PathBuf::from(fallback);
        if pb.join("steamapps").exists() {
            return Some(pb);
        }
    }
    None
}

pub fn parse_library_folders(steam_root: &Path) -> Vec<PathBuf> {
    let mut libs = vec![steam_root.to_path_buf()];
    let vdf_path = steam_root.join("steamapps").join("libraryfolders.vdf");
    let Ok(content) = fs::read_to_string(&vdf_path) else {
        return libs;
    };

    for path in extract_vdf_library_paths(&content) {
        let pb = PathBuf::from(path);
        if pb.exists() && !libs.iter().any(|l| l.eq_ignore_ascii_case(&pb)) {
            libs.push(pb);
        }
    }
    libs
}

pub fn extract_vdf_library_paths(content: &str) -> Vec<String> {
    let re = Regex::new(r#""path"\s+"([^"]+)""#).unwrap();
    let mut out = Vec::new();
    for cap in re.captures_iter(content) {
        if let Some(m) = cap.get(1) {
            out.push(m.as_str().replace("\\\\", "\\"));
        }
    }
    out
}

pub fn parse_acf_manifest(content: &str, steamapps_dir: &Path) -> Option<DiscoveredGame> {
    let appid = extract_vdf_field(content, "appid")?;
    let raw_name = extract_vdf_field(content, "name")?;
    let installdir = extract_vdf_field(content, "installdir")?;

    // Steam StateFlags bit 4 (0x04) = StateFullyInstalled. Skip queued/uninstalled/incomplete manifests!
    if let Some(flags) = extract_vdf_field(content, "StateFlags").and_then(|s| s.parse::<u32>().ok())
    {
        if (flags & 4) == 0 {
            return None;
        }
    }

    if IGNORED_STEAM_APPIDS.contains(&appid.as_str()) {
        return None;
    }

    let cleaned_name = clean_steam_title(&raw_name);
    let name = if cleaned_name.is_empty() || is_steam_placeholder_title(&cleaned_name) {
        crate::scanners::epic::beautify_folder_title(&installdir)
    } else {
        cleaned_name
    };

    let name_lower = name.to_lowercase();
    if name_lower.contains("steamworks common redistributables")
        || name_lower.starts_with("proton ")
        || name_lower.starts_with("steam linux runtime")
        || name_lower.contains("dedicated server")
    {
        return None;
    }

    let size_bytes = extract_vdf_field(content, "SizeOnDisk")
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|&v| v > 0);

    let last_played_at = extract_vdf_field(content, "LastPlayed")
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|&ts| ts > 0)
        .and_then(|ts| DateTime::<Utc>::from_timestamp(ts, 0))
        .map(|dt| dt.to_rfc3339());

    let install_path = steamapps_dir.join("common").join(&installdir);
    let install_path_str = install_path.to_string_lossy().to_string();

    let metadata = GameMetadata {
        cover_url: Some(format!(
            "https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/library_600x900_2x.jpg"
        )),
        hero_url: Some(format!(
            "https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/library_hero.jpg"
        )),
        logo_url: Some(format!(
            "https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/logo.png"
        )),
        ..Default::default()
    };

    Some(DiscoveredGame {
        input: NewGameInput {
            title: name,
            source: "steam".into(),
            external_id: Some(appid.clone()),
            install_path: Some(install_path_str),
            executable_path: None,
            launch_uri: Some(format!("steam://rungameid/{appid}")),
            is_installed: true,
            disk_size_bytes: size_bytes,
            playtime_seconds: 0,
            last_played_at,
        },
        initial_metadata: Some(metadata),
    })
}

pub fn is_steam_placeholder_title(title: &str) -> bool {
    let lower = title.trim().to_lowercase();
    if let Some(rest) = lower.strip_prefix("appid_") {
        return !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit());
    }
    false
}

pub fn clean_steam_title(raw: &str) -> String {
    raw.trim()
        .replace('™', "")
        .replace('®', "")
        .replace("  ", " ")
        .trim()
        .to_string()
}

fn extract_vdf_field(content: &str, key: &str) -> Option<String> {
    let pattern = format!(r#"(?i)"{}"\s+"([^"]*)""#, regex::escape(key));
    let re = Regex::new(&pattern).ok()?;
    re.captures(content)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().replace("\\\\", "\\"))
}

trait PathEqIgnoreCase {
    fn eq_ignore_ascii_case(&self, other: &Path) -> bool;
}

impl PathEqIgnoreCase for PathBuf {
    fn eq_ignore_ascii_case(&self, other: &Path) -> bool {
        self.to_string_lossy()
            .eq_ignore_ascii_case(&other.to_string_lossy())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_vdf_library_paths() {
        let sample = r#"
        "libraryfolders"
        {
            "0" { "path" "C:\\Program Files (x86)\\Steam" }
            "1" { "path" "D:\\SteamLibrary" }
        }
        "#;
        let paths = extract_vdf_library_paths(sample);
        assert_eq!(
            paths,
            vec![r"C:\Program Files (x86)\Steam", r"D:\SteamLibrary"]
        );
    }

    #[test]
    fn test_parse_acf_manifest() {
        let sample = r#"
        "AppState"
        {
            "appid"     "1091500"
            "name"      "Cyberpunk 2077"
            "installdir" "Cyberpunk 2077"
            "SizeOnDisk" "72345678901"
            "LastPlayed" "1730000000"
        }
        "#;
        let g = parse_acf_manifest(sample, Path::new(r"D:\SteamLibrary\steamapps")).unwrap();
        assert_eq!(g.input.title, "Cyberpunk 2077");
        assert_eq!(g.input.external_id.as_deref(), Some("1091500"));
        assert_eq!(g.input.disk_size_bytes, Some(72345678901));
        assert!(g.initial_metadata.unwrap().cover_url.unwrap().contains("1091500"));
    }

    #[test]
    fn test_replaces_appid_placeholder_title() {
        let sample = r#"
        "AppState"
        {
            "appid" "221380"
            "name" "appid_221380"
            "installdir" "Age2HD"
            "StateFlags" "4"
        }
        "#;
        let g = parse_acf_manifest(sample, Path::new(r"E:\SteamLibrary\steamapps")).unwrap();
        assert_eq!(g.input.title, "Age 2 HD");
        assert!(is_steam_placeholder_title("appid_221380"));
        assert!(!is_steam_placeholder_title("Age of Empires II"));
    }

    #[test]
    fn test_skips_steamworks_redist() {
        let sample = r#"
        "AppState"
        {
            "appid" "228980"
            "name" "Steamworks Common Redistributables"
            "installdir" "Steamworks Shared"
        }
        "#;
        assert!(parse_acf_manifest(sample, Path::new(r"C:\Steam\steamapps")).is_none());
    }

    #[test]
    fn test_parse_localconfig_playtimes() {
        let sample = r#"
        "UserLocalConfigStore"
        {
            "Software"
            {
                "Valve"
                {
                    "Steam"
                    {
                        "apps"
                        {
                            "730"
                            {
                                "LastPlayed" "1730000000"
                                "Playtime" "125"
                            }
                            "570"
                            {
                                "LastPlayed" "1730000000"
                                "Playtime" "0"
                            }
                        }
                    }
                }
            }
        }
        "#;
        let map = parse_localconfig_playtimes(sample);
        let (cs_secs, cs_last) = map.get("730").unwrap();
        assert_eq!(*cs_secs, 125 * 60);
        assert!(cs_last.is_some());
        let (dota_secs, dota_last) = map.get("570").unwrap();
        assert_eq!(*dota_secs, 0);
        assert!(dota_last.is_none());
    }
}
