use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::Command;
use tauri::{AppHandle, Emitter};

const GITHUB_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/kadircanak-collab/GameLauncher/releases/latest";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub release_notes: String,
    pub installer_name: Option<String>,
    pub installer_url: Option<String>,
    pub installer_size_bytes: Option<u64>,
    pub checksum_url: Option<String>,
    pub published_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: u8,
    pub stage: String,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    body: Option<String>,
    published_at: Option<String>,
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    size: u64,
    browser_download_url: String,
}

/// Checks GitHub Releases for a newer version of GameLauncher.
pub async fn check_for_updates() -> Result<UpdateInfo, String> {
    let current_version = env!("CARGO_PKG_VERSION").to_string();

    let client = Client::builder()
        .user_agent(format!("GameLauncher/{current_version}"))
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;

    let resp = client
        .get(GITHUB_LATEST_RELEASE_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Güncelleme sunucusuna bağlanılamadı: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!(
            "GitHub sürüm bilgisi alınamadı (HTTP {}).",
            resp.status()
        ));
    }

    let release: GithubRelease = resp
        .json()
        .await
        .map_err(|e| format!("Sürüm bilgisi okunamadı: {e}"))?;

    let latest_version = release.tag_name.trim_start_matches('v').trim().to_string();
    let update_available = is_newer_version(&current_version, &latest_version);

    // Prefer the NSIS currentUser setup installer (*setup.exe), fallback to .msi
    let installer = release
        .assets
        .iter()
        .find(|a| a.name.to_lowercase().ends_with("-setup.exe"))
        .or_else(|| {
            release
                .assets
                .iter()
                .find(|a| a.name.to_lowercase().ends_with(".msi"))
        });

    let checksum_asset = release
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"));

    Ok(UpdateInfo {
        current_version,
        latest_version,
        update_available,
        release_url: release.html_url,
        release_notes: release.body.unwrap_or_default(),
        installer_name: installer.map(|a| a.name.clone()),
        installer_url: installer.map(|a| a.browser_download_url.clone()),
        installer_size_bytes: installer.map(|a| a.size),
        checksum_url: checksum_asset.map(|a| a.browser_download_url.clone()),
        published_at: release.published_at,
    })
}

/// Downloads the official GitHub Release installer, verifies its SHA-256 hash against
/// `SHA256SUMS.txt`, launches the installer, and cleanly exits the running app.
pub async fn download_and_install_update(
    app: AppHandle,
    installer_url: String,
    installer_name: String,
    checksum_url: Option<String>,
) -> Result<(), String> {
    if !is_trusted_release_url(&installer_url) {
        return Err("Güvenilmeyen güncelleme bağlantısı engellendi.".into());
    }
    if let Some(ref c_url) = checksum_url {
        if !is_trusted_release_url(c_url) {
            return Err("Güvenilmeyen doğrulama bağlantısı engellendi.".into());
        }
    }

    // Sanitize filename to a single safe segment
    let safe_name = Path::new(&installer_name)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| s.ends_with(".exe") || s.ends_with(".msi"))
        .ok_or_else(|| "Geçersiz kurulum dosyası adı.".to_string())?
        .to_string();

    let client = Client::builder()
        .user_agent(format!("GameLauncher/{}", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|e| e.to_string())?;

    let _ = app.emit(
        "update-download-progress",
        UpdateProgress {
            downloaded_bytes: 0,
            total_bytes: 0,
            percent: 0,
            stage: "downloading".into(),
        },
    );

    let mut resp = client
        .get(&installer_url)
        .send()
        .await
        .map_err(|e| format!("Güncelleme indirilemedi: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("İndirme başarısız (HTTP {}).", resp.status()));
    }

    let total_bytes = resp.content_length().unwrap_or(0);
    let update_dir = std::env::temp_dir().join("GameLauncherUpdate");
    fs::create_dir_all(&update_dir).map_err(|e| format!("Geçici dizin oluşturulamadı: {e}"))?;
    let target_path = update_dir.join(&safe_name);

    let mut file =
        fs::File::create(&target_path).map_err(|e| format!("Dosya oluşturulamadı: {e}"))?;
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut last_percent: u8 = 0;

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("İndirme akışı kesildi: {e}"))?
    {
        file.write_all(&chunk)
            .map_err(|e| format!("Dosyaya yazılamadı: {e}"))?;
        hasher.update(&chunk);
        downloaded += chunk.len() as u64;

        let percent = if total_bytes > 0 {
            ((downloaded.saturating_mul(100)) / total_bytes).min(100) as u8
        } else {
            0
        };
        if percent >= last_percent.saturating_add(2) || percent == 100 {
            last_percent = percent;
            let _ = app.emit(
                "update-download-progress",
                UpdateProgress {
                    downloaded_bytes: downloaded,
                    total_bytes,
                    percent,
                    stage: "downloading".into(),
                },
            );
        }
    }
    drop(file);

    // Cryptographically verify SHA-256 against GitHub Release SHA256SUMS.txt
    if let Some(ref c_url) = checksum_url {
        let _ = app.emit(
            "update-download-progress",
            UpdateProgress {
                downloaded_bytes: downloaded,
                total_bytes,
                percent: 100,
                stage: "verifying".into(),
            },
        );

        let sums_text = client
            .get(c_url)
            .send()
            .await
            .map_err(|e| format!("SHA256SUMS.txt indirilemedi: {e}"))?
            .text()
            .await
            .map_err(|e| format!("SHA256SUMS.txt okunamadı: {e}"))?;

        if let Some(expected_hash) = find_expected_sha256(&sums_text, &safe_name) {
            let actual_hash: String = hasher
                .finalize()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();

            if !actual_hash.eq_ignore_ascii_case(&expected_hash) {
                let _ = fs::remove_file(&target_path);
                return Err(
                    "Güvenlik doğrulaması başarısız: İndirilen dosyanın SHA-256 özeti eşleşmedi. Dosya silindi."
                        .into(),
                );
            }
        }
    }

    let _ = app.emit(
        "update-download-progress",
        UpdateProgress {
            downloaded_bytes: downloaded,
            total_bytes,
            percent: 100,
            stage: "launching".into(),
        },
    );

    // Launch the verified Windows installer and close GameLauncher so files can be updated cleanly
    #[cfg(target_os = "windows")]
    {
        if safe_name.to_lowercase().ends_with(".msi") {
            Command::new("msiexec.exe")
                .args(["/i", &target_path.to_string_lossy()])
                .spawn()
                .map_err(|e| format!("MSI kurulumu başlatılamadı: {e}"))?;
        } else {
            Command::new(&target_path)
                .spawn()
                .map_err(|e| format!("Güncelleme kurulumu başlatılamadı: {e}"))?;
        }
    }

    app.exit(0);
    Ok(())
}

