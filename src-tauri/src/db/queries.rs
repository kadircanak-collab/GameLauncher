use crate::db::models::{
    normalize_title, ConnectedAccount, GameMetadata, GameRecord, NewGameInput, PlaySession,
    ScanCandidate, UpdateGameInput, WindowBehaviorSettings,
};
use crate::db::Database;
use chrono::Utc;
use rusqlite::{params, OptionalExtension, Row};
use uuid::Uuid;

fn map_game_row(row: &Row) -> rusqlite::Result<GameRecord> {
    let genres_json: String = row.get::<_, Option<String>>(28)?.unwrap_or_else(|| "[]".into());
    let genres: Vec<String> = serde_json::from_str(&genres_json).unwrap_or_default();

    Ok(GameRecord {
        id: row.get(0)?,
        title: row.get(1)?,
        normalized_title: row.get(2)?,
        source: row.get(3)?,
        external_id: row.get(4)?,
        install_path: row.get(5)?,
        executable_path: row.get(6)?,
        launch_uri: row.get(7)?,
        is_installed: row.get::<_, i64>(8)? != 0,
        disk_size_bytes: row.get(9)?,
        playtime_seconds: row.get(10)?,
        last_played_at: row.get(11)?,
        added_at: row.get(12)?,
        favorite: row.get::<_, i64>(13)? != 0,
        hidden: row.get::<_, i64>(14)? != 0,
        notes: row.get(15)?,
        metadata: GameMetadata {
            steamgriddb_id: row.get(16)?,
            igdb_id: row.get(17)?,
            cover_url: row.get(18)?,
            cover_local_path: row.get(19)?,
            hero_url: row.get(20)?,
            hero_local_path: row.get(21)?,
            logo_url: row.get(22)?,
            logo_local_path: row.get(23)?,
            metacritic_score: row.get(24)?,
            metacritic_url: row.get(25)?,
            hltb_main_hours: row.get(26)?,
            hltb_extra_hours: row.get(27)?,
            hltb_completionist_hours: row.get(29)?,
            summary: row.get(30)?,
            genres,
            release_date: row.get(31)?,
            developer: row.get(32)?,
            updated_at: row.get(33)?,
            estimated_size_bytes: row.get(34)?,
            artwork_locked: row.get::<_, Option<i64>>(35)?.unwrap_or(0) != 0,
        },
    })
}

const SELECT_GAME_JOIN: &str = r#"
    SELECT
        g.id, g.title, g.normalized_title, g.source, g.external_id,
        g.install_path, g.executable_path, g.launch_uri, g.is_installed,
        g.disk_size_bytes, g.playtime_seconds, g.last_played_at, g.added_at,
        g.favorite, g.hidden, g.notes,
        m.steamgriddb_id, m.igdb_id, m.cover_url, m.cover_local_path,
        m.hero_url, m.hero_local_path, m.logo_url, m.logo_local_path,
        m.metacritic_score, m.metacritic_url, m.hltb_main_hours, m.hltb_extra_hours,
        m.genres_json, m.hltb_completionist_hours, m.summary, m.release_date,
        m.developer, m.updated_at, m.estimated_size_bytes, m.artwork_locked
    FROM games g
    LEFT JOIN game_metadata m ON m.game_id = g.id
"#;

