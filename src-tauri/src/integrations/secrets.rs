use keyring::Entry;

const SERVICE_NAME: &str = "GameLauncher";
/// Windows Credential Manager (`CredWriteW`) caps credential blobs at 2560 bytes (~1280 UTF-16 chars).
/// Splitting long OAuth JWTs (such as Epic's eg1 tokens) into 800-char chunks keeps every chunk
/// well below the OS limit while staying 100% encrypted inside Windows Credential Manager (DPAPI).
const CHUNK_CHAR_LIMIT: usize = 800;
const CHUNK_HEADER_PREFIX: &str = "__CHUNKED__:";
const MAX_CHUNKS: usize = 32;

pub const KEY_STEAM_API: &str = "steam_api_key";
pub const KEY_STEAMGRIDDB_API: &str = "steamgriddb_api_key";
pub const KEY_IGDB_CLIENT_ID: &str = "igdb_client_id";
pub const KEY_IGDB_CLIENT_SECRET: &str = "igdb_client_secret";
pub const KEY_EPIC_ACCESS_TOKEN: &str = "epic_access_token";
pub const KEY_EPIC_REFRESH_TOKEN: &str = "epic_refresh_token";
pub const KEY_GOG_ACCESS_TOKEN: &str = "gog_access_token";
pub const KEY_GOG_REFRESH_TOKEN: &str = "gog_refresh_token";
pub const KEY_XBOX_ACCESS_TOKEN: &str = "xbox_access_token";
pub const KEY_XBOX_REFRESH_TOKEN: &str = "xbox_refresh_token";
pub const KEY_XBOX_XSTS_JSON: &str = "xbox_xsts_json";
pub const KEY_EA_ACCESS_TOKEN: &str = "ea_access_token";
pub const KEY_ITCH_API_KEY: &str = "itch_api_key";

fn part_key(key: &str, idx: usize) -> String {
    format!("{key}__p{idx}")
}

/// Stores a secret encrypted inside Windows Credential Manager (DPAPI),
/// automatically chunking long JWT tokens (> 800 chars) across multiple entries.
pub fn set_secret(key: &str, value: &str) -> Result<(), String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        delete_secret(key);
        return Ok(());
    }

    // Clear any previous chunks before writing
    clear_existing_chunks(key);

    let entry =
        Entry::new(SERVICE_NAME, key).map_err(|e| format!("Credential Manager hatası: {e}"))?;

    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= CHUNK_CHAR_LIMIT {
        entry
            .set_password(trimmed)
            .map_err(|e| format!("Anahtar güvenli kasaya yazılamadı: {e}"))?;
        return Ok(());
    }

    let chunks: Vec<String> = chars
        .chunks(CHUNK_CHAR_LIMIT)
        .map(|slice| slice.iter().collect())
        .collect();

    if chunks.len() > MAX_CHUNKS {
        return Err("Token boyutu güvenli kasa üst sınırını aşıyor.".into());
    }

    for (idx, chunk) in chunks.iter().enumerate() {
        let p_entry = Entry::new(SERVICE_NAME, &part_key(key, idx))
            .map_err(|e| format!("Credential Manager parça hatası: {e}"))?;
        p_entry
            .set_password(chunk)
            .map_err(|e| format!("Token parçası güvenli kasaya yazılamadı: {e}"))?;
    }

    let header = format!("{CHUNK_HEADER_PREFIX}{}", chunks.len());
    entry
        .set_password(&header)
        .map_err(|e| format!("Token başlığı güvenli kasaya yazılamadı: {e}"))?;

    Ok(())
}

pub fn get_secret(key: &str) -> Option<String> {
    let entry = Entry::new(SERVICE_NAME, key).ok()?;
    let raw = entry.get_password().ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Some(count_str) = trimmed.strip_prefix(CHUNK_HEADER_PREFIX) {
        let count: usize = count_str.parse().ok()?;
        if count == 0 || count > MAX_CHUNKS {
            return None;
        }
        let mut combined = String::with_capacity(count * CHUNK_CHAR_LIMIT);
        for idx in 0..count {
            let p_entry = Entry::new(SERVICE_NAME, &part_key(key, idx)).ok()?;
            let part = p_entry.get_password().ok()?;
            combined.push_str(&part);
        }
        if combined.is_empty() {
            None
        } else {
            Some(combined)
        }
    } else {
        Some(trimmed.to_string())
    }
}

pub fn delete_secret(key: &str) {
    clear_existing_chunks(key);
    if let Ok(entry) = Entry::new(SERVICE_NAME, key) {
        let _ = entry.delete_credential();
    }
}

fn clear_existing_chunks(key: &str) {
    if let Ok(entry) = Entry::new(SERVICE_NAME, key) {
        if let Ok(raw) = entry.get_password() {
            if let Some(count_str) = raw.trim().strip_prefix(CHUNK_HEADER_PREFIX) {
                if let Ok(count) = count_str.parse::<usize>() {
                    for idx in 0..count.min(MAX_CHUNKS) {
                        if let Ok(p) = Entry::new(SERVICE_NAME, &part_key(key, idx)) {
                            let _ = p.delete_credential();
                        }
                    }
                }
            }
        }
    }
}

pub fn has_secret(key: &str) -> bool {
    get_secret(key).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_long_jwt_secret_chunked_roundtrip() {
        if std::env::var("CI").is_ok() {
            return;
        }
        let test_key = "__gamelauncher_unit_test_long_jwt";
        // Simulate a 2400-char Epic eg1 JWT token (4800 bytes UTF-16 > 2560 Windows limit)
        let long_token: String = (0..2400).map(|i| (b'A' + (i % 26) as u8) as char).collect();

        set_secret(test_key, &long_token).expect("Uzun token DPAPI chunk ile kaydedilmeli");
        let loaded = get_secret(test_key).expect("Uzun token geri okunmalı");
        assert_eq!(loaded, long_token);

        delete_secret(test_key);
        assert!(get_secret(test_key).is_none());
    }
}
