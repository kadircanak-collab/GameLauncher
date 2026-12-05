use crate::db::models::RunningGameStatus;
use crate::db::Database;
use chrono::{DateTime, Utc};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Debug, Clone)]
pub struct ActiveSession {
    pub game_id: String,
    pub title: String,
    pub started_at: DateTime<Utc>,
    pub pid: Option<u32>,
    pub exe_name: Option<String>,
    pub install_dir_lower: Option<String>,
    pub record_local_playtime: bool,
}

pub struct PlaytimeTracker {
    pub active: Arc<Mutex<Option<ActiveSession>>>,
}

impl PlaytimeTracker {
    pub fn new() -> Self {
        Self {
            active: Arc::new(Mutex::new(None)),
        }
    }

    pub fn current_status(&self) -> Option<RunningGameStatus> {
        let guard = self.active.lock().ok()?;
        let session = guard.as_ref()?;
        let elapsed = (Utc::now() - session.started_at).num_seconds().max(0);
        Some(RunningGameStatus {
            game_id: session.game_id.clone(),
            title: session.title.clone(),
            started_at: session.started_at.to_rfc3339(),
            elapsed_seconds: elapsed,
        })
    }

    /// Starts lightweight background monitoring for a launched game on a dedicated OS thread
    /// (never blocking Tokio or the UI thread). Restores GameLauncher smoothly when the game exits.
    /// For Steam/Epic/GOG (`record_local_playtime = false`), authoritative playtime comes directly
    /// from the platform instead of local process timing.
    #[allow(clippy::too_many_arguments)]
    pub fn start_tracking(
        &self,
        app: AppHandle,
        db: Arc<Database>,
        game_id: String,
        title: String,
        pid: Option<u32>,
        executable_path: Option<String>,
        install_path: Option<String>,
        record_local_playtime: bool,
    ) {
        let exe_name = executable_path
            .as_deref()
            .and_then(|p| Path::new(p).file_name())
            .and_then(|s| s.to_str())
            .map(|s| s.to_lowercase());
        let install_dir_lower = install_path.map(|p| p.to_lowercase());

        let started_at = Utc::now();
        let session = ActiveSession {
            game_id: game_id.clone(),
            title: title.clone(),
            started_at,
            pid,
            exe_name: exe_name.clone(),
            install_dir_lower: install_dir_lower.clone(),
            record_local_playtime,
        };

        if let Ok(mut guard) = self.active.lock() {
            *guard = Some(session);
        }

        let _ = app.emit(
            "game-session-started",
            RunningGameStatus {
                game_id: game_id.clone(),
                title: title.clone(),
                started_at: started_at.to_rfc3339(),
                elapsed_seconds: 0,
            },
        );

        let active_ref = Arc::clone(&self.active);

        std::thread::spawn(move || {
            let mut sys = System::new();
            let refresh_kind =
                ProcessRefreshKind::nothing().with_exe(sysinfo::UpdateKind::OnlyIfNotSet);

            // Give URI-launched games (Steam/Epic/Xbox) up to 60 seconds to spawn their real process
            let mut ever_seen = pid.is_some();
            let mut startup_checks = 0u32;
            let mut missed_checks = 0u32;

            loop {
                std::thread::sleep(Duration::from_secs(4));

                let still_current = active_ref
                    .lock()
                    .ok()
                    .and_then(|g| {
                        g.as_ref()
                            .map(|s| s.game_id == game_id && s.started_at == started_at)
                    })
                    .unwrap_or(false);
                if !still_current {
                    return;
                }

                sys.refresh_processes_specifics(ProcessesToUpdate::All, true, refresh_kind);

                let running =
                    is_game_running(&sys, pid, exe_name.as_deref(), install_dir_lower.as_deref());

                if running {
                    ever_seen = true;
                    missed_checks = 0;
                } else if !ever_seen {
                    startup_checks += 1;
                    if startup_checks >= 15 {
                        break;
                    }
                } else {
                    missed_checks += 1;
                    if missed_checks >= 2 {
                        break;
                    }
                }
            }

            let ended_at = Utc::now();
            let duration = (ended_at - started_at).num_seconds().max(0);

            if let Ok(mut guard) = active_ref.lock() {
                if guard.as_ref().map(|s| s.game_id == game_id).unwrap_or(false) {
                    *guard = None;
                }
            }

            // Only record local playtime for non-Steam/Epic/GOG titles, and require >= 60s of real play
            // so accidental clicks or instant exits never falsely mark a game as played!
            if record_local_playtime && ever_seen && duration >= 60 {
                let _ = db.record_play_session(
                    &game_id,
                    &started_at.to_rfc3339(),
                    &ended_at.to_rfc3339(),
                    duration,
                );
            }

            let _ = app.emit("game-session-ended", &game_id);

            // Gently restore GameLauncher window when the game closes
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.unminimize();
            }
        });
    }

    pub fn stop_tracking(&self, db: &Database) -> Result<(), String> {
        let popped = self
            .active
            .lock()
            .map_err(|_| "Tracker kilidi alınamadı".to_string())?
            .take();
        if let Some(session) = popped {
            let ended_at = Utc::now();
            let duration = (ended_at - session.started_at).num_seconds().max(0);
            if session.record_local_playtime && duration >= 60 {
                db.record_play_session(
                    &session.game_id,
                    &session.started_at.to_rfc3339(),
                    &ended_at.to_rfc3339(),
                    duration,
                )?;
            }
        }
        Ok(())
    }
}

fn is_game_running(
    sys: &System,
    pid: Option<u32>,
    exe_name: Option<&str>,
    install_dir_lower: Option<&str>,
) -> bool {
    if let Some(p) = pid {
        if sys.process(Pid::from_u32(p)).is_some() {
            return true;
        }
    }

    for process in sys.processes().values() {
        if let Some(target_exe) = exe_name {
            if process.name().to_string_lossy().to_lowercase() == target_exe {
                return true;
            }
        }
        if let Some(target_dir) = install_dir_lower {
            if let Some(exe) = process.exe() {
                if exe.to_string_lossy().to_lowercase().starts_with(target_dir) {
                    return true;
                }
            }
        }
    }

    false
}
