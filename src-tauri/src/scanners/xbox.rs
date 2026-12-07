use crate::db::models::NewGameInput;
use crate::runtime::disk_size::compute_dir_size_bytes;
use crate::scanners::generic::list_available_drives;
use crate::scanners::DiscoveredGame;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[cfg(target_os = "windows")]
use winreg::enums::HKEY_LOCAL_MACHINE;
#[cfg(target_os = "windows")]
use winreg::RegKey;

/// Dedicated Playnite-grade scanner for Xbox App / PC Game Pass / Microsoft Store PC games.
/// Checks official `GamingServices` registry package roots plus `XboxGames` / `Xbox Games` /
/// `ModifiableWindowsApps` across all drives, while strictly excluding Microsoft GDK DLC/Add-on
/// packages (`<MainPackageDependency>`, `<AllowedProducts>`, or missing `<ExecutableList>`).
pub fn scan_xbox_games() -> Vec<DiscoveredGame> {
    scan_xbox_games_with_cache(&HashMap::new())
}

pub fn scan_xbox_games_with_cache(known_sizes: &HashMap<String, i64>) -> Vec<DiscoveredGame> {
    let mut results = Vec::new();
    let mut seen_paths = HashSet::new();
    let mut candidate_game_roots: Vec<PathBuf> = Vec::new();

    // 1. Official Windows GamingServices registry roots (catches ANY custom Xbox App install path!)
    #[cfg(target_os = "windows")]
    {
        if let Ok(root) = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey(r"SOFTWARE\Microsoft\GamingServices\PackageRepository\Root")
        {
            for subkey_name in root.enum_keys().flatten() {
                if let Ok(sub) = root.open_subkey(&subkey_name) {
                    if let Ok(p) = sub.get_value::<String, _>("Root") {
                        let pb = PathBuf::from(p.trim().trim_matches('"'));
                        if pb.is_dir() {
                            candidate_game_roots.push(pb);
                        }
                    }
                    for inner_name in sub.enum_keys().flatten() {
                        if let Ok(inner) = sub.open_subkey(&inner_name) {
                            if let Ok(p) = inner.get_value::<String, _>("Root") {
                                let pb = PathBuf::from(p.trim().trim_matches('"'));
                                if pb.is_dir() {
                                    candidate_game_roots.push(pb);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Scan ALL drives for `XboxGames`, `Xbox Games`, `Program Files\ModifiableWindowsApps`
    for drive in list_available_drives() {
        let root = PathBuf::from(&drive);
        for container in [
            root.join("XboxGames"),
            root.join("Xbox Games"),
            root.join("Program Files").join("ModifiableWindowsApps"),
            root.join("Games").join("XboxGames"),
            root.join("Games").join("Xbox Games"),
        ] {
            if !container.is_dir() {
                continue;
            }
            if let Ok(entries) = fs::read_dir(&container) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        candidate_game_roots.push(p);
                    }
                }
            }
        }
    }

    for game_root in candidate_game_roots {
        let Some(folder_name) = game_root.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if folder_name.eq_ignore_ascii_case("GameSave")
            || folder_name.starts_with('.')
            || folder_name.starts_with('$')
        {
            continue;
        }

        // Normalize if GamingServices pointed directly to `...\Content`
        let (effective_root, content_dir) = if folder_name.eq_ignore_ascii_case("Content") {
            let parent = game_root.parent().unwrap_or(&game_root).to_path_buf();
            (parent, game_root.clone())
        } else if game_root.join("Content").is_dir() {
            (game_root.clone(), game_root.join("Content"))
        } else {
            (game_root.clone(), game_root.clone())
        };

        let mgc_path = content_dir.join("MicrosoftGame.config");
        let appx_path = content_dir.join("appxmanifest.xml");
        let appx_path_alt = content_dir.join("AppxManifest.xml");

        let mgc_xml = fs::read_to_string(&mgc_path).ok();
        let appx_xml = fs::read_to_string(&appx_path)
            .or_else(|_| fs::read_to_string(&appx_path_alt))
            .ok();

        if mgc_xml.is_none() && appx_xml.is_none() {
            continue;
        }

        // Microsoft GDK / Playnite DLC exclusion rule:
        // Never treat DLC / Add-on packages as standalone games (even if they contain `gamelaunchhelper.exe`).
        if is_xbox_dlc_manifest(mgc_xml.as_deref(), appx_xml.as_deref()) {
            continue;
        }

        let effective_folder_name = effective_root
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Xbox Oyunu");

        let title = mgc_xml
            .as_deref()
            .and_then(parse_mgc_display_name)
            .or_else(|| appx_xml.as_deref().and_then(parse_appx_display_name))
            .unwrap_or_else(|| effective_folder_name.to_string());

        let identity = mgc_xml
            .as_deref()
            .and_then(parse_mgc_identity)
            .or_else(|| appx_xml.as_deref().and_then(parse_mgc_identity))
            .unwrap_or_else(|| effective_folder_name.to_lowercase());

        if crate::integrations::xbox_api::is_xbox_system_identity(&identity) {
            continue;
        }

        let store_id = mgc_xml.as_deref().and_then(parse_mgc_store_id);
        let launch_uri = store_id
            .as_deref()
            .map(|sid| format!("ms-windows-store://pdp/?ProductId={}", urlencoding::encode(sid)));

        // Prefer gamelaunchhelper.exe (official Xbox/Store license-aware stub) ONLY AFTER confirming
        // the package is a real playable base game with an executable entry above.
        let helper = content_dir.join("gamelaunchhelper.exe");
        let exe_path = if helper.exists() {
            Some(helper.to_string_lossy().to_string())
        } else {
            mgc_xml
                .as_deref()
                .and_then(|xml| parse_mgc_executable(xml, &content_dir))
                .map(|p| p.to_string_lossy().to_string())
        };

        let canonical = effective_root
            .to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_lowercase();
        if !seen_paths.insert(canonical.clone()) {
            continue;
        }

        let disk_size = known_sizes
            .get(&canonical)
            .copied()
            .unwrap_or_else(|| compute_dir_size_bytes(&effective_root) as i64);

        results.push(DiscoveredGame {
            input: NewGameInput {
                title,
                source: "xbox".into(),
                external_id: Some(identity),
                install_path: Some(effective_root.to_string_lossy().to_string()),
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

/// Checks on disk whether an already-stored Xbox install directory is actually a DLC / Add-on
/// package (used by startup DB self-healing to purge stale DLC rows from earlier versions).
pub fn is_xbox_dlc_install_dir(install_path: &Path) -> bool {
    let content_dir = if install_path.join("Content").is_dir() {
        install_path.join("Content")
    } else {
        install_path.to_path_buf()
    };
    let mgc_xml = fs::read_to_string(content_dir.join("MicrosoftGame.config")).ok();
    let appx_xml = fs::read_to_string(content_dir.join("appxmanifest.xml"))
        .or_else(|_| fs::read_to_string(content_dir.join("AppxManifest.xml")))
        .ok();
    if mgc_xml.is_none() && appx_xml.is_none() {
        return false;
    }
    is_xbox_dlc_manifest(mgc_xml.as_deref(), appx_xml.as_deref())
}

/// Authoritative Microsoft GDK & UWP DLC / Add-On check:
/// - GDK DLCs declare `<MainPackageDependency ...>` and/or `<AllowedProducts>` and have NO `<ExecutableList>`.
/// - UWP DLCs declare `<uap3:MainPackageDependency ...>` or have NO `<Applications>` executable entry.
pub fn is_xbox_dlc_manifest(mgc_xml: Option<&str>, appx_xml: Option<&str>) -> bool {
    if let Some(mgc) = mgc_xml {
        if mgc.contains("MainPackageDependency") || mgc.contains("<AllowedProducts") {
            return true;
        }
        let has_executable = mgc.contains("<ExecutableList") && mgc.contains("<Executable");
        if !has_executable {
            return true;
        }
        return false;
    }

    if let Some(appx) = appx_xml {
        if appx.contains("MainPackageDependency") {
            return true;
        }
        let has_app = appx.contains("<Applications") && appx.contains("Executable=");
        if !has_app {
            return true;
        }
    }

    false
}

fn parse_mgc_display_name(xml: &str) -> Option<String> {
    let re = Regex::new(r#"DefaultDisplayName\s*=\s*"([^"]+)""#).ok()?;
    let val = re.captures(xml)?.get(1)?.as_str().trim();
    if val.is_empty() || val.starts_with("ms-resource:") {
        None
    } else {
        Some(val.to_string())
    }
}

fn parse_mgc_identity(xml: &str) -> Option<String> {
    let re = Regex::new(r#"<Identity[^>]*\bName\s*=\s*"([^"]+)""#).ok()?;
    Some(re.captures(xml)?.get(1)?.as_str().trim().to_string())
}

fn parse_mgc_store_id(xml: &str) -> Option<String> {
    let re = Regex::new(r"(?s)<StoreId>\s*([A-Za-z0-9]{12})\s*</StoreId>").ok()?;
    let val = re.captures(xml)?.get(1)?.as_str().trim();
    // Ignore dummy placeholder StoreIds such as `000000000000`
    if val.chars().all(|c| c == '0') {
        return None;
    }
    Some(val.to_string())
}

fn parse_mgc_executable(xml: &str, content_dir: &Path) -> Option<PathBuf> {
    let re = Regex::new(r#"<Executable[^>]*\bName\s*=\s*"([^"]+\.exe)""#).ok()?;
    for cap in re.captures_iter(xml) {
        if let Some(m) = cap.get(1) {
            let p = content_dir.join(m.as_str());
            if p.exists() {
                return Some(p);
            }
        }
    }
    None
}

fn parse_appx_display_name(xml: &str) -> Option<String> {
    let re = Regex::new(r#"<DisplayName>([^<]+)</DisplayName>"#).ok()?;
    let val = re.captures(xml)?.get(1)?.as_str().trim();
    if val.is_empty() || val.starts_with("ms-resource:") {
        None
    } else {
        Some(val.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_mgc_display_name() {
        let sample = r#"<Game><Identity Name="SystemEraSoftworks.29415440E1269" /><ExecutableList><Executable Name="Astro.exe" Id="Game" /></ExecutableList><ShellVisuals DefaultDisplayName="ASTRONEER" /></Game>"#;
        assert_eq!(parse_mgc_display_name(sample).as_deref(), Some("ASTRONEER"));
        assert_eq!(
            parse_mgc_identity(sample).as_deref(),
            Some("SystemEraSoftworks.29415440E1269")
        );
        assert!(!is_xbox_dlc_manifest(Some(sample), None));
    }

    #[test]
    fn test_rejects_xbox_dlc_manifest() {
        let dlc_xml = r#"
        <Game configVersion="1">
            <Identity Name="Microsoft.PDLC01" Publisher="CN=Microsoft" Version="1.0.0.0"/>
            <ShellVisuals DefaultDisplayName="Age Of Mythology: Retold - China" />
            <AllowedProducts><AllowedProduct>9NPKGVXPFRSX</AllowedProduct></AllowedProducts>
            <DesktopRegistration>
                <MainPackageDependency Name="Microsoft.AthensStandardEdition" />
            </DesktopRegistration>
        </Game>
        "#;
        assert!(is_xbox_dlc_manifest(Some(dlc_xml), None));
    }
}
