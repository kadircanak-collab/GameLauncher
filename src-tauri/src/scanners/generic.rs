use crate::db::models::ScanCandidate;
use crate::runtime::disk_size::compute_dir_size_bytes;
use rayon::prelude::*;
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use uuid::Uuid;
use walkdir::WalkDir;

/// Directories that are strictly system, development, backup, launcher-runtime, or non-game apps.
/// Never entered and never evaluated as games.
const BLACKLISTED_DIR_NAMES: &[&str] = &[
    "windows",
    "programdata",
    "appdata",
    "$recycle.bin",
    "system volume information",
    "recovery",
    "perflogs",
    "msocache",
    "config.msi",
    "boot",
    "inetpub",
    "intel",
    "amd",
    "nvidia corporation",
    "nvidia",
    "realtek",
    "microsoft",
    "microsoft office",
    "microsoft visual studio",
    "microsoft sdks",
    "microsoft.net",
    "microsoft gameinput",
    "windowsapps",
    "windows defender",
    "windows nt",
    "windows powershell",
    "internet explorer",
    "common files",
    "google",
    "mozilla firefox",
    "mozilla",
    "brave",
    "opera",
    "vivaldi",
    "adobe",
    "jetbrains",
    "visual studio code",
    "vscode",
    "cursor",
    "antigravity",
    "docker",
    "vmware",
    "virtualbox",
    "oracle",
    "java",
    "eclipse adoptium",
    "python",
    "python312",
    "nodejs",
    "npm",
    "pnpm",
    "dotnet",
    "rust",
    "cargo",
    "git",
    "github cli",
    "android",
    "gradle",
    "node_modules",
    ".git",
    ".cache",
    "discord",
    "spotify",
    "telegram desktop",
    "whatsapp",
    "vlc",
    "videolan",
    "obs-studio",
    "7-zip",
    "winrar",
    "notepad++",
    "foxit",
    "foxit software",
    "huawei",
    "honor",
    "honorsuite",
    "aomei",
    "capframex",
    "bleachbit",
    "rivatuner statistics server",
    "corsair",
    "logitech",
    "razer",
    "steelseries",
    "msi afterburner",
    "wireguard",
    "openvpn",
    "steam",
    "steamlibrary",
    "gog galaxy",
    "xboxgames",
    "riot games",
    "riot vanguard",
    "ubisoft",
    "ubisoft game launcher",
    "electronic arts",
    "battle.net",
    "epic online services",
    "launcher",
    "portal",
    "directxredist",
    "redist",
    "_commonredist",
    "commonredist",
    "autocad",
    "netcad",
    "solidworks",
    "matlab",
    "blender",
    "yedek",
    "backup",
    "backups",
    "drivers",
    "kurulum",
];

/// Container / library root folder names that may HOLD games as children,
/// but must NEVER themselves be detected or named as a game.
const CONTAINER_DIR_NAMES: &[&str] = &[
    "program files",
    "program files (x86)",
    "games",
    "game",
    "oyunlar",
    "oyun",
    "gog games",
    "epic games",
    "epicgames",
    "ea games",
    "origin games",
    "xbox games",
    "ubisoft games",
    "blizzard",
    "battlestate games",
    "emulators",
    "repacks",
    "downloads",
    "steamapps",
    "common",
];

/// Structural engine/game subfolder names that must NEVER be used as a game's title,
/// and ARE allowed to contain the primary `.exe` inside a parent game directory.
const STRUCTURAL_SUBFOLDER_NAMES: &[&str] = &[
    "content",
    "live",
    "pbe",
    "game",
    "games",
    "bin",
    "binaries",
    "win64",
    "win32",
    "wingdk",
    "x64",
    "x86",
    "retail",
    "shipping",
    "release",
    "build",
    "data",
    "engine",
    "client",
    "exec",
    "app",
    "system",
    "program",
    "windows",
    "pc",
    "dist",
    "source",
    "launcher",
];

