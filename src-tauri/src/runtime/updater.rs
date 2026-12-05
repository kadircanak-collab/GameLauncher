use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
use tauri::{AppHandle, Emitter};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NEW_PROCESS_GROUP: u32 = 0x00000200;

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
    pub binary_name: Option<String>,
    pub binary_url: Option<String>,
    pub binary_size_bytes: Option<u64>,
    pub supports_in_place: bool,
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

/// Runs at the very start of `lib::run()` BEFORE `single_instance` initializes:
/// 1. If launched with `--wait-pid <pid>`, waits cleanly for the previous app process to exit
///    so the single-instance mutex is freed and the old `.exe` can be deleted.
/// 2. Deletes any leftover `*.old.exe` binary from a previous in-place update.
/// 3. Returns `Some(version)` if launched with `--updated <version>` so the UI can show a toast.
pub fn handle_post_update_startup() -> Option<String> {
    let args: Vec<String> = std::env::args().collect();

    let wait_pid: Option<u32> = args
        .windows(2)
        .find(|w| w[0] == "--wait-pid")
        .and_then(|w| w[1].parse::<u32>().ok());

    let updated_version: Option<String> = args
        .windows(2)
        .find(|w| w[0] == "--updated")
        .map(|w| w[1].clone());

    if let Some(pid_u32) = wait_pid {
        let mut sys = System::new();
        let target_pid = Pid::from_u32(pid_u32);
        let pids = [target_pid];
        for _ in 0..80 {
            sys.refresh_processes_specifics(
                ProcessesToUpdate::Some(&pids),
                true,
                ProcessRefreshKind::nothing(),
            );
            if sys.process(target_pid).is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        // Small grace period for OS file handle release
        std::thread::sleep(Duration::from_millis(150));
    }

    // Clean up any leftover `.old.exe` beside the current executable
    if let Ok(exe) = std::env::current_exe() {
        let old_exe = old_backup_path(&exe);
        if old_exe.exists() {
            for _ in 0..5 {
                if fs::remove_file(&old_exe).is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(150));
            }
        }
        if let Some(parent) = exe.parent() {
            let staging = parent.join(".gamelauncher_update_staging.exe");
            let _ = fs::remove_file(staging);
        }
    }

    updated_version
}

/// Checks if the current executable directory is writable by the current user
/// (true for NSIS currentUser installs in `%LOCALAPPDATA%` and portable runs).
pub fn can_self_update_in_place() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Some(dir) = exe.parent() else {
        return false;
    };
    let probe = dir.join(format!(".gl_write_probe_{}.tmp", std::process::id()));
    match fs::File::create(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn old_backup_path(exe: &Path) -> PathBuf {
    let stem = exe
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("game-launcher");
    exe.with_file_name(format!("{stem}.old.exe"))
}

/// Checks GitHub Releases for a newer version of GameLauncher.
pub async fn check_for_updates() -> Result<UpdateInfo, String> {
    let current_version = env!("CARGO_PKG_VERSION").to_string();

    let client = Client::builder()
        .user_agent(format!("GameLauncher/{current_version}"))
        .timeout(Duration::from_secs(15))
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

    // Direct compiled binary for true zero-uninstall in-place self-update
    let binary = release
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("GameLauncher_x64_portable.exe"));

    // Fallback NSIS silent setup installer (*-setup.exe) or .msi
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

    let supports_in_place = binary.is_some() && can_self_update_in_place();

    Ok(UpdateInfo {
        current_version,
        latest_version,
        update_available,
        release_url: release.html_url,
        release_notes: release.body.unwrap_or_default(),
        installer_name: installer.map(|a| a.name.clone()),
        installer_url: installer.map(|a| a.browser_download_url.clone()),
        installer_size_bytes: installer.map(|a| a.size),
        binary_name: binary.map(|a| a.name.clone()),
        binary_url: binary.map(|a| a.browser_download_url.clone()),
        binary_size_bytes: binary.map(|a| a.size),
        supports_in_place,
        checksum_url: checksum_asset.map(|a| a.browser_download_url.clone()),
        published_at: release.published_at,
    })
}

