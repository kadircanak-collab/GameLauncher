use crate::db::models::{ConnectedAccount, GameMetadata, NewGameInput, SyncSummary};
use crate::db::Database;
use chrono::Utc;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

#[cfg(target_os = "windows")]
use winreg::enums::HKEY_LOCAL_MACHINE;
#[cfg(target_os = "windows")]
use winreg::RegKey;

const UBISOFT_ASSET_BASE: &str =
    "https://ubistatic3-a.akamaihd.net/orbit/uplay_launcher_3_0/assets/";

#[derive(Debug, Clone)]
pub struct UplayCacheEntry {
    pub uplay_id: u32,
    pub install_id: u32,
    pub game_info_yaml: String,
}

#[derive(Debug, Clone)]
pub struct UplayOwnershipRecord {
    pub product_id: u32,
    pub install_id: u32,
    pub platform: u32,
    pub product_type: u32,
}

#[derive(Debug, Clone)]
pub struct ParsedUplayProduct {
    pub uplay_id: u32,
    pub install_id: u32,
    pub name: String,
    pub thumb_image: Option<String>,
    pub background_image: Option<String>,
    pub logo_image: Option<String>,
    pub is_ulc: bool,
    pub is_visible: bool,
    pub has_third_party_platform: bool,
    pub has_native_start_game: bool,
    pub addon_ids: Vec<u32>,
}