/// Executables that are helpers, installers, crash handlers, overlays, or platform launchers — never the game itself.
const EXCLUDED_EXE_SUBSTRINGS: &[&str] = &[
    "unins",
    "setup",
    "install",
    "crashhandler",
    "crashreport",
    "crs-handler",
    "crs-uploader",
    "unitycrashhandler",
    "vc_redist",
    "vcredist",
    "dxsetup",
    "ueprereq",
    "updater",
    "update",
    "redist",
    "cefprocess",
    "subprocess",
    "eac_launcher",
    "easyanticheat",
    "battleye",
    "beservice",
    "activation",
    "cleanup",
    "touchup",
    "configtool",
    "benchmark",
    "qtwebengine",
    "redprelauncher",
    "redlauncher",
    "eosoverlay",
    "epicgameslauncher",
    "epicwebhelper",
    "unrealversionselector",
    "gamelaunchhelper",
    "riotclient",
    "ubisoftconnect",
    "eadesktop",
    "battle.net",
    "bsglauncher",
    "python",
    "node.exe",
];

/// Exact or prefix-matched Game Engine & Game SDK DLL fingerprints.
/// Only includes genuine game-specific engines/SDKs (no generic Windows system/UI DLLs).
const GAME_SDK_PREFIXES: &[(&str, i32, &str, bool)] = &[
    ("unityplayer.dll", 55, "Unity Engine", true),
    ("crysystem.dll", 55, "CryEngine", true),
    ("steam_api", 40, "Steamworks SDK", true),
    ("eossdk", 40, "Epic Online Services", true),
    ("gameservicesepic", 35, "Epic Game Services", true),
    ("galaxy64.dll", 40, "GOG Galaxy SDK", true),
    ("galaxy.dll", 40, "GOG Galaxy SDK", true),
    ("uplay_r1_loader", 40, "Ubisoft SDK", true),
    ("bink2w", 30, "Bink Video", true),
    ("binkw", 25, "Bink Video", true),
    ("fmodstudio", 30, "FMOD Audio", true),
    ("fmod", 20, "FMOD Audio", false),
    ("aksoundengine", 30, "Wwise Audio", true),
    ("physx", 30, "NVIDIA PhysX", true),
    ("nvngx_", 35, "NVIDIA DLSS", true),
    ("sl.interposer", 30, "NVIDIA Streamline", true),
    ("amd_fidelityfx", 35, "AMD FSR", true),
    ("amd_ags_", 30, "AMD AGS Game SDK", true),
    ("libxess", 30, "Intel XeSS", true),
    ("oo2core_", 30, "Oodle Compression", true),
    ("oo2ext_", 30, "Oodle Compression", true),
    ("dstorage.dll", 30, "DirectStorage", true),
    ("gfsdk_", 30, "NVIDIA GameWorks", true),
    ("onlinefix", 35, "OnlineFix", true),
    ("steamclient", 35, "Steam Client DLL", true),
    ("goldberg", 35, "Goldberg Emu", true),
    ("emp.dll", 35, "Game Runtime DLL", true),
    ("rld.dll", 35, "Game Runtime DLL", true),
    ("d3dx9_", 15, "DirectX 9 Game SDK", false),
    ("d3dx10_", 15, "DirectX 10 Game SDK", false),
    ("d3dx11_", 15, "DirectX 11 Game SDK", false),
    ("xaudio2_", 15, "XAudio2 Game Audio", false),
    ("xinput1_", 10, "XInput Controller", false),
    ("sdl2.dll", 15, "SDL2", false),
];

/// Exclusively game-data archive extensions (intentionally excludes `.img` which is common for disk images/backups).
const GAME_ARCHIVE_EXTENSIONS: &[&str] = &[
    "archive", "pak", "vpk", "bsa", "ba2", "rpf", "forge", "cpk", "wad", "pck", "rpa", "rgss3a",
    "rgss2a", "assets", "unity3d", "big", "upk", "uasset", "sdfdata",
];

pub fn list_available_drives() -> Vec<String> {
    let mut drives = Vec::new();
    for letter in b'C'..=b'Z' {
        let root = format!("{}:\\", letter as char);
        let p = Path::new(&root);
        if p.exists() && fs::read_dir(p).is_ok() {
            drives.push(root);
        }
    }
    drives
}

/// Returns true if a folder path should never be stored as a game candidate
/// (e.g. `E:\EpicGames`, `D:\Epic Games\Launcher\Portal`, `D:\netcad autocad yedek`).
pub fn is_container_or_blacklisted_folder(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return true;
    };
    let lower = name.to_lowercase();
    if is_blacklisted_dir(&lower)
        || is_container_dir(&lower)
        || STRUCTURAL_SUBFOLDER_NAMES.contains(&lower.as_str())
    {
        return true;
    }
    // Also reject any folder nested inside an Epic/Steam/Riot/Ubisoft/EA launcher directory
    let full = path.to_string_lossy().to_lowercase();
    full.contains("\\epic games\\launcher")
        || full.contains("\\epic online services")
        || full.contains("\\ubisoft game launcher\\")
        || full.contains("\\riot client\\")
        || full.contains("\\battle.net\\")
        || full.contains("\\bsglauncher")
}

