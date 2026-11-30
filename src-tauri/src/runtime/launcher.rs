use crate::db::models::GameRecord;
use std::path::Path;
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Launches a game via its direct executable, Riot Client CLI args, or platform URI
/// (steam://, com.epicgames.launcher://, etc.). Returns spawned OS PID if launched directly.
pub fn launch_game_process(game: &GameRecord) -> Result<Option<u32>, String> {
    // Handle Riot Client custom launch URI: riotclient://<product>/<patchline>?exe=<encoded_exe>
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
                let child = Command::new(&rc_exe)
                    .args([
                        format!("--launch-product={product}"),
                        format!("--launch-patchline={patchline}"),
                    ])
                    .spawn()
                    .map_err(|e| format!("Riot Client başlatılamadı: {e}"))?;
                return Ok(Some(child.id()));
            }
        }
    }

    // Prefer direct executable for custom, GOG, Xbox (gamelaunchhelper), and direct Epic installs
    if let Some(ref exe) = game.executable_path {
        let exe_path = Path::new(exe);
        if exe_path.exists()
            && (matches!(game.source.as_str(), "custom" | "gog" | "xbox")
                || game.launch_uri.is_none())
        {
            let mut cmd = Command::new(exe_path);
            if let Some(parent) = exe_path.parent() {
                cmd.current_dir(parent);
            }
            let child = cmd
                .spawn()
                .map_err(|e| format!("Oyun çalıştırılamadı ({exe}): {e}"))?;
            return Ok(Some(child.id()));
        }
    }

    if let Some(ref uri) = game.launch_uri {
        open_uri_windows(uri)?;
        return Ok(None);
    }

    if let Some(ref exe) = game.executable_path {
        let exe_path = Path::new(exe);
        if exe_path.exists() {
            let mut cmd = Command::new(exe_path);
            if let Some(parent) = exe_path.parent() {
                cmd.current_dir(parent);
            }
            let child = cmd
                .spawn()
                .map_err(|e| format!("Oyun çalıştırılamadı ({exe}): {e}"))?;
            return Ok(Some(child.id()));
        }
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
            .spawn()
            .map_err(|e| format!("Explorer açılamadı: {e}"))?;
    }
    Ok(())
}

pub fn open_uri_windows(uri: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(["/C", "start", "", uri])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Bağlantı açılamadı ({uri}): {e}"))?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = uri;
        Err("Yalnızca Windows desteklenir".into())
    }
}