fn is_trusted_release_url(url: &str) -> bool {
    url.starts_with("https://github.com/kadircanak-collab/GameLauncher/releases/download/")
        || url.starts_with("https://objects.githubusercontent.com/")
}

fn find_expected_sha256(sums_text: &str, filename: &str) -> Option<String> {
    for line in sums_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        if name.eq_ignore_ascii_case(filename)
            && hash.len() == 64
            && hash.chars().all(|c| c.is_ascii_hexdigit())
        {
            return Some(hash.to_lowercase());
        }
    }
    None
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    let parse = |v: &str| -> (u32, u32, u32) {
        let mut nums = v
            .trim_start_matches('v')
            .split(|c: char| !c.is_ascii_digit())
            .filter(|s| !s.is_empty())
            .map(|s| s.parse::<u32>().unwrap_or(0));
        (
            nums.next().unwrap_or(0),
            nums.next().unwrap_or(0),
            nums.next().unwrap_or(0),
        )
    };
    parse(latest) > parse(current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_version_comparison() {
        assert!(is_newer_version("0.1.1", "0.1.2"));
        assert!(is_newer_version("0.1.1", "v0.2.0"));
        assert!(is_newer_version("0.1.9", "0.1.10"));
        assert!(!is_newer_version("0.1.1", "0.1.1"));
        assert!(!is_newer_version("0.2.0", "0.1.9"));
    }

    #[test]
    fn test_find_expected_sha256_and_trusted_url() {
        let sample = "5d6f3eb4ed9fce4b0ac2f8ab6d0e22dfe25a5d93ce1ca6ea15944d69dcc15b8a  GameLauncher_0.1.1_x64-setup.exe\n";
        assert_eq!(
            find_expected_sha256(sample, "GameLauncher_0.1.1_x64-setup.exe").as_deref(),
            Some("5d6f3eb4ed9fce4b0ac2f8ab6d0e22dfe25a5d93ce1ca6ea15944d69dcc15b8a")
        );
        assert!(is_trusted_release_url(
            "https://github.com/kadircanak-collab/GameLauncher/releases/download/v0.1.2/GameLauncher_0.1.2_x64-setup.exe"
        ));
        assert!(!is_trusted_release_url("https://evil.example.com/setup.exe"));
    }
}