/// Authoritative Ubisoft Connect account library sync:
/// 1. Reads the logged-in user's `cache\ownership\<user_guid>` protobuf (264-byte header +
///    `OwnershipCache`) to extract ONLY genuinely owned native Ubisoft PC base games
///    (`product_type == 0 && platform == 0`), eliminating all unowned Ubisoft+ / free-weekend /
///    global catalog entries from `configurations`!
/// 2. Joins those verified owned IDs against `cache\configuration\configurations` for official
///    localized titles, cover/hero/logo art, and DLC (`addons`) exclusion.
pub fn connect_and_sync_ubisoft(db: &Database) -> Result<SyncSummary, String> {
    let (ownership_guid, owned_records) = load_latest_ownership_file().ok_or_else(|| {
        "Ubisoft Connect sahiplik dosyası (cache\\ownership) okunamadı. Lütfen Ubisoft Connect masaüstü uygulamasını açıp hesabınızla giriş yapın.".to_string()
    })?;

    let owned_base_ids: HashSet<u32> = owned_records
        .values()
        .filter(|r| r.product_type == 0 && r.platform == 0)
        .map(|r| r.product_id)
        .collect();

    let config_path = find_ubisoft_configurations_file().ok_or_else(|| {
        "Ubisoft Connect kütüphane önbelleği (configurations) bulunamadı. Lütfen Ubisoft Connect'i en az bir kez açıp giriş yapın.".to_string()
    })?;

    let bytes = fs::read(&config_path)
        .map_err(|e| format!("Ubisoft yapılandırma önbelleği okunamadı: {e}"))?;
    let raw_entries = parse_uplay_configurations_protobuf(&bytes);
    if raw_entries.is_empty() {
        return Err("Ubisoft Connect önbelleğinde oyun kaydı bulunamadı.".into());
    }

    let parsed_products: Vec<ParsedUplayProduct> = raw_entries
        .iter()
        .filter_map(|e| parse_uplay_product_yaml(e.uplay_id, e.install_id, &e.game_info_yaml))
        .collect();

    // Collect all addon/DLC IDs referenced by parent games
    let mut dlcs_to_ignore: HashSet<u32> = HashSet::new();
    for prod in &parsed_products {
        for &aid in &prod.addon_ids {
            dlcs_to_ignore.insert(aid);
        }
        if prod.is_ulc {
            dlcs_to_ignore.insert(prod.uplay_id);
        }
    }

    let mut fetched = 0usize;
    let mut added = 0usize;
    let mut updated = 0usize;
    let mut kept_ids = HashSet::new();
    let mut seen_uplay_ids = HashSet::new();

    for prod in parsed_products {
        // STRICT ownership gate: NEVER import unowned catalog/Ubisoft+ entries!
        if !owned_base_ids.contains(&prod.uplay_id) {
            continue;
        }
        if prod.is_ulc
            || !prod.is_visible
            || prod.has_third_party_platform
            || !prod.has_native_start_game
            || dlcs_to_ignore.contains(&prod.uplay_id)
        {
            continue;
        }
        let title = clean_ubisoft_title(&prod.name);
        if title.is_empty() || is_ubisoft_non_game_title(&title) {
            continue;
        }
        if !seen_uplay_ids.insert(prod.uplay_id) {
            continue;
        }

        // Prefer `install_id` if non-zero so it matches Registry `Installs\<id>` cleanly
        let canonical_id = if prod.install_id > 0 {
            prod.install_id
        } else {
            prod.uplay_id
        };
        let ext_id = canonical_id.to_string();
        let input = NewGameInput {
            title,
            source: "ubisoft".into(),
            external_id: Some(ext_id.clone()),
            install_path: None,
            executable_path: None,
            launch_uri: Some(format!("uplay://launch/{ext_id}/0")),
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
        kept_ids.insert(game_id.clone());

        if inserted {
            added += 1;
        } else {
            updated += 1;
        }

        let cover_url = prod.thumb_image.map(|f| build_asset_url(&f));
        let hero_url = prod.background_image.map(|f| build_asset_url(&f));
        let logo_url = prod.logo_image.map(|f| build_asset_url(&f));

        if cover_url.is_some() || hero_url.is_some() || logo_url.is_some() {
            let _ = db.upsert_initial_metadata(
                &game_id,
                &GameMetadata {
                    cover_url,
                    hero_url,
                    logo_url,
                    ..Default::default()
                },
            );
        }
    }

    // ALWAYS purge previously leaked unowned catalog entries once ownership was verified
    let _ = db.purge_uninstalled_source_except("ubisoft", &kept_ids);

    let now = Utc::now().to_rfc3339();
    db.upsert_account(&ConnectedAccount {
        provider: "ubisoft".into(),
        account_id: ownership_guid,
        display_name: "Ubisoft Connect (Yerel İstemci)".into(),
        avatar_url: None,
        connected_at: now.clone(),
        last_synced_at: Some(now),
    })?;

    Ok(SyncSummary {
        provider: "ubisoft".into(),
        games_fetched: fetched,
        games_added: added,
        games_updated: updated,
    })
}

/// Helper used by DB startup self-healing to purge unowned Ubisoft entries automatically.
pub fn load_local_owned_ubisoft_ids() -> Option<HashSet<u32>> {
    let (_guid, records) = load_latest_ownership_file()?;
    let mut ids = HashSet::new();
    for r in records.values() {
        if r.product_type == 0 && r.platform == 0 {
            ids.insert(r.product_id);
            if r.install_id > 0 {
                ids.insert(r.install_id);
            }
        }
    }
    Some(ids)
}

fn load_latest_ownership_file() -> Option<(String, HashMap<u32, UplayOwnershipRecord>)> {
    let mut dirs = Vec::new();
    if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        dirs.push(
            PathBuf::from(local_app)
                .join("Ubisoft Game Launcher")
                .join("cache")
                .join("ownership"),
        );
    }
    for base in ubisoft_install_dirs() {
        dirs.push(base.join("cache").join("ownership"));
    }

    let mut candidates: Vec<(std::time::SystemTime, String, PathBuf)> = Vec::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            // Skip encrypted `.vdat` files; read the standard binary ownership cache `<user_guid>`
            if p.extension().is_some() {
                continue;
            }
            let Some(name) = p.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if name.len() < 16 || !name.contains('-') {
                continue;
            }
            let mtime = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            candidates.push((mtime, name.to_string(), p));
        }
    }

    // Prefer the most recently updated ownership file
    candidates.sort_by(|a, b| b.0.cmp(&a.0));

    for (_mtime, guid, path) in candidates {
        if let Ok(bytes) = fs::read(&path) {
            let parsed = parse_uplay_ownership_protobuf(&bytes);
            if !parsed.is_empty() {
                return Some((guid, parsed));
            }
        }
    }
    None
}

