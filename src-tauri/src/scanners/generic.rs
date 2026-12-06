use crate::db::models::ScanCandidate;
use crate::runtime::disk_size::compute_dir_size_bytes;
use rayon::prelude::*;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;
use walkdir::WalkDir;

/// Directories that are strictly system, development, or everyday non-game applications.
/// Also skips dedicated platform roots handled by Steam/Xbox/Riot scanners to avoid duplicates.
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
];

/// Structural subfolder names that must NEVER be used as a game's title.
const GENERIC_SUBFOLDER_NAMES: &[&str] = &[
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
];

/// Executables that are helpers, installers, crash handlers, or redistributables — never the game itself.
const EXCLUDED_EXE_SUBSTRINGS: &[&str] = &[
    "unins",
    "setup",
    "install",
    "crashhandler",
    "crashreport",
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
    "python",
    "node.exe",
];

/// Exact or prefix-matched Game Engine & Game SDK DLL fingerprints.
const GAME_SDK_PREFIXES: &[(&str, i32, &str)] = &[
    ("unityplayer.dll", 55, "Unity Engine"),
    ("crysystem.dll", 55, "CryEngine"),
    ("steam_api", 35, "Steamworks SDK"),
    ("eossdk", 35, "Epic Online Services"),
    ("gameservicesepic", 30, "Epic Game Services"),
    ("galaxy64.dll", 35, "GOG Galaxy SDK"),
    ("galaxy.dll", 35, "GOG Galaxy SDK"),
    ("uplay_r1_loader", 35, "Ubisoft SDK"),
    ("bink2w", 25, "Bink Video"),
    ("binkw", 25, "Bink Video"),
    ("fmodstudio", 25, "FMOD Audio"),
    ("fmod", 20, "FMOD Audio"),
    ("aksoundengine", 25, "Wwise Audio"),
    ("physx", 25, "NVIDIA PhysX"),
    ("nvngx_", 30, "NVIDIA DLSS"),
    ("sl.interposer", 25, "NVIDIA Streamline"),
    ("amd_fidelityfx", 30, "AMD FSR"),
    ("amd_ags_", 25, "AMD AGS Game SDK"),
    ("libxess", 25, "Intel XeSS"),
    ("oo2core_", 25, "Oodle Compression"),
    ("oo2ext_", 25, "Oodle Compression"),
    ("dstorage.dll", 25, "DirectStorage"),
    ("gfsdk_", 25, "NVIDIA GameWorks"),
    ("onlinefix", 30, "OnlineFix"),
    ("steamclient", 30, "Steam Client DLL"),
    ("goldberg", 30, "Goldberg Emu"),
    ("emp.dll", 30, "Game Runtime DLL"),
    ("rld.dll", 30, "Game Runtime DLL"),
    ("d3dx9_", 25, "DirectX 9 Game SDK"),
    ("d3dx10_", 25, "DirectX 10 Game SDK"),
    ("d3dx11_", 25, "DirectX 11 Game SDK"),
    ("xaudio2_", 20, "XAudio2 Game Audio"),
    ("xinput1_", 15, "XInput Controller"),
    ("sdl2.dll", 15, "SDL2"),
];

