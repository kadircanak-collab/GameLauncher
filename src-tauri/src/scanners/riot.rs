use crate::db::models::NewGameInput;
use crate::runtime::disk_size::compute_dir_size_bytes;
use crate::scanners::DiscoveredGame;
use regex::Regex;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
struct RiotClientInstalls {
    rc_default: Option<String>,
    rc_live: Option<String>,
}

/// Dedicated scanner for Riot Games titles (League of Legends, Teamfight Tactics, VALORANT,
/// Legends of Runeterra, 2XKO) using C:\ProgramData\Riot Games\Metadata\*\*.product_settings.yaml.
pub fn scan_riot_games() -> Vec<DiscoveredGame> {
    scan_riot_games_with_cache(&HashMap::new())
}

pub fn scan_riot_games_with_cache(known_sizes: &HashMap<String, i64>) -> Vec<DiscoveredGame> {
    let metadata_root = PathBuf::from(r"C:\ProgramData\Riot Games\Metadata");
    if !metadata_root.is_dir() {
        return Vec::new();
    }

    let riot_client_exe = read_riot_client_exe();
    let mut results = Vec::new();
    let mut seen_ids = HashSet::new();

    let Ok(entries) = fs::read_dir(&metadata_root) else {
        return results;
    };

    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let Some(dir_name) = dir.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if dir_name.eq_ignore_ascii_case("Riot Client") {
            continue;
        }

        let yaml_path = dir.join(format!("{dir_name}.product_settings.yaml"));
        let Ok(content) = fs::read_to_string(&yaml_path) else {
            continue;
        };

        let Some(install_path_raw) = extract_yaml_string(&content, "product_install_full_path") else {
            continue;
        };
        let install_path = PathBuf::from(install_path_raw.replace('/', "\\"));
        if !install_path.is_dir() {
            // Skip uninstalled patchlines (e.g. PBE metadata left behind)
            continue;
        }

        let (product_key, patchline, title) = parse_riot_product(dir_name, &install_path);
        let ext_id = dir_name.to_lowercase();
        if !seen_ids.insert(ext_id.clone()) {
            continue;
        }

        // Launch cleanly via Riot Client URI / args
        let launch_uri = riot_client_exe.as_ref().map(|rc| {
            format!("riotclient://{product_key}/{patchline}?exe={}", urlencoding::encode(rc))
        });

        let cache_key = install_path
            .to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_lowercase();
        let disk_size = known_sizes
            .get(&cache_key)
            .copied()
            .unwrap_or_else(|| compute_dir_size_bytes(&install_path) as i64);

        results.push(DiscoveredGame {
            input: NewGameInput {
                title,
                source: "riot".into(),
                external_id: Some(ext_id),
                install_path: Some(install_path.to_string_lossy().to_string()),
                executable_path: riot_client_exe.clone(),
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

fn read_riot_client_exe() -> Option<String> {
    let path = Path::new(r"C:\ProgramData\Riot Games\RiotClientInstalls.json");
    if let Ok(text) = fs::read_to_string(path) {
        if let Ok(parsed) = serde_json::from_str::<RiotClientInstalls>(&text) {
            if let Some(rc) = parsed.rc_live.or(parsed.rc_default) {
                let norm = rc.replace('/', "\\");
                if Path::new(&norm).exists() {
                    return Some(norm);
                }
            }
        }
    }
    let fallback = r"C:\Riot Games\Riot Client\RiotClientServices.exe";
    if Path::new(fallback).exists() {
        Some(fallback.to_string())
    } else {
        None
    }
}

fn extract_yaml_string(content: &str, key: &str) -> Option<String> {
    let pattern = format!(r#"(?m)^{}\s*:\s*"([^"]+)""#, regex::escape(key));
    let re = Regex::new(&pattern).ok()?;
    re.captures(content)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string())
}

fn parse_riot_product(dir_name: &str, install_path: &Path) -> (String, String, String) {
    let lower = dir_name.to_lowercase();
    let mut parts = lower.splitn(2, '.');
    let product = parts.next().unwrap_or(&lower).to_string();
    let patchline = parts.next().unwrap_or("live").to_string();

    let base_name = match product.as_str() {
        "league_of_legends" => "League of Legends".to_string(),
        "teamfighttactics" => "Teamfight Tactics".to_string(),
        "valorant" => "VALORANT".to_string(),
        "bacon" => "Legends of Runeterra".to_string(),
        "lion" => "2XKO".to_string(),
        _ => {
            // Fall back to parent folder if dir ends in "Live" / "PBE"
            let leaf = install_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(dir_name);
            if matches!(leaf.to_lowercase().as_str(), "live" | "pbe") {
                install_path
                    .parent()
                    .and_then(|p| p.file_name())
                    .and_then(|s| s.to_str())
                    .unwrap_or(dir_name)
                    .to_string()
            } else {
                leaf.to_string()
            }
        }
    };

    let title = if patchline != "live" {
        format!("{base_name} ({})", patchline.to_uppercase())
    } else {
        base_name
    };

    (product, patchline, title)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_riot_product() {
        let (_, _, t1) = parse_riot_product("league_of_legends.live", Path::new(r"C:\Riot Games\League of Legends"));
        let (_, _, t2) = parse_riot_product("teamfighttactics.live", Path::new(r"C:\Riot Games\Teamfight Tactics\Live"));
        assert_eq!(t1, "League of Legends");
        assert_eq!(t2, "Teamfight Tactics");
    }
}