/// Parses Ubisoft Connect's `cache\ownership\<user_guid>` file:
/// - 264-byte (`0x108`) binary signature/header, immediately followed by protobuf `OwnershipCache`:
///   `message OwnershipCache { repeated OwnedGame owned_games = 1; }`
///   `message OwnedGame { uint32 product_id = 1; uint32 install_id = 2; uint32 platform = 5; uint32 product_type = 6; }`
pub fn parse_uplay_ownership_protobuf(data: &[u8]) -> HashMap<u32, UplayOwnershipRecord> {
    if data.len() <= 264 {
        return HashMap::new();
    }

    // Standard header is 264 bytes (`0x108`), starting with tag 0x0A
    let start_offset = if data.get(264) == Some(&0x0A) {
        264
    } else {
        // Fallback: locate the first plausible protobuf repeated field-1 entry after header
        match (200..data.len().min(512)).find(|&off| {
            data[off] == 0x0A && !decode_ownership_from_slice(&data[off..]).is_empty()
        }) {
            Some(off) => off,
            None => return HashMap::new(),
        }
    };

    decode_ownership_from_slice(&data[start_offset..])
}

fn decode_ownership_from_slice(slice: &[u8]) -> HashMap<u32, UplayOwnershipRecord> {
    let mut map = HashMap::new();
    let mut pos = 0usize;

    while pos < slice.len() {
        let Some((tag, next)) = read_varint(slice, pos) else {
            break;
        };
        pos = next;
        let field = tag >> 3;
        let wire_type = tag & 0x07;

        match wire_type {
            0 => {
                let Some((_, np)) = read_varint(slice, pos) else {
                    break;
                };
                pos = np;
            }
            1 => {
                if pos + 8 > slice.len() {
                    break;
                }
                pos += 8;
            }
            2 => {
                let Some((len, np)) = read_varint(slice, pos) else {
                    break;
                };
                let len = len as usize;
                if np + len > slice.len() {
                    break;
                }
                let msg = &slice[np..np + len];
                pos = np + len;
                if field == 1 {
                    if let Some(rec) = parse_owned_game_msg(msg) {
                        map.insert(rec.product_id, rec);
                    }
                }
            }
            5 => {
                if pos + 4 > slice.len() {
                    break;
                }
                pos += 4;
            }
            _ => break,
        }
    }

    map
}

fn parse_owned_game_msg(buf: &[u8]) -> Option<UplayOwnershipRecord> {
    let mut pos = 0usize;
    let mut product_id = 0u32;
    let mut install_id = 0u32;
    let mut platform = 0u32;
    let mut product_type = 0u32;

    while pos < buf.len() {
        let (tag, next) = read_varint(buf, pos)?;
        pos = next;
        let field = tag >> 3;
        let wire_type = tag & 0x07;

        match wire_type {
            0 => {
                let (v, np) = read_varint(buf, pos)?;
                pos = np;
                match field {
                    1 => product_id = v as u32,
                    2 => install_id = v as u32,
                    5 => platform = v as u32,
                    6 => product_type = v as u32,
                    _ => {}
                }
            }
            1 => {
                if pos + 8 > buf.len() {
                    break;
                }
                pos += 8;
            }
            2 => {
                let (len, np) = read_varint(buf, pos)?;
                let len = len as usize;
                if np + len > buf.len() {
                    break;
                }
                pos = np + len;
            }
            5 => {
                if pos + 4 > buf.len() {
                    break;
                }
                pos += 4;
            }
            _ => break,
        }
    }

    if product_id == 0 {
        None
    } else {
        Some(UplayOwnershipRecord {
            product_id,
            install_id,
            platform,
            product_type,
        })
    }
}

fn ubisoft_install_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    #[cfg(target_os = "windows")]
    {
        for reg_path in [
            r"SOFTWARE\WOW6432Node\Ubisoft\Launcher",
            r"SOFTWARE\Ubisoft\Launcher",
        ] {
            if let Ok(key) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(reg_path) {
                if let Ok(dir) = key.get_value::<String, _>("InstallDir") {
                    let pb = PathBuf::from(dir.trim().trim_matches('"'));
                    if pb.is_dir() {
                        out.push(pb);
                    }
                }
            }
        }
    }
    for fallback in [
        r"C:\Program Files (x86)\Ubisoft\Ubisoft Game Launcher",
        r"C:\Program Files\Ubisoft\Ubisoft Game Launcher",
    ] {
        let pb = PathBuf::from(fallback);
        if pb.is_dir() {
            out.push(pb);
        }
    }
    out
}

