pub mod battlenet;
pub mod bsg;
pub mod ea;
pub mod epic;
pub mod generic;
pub mod gog;
pub mod riot;
pub mod steam;
pub mod ubisoft;
pub mod xbox;

use crate::db::models::{normalize_title, GameMetadata, NewGameInput, QuickSyncResult, ScanSummary};
use crate::db::Database;
use std::collections::HashSet;

#[derive(Debug, Clone)]
pub struct DiscoveredGame {
    pub input: NewGameInput,
    pub initial_metadata: Option<GameMetadata>,
}

/// Ultra-fast incremental manifest sync for app startup (< 60 ms):
/// - Reads ONLY platform manifests/configs (Steam, Epic, GOG, Xbox, Riot, Ubisoft, EA App, Battle.net).
/// - Reuses cached disk sizes from SQLite so it never re-walks huge game folders.
/// - Skips deep 3rd-party `WalkDir` scanning completely (reserved for manual Tarama Merkezi scan).
/// - Inserts ONLY brand-new games and marks uninstalled folders offline cleanly.
pub fn run_incremental_manifest_sync(db: &Database) -> Result<QuickSyncResult, String> {
    let known_sizes = db.known_installed_size_map().unwrap_or_default();

    let steam_games = steam::scan_steam_games();
    let epic_games = epic::scan_epic_games_with_cache(&known_sizes);
    let gog_games = gog::scan_gog_games();
    let xbox_games = xbox::scan_xbox_games_with_cache(&known_sizes);
    let riot_games = riot::scan_riot_games_with_cache(&known_sizes);
    let ubisoft_games = ubisoft::scan_ubisoft_games_with_cache(&known_sizes);
    let ea_games = ea::scan_ea_games_with_cache(&known_sizes);
    let battlenet_games = battlenet::scan_battlenet_games_with_cache(&known_sizes);
    let bsg_games = bsg::scan_bsg_games_with_cache(&known_sizes);

    let mut new_game_ids = Vec::new();
    let mut active_installed_ids: HashSet<String> = HashSet::new();

    for discovered in steam_games
        .into_iter()
        .chain(epic_games.into_iter())
        .chain(gog_games.into_iter())
        .chain(xbox_games.into_iter())
        .chain(riot_games.into_iter())
        .chain(ubisoft_games.into_iter())
        .chain(ea_games.into_iter())
        .chain(battlenet_games.into_iter())
        .chain(bsg_games.into_iter())
    {
        if db.is_game_dismissed(&discovered.input).unwrap_or(false) {
            continue;
        }

        let is_cross_merge = discovered.input.source == "ubisoft";
        let norm_title = normalize_title(&discovered.input.title);
        let (game_id, was_inserted) = db.upsert_game(&discovered.input)?;
        active_installed_ids.insert(game_id.clone());
        if is_cross_merge {
            let _ = db.merge_uninstalled_duplicate_into(&game_id, &norm_title);
        }

        if let Some(ref install_path) = discovered.input.install_path {
            let _ = db.cleanup_misnamed_custom_under_path(install_path);
        }

        if was_inserted {
            if let Some(meta) = discovered.initial_metadata {
                let _ = db.upsert_initial_metadata(&game_id, &meta);
            }
            new_game_ids.push(game_id);
        } else if let Some(meta) = discovered.initial_metadata {
            // Seed missing cover/hero URLs without touching `updated_at`
            let _ = db.upsert_initial_metadata(&game_id, &meta);
        }
    }

    let _ = db.cleanup_invalid_library_and_candidates();
    let uninstalled_count = db
        .reconcile_removed_installs(&active_installed_ids)
        .unwrap_or(0);
    let _ = db.sanitize_false_playtime_records();
    let total_games = db.list_games(false)?.len();

    Ok(QuickSyncResult {
        added_count: new_game_ids.len(),
        uninstalled_count,
        total_games,
        new_game_ids,
    })
}

