use crate::db::models::{ConnectedAccount, NewGameInput, SyncSummary};
use crate::db::Database;
use chrono::Utc;
use serde::Deserialize;
use std::collections::HashSet;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BattleNetWebSyncPayload {
    pub account: Option<BattleNetApiStatus>,
    pub games_and_subs: Option<BattleNetGamesAndSubs>,
    pub classic_games: Option<BattleNetClassicGames>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BattleNetApiStatus {
    pub authenticated: Option<bool>,
    pub account_id: Option<serde_json::Value>,
    pub battle_tag: Option<String>,
    pub email: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BattleNetGamesAndSubs {
    pub game_accounts: Option<Vec<BattleNetGameAccount>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BattleNetGameAccount {
    pub title_id: Option<i64>,
    pub localized_game_name: Option<String>,
    pub game_account_status: Option<String>,
    pub game_account_name: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BattleNetClassicGames {
    pub classic_games: Option<Vec<BattleNetClassicGame>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BattleNetClassicGame {
    pub localized_game_name: Option<String>,
}

/// Processes the authenticated JSON payload returned by Playnite's exact Battle.net Account API
/// endpoints (`/api/`, `/api/games-and-subs`, `/api/classic-games`) from our incognito WebView2 popup.
pub fn sync_battlenet_from_payload(
    db: &Database,
    payload: BattleNetWebSyncPayload,
) -> Result<SyncSummary, String> {
    let mut fetched = 0usize;
    let mut added = 0usize;
    let mut updated = 0usize;
    let mut kept_ids = HashSet::new();
    let mut seen_titles = HashSet::new();

    let has_catalog = payload.games_and_subs.is_some() || payload.classic_games.is_some();

    // 1. Modern Battle.net games (`/api/games-and-subs`)
    if let Some(gs) = payload.games_and_subs {
        for acc in gs.game_accounts.unwrap_or_default() {
            let status = acc
                .game_account_status
                .as_deref()
                .unwrap_or("")
                .to_lowercase();
            if status.contains("banned") || status.contains("suspended") {
                continue;
            }
            if let Some(ref acct_name) = acc.game_account_name {
                let an = acct_name.to_lowercase();
                if an.contains("ptr")
                    || an.contains("beta")
                    || an.contains("alpha")
                    || an.contains("starter")
                    || an.contains("trial")
                {
                    continue;
                }
            }
            let Some(raw_name) = acc
                .localized_game_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let title = clean_battlenet_title(raw_name);
            if is_battlenet_non_game(&title) {
                continue;
            }
            // Deduplicate regional / multiple sub-accounts for the same title (e.g. WoW1, WoW2)
            let norm_key = title.to_lowercase();
            if !seen_titles.insert(norm_key) {
                continue;
            }

            let uid = map_battlenet_uid(acc.title_id, &title)
                .or_else(|| acc.title_id.map(|id| id.to_string()))
                .unwrap_or_else(|| slugify_battlenet_title(&title));
            let launch_uri = Some(format!("battlenet://{uid}"));

            let input = NewGameInput {
                title,
                source: "battlenet".into(),
                external_id: Some(uid),
                install_path: None,
                executable_path: None,
                launch_uri,
                is_installed: false,
                disk_size_bytes: None,
                playtime_seconds: 0,
                last_played_at: None,
            };

            if db.is_game_dismissed(&input).unwrap_or(false) {
                continue;
            }

            fetched += 1;
            let (game_id, inserted) = db.upsert_game(&input)?;
            kept_ids.insert(game_id);
            if inserted {
                added += 1;
            } else {
                updated += 1;
            }
        }
    }

    // 2. Classic Battle.net games (`/api/classic-games`)
    if let Some(cg) = payload.classic_games {
        for item in cg.classic_games.unwrap_or_default() {
            let Some(raw_name) = item
                .localized_game_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let title = clean_battlenet_title(raw_name);
            if is_battlenet_non_game(&title) {
                continue;
            }
            if !seen_titles.insert(title.to_lowercase()) {
                continue;
            }

            let uid = map_battlenet_uid(None, &title)
                .unwrap_or_else(|| format!("classic_{}", slugify_battlenet_title(&title)));
            let input = NewGameInput {
                title,
                source: "battlenet".into(),
                external_id: Some(uid.clone()),
                install_path: None,
                executable_path: None,
                launch_uri: Some(format!("battlenet://{uid}")),
                is_installed: false,
                disk_size_bytes: None,
                playtime_seconds: 0,
                last_played_at: None,
            };

            if db.is_game_dismissed(&input).unwrap_or(false) {
                continue;
            }

            fetched += 1;
            let (game_id, inserted) = db.upsert_game(&input)?;
            kept_ids.insert(game_id);
            if inserted {
                added += 1;
            } else {
                updated += 1;
            }
        }
    }

    if has_catalog {
        let _ = db.purge_uninstalled_source_except("battlenet", &kept_ids);
    }

    let account_id = payload
        .account
        .as_ref()
        .and_then(|a| a.account_id.as_ref())
        .map(|v| match v {
            serde_json::Value::Number(n) => n.to_string(),
            serde_json::Value::String(s) => s.clone(),
            _ => "battlenet_user".into(),
        })
        .unwrap_or_else(|| "battlenet_user".into());

    let display_name = payload
        .account
        .as_ref()
        .and_then(|a| a.battle_tag.clone().or_else(|| a.email.clone()))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Battle.net Kullanıcısı".into());

    let now = Utc::now().to_rfc3339();
    db.upsert_account(&ConnectedAccount {
        provider: "battlenet".into(),
        account_id,
        display_name,
        avatar_url: None,
        connected_at: now.clone(),
        last_synced_at: Some(now),
    })?;

    Ok(SyncSummary {
        provider: "battlenet".into(),
        games_fetched: fetched,
        games_added: added,
        games_updated: updated,
    })
}

/// Maps canonical Blizzard `title_id` (and exact game title) to Battle.net product UIDs.
/// Deliberately NEVER collapses distinct Call of Duty titles or WoW / WoW Classic onto the same UID.
fn map_battlenet_uid(title_id: Option<i64>, title: &str) -> Option<String> {
    if let Some(tid) = title_id {
        let by_id = match tid {
            5730135 => Some("wow"),       // World of Warcraft
            17459 => Some("d3"),          // Diablo III
            4613486 => Some("fenris"),    // Diablo IV
            5198665 => Some("osi"),       // Diablo II: Resurrected
            5272175 => Some("pro"),       // Overwatch / Overwatch 2
            1465140039 => Some("wtcg"),   // Hearthstone
            1214607983 => Some("hero"),   // Heroes of the Storm
            21297 => Some("s1"),          // StarCraft Remastered
            21298 => Some("s2"),          // StarCraft II
            22323 => Some("w3"),          // Warcraft III: Reforged
            1447645266 => Some("viper"),  // Call of Duty: Black Ops 4
            1329875278 => Some("odin"),   // Call of Duty: Modern Warfare (2019)
            1514493267 => Some("zeus"),   // Call of Duty: Black Ops Cold War
            1179603525 => Some("fore"),   // Call of Duty: Vanguard
            1096108883 => Some("auks"),   // Call of Duty HQ (MW2/MW3/BO6/Warzone)
            _ => None,
        };
        if let Some(uid) = by_id {
            return Some(uid.to_string());
        }
    }

    let l = title.to_lowercase();
    if l.contains("overwatch") {
        Some("pro".into())
    } else if l.contains("diablo iv") || l.contains("diablo 4") {
        Some("fenris".into())
    } else if l.contains("diablo iii") || l.contains("diablo 3") {
        Some("d3".into())
    } else if l.contains("diablo ii: resurrected") {
        Some("osi".into())
    } else if l.contains("world of warcraft") && l.contains("classic") {
        Some("wow_classic".into())
    } else if l.contains("world of warcraft") {
        Some("wow".into())
    } else if l.contains("hearthstone") {
        Some("wtcg".into())
    } else if l.contains("heroes of the storm") {
        Some("hero".into())
    } else if l.contains("starcraft ii") || l.contains("starcraft 2") {
        Some("s2".into())
    } else if l.contains("starcraft") {
        Some("s1".into())
    } else if l.contains("warcraft iii") {
        Some("w3".into())
    } else if l.contains("black ops 4") {
        Some("viper".into())
    } else if l.contains("black ops cold war") {
        Some("zeus".into())
    } else if l.contains("vanguard") && l.contains("call of duty") {
        Some("fore".into())
    } else if l.contains("modern warfare") && l.contains("2019") {
        Some("odin".into())
    } else if l.contains("outer worlds 2") {
        Some("ark".into())
    } else if l.contains("avowed") {
        Some("avowed".into())
    } else {
        None
    }
}

fn slugify_battlenet_title(title: &str) -> String {
    title
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim_matches('_')
        .to_string()
}

fn clean_battlenet_title(raw: &str) -> String {
    raw.trim()
        .replace('™', "")
        .replace('®', "")
        .replace("  ", " ")
        .trim()
        .to_string()
}

fn is_battlenet_non_game(title: &str) -> bool {
    let l = title.to_lowercase();
    l.is_empty()
        || l == "battle.net"
        || l.contains("public test")
        || l.contains("ptr")
        || l.contains("beta")
        || l.contains("alpha")
        || l.contains("starter edition")
        || l.contains("free trial")
        || l.contains("diablo immortal")
        || l.contains("warcraft rumble")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_battlenet_payload_dedup_and_no_cod_collision() {
        let db = Database::init_in_memory().unwrap();
        let payload = BattleNetWebSyncPayload {
            account: Some(BattleNetApiStatus {
                authenticated: Some(true),
                account_id: Some(serde_json::json!(12345)),
                battle_tag: Some("Hero#1234".into()),
                email: None,
            }),
            games_and_subs: Some(BattleNetGamesAndSubs {
                game_accounts: Some(vec![
                    BattleNetGameAccount {
                        title_id: Some(5730135),
                        localized_game_name: Some("World of Warcraft®".into()),
                        game_account_status: Some("ACTIVE".into()),
                        game_account_name: Some("WoW1".into()),
                    },
                    BattleNetGameAccount {
                        title_id: Some(5730135),
                        localized_game_name: Some("World of Warcraft®".into()),
                        game_account_status: Some("ACTIVE".into()),
                        game_account_name: Some("WoW2".into()),
                    },
                    BattleNetGameAccount {
                        title_id: Some(5730135),
                        localized_game_name: Some("World of Warcraft®".into()),
                        game_account_status: Some("ACTIVE".into()),
                        game_account_name: Some("WoW PTR".into()),
                    },
                    BattleNetGameAccount {
                        title_id: Some(1514493267),
                        localized_game_name: Some("Call of Duty: Black Ops Cold War".into()),
                        game_account_status: Some("ACTIVE".into()),
                        game_account_name: None,
                    },
                    BattleNetGameAccount {
                        title_id: Some(1179603525),
                        localized_game_name: Some("Call of Duty: Vanguard".into()),
                        game_account_status: Some("ACTIVE".into()),
                        game_account_name: None,
                    },
                    BattleNetGameAccount {
                        title_id: Some(999999),
                        localized_game_name: Some("Diablo Immortal".into()),
                        game_account_status: Some("ACTIVE".into()),
                        game_account_name: None,
                    },
                ]),
            }),
            classic_games: None,
        };

        let res = sync_battlenet_from_payload(&db, payload).unwrap();
        assert_eq!(res.games_fetched, 3);
        assert_eq!(res.games_added, 3);
        let games = db.list_games(true).unwrap();
        assert_eq!(games.len(), 3);
        assert!(games.iter().any(|g| g.title.contains("Cold War")));
        assert!(games.iter().any(|g| g.title.contains("Vanguard")));
        assert!(!games.iter().any(|g| g.title.contains("Immortal")));
        let accs = db.list_accounts().unwrap();
        assert_eq!(accs[0].display_name, "Hero#1234");
    }
}