fn find_ubisoft_configurations_file() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        candidates.push(
            PathBuf::from(local_app)
                .join("Ubisoft Game Launcher")
                .join("cache")
                .join("configuration")
                .join("configurations"),
        );
    }
    for base in ubisoft_install_dirs() {
        candidates.push(base.join("cache").join("configuration").join("configurations"));
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// Zero-dependency protobuf wire decoder for Ubisoft Connect's `UplayCacheGameCollection`.
pub fn parse_uplay_configurations_protobuf(data: &[u8]) -> Vec<UplayCacheEntry> {
    let mut out = Vec::new();
    let mut pos = 0usize;

    while pos < data.len() {
        let Some((tag, next)) = read_varint(data, pos) else {
            break;
        };
        pos = next;
        let field = tag >> 3;
        let wire_type = tag & 0x07;

        match wire_type {
            0 => {
                let Some((_, np)) = read_varint(data, pos) else {
                    break;
                };
                pos = np;
            }
            1 => {
                if pos + 8 > data.len() {
                    break;
                }
                pos += 8;
            }
            2 => {
                let Some((len, np)) = read_varint(data, pos) else {
                    break;
                };
                let len = len as usize;
                if np + len > data.len() {
                    break;
                }
                let slice = &data[np..np + len];
                pos = np + len;
                if field == 1 {
                    if let Some(entry) = parse_uplay_game_msg(slice) {
                        out.push(entry);
                    }
                }
            }
            5 => {
                if pos + 4 > data.len() {
                    break;
                }
                pos += 4;
            }
            _ => break,
        }
    }

    out
}

fn parse_uplay_game_msg(buf: &[u8]) -> Option<UplayCacheEntry> {
    let mut pos = 0usize;
    let mut uplay_id = 0u32;
    let mut install_id = 0u32;
    let mut game_info_yaml = String::new();

    while pos < buf.len() {
        let (tag, next) = read_varint(buf, pos)?;
        pos = next;
        let field = tag >> 3;
        let wire_type = tag & 0x07;

        match wire_type {
            0 => {
                let (v, np) = read_varint(buf, pos)?;
                pos = np;
                if field == 1 {
                    uplay_id = v as u32;
                } else if field == 2 {
                    install_id = v as u32;
                }
            }
            1 => {
                if pos + 8 > buf.len() {
                    break;
                }
                pos += 8;
            }
            2 => {
                let (len, np) = read_varint(buf, pos)?;
                let len = len as usize;
                if np + len > buf.len() {
                    break;
                }
                let slice = &buf[np..np + len];
                pos = np + len;
                if field == 3 {
                    game_info_yaml = String::from_utf8_lossy(slice).into_owned();
                }
            }
            5 => {
                if pos + 4 > buf.len() {
                    break;
                }
                pos += 4;
            }
            _ => break,
        }
    }

    if uplay_id == 0 || game_info_yaml.is_empty() {
        None
    } else {
        Some(UplayCacheEntry {
            uplay_id,
            install_id,
            game_info_yaml,
        })
    }
}

fn read_varint(buf: &[u8], mut pos: usize) -> Option<(u64, usize)> {
    let mut result = 0u64;
    let mut shift = 0u32;
    while pos < buf.len() {
        let b = buf[pos];
        pos += 1;
        result |= ((b & 0x7F) as u64) << shift;
        if (b & 0x80) == 0 {
            return Some((result, pos));
        }
        shift += 7;
        if shift >= 64 {
            return None;
        }
    }
    None
}

/// Parses Ubisoft Connect's `root:` + `localizations.default:` YAML blocks,
/// properly handling 2-space `- id:` `addons:` lists, native `online:`/`offline:` `start_game`,
/// `is_visible`, and `localizations.default` key resolution.
pub fn parse_uplay_product_yaml(
    uplay_id: u32,
    install_id: u32,
    yaml: &str,
) -> Option<ParsedUplayProduct> {
    let mut section = "";
    let mut sub_section = "";
    let mut in_default_loc = false;
    let mut in_addons = false;

    let mut raw_name = String::new();
    let mut thumb = None::<String>;
    let mut bg = None::<String>;
    let mut logo = None::<String>;
    let mut is_ulc = false;
    let mut is_visible = true;
    let mut has_third_party_platform = false;
    let mut has_native_start_game = false;
    let mut addon_ids: Vec<u32> = Vec::new();
    let mut loc_default: HashMap<String, String> = HashMap::new();

    for line in yaml.lines() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start_matches(' ').len();
        let trimmed = line.trim();

        if indent == 0 {
            in_default_loc = false;
            in_addons = false;
            sub_section = "";
            if trimmed.starts_with("root:") {
                section = "root";
            } else if trimmed.starts_with("localizations:") {
                section = "localizations";
            } else {
                section = "other";
            }
            continue;
        }

        if section == "root" {
            // Handle 2-space or 4-space YAML sequence items under `addons:` BEFORE resetting at indent 2!
            if in_addons && sub_section == "addons" && (indent > 2 || trimmed.starts_with('-')) {
                let cleaned = trimmed.trim_start_matches('-').trim();
                if let Some((k, v)) = cleaned.split_once(':') {
                    if k.trim() == "id" {
                        if let Ok(aid) = unquote_yaml(v).parse::<u32>() {
                            addon_ids.push(aid);
                        }
                    }
                }
                continue;
            }

            if indent == 2 {
                in_addons = false;
                if let Some((k, v)) = trimmed.split_once(':') {
                    let key = k.trim();
                    let val = unquote_yaml(v);
                    sub_section = match key {
                        "start_game" => "start_game",
                        "addons" => {
                            in_addons = true;
                            "addons"
                        }
                        "third_party_platform" => {
                            has_third_party_platform = true;
                            "third_party_platform"
                        }
                        _ => "",
                    };
                    match key {
                        "name" if raw_name.is_empty() && !val.is_empty() => raw_name = val,
                        "thumb_image" if !val.is_empty() => thumb = Some(val),
                        "background_image" if !val.is_empty() => bg = Some(val),
                        "logo_image" if !val.is_empty() => logo = Some(val),
                        "is_ulc" => {
                            let lv = val.to_lowercase();
                            if lv == "yes" || lv == "true" {
                                is_ulc = true;
                            }
                        }
                        "is_visible" => {
                            let lv = val.to_lowercase();
                            if lv == "no" || lv == "false" {
                                is_visible = false;
                            }
                        }
                        _ => {}
                    }
                }
            } else if indent == 4 && sub_section == "start_game" {
                if let Some((k, _)) = trimmed.split_once(':') {
                    match k.trim() {
                        "online" | "offline" => has_native_start_game = true,
                        "steam" | "epic" => has_third_party_platform = true,
                        _ => {}
                    }
                }
            }
        } else if section == "localizations" {
            if indent == 2 {
                in_default_loc = trimmed.starts_with("default:");
            } else if in_default_loc && indent >= 4 {
                if let Some((k, v)) = trimmed.split_once(':') {
                    let key = k.trim().to_string();
                    let val = unquote_yaml(v);
                    if !key.is_empty() && !val.is_empty() {
                        loc_default.insert(key, val);
                    }
                }
            }
        }
    }

    let resolve_loc = |val: String| -> String {
        if let Some(mapped) = loc_default.get(&val) {
            mapped.clone()
        } else {
            val
        }
    };

    let name = resolve_loc(raw_name);
    if name.is_empty() {
        return None;
    }

    let thumb_image = thumb
        .map(resolve_loc)
        .filter(|s| s.contains('.') && !s.contains(' '));
    let background_image = bg
        .map(resolve_loc)
        .filter(|s| s.contains('.') && !s.contains(' '));
    let logo_image = logo
        .map(resolve_loc)
        .filter(|s| s.contains('.') && !s.contains(' '));

    Some(ParsedUplayProduct {
        uplay_id,
        install_id,
        name,
        thumb_image,
        background_image,
        logo_image,
        is_ulc,
        is_visible,
        has_third_party_platform,
        has_native_start_game,
        addon_ids,
    })
}