impl Database {
    pub fn list_games(&self, include_hidden: bool) -> Result<Vec<GameRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let sql = if include_hidden {
            format!("{SELECT_GAME_JOIN} ORDER BY g.favorite DESC, g.is_installed DESC, g.title COLLATE NOCASE ASC")
        } else {
            format!("{SELECT_GAME_JOIN} WHERE g.hidden = 0 ORDER BY g.favorite DESC, g.is_installed DESC, g.title COLLATE NOCASE ASC")
        };

        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], map_game_row)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(rows)
    }

    pub fn get_game(&self, id: &str) -> Result<Option<GameRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let sql = format!("{SELECT_GAME_JOIN} WHERE g.id = ?1");
        conn.query_row(&sql, params![id], map_game_row)
            .optional()
            .map_err(|e| e.to_string())
    }

    /// Upsert game by (source, external_id), install_path, or normalized_title+source.
    /// Returns (game_id, was_inserted).
    pub fn upsert_game(&self, input: &NewGameInput) -> Result<(String, bool), String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let norm = normalize_title(&input.title);

        let existing_id: Option<String> = {
            let mut found: Option<String> = None;
            if let Some(ref ext_id) = input.external_id {
                found = conn
                    .query_row(
                        "SELECT id FROM games WHERE source = ?1 AND lower(external_id) = lower(?2)",
                        params![input.source, ext_id],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(|e| e.to_string())?;
            }
            if found.is_none() {
                if let Some(ref path) = input.install_path {
                    let clean_p = path.trim().replace('/', "\\").trim_end_matches('\\').to_lowercase();
                    if !clean_p.is_empty() {
                        found = conn
                            .query_row(
                                "SELECT id FROM games WHERE lower(rtrim(replace(install_path, '/', '\\'), '\\')) = ?1",
                                params![clean_p],
                                |r| r.get(0),
                            )
                            .optional()
                            .map_err(|e| e.to_string())?;
                    }
                }
            }
            if found.is_none() && !norm.is_empty() {
                found = conn
                    .query_row(
                        "SELECT id FROM games WHERE source = ?1 AND normalized_title = ?2",
                        params![input.source, norm],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(|e| e.to_string())?;
            }
            // If an uninstalled Epic/Steam cloud entry matches an already-installed Ubisoft Connect game,
            // reuse the installed Ubisoft entry instead of creating an uninstalled duplicate card.
            if found.is_none()
                && !input.is_installed
                && matches!(input.source.as_str(), "epic" | "steam")
                && !norm.is_empty()
            {
                found = conn
                    .query_row(
                        "SELECT id FROM games WHERE source = 'ubisoft' AND is_installed = 1 AND normalized_title = ?1",
                        params![norm],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(|e| e.to_string())?;
            }
            found
        };

        if let Some(id) = existing_id {
            // Check if a Steam `appid_*` placeholder title is being upgraded so we re-trigger metadata enrichment once
            let was_steam_placeholder: bool = if input.source == "steam" {
                conn.query_row(
                    "SELECT title FROM games WHERE id = ?1",
                    params![id],
                    |r| r.get::<_, String>(0),
                )
                .ok()
                .map(|t| crate::scanners::steam::is_steam_placeholder_title(&t))
                .unwrap_or(false)
            } else {
                false
            };

            // Merge carefully:
            // - Never let a DIFFERENT source overwrite an existing game's title, external_id, exe, or launch_uri.
            // - Never let an uninstalled cloud sync overwrite a clean installed game's title or external_id
            //   (except repairing Steam `appid_*` placeholders or legacy broken `'ms-xbox://'` URIs).
            conn.execute(
                r#"
                UPDATE games SET
                    title = CASE
                        WHEN source = ?12 AND ?8 = 1 AND length(?2) > 0 THEN ?2
                        WHEN source = ?12 AND is_installed = 0 AND length(?2) > 0 THEN ?2
                        WHEN source = ?12 AND length(?2) > 0 AND (title LIKE 'appid_%' OR lower(title) = lower(COALESCE(external_id, ''))) THEN ?2
                        ELSE title
                    END,
                    normalized_title = CASE
                        WHEN source = ?12 AND (?8 = 1 OR is_installed = 0) AND length(?3) > 0 THEN ?3
                        ELSE normalized_title
                    END,
                    external_id = CASE
                        WHEN source = ?12 AND (?8 = 1 OR external_id IS NULL OR external_id = '') THEN COALESCE(?4, external_id)
                        ELSE external_id
                    END,
                    install_path = CASE
                        WHEN source = ?12 THEN COALESCE(?5, install_path)
                        ELSE install_path
                    END,
                    executable_path = CASE
                        WHEN source = ?12 THEN COALESCE(?6, executable_path)
                        ELSE executable_path
                    END,
                    launch_uri = CASE
                        WHEN source = ?12 AND (?8 = 1 OR launch_uri IS NULL OR launch_uri = 'ms-xbox://') THEN COALESCE(?7, launch_uri)
                        ELSE launch_uri
                    END,
                    is_installed = CASE WHEN ?8 = 1 THEN 1 ELSE is_installed END,
                    disk_size_bytes = CASE
                        WHEN source = ?12 THEN COALESCE(?9, disk_size_bytes)
                        ELSE disk_size_bytes
                    END,
                    playtime_seconds = MAX(playtime_seconds, ?10),
                    last_played_at = COALESCE(?11, last_played_at)
                WHERE id = ?1
                "#,
                params![
                    id,
                    input.title,
                    norm,
                    input.external_id,
                    input.install_path,
                    input.executable_path,
                    input.launch_uri,
                    if input.is_installed { 1 } else { 0 },
                    input.disk_size_bytes,
                    input.playtime_seconds,
                    input.last_played_at,
                    input.source,
                ],
            )
            .map_err(|e| e.to_string())?;
            if was_steam_placeholder {
                let _ = conn.execute(
                    "UPDATE game_metadata SET updated_at = NULL WHERE game_id = ?1",
                    params![id],
                );
            }
            return Ok((id, false));
        }

        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        conn.execute(
            r#"
            INSERT INTO games (
                id, title, normalized_title, source, external_id,
                install_path, executable_path, launch_uri, is_installed,
                disk_size_bytes, playtime_seconds, last_played_at, added_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
            "#,
            params![
                id,
                input.title,
                norm,
                input.source,
                input.external_id,
                input.install_path,
                input.executable_path,
                input.launch_uri,
                if input.is_installed { 1 } else { 0 },
                input.disk_size_bytes,
                input.playtime_seconds,
                input.last_played_at,
                now,
            ],
        )
        .map_err(|e| e.to_string())?;

        // Ensure metadata row exists
        conn.execute(
            "INSERT OR IGNORE INTO game_metadata (game_id) VALUES (?1)",
            params![id],
        )
        .map_err(|e| e.to_string())?;

        Ok((id, true))
    }

    pub fn update_game(&self, input: &UpdateGameInput) -> Result<GameRecord, String> {
        {
            let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
            if let Some(ref title) = input.title {
                let norm = normalize_title(title);
                conn.execute(
                    "UPDATE games SET title = ?2, normalized_title = ?3 WHERE id = ?1",
                    params![input.id, title, norm],
                )
                .map_err(|e| e.to_string())?;
            }
            if let Some(ref p) = input.install_path {
                conn.execute(
                    "UPDATE games SET install_path = ?2, is_installed = 1 WHERE id = ?1",
                    params![input.id, p],
                )
                .map_err(|e| e.to_string())?;
            }
            if let Some(ref exe) = input.executable_path {
                conn.execute(
                    "UPDATE games SET executable_path = ?2 WHERE id = ?1",
                    params![input.id, exe],
                )
                .map_err(|e| e.to_string())?;
            }
            if let Some(ref uri) = input.launch_uri {
                conn.execute(
                    "UPDATE games SET launch_uri = ?2 WHERE id = ?1",
                    params![input.id, uri],
                )
                .map_err(|e| e.to_string())?;
            }
            if let Some(fav) = input.favorite {
                conn.execute(
                    "UPDATE games SET favorite = ?2 WHERE id = ?1",
                    params![input.id, if fav { 1 } else { 0 }],
                )
                .map_err(|e| e.to_string())?;
            }
            if let Some(hidden) = input.hidden {
                conn.execute(
                    "UPDATE games SET hidden = ?2 WHERE id = ?1",
                    params![input.id, if hidden { 1 } else { 0 }],
                )
                .map_err(|e| e.to_string())?;
            }
            if let Some(ref notes) = input.notes {
                conn.execute(
                    "UPDATE games SET notes = ?2 WHERE id = ?1",
                    params![input.id, notes],
                )
                .map_err(|e| e.to_string())?;
            }
            if let Some(pt) = input.playtime_seconds {
                conn.execute(
                    "UPDATE games SET playtime_seconds = ?2 WHERE id = ?1",
                    params![input.id, pt.max(0)],
                )
                .map_err(|e| e.to_string())?;
            }

            conn.execute(
                "INSERT OR IGNORE INTO game_metadata (game_id) VALUES (?1)",
                params![input.id],
            )
            .map_err(|e| e.to_string())?;

            if input.cover_url.is_some()
                || input.hero_url.is_some()
                || input.logo_url.is_some()
                || input.metacritic_score.is_some()
                || input.hltb_main_hours.is_some()
                || input.hltb_extra_hours.is_some()
                || input.hltb_completionist_hours.is_some()
                || input.summary.is_some()
            {
                let now = Utc::now().to_rfc3339();
                conn.execute(
                    r#"
                    UPDATE game_metadata SET
                        cover_url = COALESCE(?2, cover_url),
                        hero_url = COALESCE(?3, hero_url),
                        logo_url = COALESCE(?4, logo_url),
                        metacritic_score = COALESCE(?5, metacritic_score),
                        hltb_main_hours = COALESCE(?6, hltb_main_hours),
                        hltb_extra_hours = COALESCE(?7, hltb_extra_hours),
                        hltb_completionist_hours = COALESCE(?8, hltb_completionist_hours),
                        summary = COALESCE(?9, summary),
                        updated_at = ?10
                    WHERE game_id = ?1
                    "#,
                    params![
                        input.id,
                        input.cover_url,
                        input.hero_url,
                        input.logo_url,
                        input.metacritic_score,
                        input.hltb_main_hours,
                        input.hltb_extra_hours,
                        input.hltb_completionist_hours,
                        input.summary,
                        now,
                    ],
                )
                .map_err(|e| e.to_string())?;
            }
        }

        self.get_game(&input.id)?
            .ok_or_else(|| "Oyun bulunamadı".to_string())
    }

    pub fn upsert_metadata(&self, game_id: &str, meta: &GameMetadata) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let genres_json = serde_json::to_string(&meta.genres).unwrap_or_else(|_| "[]".into());
        let now = Utc::now().to_rfc3339();

        conn.execute(
            "INSERT OR IGNORE INTO game_metadata (game_id) VALUES (?1)",
            params![game_id],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            r#"
            UPDATE game_metadata SET
                steamgriddb_id = COALESCE(?2, steamgriddb_id),
                igdb_id = COALESCE(?3, igdb_id),
                cover_url = CASE WHEN artwork_locked = 1 THEN cover_url ELSE COALESCE(?4, cover_url) END,
                cover_local_path = CASE
                    WHEN artwork_locked = 1 THEN cover_local_path
                    WHEN ?5 IS NOT NULL THEN ?5
                    WHEN ?4 IS NOT NULL AND cover_url IS NOT NULL AND ?4 != cover_url THEN NULL
                    ELSE cover_local_path
                END,
                hero_url = CASE WHEN artwork_locked = 1 THEN hero_url ELSE COALESCE(?6, hero_url) END,
                hero_local_path = CASE
                    WHEN artwork_locked = 1 THEN hero_local_path
                    WHEN ?7 IS NOT NULL THEN ?7
                    WHEN ?6 IS NOT NULL AND hero_url IS NOT NULL AND ?6 != hero_url THEN NULL
                    ELSE hero_local_path
                END,
                logo_url = CASE WHEN artwork_locked = 1 THEN logo_url ELSE COALESCE(?8, logo_url) END,
                logo_local_path = CASE
                    WHEN artwork_locked = 1 THEN logo_local_path
                    WHEN ?9 IS NOT NULL THEN ?9
                    WHEN ?8 IS NOT NULL AND logo_url IS NOT NULL AND ?8 != logo_url THEN NULL
                    ELSE logo_local_path
                END,
                metacritic_score = COALESCE(?10, metacritic_score),
                metacritic_url = COALESCE(?11, metacritic_url),
                hltb_main_hours = COALESCE(?12, hltb_main_hours),
                hltb_extra_hours = COALESCE(?13, hltb_extra_hours),
                hltb_completionist_hours = COALESCE(?14, hltb_completionist_hours),
                summary = COALESCE(?15, summary),
                genres_json = CASE WHEN ?16 != '[]' THEN ?16 ELSE genres_json END,
                release_date = COALESCE(?17, release_date),
                developer = COALESCE(?18, developer),
                estimated_size_bytes = COALESCE(?19, estimated_size_bytes),
                updated_at = ?20
            WHERE game_id = ?1
            "#,
            params![
                game_id,
                meta.steamgriddb_id,
                meta.igdb_id,
                meta.cover_url,
                meta.cover_local_path,
                meta.hero_url,
                meta.hero_local_path,
                meta.logo_url,
                meta.logo_local_path,
                meta.metacritic_score,
                meta.metacritic_url,
                meta.hltb_main_hours,
                meta.hltb_extra_hours,
                meta.hltb_completionist_hours,
                meta.summary,
                genres_json,
                meta.release_date,
                meta.developer,
                meta.estimated_size_bytes,
                now,
            ],
        )
        .map_err(|e| e.to_string())?;

        Ok(())
    }

    /// Explicitly sets user-selected artwork (from the 1-click Visual Artwork Picker or local file)
    /// and optionally locks it (`artwork_locked = 1`) so future background scans never overwrite it.
    pub fn set_custom_artwork(
        &self,
        game_id: &str,
        cover_url: Option<String>,
        cover_local_path: Option<String>,
        hero_url: Option<String>,
        hero_local_path: Option<String>,
        logo_url: Option<String>,
        logo_local_path: Option<String>,
        replace_cover: bool,
        replace_hero: bool,
        replace_logo: bool,
        locked: bool,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT OR IGNORE INTO game_metadata (game_id) VALUES (?1)",
            params![game_id],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            r#"
            UPDATE game_metadata SET
                cover_url = CASE WHEN ?8 = 1 THEN ?2 ELSE cover_url END,
                cover_local_path = CASE WHEN ?8 = 1 THEN ?3 ELSE cover_local_path END,
                hero_url = CASE WHEN ?9 = 1 THEN ?4 ELSE hero_url END,
                hero_local_path = CASE WHEN ?9 = 1 THEN ?5 ELSE hero_local_path END,
                logo_url = CASE WHEN ?10 = 1 THEN ?6 ELSE logo_url END,
                logo_local_path = CASE WHEN ?10 = 1 THEN ?7 ELSE logo_local_path END,
                artwork_locked = ?11,
                updated_at = ?12
            WHERE game_id = ?1
            "#,
            params![
                game_id,
                cover_url,
                cover_local_path,
                hero_url,
                hero_local_path,
                logo_url,
                logo_local_path,
                if replace_cover { 1 } else { 0 },
                if replace_hero { 1 } else { 0 },
                if replace_logo { 1 } else { 0 },
                if locked { 1 } else { 0 },
                now,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn set_artwork_locked(&self, game_id: &str, locked: bool) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        conn.execute(
            "INSERT OR IGNORE INTO game_metadata (game_id) VALUES (?1)",
            params![game_id],
        )
        .map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE game_metadata SET artwork_locked = ?2 WHERE game_id = ?1",
            params![game_id, if locked { 1 } else { 0 }],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Saves initial artwork URLs discovered by local/cloud scanners WITHOUT setting `updated_at`,
    /// so one-time HLTB / Metacritic / SteamGridDB enrichment still runs once for brand-new games.
    pub fn upsert_initial_metadata(&self, game_id: &str, meta: &GameMetadata) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let genres_json = serde_json::to_string(&meta.genres).unwrap_or_else(|_| "[]".into());

        conn.execute(
            "INSERT OR IGNORE INTO game_metadata (game_id) VALUES (?1)",
            params![game_id],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            r#"
            UPDATE game_metadata SET
                cover_url = COALESCE(cover_url, ?2),
                hero_url = COALESCE(hero_url, ?3),
                logo_url = COALESCE(logo_url, ?4),
                summary = COALESCE(summary, ?5),
                genres_json = CASE WHEN genres_json = '[]' AND ?6 != '[]' THEN ?6 ELSE genres_json END,
                release_date = COALESCE(release_date, ?7),
                developer = COALESCE(developer, ?8),
                estimated_size_bytes = COALESCE(estimated_size_bytes, ?9)
            WHERE game_id = ?1
            "#,
            params![
                game_id,
                meta.cover_url,
                meta.hero_url,
                meta.logo_url,
                meta.summary,
                genres_json,
                meta.release_date,
                meta.developer,
                meta.estimated_size_bytes,
            ],
        )
        .map_err(|e| e.to_string())?;

        Ok(())
    }

    /// Returns a map of lowercase `install_path -> disk_size_bytes` for already-cached games,
    /// so incremental manifest checks never re-walk huge game folders on startup.
    pub fn known_installed_size_map(&self) -> Result<std::collections::HashMap<String, i64>, String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT install_path, disk_size_bytes FROM games WHERE install_path IS NOT NULL AND disk_size_bytes IS NOT NULL AND disk_size_bytes > 0",
            )
            .map_err(|e| e.to_string())?;
        let mut map = std::collections::HashMap::new();
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
            .map_err(|e| e.to_string())?;
        for row in rows.flatten() {
            let key = row.0.trim_end_matches(['\\', '/']).to_lowercase();
            map.insert(key, row.1);
        }
        Ok(map)
    }

    /// Authoritatively reconciles SQLite against the fresh set of installed game IDs returned by
    /// all platform scanners (`steam`, `epic`, `gog`, `xbox`, `riot`, `ubisoft`, `ea`, `battlenet`).
    ///
    /// Industry-standard (Playnite / Heroic) behavior:
    /// - Never relies solely on `Path::is_dir()` for managed platforms (which gets fooled by leftover
    ///   mod/save folders after Steam/Epic/Xbox uninstalls!).
    /// - If a managed platform has a connected cloud account in `accounts`, uninstalled games stay
    ///   in the library with `is_installed = 0` and cleared `install_path` / `executable_path` / `disk_size_bytes`.
    /// - If NO cloud account is connected for that platform (local-only library), uninstalled games
    ///   are removed cleanly from `games` WITHOUT adding them to `dismissed_games` (so reinstalling
    ///   them later restores them automatically).
    /// - For `custom` games, checks that both `install_path` and `executable_path` still exist on disk.
    pub fn reconcile_removed_installs(
        &self,
        active_installed_ids: &std::collections::HashSet<String>,
    ) -> Result<usize, String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;

        let mut acc_stmt = conn
            .prepare("SELECT provider FROM accounts")
            .map_err(|e| e.to_string())?;
        let connected_providers: std::collections::HashSet<String> = acc_stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .flatten()
            .map(|p| p.to_lowercase())
            .collect();
        drop(acc_stmt);

        let mut stmt = conn
            .prepare(
                "SELECT id, source, install_path, executable_path, is_installed, disk_size_bytes FROM games",
            )
            .map_err(|e| e.to_string())?;
        let rows: Vec<(String, String, Option<String>, Option<String>, i64, Option<i64>)> = stmt
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })
            .map_err(|e| e.to_string())?
            .flatten()
            .collect();
        drop(stmt);

        let mut changed = 0usize;
        for (id, source, install_path, executable_path, is_installed, disk_size_bytes) in rows {
            let src_lower = source.to_lowercase();

            if src_lower == "custom" {
                let folder_missing = match install_path.as_deref().map(str::trim) {
                    Some(p) if !p.is_empty() => !std::path::Path::new(p).is_dir(),
                    _ => true,
                };
                let exe_missing = match executable_path.as_deref().map(str::trim) {
                    Some(e) if !e.is_empty() => !std::path::Path::new(e).exists(),
                    _ => false,
                };
                if folder_missing || exe_missing {
                    conn.execute("DELETE FROM games WHERE id = ?1", params![id])
                        .map_err(|e| e.to_string())?;
                    changed += 1;
                }
                continue;
            }

            // Managed platform game (`steam`, `epic`, `gog`, `xbox`, `riot`, `ubisoft`, `ea`, `battlenet`)
            if active_installed_ids.contains(&id) {
                continue;
            }

            let has_cloud_account = connected_providers.contains(&src_lower);
            if has_cloud_account {
                // Keep cloud-owned game in library, but mark uninstalled and clear stale local disk size/paths
                if is_installed != 0
                    || install_path.is_some()
                    || executable_path.is_some()
                    || disk_size_bytes.is_some()
                {
                    conn.execute(
                        "UPDATE games SET is_installed = 0, install_path = NULL, executable_path = NULL, disk_size_bytes = NULL WHERE id = ?1",
                        params![id],
                    )
                    .map_err(|e| e.to_string())?;
                    if is_installed != 0 {
                        changed += 1;
                    }
                }
            } else {
                // Local-only platform (no cloud account linked): remove uninstalled game cleanly
                // without marking it dismissed, so reinstalling later adds it right back.
                conn.execute("DELETE FROM games WHERE id = ?1", params![id])
                    .map_err(|e| e.to_string())?;
                changed += 1;
            }
        }

        Ok(changed)
    }

    /// Legacy disk-only helper retained for compatibility; delegates to checking missing folders/exes.
    #[allow(dead_code)]
    pub fn mark_removed_installs_offline(&self) -> Result<usize, String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let mut stmt = conn
            .prepare("SELECT id, source, install_path, executable_path FROM games WHERE is_installed = 1")
            .map_err(|e| e.to_string())?;
        let candidates: Vec<(String, String, Option<String>, Option<String>)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .map_err(|e| e.to_string())?
            .flatten()
            .collect();
        drop(stmt);

        let mut flipped = 0usize;
        for (id, source, install_path, executable_path) in candidates {
            let folder_missing = match install_path.as_deref().map(str::trim) {
                Some(p) if !p.is_empty() => !std::path::Path::new(p).is_dir(),
                _ => true,
            };
            let exe_missing = if source == "steam" {
                false
            } else {
                match executable_path.as_deref().map(str::trim) {
                    Some(e) if !e.is_empty() => !std::path::Path::new(e).exists(),
                    _ => false,
                }
            };

            if folder_missing || exe_missing {
                conn.execute(
                    "UPDATE games SET is_installed = 0, disk_size_bytes = NULL WHERE id = ?1",
                    params![id],
                )
                .map_err(|e| e.to_string())?;
                flipped += 1;
            }
        }
        Ok(flipped)
    }

    /// Applies authoritative playtime (in seconds) and optional last-played timestamp
    /// directly from an official platform (Steam, Epic Games, GOG) instead of local guesswork.
    pub fn apply_platform_playtime(
        &self,
        source: &str,
        external_id: &str,
        playtime_seconds: i64,
        last_played_at: Option<&str>,
    ) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let clean_secs = playtime_seconds.max(0);
        // Only record last_played_at when the platform confirms real playtime (> 0s)
        let effective_last_played = if clean_secs > 0 { last_played_at } else { None };
        let changed = conn
            .execute(
                r#"
                UPDATE games SET
                    playtime_seconds = ?3,
                    last_played_at = CASE
                        WHEN ?3 = 0 THEN NULL
                        ELSE COALESCE(?4, last_played_at)
                    END
                WHERE source = ?1 AND lower(external_id) = lower(?2)
                "#,
                params![source, external_id, clean_secs, effective_last_played],
            )
            .map_err(|e| e.to_string())?;
        Ok(changed > 0)
    }

    /// Monotonically updates playtime (`MAX(playtime_seconds, new_secs)`) so cloud syncs
    /// returning 0 or stale stats never overwrite higher locally tracked playtime.
    pub fn apply_platform_playtime_max(
        &self,
        source: &str,
        external_id: &str,
        playtime_seconds: i64,
        last_played_at: Option<&str>,
    ) -> Result<bool, String> {
        let clean_secs = playtime_seconds.max(0);
        if clean_secs == 0 && last_played_at.is_none() {
            return Ok(false);
        }
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let effective_last_played = if clean_secs > 0 { last_played_at } else { None };
        let changed = conn
            .execute(
                r#"
                UPDATE games SET
                    playtime_seconds = MAX(playtime_seconds, ?3),
                    last_played_at = COALESCE(?4, last_played_at)
                WHERE source = ?1 AND lower(external_id) = lower(?2)
                "#,
                params![source, external_id, clean_secs, effective_last_played],
            )
            .map_err(|e| e.to_string())?;
        Ok(changed > 0)
    }

    /// Cleans up bogus/accidental "played" timestamps on games with < 60 seconds of recorded time
    /// (for example from earlier builds where clicking YÜKLE / AÇ started a brief local session).
    pub fn sanitize_false_playtime_records(&self) -> Result<usize, String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let _ = conn.execute("DELETE FROM play_sessions WHERE duration_seconds < 60", []);
        let cleaned = conn
            .execute(
                r#"
                UPDATE games
                SET playtime_seconds = 0, last_played_at = NULL
                WHERE playtime_seconds < 60 AND last_played_at IS NOT NULL
                "#,
                [],
            )
            .map_err(|e| e.to_string())?;
        Ok(cleaned)
    }

    /// Merges any uninstalled Epic/Steam duplicate with the exact same `normalized_title` into a newly
    /// discovered installed Ubisoft Connect game (preserving favorite, playtime & artwork while eliminating duplicate cards).
    pub fn merge_uninstalled_duplicate_into(
        &self,
        installed_id: &str,
        normalized_title: &str,
    ) -> Result<usize, String> {
        if normalized_title.is_empty() {
            return Ok(0);
        }
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, favorite, playtime_seconds, last_played_at FROM games WHERE id != ?1 AND is_installed = 0 AND normalized_title = ?2 AND source IN ('epic', 'steam')",
            )
            .map_err(|e| e.to_string())?;
        let dups: Vec<(String, i64, i64, Option<String>)> = stmt
            .query_map(params![installed_id, normalized_title], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .map_err(|e| e.to_string())?
            .flatten()
            .collect();
        drop(stmt);

        let mut merged = 0usize;
        for (dup_id, fav, pt, last_played) in dups {
            let _ = conn.execute(
                r#"
                UPDATE games SET
                    favorite = MAX(favorite, ?2),
                    playtime_seconds = MAX(playtime_seconds, ?3),
                    last_played_at = COALESCE(last_played_at, ?4)
                WHERE id = ?1
                "#,
                params![installed_id, fav, pt, last_played],
            );
            // Copy over any existing artwork/summary/scores from the cloud duplicate if missing
            let _ = conn.execute(
                r#"
                UPDATE game_metadata SET
                    cover_url = COALESCE(cover_url, (SELECT cover_url FROM game_metadata WHERE game_id = ?2)),
                    hero_url = COALESCE(hero_url, (SELECT hero_url FROM game_metadata WHERE game_id = ?2)),
                    logo_url = COALESCE(logo_url, (SELECT logo_url FROM game_metadata WHERE game_id = ?2)),
                    summary = COALESCE(summary, (SELECT summary FROM game_metadata WHERE game_id = ?2)),
                    developer = COALESCE(developer, (SELECT developer FROM game_metadata WHERE game_id = ?2)),
                    metacritic_score = COALESCE(metacritic_score, (SELECT metacritic_score FROM game_metadata WHERE game_id = ?2)),
                    hltb_main_hours = COALESCE(hltb_main_hours, (SELECT hltb_main_hours FROM game_metadata WHERE game_id = ?2)),
                    hltb_extra_hours = COALESCE(hltb_extra_hours, (SELECT hltb_extra_hours FROM game_metadata WHERE game_id = ?2)),
                    hltb_completionist_hours = COALESCE(hltb_completionist_hours, (SELECT hltb_completionist_hours FROM game_metadata WHERE game_id = ?2))
                WHERE game_id = ?1
                "#,
                params![installed_id, dup_id],
            );
            let _ = conn.execute("DELETE FROM games WHERE id = ?1", params![dup_id]);
            merged += 1;
        }
        Ok(merged)
    }

    pub fn update_disk_size(&self, game_id: &str, bytes: i64) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        conn.execute(
            "UPDATE games SET disk_size_bytes = ?2 WHERE id = ?1",
            params![game_id, bytes],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_game(&self, game_id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;

        // Remember this game as dismissed so automatic scans do not re-add it
        let existing: Option<(String, Option<String>, Option<String>, String)> = conn
            .query_row(
                "SELECT source, external_id, install_path, normalized_title FROM games WHERE id = ?1",
                params![game_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;

        if let Some((source, external_id, install_path, normalized_title)) = existing {
            let now = Utc::now().to_rfc3339();
            let norm_path = install_path
                .as_deref()
                .map(|p| p.trim_end_matches(['\\', '/']).to_lowercase());
            conn.execute(
                "INSERT INTO dismissed_games (id, source, external_id, install_path, normalized_title, dismissed_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![Uuid::new_v4().to_string(), source, external_id, norm_path, normalized_title, now],
            )
            .map_err(|e| e.to_string())?;

            if let Some(ref p) = install_path {
                let clean = p.trim_end_matches(['\\', '/']).to_lowercase();
                let _ = conn.execute(
                    "UPDATE scan_candidates SET status = 'ignored' WHERE lower(rtrim(folder_path, '\\/')) = ?1",
                    params![clean],
                );
            }
        }

        conn.execute("DELETE FROM games WHERE id = ?1", params![game_id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn is_game_dismissed(&self, input: &NewGameInput) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let norm_title = normalize_title(&input.title);
        let norm_path = input
            .install_path
            .as_deref()
            .map(|p| p.trim_end_matches(['\\', '/']).to_lowercase());

        let count: i64 = conn
            .query_row(
                r#"
                SELECT COUNT(1) FROM dismissed_games
                WHERE (external_id IS NOT NULL AND source = ?1 AND lower(external_id) = lower(?2))
                   OR (install_path IS NOT NULL AND ?3 IS NOT NULL AND install_path = ?3)
                   OR (source = ?1 AND normalized_title = ?4)
                "#,
                params![input.source, input.external_id, norm_path, norm_title],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;

        Ok(count > 0)
    }

    pub fn clear_dismissed_games(&self) -> Result<usize, String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let removed = conn
            .execute("DELETE FROM dismissed_games", [])
            .map_err(|e| e.to_string())?;
        let _ = conn.execute(
            "UPDATE scan_candidates SET status = 'pending' WHERE status = 'ignored'",
            [],
        );
        Ok(removed)
    }

    pub fn count_dismissed_games(&self) -> Result<usize, String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let count: i64 = conn
            .query_row("SELECT COUNT(1) FROM dismissed_games", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        Ok(count.max(0) as usize)
    }

    /// Removes stale uninstalled cloud entries for a given source (such as old raw hex-ID Epic
    /// records, DLCs, or duplicates) that were not part of the latest clean catalog sync.
    pub fn purge_uninstalled_source_except(
        &self,
        source: &str,
        keep_ids: &std::collections::HashSet<String>,
    ) -> Result<usize, String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let mut stmt = conn
            .prepare("SELECT id FROM games WHERE source = ?1 AND is_installed = 0")
            .map_err(|e| e.to_string())?;
        let ids: Vec<String> = stmt
            .query_map(params![source], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        let mut deleted = 0usize;
        for id in ids {
            if !keep_ids.contains(&id) {
                conn.execute("DELETE FROM games WHERE id = ?1", params![id])
                    .map_err(|e| e.to_string())?;
                deleted += 1;
            }
        }
        Ok(deleted)
    }

    pub fn record_play_session(
        &self,
        game_id: &str,
        started_at: &str,
        ended_at: &str,
        duration_seconds: i64,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let id = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO play_sessions (id, game_id, started_at, ended_at, duration_seconds) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, game_id, started_at, ended_at, duration_seconds.max(0)],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "UPDATE games SET playtime_seconds = playtime_seconds + ?2, last_played_at = ?3 WHERE id = ?1",
            params![game_id, duration_seconds.max(0), ended_at],
        )
        .map_err(|e| e.to_string())?;

        Ok(())
    }

    pub fn list_play_sessions(&self, game_id: &str) -> Result<Vec<PlaySession>, String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let mut stmt = conn
            .prepare("SELECT id, game_id, started_at, ended_at, duration_seconds FROM play_sessions WHERE game_id = ?1 ORDER BY started_at DESC LIMIT 25")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![game_id], |r| {
                Ok(PlaySession {
                    id: r.get(0)?,
                    game_id: r.get(1)?,
                    started_at: r.get(2)?,
                    ended_at: r.get(3)?,
                    duration_seconds: r.get(4)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(rows)
    }

    pub fn upsert_scan_candidate(&self, cand: &ScanCandidate) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let signals_json = serde_json::to_string(&cand.signals).unwrap_or_else(|_| "[]".into());
        // Preserve already approved/ignored status
        conn.execute(
            r#"
            INSERT INTO scan_candidates (
                id, detected_title, folder_path, executable_path, engine_hint,
                signals_json, confidence_score, disk_size_bytes, status
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'pending')
            ON CONFLICT(folder_path) DO UPDATE SET
                detected_title = excluded.detected_title,
                executable_path = excluded.executable_path,
                engine_hint = excluded.engine_hint,
                signals_json = excluded.signals_json,
                confidence_score = excluded.confidence_score,
                disk_size_bytes = excluded.disk_size_bytes
            "#,
            params![
                cand.id,
                cand.detected_title,
                cand.folder_path,
                cand.executable_path,
                cand.engine_hint,
                signals_json,
                cand.confidence_score,
                cand.disk_size_bytes,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_scan_candidates(&self, status_filter: Option<&str>) -> Result<Vec<ScanCandidate>, String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let (sql, filter) = match status_filter {
            Some(s) => (
                "SELECT id, detected_title, folder_path, executable_path, engine_hint, signals_json, confidence_score, disk_size_bytes, status FROM scan_candidates WHERE status = ?1 ORDER BY confidence_score DESC, detected_title ASC",
                Some(s.to_string()),
            ),
            None => (
                "SELECT id, detected_title, folder_path, executable_path, engine_hint, signals_json, confidence_score, disk_size_bytes, status FROM scan_candidates ORDER BY confidence_score DESC, detected_title ASC",
                None,
            ),
        };

        let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
        let mapper = |r: &Row| -> rusqlite::Result<ScanCandidate> {
            let sjson: String = r.get(5)?;
            let signals: Vec<String> = serde_json::from_str(&sjson).unwrap_or_default();
            Ok(ScanCandidate {
                id: r.get(0)?,
                detected_title: r.get(1)?,
                folder_path: r.get(2)?,
                executable_path: r.get(3)?,
                engine_hint: r.get(4)?,
                signals,
                confidence_score: r.get(6)?,
                disk_size_bytes: r.get(7)?,
                status: r.get(8)?,
            })
        };

        let rows = if let Some(st) = filter {
            stmt.query_map(params![st], mapper)
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?
        } else {
            stmt.query_map([], mapper)
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?
        };
        Ok(rows)
    }

    pub fn set_candidate_status(&self, candidate_id: &str, status: &str) -> Result<Option<ScanCandidate>, String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        conn.execute(
            "UPDATE scan_candidates SET status = ?2 WHERE id = ?1",
            params![candidate_id, status],
        )
        .map_err(|e| e.to_string())?;

        conn.query_row(
            "SELECT id, detected_title, folder_path, executable_path, engine_hint, signals_json, confidence_score, disk_size_bytes, status FROM scan_candidates WHERE id = ?1",
            params![candidate_id],
            |r| {
                let sjson: String = r.get(5)?;
                let signals: Vec<String> = serde_json::from_str(&sjson).unwrap_or_default();
                Ok(ScanCandidate {
                    id: r.get(0)?,
                    detected_title: r.get(1)?,
                    folder_path: r.get(2)?,
                    executable_path: r.get(3)?,
                    engine_hint: r.get(4)?,
                    signals,
                    confidence_score: r.get(6)?,
                    disk_size_bytes: r.get(7)?,
                    status: r.get(8)?,
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn known_install_paths(&self) -> Result<Vec<String>, String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let mut stmt = conn
            .prepare("SELECT install_path FROM games WHERE install_path IS NOT NULL")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(rows)
    }

    /// Removes legacy generic 'custom' games or pending candidates whose path equals,
    /// is a child of, or is a parent container of a dedicated platform game's install path
    /// (e.g. old 'Content', 'Live', or 'E:\EpicGames' pointing to 'E:\EpicGames\GodofWarRagnarok').
    pub fn cleanup_misnamed_custom_under_path(&self, install_path: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let clean = install_path
            .trim()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase();
        if clean.is_empty() {
            return Ok(());
        }
        let prefix = format!("{clean}\\%");

        conn.execute(
            "DELETE FROM games WHERE source = 'custom' AND (lower(rtrim(install_path, '\\/')) = ?1 OR lower(install_path) LIKE ?2)",
            params![clean, prefix],
        )
        .map_err(|e| e.to_string())?;

        // Delete candidates that match, are nested inside, OR are parent folders of this install_path
        let mut stmt = conn
            .prepare("SELECT id, folder_path FROM scan_candidates")
            .map_err(|e| e.to_string())?;
        let cand_rows: Vec<(String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| e.to_string())?
            .flatten()
            .collect();
        drop(stmt);

        for (cid, fp) in cand_rows {
            let cf = fp
                .trim()
                .replace('/', "\\")
                .trim_end_matches('\\')
                .to_lowercase();
            if cf == clean
                || cf.starts_with(&format!("{clean}\\"))
                || clean.starts_with(&format!("{cf}\\"))
            {
                let _ = conn.execute("DELETE FROM scan_candidates WHERE id = ?1", params![cid]);
            }
        }

        Ok(())
    }

    /// Updates a game's title & normalized_title (e.g. when repairing a Steam `appid_221380`
    /// placeholder with the official Steam Store title).
    pub fn update_game_title(&self, game_id: &str, new_title: &str) -> Result<(), String> {
        let trimmed = new_title.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        let norm = normalize_title(trimmed);
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        conn.execute(
            "UPDATE games SET title = ?2, normalized_title = ?3 WHERE id = ?1",
            params![game_id, trimmed, norm],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Checks whether an installed game with the same `normalized_title` already exists on
    /// a different store (prevents uninstalled Xbox/cloud ghost duplicates of Steam/Epic games).
    pub fn has_installed_title_on_other_source(
        &self,
        source: &str,
        normalized_title: &str,
    ) -> Result<bool, String> {
        if normalized_title.is_empty() {
            return Ok(false);
        }
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(1) FROM games WHERE is_installed = 1 AND source != ?1 AND normalized_title = ?2",
                params![source, normalized_title],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        Ok(count > 0)
    }

    /// Recomputes `normalized_title` for all existing games (after normalization rule upgrades)
    /// and purges previously polluted uninstalled Xbox Game Bar Win32 rows (`ms-xbox://` / numeric ID)
    /// and unowned Ubisoft catalog leaks when local ownership file is present.
    pub fn cleanup_invalid_library_and_candidates(&self) -> Result<usize, String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let mut removed = 0usize;

        // 0. Re-normalize existing rows cleanly when `normalize_title` improves
        {
            let mut stmt = conn
                .prepare("SELECT id, title, normalized_title FROM games")
                .map_err(|e| e.to_string())?;
            let all_titles: Vec<(String, String, String)> = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .map_err(|e| e.to_string())?
                .flatten()
                .collect();
            drop(stmt);
            for (id, title, old_norm) in all_titles {
                let new_norm = normalize_title(&title);
                if new_norm != old_norm && !new_norm.is_empty() {
                    let _ = conn.execute(
                        "UPDATE games SET normalized_title = ?2 WHERE id = ?1",
                        params![id, new_norm],
                    );
                }
            }
        }

        // 0b. Purge legacy polluted uninstalled Xbox Game Bar Win32 rows (`launch_uri = 'ms-xbox://'`
        //     or numeric-only `external_id` with no PFN) and non-game Xbox system/launcher apps
        if let Ok(n) = conn.execute(
            "DELETE FROM games WHERE source = 'xbox' AND is_installed = 0 AND (launch_uri = 'ms-xbox://' OR (external_id IS NOT NULL AND external_id NOT LIKE '%.%') OR lower(external_id) IN ('microsoft.microsoftsolitairecollection', 'microsoft.4297127d64ec6'))",
            [],
        ) {
            removed += n;
        }
        let _ = conn.execute(
            "UPDATE games SET launch_uri = NULL WHERE source = 'xbox' AND launch_uri = 'ms-windows-store://pdp/?ProductId=000000000000'",
            [],
        );

        // 0c. Purge previously leaked unowned Ubisoft catalog rows using local `cache\ownership\*`
        if let Some(owned_ids) = crate::integrations::ubisoft_api::load_local_owned_ubisoft_ids() {
            let mut stmt = conn
                .prepare("SELECT id, title, external_id FROM games WHERE source = 'ubisoft' AND is_installed = 0")
                .map_err(|e| e.to_string())?;
            let ubi_rows: Vec<(String, String, Option<String>)> = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .map_err(|e| e.to_string())?
                .flatten()
                .collect();
            drop(stmt);

            for (id, title, ext_id) in ubi_rows {
                let parsed_id = ext_id.as_deref().and_then(|s| s.parse::<u32>().ok());
                let is_owned = parsed_id.map(|uid| owned_ids.contains(&uid)).unwrap_or(false);
                if !is_owned || crate::integrations::ubisoft_api::is_ubisoft_non_game_title(&title) {
                    if conn
                        .execute("DELETE FROM games WHERE id = ?1", params![id])
                        .is_ok()
                    {
                        removed += 1;
                    }
                }
            }
        }

        // 1. Prune invalid installed Epic entries (EOS, BonusContent, incomplete no-exe folders)
        let mut stmt = conn
            .prepare(
                "SELECT id, title, install_path, executable_path FROM games WHERE source = 'epic' AND is_installed = 1",
            )
            .map_err(|e| e.to_string())?;
        let epic_rows: Vec<(String, String, Option<String>, Option<String>)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .map_err(|e| e.to_string())?
            .flatten()
            .collect();
        drop(stmt);

        for (id, title, install_path, exe_path) in epic_rows {
            let exe_str = exe_path.as_deref().unwrap_or("").trim().to_lowercase();
            let path_str = install_path.as_deref().unwrap_or("").trim().to_lowercase();
            let invalid_exe = exe_str.is_empty()
                || exe_str.contains("eosoverlay")
                || exe_str.contains("epicgameslauncher")
                || exe_str.ends_with("here.bat");
            let invalid_name = crate::scanners::epic::is_epic_non_game_name(&title)
                || path_str.contains("\\epic online services")
                || path_str.contains("bonuscontent");
            if invalid_exe || invalid_name {
                if conn
                    .execute("DELETE FROM games WHERE id = ?1", params![id])
                    .is_ok()
                {
                    removed += 1;
                }
            }
        }

        // 2. Prune invalid installed Xbox DLC entries (MicrosoftGame.config with MainPackageDependency / no ExecutableList)
        let mut stmt = conn
            .prepare("SELECT id, install_path FROM games WHERE source = 'xbox' AND is_installed = 1 AND install_path IS NOT NULL")
            .map_err(|e| e.to_string())?;
        let xbox_rows: Vec<(String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| e.to_string())?
            .flatten()
            .collect();
        drop(stmt);

        for (id, path_str) in xbox_rows {
            if crate::scanners::xbox::is_xbox_dlc_install_dir(std::path::Path::new(&path_str)) {
                if conn
                    .execute("DELETE FROM games WHERE id = ?1", params![id])
                    .is_ok()
                {
                    removed += 1;
                }
            }
        }

        // 3. Prune stale, blacklisted, container, or already-covered `scan_candidates`
        let mut stmt = conn
            .prepare("SELECT install_path FROM games WHERE install_path IS NOT NULL")
            .map_err(|e| e.to_string())?;
        let known_paths: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .flatten()
            .map(|p| {
                p.trim()
                    .replace('/', "\\")
                    .trim_end_matches('\\')
                    .to_lowercase()
            })
            .filter(|p| !p.is_empty())
            .collect();
        drop(stmt);

        let mut stmt = conn
            .prepare("SELECT id, folder_path, executable_path FROM scan_candidates")
            .map_err(|e| e.to_string())?;
        let cand_rows: Vec<(String, String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(|e| e.to_string())?
            .flatten()
            .collect();
        drop(stmt);

        for (cid, folder_path, exe_path) in cand_rows {
            let norm_folder = folder_path
                .trim()
                .replace('/', "\\")
                .trim_end_matches('\\')
                .to_lowercase();
            let fp = std::path::Path::new(&folder_path);
            let ep = std::path::Path::new(&exe_path);

            let overlaps_known = known_paths.iter().any(|k| {
                norm_folder == *k
                    || norm_folder.starts_with(&format!("{k}\\"))
                    || k.starts_with(&format!("{norm_folder}\\"))
            });
            let bad_folder = crate::scanners::generic::is_container_or_blacklisted_folder(fp)
                || crate::scanners::generic::is_excluded_exe_path(ep)
                || !fp.is_dir();

            if overlaps_known || bad_folder {
                if conn
                    .execute("DELETE FROM scan_candidates WHERE id = ?1", params![cid])
                    .is_ok()
                {
                    removed += 1;
                }
            }
        }

        Ok(removed)
    }

    pub fn upsert_account(&self, account: &ConnectedAccount) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        conn.execute(
            r#"
            INSERT INTO accounts (provider, account_id, display_name, avatar_url, connected_at, last_synced_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6)
            ON CONFLICT(provider) DO UPDATE SET
                account_id = excluded.account_id,
                display_name = excluded.display_name,
                avatar_url = COALESCE(excluded.avatar_url, accounts.avatar_url),
                last_synced_at = excluded.last_synced_at
            "#,
            params![
                account.provider,
                account.account_id,
                account.display_name,
                account.avatar_url,
                account.connected_at,
                account.last_synced_at,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_accounts(&self) -> Result<Vec<ConnectedAccount>, String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        let mut stmt = conn
            .prepare("SELECT provider, account_id, display_name, avatar_url, connected_at, last_synced_at FROM accounts ORDER BY provider ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(ConnectedAccount {
                    provider: r.get(0)?,
                    account_id: r.get(1)?,
                    display_name: r.get(2)?,
                    avatar_url: r.get(3)?,
                    connected_at: r.get(4)?,
                    last_synced_at: r.get(5)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(rows)
    }

    pub fn remove_account(&self, provider: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        conn.execute("DELETE FROM accounts WHERE provider = ?1", params![provider])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        conn.execute(
            "INSERT INTO app_settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>, String> {
        let conn = self.conn.lock().map_err(|_| "DB kilidi alınamadı".to_string())?;
        conn.query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            params![key],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn get_window_behavior_settings(&self) -> Result<WindowBehaviorSettings, String> {
        let close_action = match self
            .get_setting("window.close_action")?
            .as_deref()
            .map(str::trim)
        {
            Some("tray") => "tray".to_string(),
            _ => "exit".to_string(),
        };
        let minimize_to_tray = matches!(
            self.get_setting("window.minimize_to_tray")?
                .as_deref()
                .map(str::trim),
            Some("true" | "1")
        );
        Ok(WindowBehaviorSettings {
            close_action,
            minimize_to_tray,
        })
    }

    pub fn save_window_behavior_settings(
        &self,
        settings: &WindowBehaviorSettings,
    ) -> Result<WindowBehaviorSettings, String> {
        let normalized = WindowBehaviorSettings {
            close_action: if settings.close_action.trim() == "tray" {
                "tray".to_string()
            } else {
                "exit".to_string()
            },
            minimize_to_tray: settings.minimize_to_tray,
        };
        self.set_setting("window.close_action", &normalized.close_action)?;
        self.set_setting(
            "window.minimize_to_tray",
            if normalized.minimize_to_tray {
                "true"
            } else {
                "false"
            },
        )?;
        Ok(normalized)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_window_behavior_settings_roundtrip() {
        let db = Database::init_in_memory().unwrap();
        let initial = db.get_window_behavior_settings().unwrap();
        assert_eq!(initial.close_action, "exit");
        assert!(!initial.minimize_to_tray);

        let saved = db
            .save_window_behavior_settings(&WindowBehaviorSettings {
                close_action: "tray".into(),
                minimize_to_tray: true,
            })
            .unwrap();
        assert_eq!(saved.close_action, "tray");
        assert!(saved.minimize_to_tray);

        let reloaded = db.get_window_behavior_settings().unwrap();
        assert_eq!(reloaded, saved);

        let sanitized = db
            .save_window_behavior_settings(&WindowBehaviorSettings {
                close_action: "invalid_value".into(),
                minimize_to_tray: false,
            })
            .unwrap();
        assert_eq!(sanitized.close_action, "exit");
        assert!(!sanitized.minimize_to_tray);
    }

    #[test]
    fn test_upsert_and_merge_game() {
        let db = Database::init_in_memory().unwrap();
        let (id1, inserted) = db
            .upsert_game(&NewGameInput {
                title: "The Witcher 3: Wild Hunt".into(),
                source: "steam".into(),
                external_id: Some("292030".into()),
                install_path: Some(r"C:\Games\Witcher3".into()),
                executable_path: None,
                launch_uri: Some("steam://rungameid/292030".into()),
                is_installed: true,
                disk_size_bytes: Some(50_000_000_000),
                playtime_seconds: 1200,
                last_played_at: None,
            })
            .unwrap();
        assert!(inserted);

        let (id2, inserted2) = db
            .upsert_game(&NewGameInput {
                title: "The Witcher 3: Wild Hunt".into(),
                source: "steam".into(),
                external_id: Some("292030".into()),
                install_path: None,
                executable_path: None,
                launch_uri: None,
                is_installed: false,
                disk_size_bytes: None,
                playtime_seconds: 7200,
                last_played_at: None,
            })
            .unwrap();
        assert!(!inserted2);
        assert_eq!(id1, id2);

        let game = db.get_game(&id1).unwrap().unwrap();
        assert!(game.is_installed);
        assert_eq!(game.playtime_seconds, 7200);
        assert_eq!(game.disk_size_bytes, Some(50_000_000_000));
    }

    #[test]
    fn test_cleanup_invalid_library_and_candidates() {
        let db = Database::init_in_memory().unwrap();

        // Real installed Epic game
        db.upsert_game(&NewGameInput {
            title: "God of War Ragnarök".into(),
            source: "epic".into(),
            external_id: Some("456afef39a4c4cbbb6b17e92201443d7".into()),
            install_path: Some(r"E:\EpicGames\GodofWarRagnarok".into()),
            executable_path: Some(r"E:\EpicGames\GodofWarRagnarok\GoWR.exe".into()),
            launch_uri: Some("com.epicgames.launcher://apps/456afef39a4c4cbbb6b17e92201443d7".into()),
            is_installed: true,
            disk_size_bytes: None,
            playtime_seconds: 0,
            last_played_at: None,
        })
        .unwrap();

        // Junk Epic entries from older scanner versions
        db.upsert_game(&NewGameInput {
            title: "Epic Online Services".into(),
            source: "epic".into(),
            external_id: Some("epic online services".into()),
            install_path: Some(r"C:\Program Files (x86)\Epic Games\Epic Online Services".into()),
            executable_path: Some(r"C:\Program Files (x86)\Epic Games\Epic Online Services\EOSOverlayRenderer-Win64-Shipping.exe".into()),
            launch_uri: None,
            is_installed: true,
            disk_size_bytes: None,
            playtime_seconds: 0,
            last_played_at: None,
        })
        .unwrap();
        db.upsert_game(&NewGameInput {
            title: "CP 2077Bonus Content".into(),
            source: "epic".into(),
            external_id: Some("cp2077bonuscontent".into()),
            install_path: Some(r"C:\Users\akyil\Epic Games\CP2077BonusContent".into()),
            executable_path: None,
            launch_uri: None,
            is_installed: true,
            disk_size_bytes: None,
            playtime_seconds: 0,
            last_played_at: None,
        })
        .unwrap();

        // Stale parent-container candidate `E:\EpicGames` pointing to GoWR.exe
        db.upsert_scan_candidate(&ScanCandidate {
            id: Uuid::new_v4().to_string(),
            detected_title: "Epic Games".into(),
            folder_path: r"E:\EpicGames".into(),
            executable_path: r"E:\EpicGames\GodofWarRagnarok\GoWR.exe".into(),
            engine_hint: "Bağımsız Oyun".into(),
            signals: vec![],
            confidence_score: 100,
            disk_size_bytes: 0,
            status: "pending".into(),
        })
        .unwrap();

        let removed = db.cleanup_invalid_library_and_candidates().unwrap();
        assert!(removed >= 3);

        let games = db.list_games(true).unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].title, "God of War Ragnarök");

        let cands = db.list_scan_candidates(None).unwrap();
        assert!(cands.is_empty());
    }

    #[test]
    fn test_reconcile_removed_installs_local_vs_cloud() {
        let db = Database::init_in_memory().unwrap();

        // Connect ONLY Epic cloud account (Steam has NO cloud account connected)
        db.upsert_account(&ConnectedAccount {
            provider: "epic".into(),
            account_id: "epic_u1".into(),
            display_name: "Tester".into(),
            avatar_url: None,
            connected_at: Utc::now().to_rfc3339(),
            last_synced_at: None,
        })
        .unwrap();

        // Installed Steam game that stays installed
        let (steam_kept, _) = db
            .upsert_game(&NewGameInput {
                title: "DOOM".into(),
                source: "steam".into(),
                external_id: Some("379720".into()),
                install_path: Some(r"E:\SteamLibrary\steamapps\common\DOOM".into()),
                executable_path: None,
                launch_uri: Some("steam://rungameid/379720".into()),
                is_installed: true,
                disk_size_bytes: Some(70_000_000_000),
                playtime_seconds: 0,
                last_played_at: None,
            })
            .unwrap();

        // Uninstalled Steam game (even if leftover folder still exists on disk — not in active set!)
        let (_steam_removed, _) = db
            .upsert_game(&NewGameInput {
                title: "Mount & Blade II: Bannerlord".into(),
                source: "steam".into(),
                external_id: Some("261550".into()),
                install_path: Some(r"E:\SteamLibrary\steamapps\common\Mount & Blade II Bannerlord".into()),
                executable_path: None,
                launch_uri: Some("steam://rungameid/261550".into()),
                is_installed: true,
                disk_size_bytes: Some(50_000_000_000),
                playtime_seconds: 0,
                last_played_at: None,
            })
            .unwrap();

        // Uninstalled Epic game (Epic cloud account IS connected -> keep as uninstalled, clear disk size!)
        let (epic_removed, _) = db
            .upsert_game(&NewGameInput {
                title: "Alan Wake 2".into(),
                source: "epic".into(),
                external_id: Some("alanwake2".into()),
                install_path: Some(r"C:\Epic\AlanWake2".into()),
                executable_path: Some(r"C:\Epic\AlanWake2\AlanWake2.exe".into()),
                launch_uri: Some("com.epicgames.launcher://apps/alanwake2".into()),
                is_installed: true,
                disk_size_bytes: Some(90_000_000_000),
                playtime_seconds: 3600,
                last_played_at: None,
            })
            .unwrap();

        let mut active = std::collections::HashSet::new();
        active.insert(steam_kept.clone());

        let changed = db.reconcile_removed_installs(&active).unwrap();
        assert_eq!(changed, 2);

        let games = db.list_games(true).unwrap();
        assert_eq!(games.len(), 2);

        // Steam uninstalled game removed cleanly WITHOUT being added to dismissed_games
        assert!(games.iter().any(|g| g.id == steam_kept && g.is_installed));
        assert!(!games.iter().any(|g| g.title.contains("Bannerlord")));
        assert_eq!(db.count_dismissed_games().unwrap(), 0);

        // Cloud-connected Epic game stayed in library as uninstalled with cleared disk size & paths
        let aw2 = db.get_game(&epic_removed).unwrap().unwrap();
        assert!(!aw2.is_installed);
        assert!(aw2.disk_size_bytes.is_none());
        assert!(aw2.install_path.is_none());
        assert_eq!(aw2.playtime_seconds, 3600);
    }
}
