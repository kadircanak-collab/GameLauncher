use crate::db::models::NewGameInput;
use crate::runtime::disk_size::compute_dir_size_bytes;
use crate::scanners::generic::list_available_drives;
use crate::scanners::DiscoveredGame;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Dedicated scanner for Xbox App / Microsoft Store PC games (e.g. C:\XboxGames\<Game>\Content).
/// Reads MicrosoftGame.config and AppxManifest.xml to extract the exact official display name
/// and launch executable (never misnaming games as "Content").
pub fn scan_xbox_games() -> Vec<DiscoveredGame> {
    scan_xbox_games_with_cache(&HashMap::new())
}

pub fn scan_xbox_games_with_cache(known_sizes: &HashMap<String, i64>) -> Vec<DiscoveredGame> {
    let mut results = Vec::new();
    let mut seen_paths = HashSet::new();

    for drive in list_available_drives() {
        let xbox_root = PathBuf::from(&drive).join("XboxGames");
        if !xbox_root.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(&xbox_root) else {
            continue;
        };

        for entry in entries.flatten() {
            let game_root = entry.path();
            if !game_root.is_dir() {
                continue;
            }
            let Some(folder_name) = game_root.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if folder_name.eq_ignore_ascii_case("GameSave")
                || folder_name.starts_with('.')
                || folder_name.starts_with('$')
            {
                continue;
            }

            let content_dir = if game_root.join("Content").is_dir() {
                game_root.join("Content")
            } else {
                game_root.clone()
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

            let title = mgc_xml
                .as_deref()
                .and_then(parse_mgc_display_name)
                .or_else(|| appx_xml.as_deref().and_then(parse_appx_display_name))
                .unwrap_or_else(|| folder_name.to_string());

            let identity = mgc_xml
                .as_deref()
                .and_then(parse_mgc_identity)
                .unwrap_or_else(|| folder_name.to_lowercase());

            // Prefer gamelaunchhelper.exe (official Xbox/Store license-aware stub),
            // otherwise use the Executable specified inside MicrosoftGame.config
            let helper = content_dir.join("gamelaunchhelper.exe");
            let exe_path = if helper.exists() {
                Some(helper.to_string_lossy().to_string())
            } else {
                mgc_xml
                    .as_deref()
                    .and_then(|xml| parse_mgc_executable(xml, &content_dir))
                    .map(|p| p.to_string_lossy().to_string())
            };

            let canonical = game_root.to_string_lossy().to_lowercase();
            let cache_key = canonical.trim_end_matches(['\\', '/']).to_string();
            if !seen_paths.insert(canonical) {
                continue;
            }

            let disk_size = known_sizes
                .get(&cache_key)
                .copied()
                .unwrap_or_else(|| compute_dir_size_bytes(&game_root) as i64);

            results.push(DiscoveredGame {
                input: NewGameInput {
                    title,
                    source: "xbox".into(),
                    external_id: Some(identity),
                    install_path: Some(game_root.to_string_lossy().to_string()),
                    executable_path: exe_path,
                    launch_uri: None,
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
        let sample = r#"<Game><Identity Name="SystemEraSoftworks.29415440E1269" /><ShellVisuals DefaultDisplayName="ASTRONEER" /></Game>"#;
        assert_eq!(parse_mgc_display_name(sample).as_deref(), Some("ASTRONEER"));
        assert_eq!(
            parse_mgc_identity(sample).as_deref(),
            Some("SystemEraSoftworks.29415440E1269")
        );
    }
}
