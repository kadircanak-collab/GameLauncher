use crate::db::models::NewGameInput;
use crate::runtime::disk_size::compute_dir_size_bytes;
use crate::scanners::DiscoveredGame;
use rusqlite::Connection;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[cfg(target_os = "windows")]
use winreg::enums::HKEY_LOCAL_MACHINE;
#[cfg(target_os = "windows")]
use winreg::RegKey;

pub fn scan_gog_games() -> Vec<DiscoveredGame> {
    let mut results = Vec::new();
    let mut seen = HashSet::new();

    // Optional playtime map from local GOG Galaxy 2.0 SQLite DB
    let galaxy_playtimes = read_gog_galaxy_playtimes();

    #[cfg(target_os = "windows")]
    {
        for reg_path in [
            r"SOFTWARE\WOW6432Node\GOG.com\Games",
            r"SOFTWARE\GOG.com\Games",
        ] {
            let Ok(root) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(reg_path) else {
                continue;
            };
            for subkey_name in root.enum_keys().flatten() {
                let Ok(sub) = root.open_subkey(&subkey_name) else {
                    continue;
                };
                let game_id: String = sub
                    .get_value("gameID")
                    .unwrap_or_else(|_| subkey_name.clone());
                if !seen.insert(game_id.clone()) {
                    continue;
                }
                let title: String = match sub.get_value("gameName") {
                    Ok(n) => n,
                    Err(_) => continue,
                };
                let install_path: String = match sub.get_value("path") {
                    Ok(p) => p,
                    Err(_) => continue,
                };
                if !Path::new(&install_path).exists() {
                    continue;
                }

                let exe_path: Option<String> = sub
                    .get_value::<String, _>("exe")
                    .ok()
                    .filter(|s| !s.is_empty());

                let disk_size = compute_dir_size_bytes(Path::new(&install_path)) as i64;
                let playtime_secs = galaxy_playtimes.get(&game_id).copied().unwrap_or(0);

                results.push(DiscoveredGame {
                    input: NewGameInput {
                        title,
                        source: "gog".into(),
                        external_id: Some(game_id.clone()),
                        install_path: Some(install_path),
                        executable_path: exe_path,
                        launch_uri: Some(format!("goggalaxy://openGameView/{game_id}")),
                        is_installed: true,
                        disk_size_bytes: if disk_size > 0 { Some(disk_size) } else { None },
                        playtime_seconds: playtime_secs,
                        last_played_at: None,
                    },
                    initial_metadata: None,
                });
            }
        }
    }

    results
}

fn read_gog_galaxy_playtimes() -> HashMap<String, i64> {
    let mut map = HashMap::new();
    let db_path = PathBuf::from(r"C:\ProgramData\GOG.com\Galaxy\storage\galaxy-2.0.db");
    if !db_path.exists() {
        return map;
    }

    // Open read-only to avoid locking GOG Galaxy
    let Ok(conn) = Connection::open_with_flags(
        &db_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return map;
    };

    let Ok(mut stmt) = conn.prepare(
        "SELECT releaseKey, minutesInGame FROM GameTimes WHERE releaseKey LIKE 'gog_%'",
    ) else {
        return map;
    };

    if let Ok(rows) = stmt.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
    }) {
        for row in rows.flatten() {
            if let Some(id) = row.0.strip_prefix("gog_") {
                map.insert(id.to_string(), row.1.max(0) * 60);
            }
        }
    }

    map
}