/// Runs all local scanners (Steam, Epic, GOG, Xbox/Microsoft Store, Riot Games, Ubisoft Connect,
/// EA App, Blizzard Battle.net, and optional full-PC deep 3rd-party scan).
pub fn run_full_local_scan(
    db: &Database,
    include_third_party: bool,
    selected_drives: Option<Vec<String>>,
) -> Result<ScanSummary, String> {
    let known_sizes = db.known_installed_size_map().unwrap_or_default();

    let steam_games = steam::scan_steam_games();
    let epic_games = epic::scan_epic_games_with_cache(&known_sizes);
    let gog_games = gog::scan_gog_games();
    let xbox_games = xbox::scan_xbox_games_with_cache(&known_sizes);
    let riot_games = riot::scan_riot_games_with_cache(&known_sizes);
    let ubisoft_games = ubisoft::scan_ubisoft_games_with_cache(&known_sizes);
    let ea_games = ea::scan_ea_games_with_cache(&known_sizes);
    let battlenet_games = battlenet::scan_battlenet_games_with_cache(&known_sizes);
    let bsg_games = bsg::scan_bsg_games_with_cache(&known_sizes);

    let steam_found = steam_games.len();
    let epic_found = epic_games.len();
    let gog_found = gog_games.len();
    let xbox_found = xbox_games.len();
    let riot_found = riot_games.len();
    let ubisoft_found = ubisoft_games.len();
    let ea_found = ea_games.len();
    let battlenet_found = battlenet_games.len();
    let bsg_found = bsg_games.len();

    let mut active_installed_ids: HashSet<String> = HashSet::new();

    for discovered in steam_games
        .into_iter()
        .chain(epic_games.into_iter())
        .chain(gog_games.into_iter())
        .chain(xbox_games.into_iter())
        .chain(riot_games.into_iter())
        .chain(ubisoft_games.into_iter())
        .chain(ea_games.into_iter())
        .chain(battlenet_games.into_iter())
        .chain(bsg_games.into_iter())
    {
        // Clean up any previously misnamed generic custom entry inside this dedicated game's folder
        if let Some(ref install_path) = discovered.input.install_path {
            let _ = db.cleanup_misnamed_custom_under_path(install_path);
        }

        // Respect games explicitly removed by the user
        if db.is_game_dismissed(&discovered.input).unwrap_or(false) {
            continue;
        }

        let is_cross_merge = discovered.input.source == "ubisoft";
        let norm_title = normalize_title(&discovered.input.title);
        let (game_id, _) = db.upsert_game(&discovered.input)?;
        active_installed_ids.insert(game_id.clone());
        if is_cross_merge {
            let _ = db.merge_uninstalled_duplicate_into(&game_id, &norm_title);
        }
        if let Some(meta) = discovered.initial_metadata {
            let _ = db.upsert_initial_metadata(&game_id, &meta);
        }
    }

    let _ = db.cleanup_invalid_library_and_candidates();
    let _ = db.reconcile_removed_installs(&active_installed_ids);

    let known_paths: HashSet<String> = db
        .known_install_paths()?
        .into_iter()
        .map(|p| p.trim_end_matches(['\\', '/']).to_lowercase())
        .collect();

    let (candidates, drives_scanned) = if include_third_party {
        generic::scan_third_party_games(&known_paths, selected_drives)
    } else {
        (Vec::new(), generic::list_available_drives())
    };

    let third_party_candidates = candidates.len();
    for cand in candidates {
        db.upsert_scan_candidate(&cand)?;
    }

    let total_games = db.list_games(false)?.len();

    Ok(ScanSummary {
        steam_found,
        epic_found,
        gog_found,
        xbox_found,
        riot_found,
        ubisoft_found,
        ea_found,
        battlenet_found,
        bsg_found,
        third_party_candidates,
        total_games,
        drives_scanned,
    })
}