/// Returns true if an executable path is a known non-game helper/overlay/installer.
pub fn is_excluded_exe_path(path: &Path) -> bool {
    let lower = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    is_excluded_exe(&lower)
}

/// Scans all selected Windows drives (or all drives if None) for 3rd-party / standalone games
/// using an intelligent deep game fingerprint scoring engine while excluding regular applications,
/// container folders, and dedicated platform libraries.
pub fn scan_third_party_games(
    known_install_paths: &HashSet<String>,
    selected_drives: Option<Vec<String>>,
) -> (Vec<ScanCandidate>, Vec<String>) {
    let drives = selected_drives
        .filter(|d| !d.is_empty())
        .unwrap_or_else(list_available_drives);

    let candidate_dirs = collect_candidate_directories(&drives, known_install_paths);

    let mut found: Vec<ScanCandidate> = candidate_dirs
        .into_par_iter()
        .filter_map(|dir| evaluate_game_directory(&dir))
        .collect();

    // Remove nested folders if a parent directory was already detected as a game
    found.sort_by_key(|c| c.folder_path.len());
    let mut deduped: Vec<ScanCandidate> = Vec::new();
    for cand in found {
        let lower = cand.folder_path.to_lowercase();
        let is_nested = deduped.iter().any(|parent| {
            let p = parent.folder_path.to_lowercase();
            lower == p || lower.starts_with(&format!("{p}\\"))
        });
        if !is_nested
            && !is_known_or_nested_path(Path::new(&cand.folder_path), known_install_paths)
        {
            deduped.push(cand);
        }
    }

    deduped.sort_by(|a, b| {
        b.confidence_score
            .cmp(&a.confidence_score)
            .then_with(|| a.detected_title.cmp(&b.detected_title))
    });

    (deduped, drives)
}

fn collect_candidate_directories(
    drives: &[String],
    known_install_paths: &HashSet<String>,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();

    for drive in drives {
        let root = PathBuf::from(drive);
        let Ok(top_entries) = fs::read_dir(&root) else {
            continue;
        };

        for entry in top_entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let lower = name.to_lowercase();
            if is_blacklisted_dir(&lower) || lower.starts_with('.') || lower.starts_with('$') {
                continue;
            }
            if is_known_or_nested_path(&path, known_install_paths) {
                continue;
            }

            if is_container_dir(&lower) {
                collect_subfolders(&path, 4, known_install_paths, &mut dirs);
            } else if lower == "users" {
                if let Ok(users) = fs::read_dir(&path) {
                    for u in users.flatten() {
                        let up = u.path();
                        if !up.is_dir() {
                            continue;
                        }
                        for sub in [
                            "Games",
                            "Oyunlar",
                            "Epic Games",
                            "EpicGames",
                            "Downloads",
                            "Desktop",
                            "Documents",
                        ] {
                            let sp = up.join(sub);
                            if sp.is_dir() {
                                collect_subfolders(&sp, 3, known_install_paths, &mut dirs);
                            }
                        }
                    }
                }
            } else {
                dirs.push(path.clone());
                collect_subfolders(&path, 3, known_install_paths, &mut dirs);
            }
        }
    }

    dirs
}

fn collect_subfolders(
    parent: &Path,
    depth: usize,
    known_install_paths: &HashSet<String>,
    out: &mut Vec<PathBuf>,
) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_dir() {
            continue;
        }
        let Some(name) = p.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let lower = name.to_lowercase();
        if is_blacklisted_dir(&lower)
            || lower.starts_with('.')
            || lower.starts_with('$')
            || STRUCTURAL_SUBFOLDER_NAMES.contains(&lower.as_str())
        {
            continue;
        }
        if is_known_or_nested_path(&p, known_install_paths) {
            continue;
        }
        // Container folders nested inside Program Files / Games (e.g. `Program Files\Epic Games`)
        // must ONLY be recursed into, NEVER emitted themselves as a game!
        if is_container_dir(&lower) {
            if depth > 1 {
                collect_subfolders(&p, depth - 1, known_install_paths, out);
            }
            continue;
        }
        out.push(p.clone());
        if depth > 1 {
            collect_subfolders(&p, depth - 1, known_install_paths, out);
        }
    }
}

