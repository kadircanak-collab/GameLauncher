pub mod epic;
pub mod generic;
pub mod gog;
pub mod riot;
pub mod steam;
pub mod xbox;

use crate::db::models::{GameMetadata, NewGameInput, ScanSummary};
use crate::db::Database;
use std::collections::HashSet;

#[derive(Debug, Clone)]
pub struct DiscoveredGame {
    pub input: NewGameInput,
    pub initial_metadata: Option<GameMetadata>,
}

/// Runs all local scanners (Steam, Epic, GOG, Xbox/Microsoft Store, Riot Games,
/// and optional full-PC deep 3rd-party scan).
pub fn run_full_local_scan(
    db: &Database,
    include_third_party: bool,
    selected_drives: Option<Vec<String>>,
) -> Result<ScanSummary, String> {
    let steam_games = steam::scan_steam_games();
    let epic_games = epic::scan_epic_games();
    let gog_games = gog::scan_gog_games();
    let xbox_games = xbox::scan_xbox_games();
    let riot_games = riot::scan_riot_games();

    let steam_found = steam_games.len();
    let epic_found = epic_games.len();
    let gog_found = gog_games.len();
    let xbox_found = xbox_games.len();
    let riot_found = riot_games.len();

    for discovered in steam_games
        .into_iter()
        .chain(epic_games.into_iter())
        .chain(gog_games.into_iter())
        .chain(xbox_games.into_iter())
        .chain(riot_games.into_iter())
    {
        // Clean up any previously misnamed generic custom entry inside this dedicated game's folder
        if let Some(ref install_path) = discovered.input.install_path {
            let _ = db.cleanup_misnamed_custom_under_path(install_path);
        }

        // Respect games explicitly removed by the user
        if db.is_game_dismissed(&discovered.input).unwrap_or(false) {
            continue;
        }

        let (game_id, _) = db.upsert_game(&discovered.input)?;
        if let Some(meta) = discovered.initial_metadata {
            let _ = db.upsert_metadata(&game_id, &meta);
        }
    }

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
        third_party_candidates,
        total_games,
        drives_scanned,
    })
}