/// Performs a seamless 1-click update:
/// - **Primary path (In-Place Atomic Swap — ZERO uninstall, ZERO setup wizard):**
///   Downloads the verified executable (`GameLauncher_x64_portable.exe`), verifies SHA-256
///   against `SHA256SUMS.txt`, atomically swaps the running `.exe` (`current -> .old.exe`,
///   `staging -> current`), updates Windows Uninstall `DisplayVersion`, and relaunches itself
///   automatically with `--wait-pid <pid> --updated <version>`.
/// - **Fallback path (Read-only Program Files install):**
///   Downloads the verified NSIS installer and runs it silently (`/S`) without an interactive wizard.
pub async fn download_and_install_update(
    app: AppHandle,
    installer_url: String,
    installer_name: String,
    checksum_url: Option<String>,
    binary_url: Option<String>,
    binary_name: Option<String>,
    latest_version: Option<String>,
) -> Result<(), String> {
    let use_in_place =
        binary_url.is_some() && binary_name.is_some() && can_self_update_in_place();

    let (download_url, asset_name) = if use_in_place {
        (binary_url.unwrap(), binary_name.unwrap())
    } else {
        (installer_url, installer_name)
    };

    if !is_trusted_release_url(&download_url) {
        return Err("Güvenilmeyen güncelleme bağlantısı engellendi.".into());
    }
    if let Some(ref c_url) = checksum_url {
        if !is_trusted_release_url(c_url) {
            return Err("Güvenilmeyen doğrulama bağlantısı engellendi.".into());
        }
    }

    let safe_name = Path::new(&asset_name)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| s.ends_with(".exe") || s.ends_with(".msi"))
        .ok_or_else(|| "Geçersiz güncelleme dosyası adı.".to_string())?
        .to_string();

    let client = Client::builder()
        .user_agent(format!("GameLauncher/{}", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(300))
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
        .get(&download_url)
        .send()
        .await
        .map_err(|e| format!("Güncelleme indirilemedi: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("İndirme başarısız (HTTP {}).", resp.status()));
    }

    let total_bytes = resp.content_length().unwrap_or(0);

    let target_path = if use_in_place {
        let exe = std::env::current_exe()
            .map_err(|e| format!("Mevcut uygulama yolu bulunamadı: {e}"))?;
        let dir = exe
            .parent()
            .ok_or_else(|| "Uygulama klasörü bulunamadı.".to_string())?;
        dir.join(".gamelauncher_update_staging.exe")
    } else {
        let update_dir = std::env::temp_dir().join("GameLauncherUpdate");
        fs::create_dir_all(&update_dir)
            .map_err(|e| format!("Geçici dizin oluşturulamadı: {e}"))?;
        update_dir.join(&safe_name)
    };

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
    file.flush().map_err(|e| format!("Dosya yazılamadı: {e}"))?;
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
            stage: if use_in_place {
                "applying".into()
            } else {
                "launching".into()
            },
        },
    );

    if use_in_place {
        apply_in_place_swap(&target_path, latest_version.as_deref())?;
        app.exit(0);
        return Ok(());
    }

    // Fallback: Silent NSIS/MSI upgrade for read-only Program Files installations
    #[cfg(target_os = "windows")]
    {
        if safe_name.to_lowercase().ends_with(".msi") {
            Command::new("msiexec.exe")
                .args(["/i", &target_path.to_string_lossy(), "/passive"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NEW_PROCESS_GROUP)
                .spawn()
                .map_err(|e| format!("MSI güncellemesi başlatılamadı: {e}"))?;
        } else {
            Command::new(&target_path)
                .arg("/S")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NEW_PROCESS_GROUP)
                .spawn()
                .map_err(|e| format!("Sessiz güncelleme başlatılamadı: {e}"))?;
        }
    }

    app.exit(0);
    Ok(())
}