fn is_blacklisted_dir(lower_name: &str) -> bool {
    BLACKLISTED_DIR_NAMES.iter().any(|b| {
        lower_name == *b
            || lower_name.starts_with(&format!("{b} "))
            || lower_name.ends_with(&format!(" {b}"))
            || lower_name.contains(&format!(" {b} "))
    })
}

fn is_container_dir(lower_name: &str) -> bool {
    CONTAINER_DIR_NAMES.contains(&lower_name)
}

fn is_known_or_nested_path(path: &Path, known: &HashSet<String>) -> bool {
    let norm = path
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_lowercase();
    known.iter().any(|k| {
        norm == *k || norm.starts_with(&format!("{k}\\")) || k.starts_with(&format!("{norm}\\"))
    })
}

fn has_dedicated_platform_marker(dir: &Path) -> bool {
    dir.join(".egstore").is_dir()
        || dir.join("MicrosoftGame.config").is_file()
        || dir.join("Content").join("MicrosoftGame.config").is_file()
        || dir.join("__Installer").join("installerdata.xml").is_file()
}

/// Evaluates whether a single directory is a real video game (and NOT a normal Windows app
/// or a parent container folder holding separate games).
/// Inspects up to depth 3 inside the folder so deep engines like REDengine (`bin/x64`),
/// Unreal (`Binaries/Win64`), and Source 2 (`game/bin/win64`) are detected accurately.
pub fn evaluate_game_directory(dir: &Path) -> Option<ScanCandidate> {
    if !dir.is_dir() || is_container_or_blacklisted_folder(dir) {
        return None;
    }

    let mut score: i32 = 0;
    let mut has_strong_game_signal = false;
    let mut signals: Vec<String> = Vec::new();
    let mut seen_signal_keys: HashSet<String> = HashSet::new();
    let mut engine_hint = String::from("Bağımsız Oyun");
    let mut exe_candidates: Vec<(PathBuf, u64)> = Vec::new();
    let mut has_data_folder = false;
    let mut has_unreal_structure = false;
    let mut has_redengine_structure = false;
    let mut has_game_archive = false;

    for entry in WalkDir::new(dir)
        .max_depth(3)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            let p = e.path();
            if p == dir {
                return true;
            }
            if e.file_type().is_dir() {
                let lower = p
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                if lower.starts_with('.')
                    || lower.starts_with('$')
                    || is_blacklisted_dir(&lower)
                    || has_dedicated_platform_marker(p)
                {
                    return false;
                }
            }
            true
        })
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if path == dir {
            continue;
        }
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let lower = fname.to_lowercase();

        if entry.file_type().is_dir() {
            if lower.ends_with("_data") {
                has_data_folder = true;
            }
            if lower == "engine" && path.join("Binaries").exists() {
                has_unreal_structure = true;
            }
            if lower == "paks"
                && path
                    .parent()
                    .and_then(|p| p.file_name())
                    .and_then(|s| s.to_str())
                    .map(|s| s.eq_ignore_ascii_case("content"))
                    .unwrap_or(false)
            {
                has_unreal_structure = true;
            }
            if lower == "renpy" && dir.join("game").exists() {
                if seen_signal_keys.insert("renpy".into()) {
                    score += 55;
                    has_strong_game_signal = true;
                    engine_hint = "Ren'Py".into();
                    signals.push("Ren'Py motoru".into());
                }
            }
            if lower == "r6" && dir.join("archive").is_dir() {
                has_redengine_structure = true;
            }
        } else if entry.file_type().is_file() {
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.to_lowercase())
                .unwrap_or_default();

            if ext == "exe" {
                if lower.contains("redprelauncher") {
                    has_redengine_structure = true;
                }
                if !is_excluded_exe(&lower) {
                    let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
                    if lower.contains("-win64-shipping") || lower.contains("-wingdk-shipping") {
                        has_unreal_structure = true;
                    }
                    exe_candidates.push((path.to_path_buf(), sz));
                }
            } else if ext == "dll" {
                for (prefix, pts, label, strong) in GAME_SDK_PREFIXES {
                    if lower == *prefix || lower.starts_with(prefix) {
                        if seen_signal_keys.insert((*label).to_string()) {
                            score += *pts;
                            if *strong {
                                has_strong_game_signal = true;
                            }
                            signals.push((*label).to_string());
                            if *prefix == "unityplayer.dll" {
                                engine_hint = "Unity".into();
                            } else if *prefix == "crysystem.dll" {
                                engine_hint = "CryEngine".into();
                            }
                        }
                        break;
                    }
                }
            } else if GAME_ARCHIVE_EXTENSIONS.contains(&ext.as_str()) {
                has_game_archive = true;
                if ext == "pck" && seen_signal_keys.insert("godot".into()) {
                    engine_hint = "Godot".into();
                    score += 50;
                    has_strong_game_signal = true;
                    signals.push("Godot .pck paketi".into());
                } else if (ext == "rgss3a" || ext == "rgss2a")
                    && seen_signal_keys.insert("rpgmaker".into())
                {
                    engine_hint = "RPG Maker".into();
                    score += 55;
                    has_strong_game_signal = true;
                    signals.push("RPG Maker paketi".into());
                } else if ext == "archive" {
                    has_redengine_structure = true;
                }
            }
        }
    }

    if has_data_folder && signals.iter().any(|s| s.contains("Unity")) {
        score += 20;
        has_strong_game_signal = true;
        signals.push("Unity *_Data klasörü".into());
    }

    if has_unreal_structure {
        score += 60;
        has_strong_game_signal = true;
        engine_hint = "Unreal Engine".into();
        signals.push("Unreal Engine yapısı".into());
    }

    if has_redengine_structure {
        score += 60;
        has_strong_game_signal = true;
        engine_hint = "REDengine".into();
        signals.push("REDengine oyun yapısı".into());
    }

    if has_game_archive {
        score += 20;
        signals.push("Oyun veri arşivi".into());
    }

    if exe_candidates.is_empty() || score < 50 || !has_strong_game_signal {
        return None;
    }

    signals.sort();
    signals.dedup();

    let primary_exe = select_primary_executable(dir, &exe_candidates)?;

    // Golden Playnite/Container-Rejection Rule:
    // If the chosen primary `.exe` lives inside a named child directory that is NOT a structural
    // engine subfolder (e.g. `E:\MyGames\GodofWarRagnarok\GoWR.exe`), then `dir` (`E:\MyGames`)
    // is a PARENT CONTAINER, NOT the game itself! Reject `dir` so the actual child folder wins.
    if !exe_belongs_directly_to_game_dir(dir, &primary_exe) {
        return None;
    }

    let disk_size_bytes = compute_dir_size_bytes(dir) as i64;

    if disk_size_bytes >= 150 * 1024 * 1024 {
        score += 10;
    }

    let detected_title = resolve_game_title(dir);

    Some(ScanCandidate {
        id: Uuid::new_v4().to_string(),
        detected_title,
        folder_path: dir.to_string_lossy().to_string(),
        executable_path: primary_exe.to_string_lossy().to_string(),
        engine_hint,
        signals,
        confidence_score: score.min(100),
        disk_size_bytes,
        status: "pending".into(),
    })
}

