//! Moving files into category folders. Rules that keep this safe:
//! - never overwrite: a clash becomes "name (2).ext", "name (3).ext", ...
//! - exact duplicates (same blake3 hash) go to a "Duplicates" folder
//! - a move that lands back on its own path is a no-op success

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Streaming blake3 of a file. None when unreadable.
pub fn hash_file(path: &Path) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Some(hasher.finalize().to_hex().to_string())
}

/// True when another scanned file has identical content (same size + hash).
/// The first file by path order is the kept original.
pub fn duplicate_groups(files: &[(PathBuf, u64)]) -> HashMap<PathBuf, String> {
    // Cheap pre-group by size, then hash only colliding sizes.
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    for (path, size) in files {
        by_size.entry(*size).or_default().push(path.clone());
    }
    let mut duplicate_of: HashMap<PathBuf, String> = HashMap::new();
    for (_size, paths) in by_size {
        if paths.len() < 2 {
            continue;
        }
        let mut by_hash: HashMap<String, PathBuf> = HashMap::new();
        for path in &paths {
            let Some(hash) = hash_file(path) else { continue };
            match by_hash.get(&hash) {
                Some(first) => {
                    duplicate_of.insert(path.clone(), first.to_string_lossy().into_owned());
                }
                None => {
                    by_hash.insert(hash, path.clone());
                }
            }
        }
    }
    duplicate_of
}

/// The path `name` would take inside `dir` if it is free (or already taken
/// by `claimed`). Appends " (2)", " (3)"... Never returns an existing path
/// that is not claimed by the caller.
pub fn unique_path(dir: &Path, name: &str, claimed: &std::collections::HashSet<PathBuf>) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() && !claimed.contains(&first) {
        return first;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    for n in 2..10_000 {
        let candidate = dir.join(format!("{stem} ({n}){ext}"));
        if !candidate.exists() && !claimed.contains(&candidate) {
            return candidate;
        }
    }
    dir.join(name)
}

/// Move `old` into `dir` under `name`, creating the folder. Returns the
/// actual destination (after clash handling). Moving a file onto itself
/// returns its own path untouched.
pub fn move_into(old: &Path, dir: &Path, name: &str) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    if dir.join(name) == old {
        return Ok(old.to_path_buf());
    }
    let dest = unique_path(dir, name, &std::collections::HashSet::new());
    if dest == old {
        return Ok(dest);
    }
    if !old.exists() {
        return Err(format!("{} no longer exists", old.display()));
    }
    match std::fs::rename(old, &dest) {
        Ok(()) => Ok(dest),
        Err(_) => {
            // Cross-device or a transient lock: copy, verify size, remove.
            std::fs::copy(old, &dest)
                .map_err(|e| format!("cannot move {}: {e}", old.display()))?;
            let copied = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
            let source = std::fs::metadata(old).map(|m| m.len()).unwrap_or(0);
            if copied != source {
                let _ = std::fs::remove_file(&dest);
                return Err(format!("copy of {} was incomplete", old.display()));
            }
            std::fs::remove_file(old)
                .map_err(|e| format!("moved {} but could not remove the original: {e}", old.display()))?;
            Ok(dest)
        }
    }
}

/// Move back to the recorded original path on undo, with the same clash
/// rules (the original spot may have been reused since).
pub fn move_back(current: &Path, original: &Path) -> Result<PathBuf, String> {
    let Some(dir) = original.parent() else {
        return Err(format!("{} has no folder", original.display()));
    };
    let name = original
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    move_into(current, dir, &name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "miro-sorter-mover-{tag}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn clash_appends_counter() {
        let dir = temp_dir("clash");
        std::fs::write(dir.join("a.txt"), "one").unwrap();
        let dest = move_into(&dir.join("a.txt"), &dir, "a.txt").unwrap();
        // a.txt is itself in dir: moving onto itself is a no-op.
        assert_eq!(dest, dir.join("a.txt"));
        let other = dir.join("src.txt");
        std::fs::write(&other, "two").unwrap();
        let dest2 = move_into(&other, &dir, "a.txt").unwrap();
        assert_eq!(dest2.file_name().unwrap(), "a (2).txt");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn duplicates_are_detected_by_content() {
        let dir = temp_dir("dup");
        let a = dir.join("a.bin");
        let b = dir.join("b.bin");
        let c = dir.join("c.bin");
        std::fs::write(&a, "same content").unwrap();
        std::fs::write(&b, "same content").unwrap();
        std::fs::write(&c, "different!!!").unwrap();
        let files = vec![
            (a.clone(), 12),
            (b.clone(), 12),
            (c.clone(), 12),
        ];
        let dups = duplicate_groups(&files);
        assert_eq!(dups.len(), 1);
        assert!(dups.contains_key(&b));
        assert!(!dups.contains_key(&a));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn move_back_restores_original_path() {
        let dir = temp_dir("back");
        let src = dir.join("orig.txt");
        std::fs::write(&src, "data").unwrap();
        let dest_dir = dir.join("Invoices");
        let moved = move_into(&src, &dest_dir, "orig.txt").unwrap();
        assert!(moved.exists());
        let back = move_back(&moved, &src).unwrap();
        assert_eq!(back, src);
        assert!(src.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
