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

            let uid = map_title_to_battlenet_uid(&title)
                .or_else(|| acc.title_id.map(|id| id.to_string()))
                .unwrap_or_else(|| title.to_lowercase());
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

            let uid = map_title_to_battlenet_uid(&title)
                .unwrap_or_else(|| format!("classic_{}", title.to_lowercase().replace(' ', "_")));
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

    if fetched > 0 {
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

fn map_title_to_battlenet_uid(title: &str) -> Option<String> {
    let l = title.to_lowercase();
    if l.contains("overwatch") {
        Some("pro".into())
    } else if l.contains("diablo iv") || l.contains("diablo 4") {
        Some("fenris".into())
    } else if l.contains("diablo iii") || l.contains("diablo 3") {
        Some("d3".into())
    } else if l.contains("diablo ii: resurrected") {
        Some("osi".into())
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
    } else if l.contains("outer worlds 2") {
        Some("ark".into())
    } else if l.contains("avowed") {
        Some("avowed".into())
    } else if l.contains("call of duty") {
        Some("cod".into())
    } else {
        None
    }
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
        || l.contains("starter edition")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_battlenet_payload_dedup_and_sync() {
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
                        title_id: Some(1),
                        localized_game_name: Some("World of Warcraft®".into()),
                        game_account_status: Some("ACTIVE".into()),
                        game_account_name: Some("WoW1".into()),
                    },
                    BattleNetGameAccount {
                        title_id: Some(1),
                        localized_game_name: Some("World of Warcraft®".into()),
                        game_account_status: Some("ACTIVE".into()),
                        game_account_name: Some("WoW2".into()),
                    },
                    BattleNetGameAccount {
                        title_id: Some(2),
                        localized_game_name: Some("Diablo IV".into()),
                        game_account_status: Some("ACTIVE".into()),
                        game_account_name: None,
                    },
                ]),
            }),
            classic_games: None,
        };

        let res = sync_battlenet_from_payload(&db, payload).unwrap();
        assert_eq!(res.games_fetched, 2);
        assert_eq!(res.games_added, 2);
        let accs = db.list_accounts().unwrap();
        assert_eq!(accs[0].display_name, "Hero#1234");
    }
}