/// Verifies that `primary_exe` either sits directly in `dir` OR inside a structural engine
/// subfolder of `dir` (`bin`, `Binaries`, `Content`, `Game`, `*_Data`, or a nested subfolder
/// sharing the same normalized name as `dir` — standard for Unreal Engine games).
fn exe_belongs_directly_to_game_dir(dir: &Path, primary_exe: &Path) -> bool {
    let Ok(rel) = primary_exe.strip_prefix(dir) else {
        return false;
    };
    let mut comps = rel.components().filter_map(|c| match c {
        Component::Normal(s) => s.to_str(),
        _ => None,
    });
    let Some(first) = comps.next() else {
        return false;
    };
    // Directly inside `dir` (no intermediate subfolder)
    if comps.next().is_none() {
        return true;
    }

    let first_lower = first.to_lowercase();
    if STRUCTURAL_SUBFOLDER_NAMES.contains(&first_lower.as_str())
        || first_lower.ends_with("_data")
        || first_lower.starts_with("win")
    {
        return true;
    }

    // Unreal Engine pattern: `MyGame\MyGame\Binaries\Win64\MyGame-Win64-Shipping.exe`
    let dir_norm = dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase()
        .replace([' ', '_', '-'], "");
    let first_norm = first_lower.replace([' ', '_', '-'], "");
    !dir_norm.is_empty()
        && (first_norm == dir_norm
            || dir_norm.starts_with(&first_norm)
            || first_norm.starts_with(&dir_norm))
}

