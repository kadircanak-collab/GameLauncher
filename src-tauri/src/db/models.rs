use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GameMetadata {
    pub steamgriddb_id: Option<i64>,
    pub igdb_id: Option<i64>,
    pub cover_url: Option<String>,
    pub cover_local_path: Option<String>,
    pub hero_url: Option<String>,
    pub hero_local_path: Option<String>,
    pub logo_url: Option<String>,
    pub logo_local_path: Option<String>,
    pub metacritic_score: Option<i32>,
    pub metacritic_url: Option<String>,
    pub hltb_main_hours: Option<f64>,
    pub hltb_extra_hours: Option<f64>,
    pub hltb_completionist_hours: Option<f64>,
    pub summary: Option<String>,
    pub genres: Vec<String>,
    pub release_date: Option<String>,
    pub developer: Option<String>,
    pub estimated_size_bytes: Option<i64>,
    pub artwork_locked: bool,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameRecord {
    pub id: String,
    pub title: String,
    pub normalized_title: String,
    pub source: String,
    pub external_id: Option<String>,
    pub install_path: Option<String>,
    pub executable_path: Option<String>,
    pub launch_uri: Option<String>,
    pub is_installed: bool,
    pub disk_size_bytes: Option<i64>,
    pub playtime_seconds: i64,
    pub last_played_at: Option<String>,
    pub added_at: String,
    pub favorite: bool,
    pub hidden: bool,
    pub notes: Option<String>,
    pub metadata: GameMetadata,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewGameInput {
    pub title: String,
    pub source: String,
    pub external_id: Option<String>,
    pub install_path: Option<String>,
    pub executable_path: Option<String>,
    pub launch_uri: Option<String>,
    pub is_installed: bool,
    pub disk_size_bytes: Option<i64>,
    pub playtime_seconds: i64,
    pub last_played_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateGameInput {
    pub id: String,
    pub title: Option<String>,
    pub install_path: Option<String>,
    pub executable_path: Option<String>,
    pub launch_uri: Option<String>,
    pub favorite: Option<bool>,
    pub hidden: Option<bool>,
    pub notes: Option<String>,
    pub playtime_seconds: Option<i64>,
    pub cover_url: Option<String>,
    pub hero_url: Option<String>,
    pub logo_url: Option<String>,
    pub metacritic_score: Option<i32>,
    pub hltb_main_hours: Option<f64>,
    pub hltb_extra_hours: Option<f64>,
    pub hltb_completionist_hours: Option<f64>,
    pub summary: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanCandidate {
    pub id: String,
    pub detected_title: String,
    pub folder_path: String,
    pub executable_path: String,
    pub engine_hint: String,
    pub signals: Vec<String>,
    pub confidence_score: i32,
    pub disk_size_bytes: i64,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectedAccount {
    pub provider: String,
    pub account_id: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub connected_at: String,
    pub last_synced_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaySession {
    pub id: String,
    pub game_id: String,
    pub started_at: String,
    pub ended_at: String,
    pub duration_seconds: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanSummary {
    pub steam_found: usize,
    pub epic_found: usize,
    pub gog_found: usize,
    pub xbox_found: usize,
    pub riot_found: usize,
    pub ubisoft_found: usize,
    pub ea_found: usize,
    pub battlenet_found: usize,
    pub bsg_found: usize,
    pub third_party_candidates: usize,
    pub total_games: usize,
    pub drives_scanned: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickSyncResult {
    pub added_count: usize,
    pub uninstalled_count: usize,
    pub total_games: usize,
    pub new_game_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncSummary {
    pub provider: String,
    pub games_fetched: usize,
    pub games_added: usize,
    pub games_updated: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretStatus {
    pub steam_api_key: bool,
    pub steam_id: Option<String>,
    pub steamgriddb_api_key: bool,
    pub igdb_client_id: bool,
    pub igdb_client_secret: bool,
    pub epic_connected: bool,
    pub gog_connected: bool,
    pub xbox_connected: bool,
    pub ea_connected: bool,
    pub itch_connected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningGameStatus {
    pub game_id: String,
    pub title: String,
    pub started_at: String,
    pub elapsed_seconds: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WindowBehaviorSettings {
    /// "tray" = Kapatırken sistem tepsisine gizle, "exit" = Uygulamayı tamamen kapat
    pub close_action: String,
    /// true = Küçültüldüğünde görev çubuğu yerine sistem tepsisine gizle
    pub minimize_to_tray: bool,
}

impl Default for WindowBehaviorSettings {
    fn default() -> Self {
        Self {
            close_action: "exit".to_string(),
            minimize_to_tray: false,
        }
    }
}

pub fn normalize_title(raw: &str) -> String {
    let mut folded = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            // Strip apostrophes completely so "Assassin's" == "Assassins"
            '\'' | '\u{2018}' | '\u{2019}' | '`' => continue,
            // Fold common Latin diacritics so "Ragnarök" == "Ragnarok"
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'Á' | 'À' | 'Â' | 'Ä' | 'Ã' | 'Å' => {
                folded.push('a')
            }
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => folded.push('e'),
            'í' | 'ì' | 'î' | 'ï' | 'ı' | 'İ' | 'Í' | 'Ì' | 'Î' | 'Ï' => folded.push('i'),
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' | 'Ó' | 'Ò' | 'Ô' | 'Ö' | 'Õ' | 'Ø' => {
                folded.push('o')
            }
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => folded.push('u'),
            'ç' | 'Ç' => folded.push('c'),
            'ñ' | 'Ñ' => folded.push('n'),
            'ğ' | 'Ğ' => folded.push('g'),
            'ş' | 'Ş' => folded.push('s'),
            'ß' => folded.push_str("ss"),
            '™' | '®' | '©' => folded.push(' '),
            c if c.is_ascii_alphanumeric() => folded.push(c.to_ascii_lowercase()),
            _ => folded.push(' '),
        }
    }

    folded
        .split_whitespace()
        .filter(|w| {
            !matches!(
                *w,
                "tm"
                    | "edition"
                    | "standard"
                    | "deluxe"
                    | "gold"
                    | "ultimate"
                    | "complete"
                    | "base"
                    | "digital"
                    | "game"
                    | "goty"
                    | "pc"
                    | "windows"
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}
