use rayon::prelude::*;
use std::path::Path;
use walkdir::WalkDir;

/// Fast parallel directory size calculator using rayon + walkdir.
pub fn compute_dir_size_bytes(path: &Path) -> u64 {
    if !path.exists() {
        return 0;
    }
    if path.is_file() {
        return path.metadata().map(|m| m.len()).unwrap_or(0);
    }

    // Read immediate children and parallelize across top-level subdirectories
    let entries: Vec<_> = match std::fs::read_dir(path) {
        Ok(rd) => rd.filter_map(|e| e.ok()).collect(),
        Err(_) => return 0,
    };

    entries
        .into_par_iter()
        .map(|entry| {
            let p = entry.path();
            if p.is_file() {
                entry.metadata().map(|m| m.len()).unwrap_or(0)
            } else if p.is_dir() {
                WalkDir::new(p)
                    .follow_links(false)
                    .into_iter()
                    .filter_map(|e| e.ok())
                    .filter(|e| e.file_type().is_file())
                    .map(|e| e.metadata().map(|m| m.len()).unwrap_or(0))
                    .sum()
            } else {
                0
            }
        })
        .sum()
}