const GAME_ARCHIVE_EXTENSIONS: &[&str] = &[
    "archive", "pak", "vpk", "bsa", "ba2", "rpf", "forge", "cpk", "wad", "pck", "rpa", "rgss3a",
    "rgss2a", "assets", "unity3d", "big", "upk", "uasset", "sdfdata", "img",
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

/// Scans all selected Windows drives (or all drives if None) for 3rd-party / standalone games
/// using an intelligent deep game fingerprint scoring engine while excluding regular applications.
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
        if !is_nested && !is_known_or_nested_path(Path::new(&cand.folder_path), known_install_paths) {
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

            let is_container = matches!(
                lower.as_str(),
                "program files"
                    | "program files (x86)"
                    | "games"
                    | "game"
                    | "oyunlar"
                    | "oyun"
                    | "gog games"
                    | "epic games"
                    | "epicgames"
                    | "ea games"
                    | "origin games"
                    | "xbox games"
                    | "ubisoft"
                    | "ubisoft games"
                    | "blizzard"
                    | "emulators"
                    | "repacks"
                    | "downloads"
            );

            if is_container {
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
            || GENERIC_SUBFOLDER_NAMES.contains(&lower.as_str())
        {
            continue;
        }
        if is_known_or_nested_path(&p, known_install_paths) {
            continue;
        }
        out.push(p.clone());
        if depth > 1 {
            collect_subfolders(&p, depth - 1, known_install_paths, out);
        }
    }
}

fn is_blacklisted_dir(lower_name: &str) -> bool {
    BLACKLISTED_DIR_NAMES
        .iter()
        .any(|b| lower_name == *b || lower_name.starts_with(&format!("{b} ")))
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

/// Evaluates whether a single directory is a real video game (and NOT a normal Windows app).
/// Inspects up to depth 3 inside the folder so deep engines like REDengine (`bin/x64`),
/// Unreal (`Binaries/Win64`), and Source 2 (`game/bin/win64`) are detected accurately.
pub fn evaluate_game_directory(dir: &Path) -> Option<ScanCandidate> {
    if !dir.is_dir() {
        return None;
    }

    let mut score: i32 = 0;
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
            if lower == "paks" && path.parent().and_then(|p| p.file_name()).and_then(|s| s.to_str()).map(|s| s.eq_ignore_ascii_case("content")).unwrap_or(false) {
                has_unreal_structure = true;
            }
            if lower == "renpy" && dir.join("game").exists() {
                if seen_signal_keys.insert("renpy".into()) {
                    score += 55;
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
                for (prefix, pts, label) in GAME_SDK_PREFIXES {
                    if lower == *prefix || lower.starts_with(prefix) {
                        if seen_signal_keys.insert((*label).to_string()) {
                            score += *pts;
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
                    score += 45;
                    signals.push("Godot .pck paketi".into());
                } else if (ext == "rgss3a" || ext == "rgss2a")
                    && seen_signal_keys.insert("rpgmaker".into())
                {
                    engine_hint = "RPG Maker".into();
                    score += 50;
                    signals.push("RPG Maker paketi".into());
                } else if ext == "archive" {
                    has_redengine_structure = true;
                }
            }
        }
    }

    if has_data_folder && signals.iter().any(|s| s.contains("Unity")) {
        score += 20;
        signals.push("Unity *_Data klasörü".into());
    }

    if has_unreal_structure {
        score += 60;
        engine_hint = "Unreal Engine".into();
        signals.push("Unreal Engine yapısı".into());
    }

    if has_redengine_structure {
        score += 60;
        engine_hint = "REDengine".into();
        signals.push("REDengine oyun yapısı".into());
    }

    if has_game_archive {
        score += 20;
        signals.push("Oyun veri arşivi".into());
    }

    if exe_candidates.is_empty() || score < 45 {
        return None;
    }

    signals.sort();
    signals.dedup();

    let primary_exe = select_primary_executable(dir, &exe_candidates)?;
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
            if !GENERIC_SUBFOLDER_NAMES.contains(&lower.as_str()) {
                return clean_folder_title(name);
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
            if camel_boundary || digit_boundary {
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
        fs::write(cp_dir.join("bin").join("x64").join("Cyberpunk2077.exe"), vec![0u8; 8192]).unwrap();
        fs::write(cp_dir.join("bin").join("x64").join("bink2w64.dll"), vec![0u8; 512]).unwrap();
        fs::write(cp_dir.join("bin").join("x64").join("EOSSDK-Win64-Shipping.dll"), vec![0u8; 512]).unwrap();

        let detected = evaluate_game_directory(&cp_dir).expect("Cyberpunk2077 tespit edilmeli");
        assert_eq!(detected.detected_title, "Cyberpunk 2077");
        assert_eq!(detected.engine_hint, "REDengine");
        assert!(detected.executable_path.ends_with("Cyberpunk2077.exe"));

        let _ = fs::remove_dir_all(&base);
    }
}