fn unquote_yaml(raw: &str) -> String {
    let t = raw.trim();
    if (t.starts_with('"') && t.ends_with('"') && t.len() >= 2)
        || (t.starts_with('\'') && t.ends_with('\'') && t.len() >= 2)
    {
        t[1..t.len() - 1].trim().to_string()
    } else {
        t.to_string()
    }
}

fn build_asset_url(filename: &str) -> String {
    if filename.starts_with("http://") || filename.starts_with("https://") {
        filename.to_string()
    } else {
        format!("{UBISOFT_ASSET_BASE}{filename}")
    }
}

fn clean_ubisoft_title(raw: &str) -> String {
    raw.trim()
        .replace('™', "")
        .replace('®', "")
        .replace("  ", " ")
        .trim()
        .to_string()
}

pub fn is_ubisoft_non_game_title(title: &str) -> bool {
    let lower = title.trim().to_lowercase();
    lower.is_empty()
        || lower == "l1"
        || lower == "gamename"
        || lower == "name"
        || lower.contains("public test")
        || lower.contains("test server")
        || lower.contains("closed beta")
        || lower.contains("open beta")
        || lower.contains("technical test")
        || lower.contains("free trial")
        || lower.contains("free weekend")
        || lower.contains("benchmark")
        || lower.contains("soundtrack")
        || lower.contains("artbook")
        || lower.ends_with(" demo")
        || lower.ends_with("(demo)")
        || lower.ends_with(" trial")
        || lower.ends_with(" beta")
        || lower.ends_with(" pts")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_uplay_yaml_resolves_localization_keys_and_2space_addons() {
        let sample = r#"
version: 2.0
root:
  name: l1
  thumb_image: ed9da50536f11b289121329af97881e1.jpg
  background_image: f76fdfbd11e9e9252f2dd49dcaa0c4b9.jpg
  start_game:
    online:
      executables:
        - path:
            relative: game.exe
  addons:
  - id: 999
    name: DLC Pack
  - id: 1001
    name: Season Pass
localizations:
  default:
    l1: "Assassin's Creed® Odyssey™"
"#;
        let parsed = parse_uplay_product_yaml(5059, 5059, sample).unwrap();
        assert_eq!(clean_ubisoft_title(&parsed.name), "Assassin's Creed Odyssey");
        assert!(parsed.has_native_start_game);
        assert!(!parsed.is_ulc);
        assert_eq!(parsed.addon_ids, vec![999, 1001]);
        assert!(is_ubisoft_non_game_title("Child of Light Demo"));
    }

    #[test]
    fn test_parse_uplay_ownership_protobuf_filters_dlc_and_steam() {
        let mut buf = vec![0u8; 264];
        // Native owned base game: f1=46, f2=46, f5=0, f6=0
        let g1 = vec![0x08, 46, 0x10, 46, 0x28, 0, 0x30, 0];
        // Steam-linked game: f1=63, f2=11, f5=3, f6=0
        let g2 = vec![0x08, 63, 0x10, 11, 0x28, 3, 0x30, 0];
        // DLC: f1=99, f2=99, f5=0, f6=1
        let g3 = vec![0x08, 99, 0x10, 99, 0x28, 0, 0x30, 1];
        for g in [g1, g2, g3] {
            buf.push(0x0A);
            buf.push(g.len() as u8);
            buf.extend_from_slice(&g);
        }

        let map = parse_uplay_ownership_protobuf(&buf);
        assert_eq!(map.len(), 3);
        let owned_native: Vec<u32> = map
            .values()
            .filter(|r| r.product_type == 0 && r.platform == 0)
            .map(|r| r.product_id)
            .collect();
        assert_eq!(owned_native, vec![46]);
    }

    #[test]
    fn test_parse_uplay_protobuf_wire() {
        let yaml = b"root:\n  name: \"Far Cry 3\"\n";
        let mut inner = vec![0x08, 46, 0x10, 46, 0x1A, yaml.len() as u8];
        inner.extend_from_slice(yaml);
        let mut outer = vec![0x0A, inner.len() as u8];
        outer.extend_from_slice(&inner);

        let entries = parse_uplay_configurations_protobuf(&outer);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].uplay_id, 46);
        assert!(entries[0].game_info_yaml.contains("Far Cry 3"));
    }
}
