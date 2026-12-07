pub mod models;
pub mod queries;

use directories::ProjectDirs;
use rusqlite::Connection;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

pub struct Database {
    pub conn: Mutex<Connection>,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
}

impl Database {
    pub fn init() -> Result<Self, String> {
        let project_dirs = ProjectDirs::from("com", "GameLauncher", "GameLauncher")
            .ok_or_else(|| "Uygulama veri dizini belirlenemedi".to_string())?;
        let data_dir = project_dirs.data_dir().to_path_buf();
        let cache_dir = data_dir.join("media_cache");

        fs::create_dir_all(&data_dir)
            .map_err(|e| format!("Veri dizini oluşturulamadı: {e}"))?;
        fs::create_dir_all(&cache_dir)
            .map_err(|e| format!("Önbellek dizini oluşturulamadı: {e}"))?;

        let db_path = data_dir.join("library.db");
        let conn = Connection::open(&db_path)
            .map_err(|e| format!("SQLite veritabanı açılamadı: {e}"))?;

        Self::configure_and_migrate(&conn)?;

        Ok(Self {
            conn: Mutex::new(conn),
            data_dir,
            cache_dir,
        })
    }

    #[cfg(test)]
    pub fn init_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory()
            .map_err(|e| format!("Bellek içi SQLite açılamadı: {e}"))?;
        Self::configure_and_migrate(&conn)?;
        let temp = std::env::temp_dir().join("gamelauncher_test");
        let _ = fs::create_dir_all(&temp);
        Ok(Self {
            conn: Mutex::new(conn),
            data_dir: temp.clone(),
            cache_dir: temp.join("media_cache"),
        })
    }

    fn configure_and_migrate(conn: &Connection) -> Result<(), String> {
        conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;
            PRAGMA synchronous = NORMAL;

            CREATE TABLE IF NOT EXISTS games (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                normalized_title TEXT NOT NULL,
                source TEXT NOT NULL,
                external_id TEXT,
                install_path TEXT,
                executable_path TEXT,
                launch_uri TEXT,
                is_installed INTEGER NOT NULL DEFAULT 0,
                disk_size_bytes INTEGER,
                playtime_seconds INTEGER NOT NULL DEFAULT 0,
                last_played_at TEXT,
                added_at TEXT NOT NULL,
                favorite INTEGER NOT NULL DEFAULT 0,
                hidden INTEGER NOT NULL DEFAULT 0,
                notes TEXT
            );

            CREATE INDEX IF NOT EXISTS idx_games_source_ext
                ON games(source, external_id);
            CREATE INDEX IF NOT EXISTS idx_games_normalized
                ON games(normalized_title);

            CREATE TABLE IF NOT EXISTS game_metadata (
                game_id TEXT PRIMARY KEY REFERENCES games(id) ON DELETE CASCADE,
                steamgriddb_id INTEGER,
                igdb_id INTEGER,
                cover_url TEXT,
                cover_local_path TEXT,
                hero_url TEXT,
                hero_local_path TEXT,
                logo_url TEXT,
                logo_local_path TEXT,
                metacritic_score INTEGER,
                metacritic_url TEXT,
                hltb_main_hours REAL,
                hltb_extra_hours REAL,
                hltb_completionist_hours REAL,
                summary TEXT,
                genres_json TEXT NOT NULL DEFAULT '[]',
                release_date TEXT,
                developer TEXT,
                estimated_size_bytes INTEGER,
                updated_at TEXT
            );

            CREATE TABLE IF NOT EXISTS scan_candidates (
                id TEXT PRIMARY KEY,
                detected_title TEXT NOT NULL,
                folder_path TEXT NOT NULL UNIQUE,
                executable_path TEXT NOT NULL,
                engine_hint TEXT NOT NULL,
                signals_json TEXT NOT NULL DEFAULT '[]',
                confidence_score INTEGER NOT NULL DEFAULT 0,
                disk_size_bytes INTEGER NOT NULL DEFAULT 0,
                status TEXT NOT NULL DEFAULT 'pending'
            );

            CREATE TABLE IF NOT EXISTS play_sessions (
                id TEXT PRIMARY KEY,
                game_id TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
                started_at TEXT NOT NULL,
                ended_at TEXT NOT NULL,
                duration_seconds INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS accounts (
                provider TEXT PRIMARY KEY,
                account_id TEXT NOT NULL,
                display_name TEXT NOT NULL,
                avatar_url TEXT,
                connected_at TEXT NOT NULL,
                last_synced_at TEXT
            );

            CREATE TABLE IF NOT EXISTS app_settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS dismissed_games (
                id TEXT PRIMARY KEY,
                source TEXT NOT NULL,
                external_id TEXT,
                install_path TEXT,
                normalized_title TEXT NOT NULL,
                dismissed_at TEXT NOT NULL
            );
            "#,
        )
        .map_err(|e| format!("Veritabanı şeması oluşturulamadı: {e}"))?;

        // Safe idempotent migration for existing databases
        let _ = conn.execute(
            "ALTER TABLE game_metadata ADD COLUMN estimated_size_bytes INTEGER",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE game_metadata ADD COLUMN artwork_locked INTEGER NOT NULL DEFAULT 0",
            [],
        );

        Ok(())
    }
}
