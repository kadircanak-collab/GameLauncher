use crate::db::models::GameRecord;
use std::path::Path;
use std::process::{Command, Stdio};
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const DETACHED_PROCESS: u32 = 0x00000008;
#[cfg(target_os = "windows")]
const CREATE_NEW_PROCESS_GROUP: u32 = 0x00000200;

/// Launches a game cleanly on Windows:
/// - Steam / Epic URIs -> native Win32 ShellExecuteW via `tauri_plugin_opener` (never `cmd /C start`,
///   which corrupts `%3A` and `&` in Epic URIs!).
/// - Xbox / Store (`gamelaunchhelper.exe`) -> native ShellExecuteW so Gaming Services activation works.
/// - Riot Games -> detached `RiotClientServices.exe --launch-product=... --launch-patchline=...`.
/// - Standalone / GOG / 3rd-party `.exe` -> fully detached Windows process with null stdio so
///   games never inherit parent pipes or freeze on a black screen.
pub fn launch_game_process(app: &AppHandle, game: &GameRecord) -> Result<Option<u32>, String> {
    // 1. Riot Client custom launch URI
    if let Some(ref uri) = game.launch_uri {
        if let Some(rest) = uri.strip_prefix("riotclient://") {
            let (path_part, query_part) = rest.split_once('?').unwrap_or((rest, ""));
            let (product, patchline) = path_part.split_once('/').unwrap_or((path_part, "live"));
            let rc_exe = query_part
                .strip_prefix("exe=")
                .and_then(|e| urlencoding::decode(e).ok())
                .map(|c| c.into_owned())
                .or_else(|| game.executable_path.clone())
                .unwrap_or_else(|| r"C:\Riot Games\Riot Client\RiotClientServices.exe".into());

            if Path::new(&rc_exe).exists() {
                let mut cmd = Command::new(&rc_exe);
                cmd.args([
                    format!("--launch-product={product}"),
                    format!("--launch-patchline={patchline}"),
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
                #[cfg(target_os = "windows")]
                cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);

                let child = cmd
                    .spawn()
                    .map_err(|e| format!("Riot Client başlatılamadı: {e}"))?;
                return Ok(Some(child.id()));
            }
        }

        // 1b. Blizzard Battle.net custom launch URI -> detached Battle.net.exe --exec="launch <uid>"
        if let Some(rest) = uri.strip_prefix("battlenet-launch://") {
            let (uid, query_part) = rest.split_once('?').unwrap_or((rest, ""));
            let bnet_exe = query_part
                .strip_prefix("exe=")
                .and_then(|e| urlencoding::decode(e).ok())
                .map(|c| c.into_owned())
                .unwrap_or_else(|| r"C:\Program Files (x86)\Battle.net\Battle.net.exe".into());

            if Path::new(&bnet_exe).exists() && !uid.is_empty() {
                let mut cmd = Command::new(&bnet_exe);
                cmd.arg(format!("--exec=launch {uid}"))
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                #[cfg(target_os = "windows")]
                cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);

                cmd.spawn()
                    .map_err(|e| format!("Battle.net başlatılamadı: {e}"))?;
                return Ok(None);
            }
        }

        // 1c. Battlestate Games Launcher (Escape from Tarkov / Arena) -> detached BsgLauncher.exe
        // Returns Ok(None) so PlaytimeTracker monitors the real `EscapeFromTarkov.exe` process instead of the launcher.
        if let Some(rest) = uri.strip_prefix("bsg-launch://") {
            let (_game_tag, query_part) = rest.split_once('?').unwrap_or((rest, ""));
            let bsg_exe = query_part
                .strip_prefix("exe=")
                .and_then(|e| urlencoding::decode(e).ok())
                .map(|c| c.into_owned())
                .filter(|p| Path::new(p).is_file())
                .or_else(crate::scanners::bsg::find_bsg_launcher_exe);

            if let Some(launcher_path) = bsg_exe {
                let p = Path::new(&launcher_path);
                let mut cmd = Command::new(p);
                if let Some(parent) = p.parent() {
                    cmd.current_dir(parent);
                }
                cmd.stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                #[cfg(target_os = "windows")]
                cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);

                cmd.spawn()
                    .map_err(|e| format!("Battlestate Games Launcher başlatılamadı: {e}"))?;
                return Ok(None);
            }
        }
    }

    // 2. Xbox / Microsoft Store games -> launch via Windows Shell (ShellExecuteW)
    if game.source == "xbox" {
        if let Some(ref exe) = game.executable_path {
            if Path::new(exe).exists() {
                app.opener()
                    .open_path(exe, None::<&str>)
                    .map_err(|e| format!("Xbox oyunu başlatılamadı ({exe}): {e}"))?;
                return Ok(None);
            }
        }
    }

    // 3. Steam / Epic / Ubisoft Connect / EA App / Battle.net URIs -> native ShellExecuteW
    if matches!(game.source.as_str(), "steam" | "epic" | "ubisoft" | "ea" | "battlenet") {
        if let Some(ref uri) = game.launch_uri {
            if !uri.starts_with("battlenet-launch://") {
                app.opener()
                    .open_url(uri, None::<&str>)
                    .map_err(|e| format!("Platform bağlantısı açılamadı ({uri}): {e}"))?;
                return Ok(None);
            }
        }
    }

    // 4. Direct executable for custom / GOG / Epic without URI -> detached process with null stdio
    if let Some(ref exe) = game.executable_path {
        let exe_path = Path::new(exe);
        if exe_path.exists() {
            let mut cmd = Command::new(exe_path);
            if let Some(parent) = exe_path.parent() {
                cmd.current_dir(parent);
            }
            cmd.stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            #[cfg(target_os = "windows")]
            cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);

            let child = cmd
                .spawn()
                .map_err(|e| format!("Oyun çalıştırılamadı ({exe}): {e}"))?;
            return Ok(Some(child.id()));
        }
    }

    // 5. Fallback to any launch URI via ShellExecuteW
    if let Some(ref uri) = game.launch_uri {
        app.opener()
            .open_url(uri, None::<&str>)
            .map_err(|e| format!("Bağlantı açılamadı ({uri}): {e}"))?;
        return Ok(None);
    }

    Err("Bu oyun için çalıştırılabilir dosya veya başlatma bağlantısı bulunamadı.".into())
}

pub fn open_folder_in_explorer(path: &str) -> Result<(), String> {
    let p = Path::new(path);
    if !p.exists() {
        return Err(format!("Klasör bulunamadı: {path}"));
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("explorer.exe")
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Explorer açılamadı: {e}"))?;
    }
    Ok(())
}