/// Finds the primary game executable inside a game folder (up to depth 3).
pub fn find_primary_executable_deep(dir: &Path) -> Option<PathBuf> {
    let mut exes = Vec::new();
    for entry in WalkDir::new(dir)
        .max_depth(3)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let p = entry.path();
        if p.extension()
            .and_then(|s| s.to_str())
            .map(|e| e.eq_ignore_ascii_case("exe"))
            .unwrap_or(false)
        {
            let lower = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_lowercase();
            if !is_excluded_exe(&lower) {
                let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
                exes.push((p.to_path_buf(), sz));
            }
        }
    }
    select_primary_executable(dir, &exes)
}

fn is_excluded_exe(lower_name: &str) -> bool {
    EXCLUDED_EXE_SUBSTRINGS
        .iter()
        .any(|s| lower_name.contains(s))
        || lower_name.ends_with("kur.exe")
}

fn select_primary_executable(dir: &Path, candidates: &[(PathBuf, u64)]) -> Option<PathBuf> {
    let folder_norm = dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase()
        .replace([' ', '_', '-'], "");

    candidates
        .iter()
        .max_by_key(|(path, size)| {
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_lowercase()
                .replace([' ', '_', '-'], "");
            let mut rank: i64 = 0;
            if stem.contains("win64shipping") || stem.contains("wingdkshipping") {
                rank += 500_000_000;
            }
            if !folder_norm.is_empty() && (stem == folder_norm || stem.contains(&folder_norm)) {
                rank += 400_000_000;
            }
            if path.parent() == Some(dir) {
                rank += 50_000_000;
            }
            rank + (*size as i64)
        })
        .map(|(p, _)| p.clone())
}

/// Never returns a structural folder name like "Content", "Live", "Bin", or "Game";
/// climbs to the parent folder if needed and formats CamelCase nicely.
fn resolve_game_title(dir: &Path) -> String {
    let mut current = Some(dir);
    while let Some(p) = current {
        if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
            let lower = name.to_lowercase();
            if !STRUCTURAL_SUBFOLDER_NAMES.contains(&lower.as_str())
                && !is_container_dir(&lower)
            {
                return crate::scanners::epic::beautify_folder_title(name);
            }
        }
        current = p.parent();
    }
    "Bilinmeyen Oyun".into()
}

/// Cleans folder names into human-readable game titles:
/// "Cyberpunk2077" -> "Cyberpunk 2077", "NeonWhite" -> "Neon White", "Game_Repack" -> "Game"
pub fn clean_folder_title(raw: &str) -> String {
    let mut s = raw.replace(['_', '.'], " ");
    for noise in [
        "Repack", "FitGirl", "DODI", "CODEX", "RUNE", "FLT", "GOG", "Build",
    ] {
        if let Some(idx) = s.find(noise) {
            if idx > 3 {
                s.truncate(idx);
            }
        }
    }
    let trimmed = s.trim().trim_end_matches(['-', '[', '(']).trim();
    split_camel_and_digits(trimmed)
}