/// Atomically swaps the running Windows executable with the SHA-256 verified replacement
/// (no uninstall, no wizard, shortcuts stay intact) and spawns the updated app automatically.
fn apply_in_place_swap(staging_exe: &Path, latest_version: Option<&str>) -> Result<(), String> {
    let current_exe =
        std::env::current_exe().map_err(|e| format!("Mevcut uygulama yolu okunamadı: {e}"))?;
    let old_exe = old_backup_path(&current_exe);

    if old_exe.exists() {
        let _ = fs::remove_file(&old_exe);
    }

    // Step 1: Rename running executable to `.old.exe` (supported on Windows NTFS while running!)
    fs::rename(&current_exe, &old_exe)
        .map_err(|e| format!("Mevcut dosya yedeklenemedi: {e}"))?;

    // Step 2: Move verified new binary into the exact original path (rollback on failure)
    if let Err(e) = fs::rename(staging_exe, &current_exe) {
        let _ = fs::rename(&old_exe, &current_exe);
        return Err(format!("Yeni sürüm yerine yerleştirilemedi: {e}"));
    }

    // Step 3: Keep Windows Installed Apps DisplayVersion in sync
    if let Some(ver) = latest_version {
        update_windows_uninstall_display_version(ver);
    }

    // Step 4: Relaunch updated executable cleanly, waiting for this PID to exit first
    let mut cmd = Command::new(&current_exe);
    cmd.arg("--wait-pid").arg(std::process::id().to_string());
    if let Some(ver) = latest_version {
        cmd.arg("--updated").arg(ver);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NEW_PROCESS_GROUP);

    cmd.spawn()
        .map_err(|e| format!("Güncellenen uygulama yeniden başlatılamadı: {e}"))?;

    Ok(())
}

#[cfg(target_os = "windows")]
fn update_windows_uninstall_display_version(version: &str) {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};
    use winreg::RegKey;

    for subkey in [
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\GameLauncher",
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\com.gamelauncher.app",
    ] {
        if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(subkey, KEY_SET_VALUE)
        {
            let _ = key.set_value("DisplayVersion", &version);
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn update_windows_uninstall_display_version(_version: &str) {}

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
        assert!(is_newer_version("0.2.1", "0.2.2"));
        assert!(!is_newer_version("0.1.1", "0.1.1"));
        assert!(!is_newer_version("0.2.0", "0.1.9"));
    }

    #[test]
    fn test_find_expected_sha256_and_trusted_url() {
        let sample = concat!(
            "5d6f3eb4ed9fce4b0ac2f8ab6d0e22dfe25a5d93ce1ca6ea15944d69dcc15b8a  GameLauncher_0.1.1_x64-setup.exe\n",
            "5caab69525a456030aff84246ec7eb7410759186b5b661e942b05757435585d6  GameLauncher_x64_portable.exe\n"
        );
        assert_eq!(
            find_expected_sha256(sample, "GameLauncher_0.1.1_x64-setup.exe").as_deref(),
            Some("5d6f3eb4ed9fce4b0ac2f8ab6d0e22dfe25a5d93ce1ca6ea15944d69dcc15b8a")
        );
        assert_eq!(
            find_expected_sha256(sample, "GameLauncher_x64_portable.exe").as_deref(),
            Some("5caab69525a456030aff84246ec7eb7410759186b5b661e942b05757435585d6")
        );
        assert!(is_trusted_release_url(
            "https://github.com/kadircanak-collab/GameLauncher/releases/download/v0.2.2/GameLauncher_x64_portable.exe"
        ));
        assert!(!is_trusted_release_url("https://evil.example.com/setup.exe"));
    }

    #[test]
    fn test_old_backup_path() {
        let p = Path::new(r"C:\Users\Test\AppData\Local\GameLauncher\game-launcher.exe");
        assert!(old_backup_path(p)
            .to_string_lossy()
            .ends_with("game-launcher.old.exe"));
    }
}