fn split_camel_and_digits(input: &str) -> String {
    if input.contains(' ') {
        return input.to_string();
    }
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len() + 4);
    for (i, &c) in chars.iter().enumerate() {
        if i > 0 {
            let prev = chars[i - 1];
            let camel_boundary = prev.is_lowercase() && c.is_uppercase();
            let digit_boundary = prev.is_alphabetic() && c.is_ascii_digit();
            let digit_to_upper =
                prev.is_ascii_digit() && c.is_uppercase() && !(prev == '3' && c == 'D');
            if camel_boundary || digit_boundary || digit_to_upper {
                out.push(' ');
            }
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clean_folder_title_camel_and_digits() {
        assert_eq!(clean_folder_title("Cyberpunk2077"), "Cyberpunk 2077");
        assert_eq!(clean_folder_title("NeonWhite"), "Neon White");
        assert_eq!(clean_folder_title("Hollow_Knight"), "Hollow Knight");
    }

    #[test]
    fn test_unity_game_detected_and_normal_app_rejected() {
        let base = std::env::temp_dir().join(format!("gl_scan_test_{}", Uuid::new_v4()));
        let unity_dir = base.join("Hollow Knight");
        let app_dir = base.join("RandomUtilityApp");
        fs::create_dir_all(unity_dir.join("Hollow Knight_Data")).unwrap();
        fs::create_dir_all(&app_dir).unwrap();

        fs::write(unity_dir.join("Hollow Knight.exe"), vec![0u8; 4096]).unwrap();
        fs::write(unity_dir.join("UnityPlayer.dll"), vec![0u8; 1024]).unwrap();
        fs::write(unity_dir.join("unins000.exe"), vec![0u8; 2048]).unwrap();

        fs::write(app_dir.join("utility.exe"), vec![0u8; 4096]).unwrap();
        fs::write(app_dir.join("readme.txt"), b"hello").unwrap();

        let detected = evaluate_game_directory(&unity_dir).expect("Unity oyunu tespit edilmeli");
        assert_eq!(detected.engine_hint, "Unity");
        assert!(detected.confidence_score >= 70);
        assert!(detected.executable_path.ends_with("Hollow Knight.exe"));

        assert!(
            evaluate_game_directory(&app_dir).is_none(),
            "Sıradan uygulama oyun olarak tespit edilmemeli"
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_deep_cyberpunk_structure_detected() {
        let base = std::env::temp_dir().join(format!("gl_cp_test_{}", Uuid::new_v4()));
        let cp_dir = base.join("Cyberpunk2077");
        fs::create_dir_all(cp_dir.join("bin").join("x64")).unwrap();
        fs::create_dir_all(cp_dir.join("archive").join("pc").join("content")).unwrap();
        fs::create_dir_all(cp_dir.join("r6")).unwrap();

        fs::write(cp_dir.join("REDprelauncher.exe"), vec![0u8; 1024]).unwrap();
        fs::write(
            cp_dir.join("bin").join("x64").join("Cyberpunk2077.exe"),
            vec![0u8; 8192],
        )
        .unwrap();
        fs::write(
            cp_dir.join("bin").join("x64").join("bink2w64.dll"),
            vec![0u8; 512],
        )
        .unwrap();
        fs::write(
            cp_dir
                .join("bin")
                .join("x64")
                .join("EOSSDK-Win64-Shipping.dll"),
            vec![0u8; 512],
        )
        .unwrap();

        let detected = evaluate_game_directory(&cp_dir).expect("Cyberpunk2077 tespit edilmeli");
        assert_eq!(detected.detected_title, "Cyberpunk 2077");
        assert_eq!(detected.engine_hint, "REDengine");
        assert!(detected.executable_path.ends_with("Cyberpunk2077.exe"));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_parent_container_never_named_as_child_game() {
        let base = std::env::temp_dir().join(format!("gl_container_test_{}", Uuid::new_v4()));
        let custom_container = base.join("MyCustomFolder");
        let gow_dir = custom_container.join("GodofWarRagnarok");
        fs::create_dir_all(&gow_dir).unwrap();
        fs::write(gow_dir.join("GoWR.exe"), vec![0u8; 8192]).unwrap();
        fs::write(gow_dir.join("EOSSDK-Win64-Shipping.dll"), vec![0u8; 512]).unwrap();
        fs::write(gow_dir.join("nvngx_dlss.dll"), vec![0u8; 512]).unwrap();

        // Parent container MUST NOT be detected as a game named "My Custom Folder"!
        assert!(
            evaluate_game_directory(&custom_container).is_none(),
            "Üst konteyner klasör alt oyunun yerine oyun olarak tespit edilmemeli"
        );
        // Actual child game folder MUST be detected properly
        let child = evaluate_game_directory(&gow_dir).expect("Alt oyun klasörü tespit edilmeli");
        assert_eq!(child.detected_title, "God of War Ragnarok");

        // Named container like `EpicGames` MUST also be rejected
        assert!(is_container_or_blacklisted_folder(Path::new(r"E:\EpicGames")));
        assert!(is_container_or_blacklisted_folder(Path::new(
            r"D:\netcad autocad yedek"
        )));
        assert!(is_excluded_exe_path(Path::new(
            r"D:\Epic Games\Launcher\Portal\Extras\Overlay\EOSOverlayRenderer-Win64-Shipping.exe"
        )));

        let _ = fs::remove_dir_all(&base);
    }
}
