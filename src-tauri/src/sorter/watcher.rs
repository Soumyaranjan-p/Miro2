//! Phase 2 auto-sort watcher: watches the chosen folders with `notify` and
//! processes a new file only once its size has been unchanged for 2 seconds
//! and it is not locked. Temporary download files are ignored. Only
//! high-confidence matches move automatically; everything else is left in
//! place and recorded as "needs review". Every auto-move lands in the same
//! SQLite history as a manual sort, so Undo works identically.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use notify::{EventKind, RecursiveMode, Watcher};
use tauri::{AppHandle, Emitter};

use super::classify::HIGH_CONFIDENCE;
use super::{history, mover, plan_single, PlanRow};

pub const STABLE_WINDOW: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_millis(400);
const MAX_WAIT: Duration = Duration::from_secs(60);

static WATCHED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

pub fn is_temp_download(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if name.starts_with("~$") || name.starts_with('.') {
        return true;
    }
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    matches!(
        ext.as_str(),
        "crdownload" | "tmp" | "part" | "partial" | "download" | "opdownload"
    )
}

/// True when the file can be opened for writing (not locked by its writer).
fn is_locked(path: &Path) -> bool {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .is_err()
}

/// Wait until the file size is unchanged across `stable_window`, polling
/// every `poll`. Returns the stable size, or None on timeout/vanish.
pub fn wait_stable(
    path: &Path,
    stable_window: Duration,
    poll: Duration,
    max_wait: Duration,
) -> Option<u64> {
    let start = Instant::now();
    let mut last_size = std::fs::metadata(path).ok()?.len();
    let mut stable_since = Instant::now();
    loop {
        if start.elapsed() > max_wait {
            return None;
        }
        std::thread::sleep(poll);
        let Ok(meta) = std::fs::metadata(path) else {
            return None;
        };
        let size = meta.len();
        if size != last_size {
            last_size = size;
            stable_since = Instant::now();
        } else if stable_since.elapsed() >= stable_window {
            return Some(size);
        }
    }
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoSortedEvent {
    pub old_path: String,
    pub new_path: String,
    pub new_name: String,
    pub folder: String,
    pub batch_id: String,
}

pub enum ProcessOutcome {
    Moved(PlanRow, String),
    NeedsReview(PlanRow),
    Skipped(String),
}

/// Process one arrived file against its watched root. Pure of notify: the
/// watcher thread and the tests both call this.
pub fn process_file(
    root: &Path,
    path: &Path,
    companies: &[String],
    user_rules: &[super::rules::UserRule],
    db: &Path,
) -> Result<ProcessOutcome, String> {
    if is_temp_download(path) {
        return Ok(ProcessOutcome::Skipped("temporary download".into()));
    }
    if !path.is_file() {
        return Ok(ProcessOutcome::Skipped("not a file".into()));
    }
    // Already inside a category folder: never re-sort our own output.
    if let Some(parent_name) = path.parent().and_then(|p| p.file_name()) {
        let name = parent_name.to_string_lossy();
        if super::CATEGORY_FOLDERS.iter().any(|c| c.eq_ignore_ascii_case(&name)) {
            return Ok(ProcessOutcome::Skipped("already in a category folder".into()));
        }
    }
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if matches!(ext.as_str(), "exe" | "lnk" | "dll") {
        return Ok(ProcessOutcome::Skipped("executable or shortcut".into()));
    }
    if is_locked(path) {
        return Ok(ProcessOutcome::Skipped("locked".into()));
    }
    let Some(row) = plan_single(root, path, companies, user_rules) else {
        return Ok(ProcessOutcome::Skipped("no plan".into()));
    };
    let conn = history::open(db)?;
    if row.confidence < HIGH_CONFIDENCE && !row.is_duplicate {
        // Merge into the needs-review list instead of replacing it (the
        // replace-all setter is for whole-folder scans).
        push_needs_review(&conn, &row).ok();
        return Ok(ProcessOutcome::NeedsReview(row));
    }
    let batch = format!("a{}", super::now_ms());
    let dest_dir = Path::new(&row.dest_folder);
    let dest = mover::move_into(path, dest_dir, &row.new_name)?;
    history::record_move(
        &conn,
        &batch,
        &row.old_path,
        &dest.to_string_lossy(),
        &row.folder,
        &row.doc_type,
        "auto",
        super::now_ms(),
    )?;
    let mut moved = row;
    moved.dest_path = dest.to_string_lossy().into_owned();
    Ok(ProcessOutcome::Moved(moved, batch))
}

fn emit_sorted(app: &AppHandle, row: &PlanRow, batch: &str) {
    let _ = app.emit(
        "sorter:auto-sorted",
        AutoSortedEvent {
            old_path: row.old_path.clone(),
            new_path: row.dest_path.clone(),
            new_name: row.new_name.clone(),
            folder: row.folder.clone(),
            batch_id: batch.to_string(),
        },
    );
}

/// (Re)start watching `folders` when auto-sort is on; stop when off.
/// Called from settings changes and once at startup.
pub fn apply_settings(app: &AppHandle) {
    let settings = super::load_settings(app);
    let mut watched = WATCHED.lock().expect("watcher mutex");
    watched.clear();
    if !settings.auto_sort {
        return;
    }
    for folder in &settings.watched_folders {
        watched.push(PathBuf::from(folder));
    }
    let folders: Vec<PathBuf> = watched.clone();
    drop(watched);
    if folders.is_empty() {
        return;
    }
    let app_handle = app.clone();
    std::thread::spawn(move || run(app_handle, folders));
}

fn run(app: AppHandle, folders: Vec<PathBuf>) {
    let (tx, rx) = mpsc::channel::<PathBuf>();
    let mut watcher = match notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let Ok(event) = res else { return };
        if !matches!(event.kind, EventKind::Create(_) | EventKind::Modify(_)) {
            return;
        }
        for path in event.paths {
            let _ = tx.send(path);
        }
    }) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("[sorter] watcher failed to start: {e}");
            return;
        }
    };
    for folder in &folders {
        if let Err(e) = watcher.watch(folder, RecursiveMode::NonRecursive) {
            eprintln!("[sorter] cannot watch {}: {e}", folder.display());
        }
    }
    let seen: Mutex<HashSet<PathBuf>> = Mutex::new(HashSet::new());
    while let Ok(first) = rx.recv() {
        // Coalesce bursts for the same path.
        let mut batch = vec![first];
        while let Ok(p) = rx.try_recv() {
            if !batch.contains(&p) {
                batch.push(p);
            }
        }
        let settings = super::load_settings(&app);
        if !settings.auto_sort {
            return;
        }
        for path in batch {
            {
                let mut guard = seen.lock().expect("seen mutex");
                if !guard.insert(path.clone()) {
                    continue;
                }
            }
            if is_temp_download(&path) || !path.is_file() {
                continue;
            }
            let Some(root) = folders
                .iter()
                .find(|f| path.parent() == Some(f.as_path()))
                .cloned()
            else {
                continue;
            };
            if wait_stable(&path, STABLE_WINDOW, POLL, MAX_WAIT).is_none() {
                continue;
            }
            let Some(db) = history::db_path(&app) else {
                continue;
            };
            match process_file(&root, &path, &settings.companies, &settings.rules, &db) {
                Ok(ProcessOutcome::Moved(row, batch_id)) => emit_sorted(&app, &row, &batch_id),
                Ok(_) => {}
                Err(e) => eprintln!("[sorter] auto-sort failed for {}: {e}", path.display()),
            }
        }
    }
}

/// Append one needs-review row without wiping the table (helper kept for
/// the watcher path; process_file uses the merge below via list+set).
pub fn push_needs_review(conn: &rusqlite::Connection, row: &PlanRow) -> Result<(), String> {
    let mut existing = history::list_needs_review(conn)?;
    existing.retain(|r| r.old_path != row.old_path);
    existing.push(history::NeedsReview {
        old_path: row.old_path.clone(),
        new_name: row.new_name.clone(),
        folder: row.folder.clone(),
        doc_type: row.doc_type.clone(),
        confidence: row.confidence,
    });
    history::set_needs_review(conn, &existing, super::now_ms())
}

pub fn spawn(app: AppHandle) {
    apply_settings(&app);
}

#[tauri::command]
pub fn sorter_watcher_set(
    app: AppHandle,
    enabled: bool,
    folders: Vec<String>,
) -> Result<(), String> {
    let mut settings = super::load_settings(&app);
    settings.auto_sort = enabled;
    settings.watched_folders = folders;
    super::save_settings(&app, &settings)?;
    apply_settings(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::time::SystemTime;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "miro-sorter-watch-{tag}-{}",
            SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn temp_downloads_are_ignored() {
        assert!(is_temp_download(Path::new("a.pdf.crdownload")));
        assert!(is_temp_download(Path::new("a.tmp")));
        assert!(is_temp_download(Path::new("a.part")));
        assert!(!is_temp_download(Path::new("invoice.pdf")));
    }

    #[test]
    fn stability_waits_for_size_to_settle() {
        let root = temp_root("stable");
        let file = root.join("growing.txt");
        std::fs::write(&file, "x").unwrap();
        let size = wait_stable(
            &file,
            Duration::from_millis(300),
            Duration::from_millis(50),
            Duration::from_secs(10),
        );
        assert_eq!(size, Some(1));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn high_confidence_file_auto_moves_and_undo_restores() {
        let root = temp_root("auto");
        let file = root.join("aws-invoice.txt");
        let mut f = std::fs::File::create(&file).unwrap();
        f.write_all(b"Amazon\nTax Invoice\nTotal: $10.00\n12/01/2025").unwrap();
        drop(f);
        let db = root.join("h.sqlite3");
        match process_file(&root, &file, &[], &[], &db).unwrap() {
            ProcessOutcome::Moved(row, _) => {
                assert!(Path::new(&row.dest_path).exists());
                assert!(!file.exists());
            }
            _ => panic!("expected an auto move"),
        }
        let errors = super::super::undo_one_path(&db, &file.to_string_lossy()).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert!(file.exists(), "undo from history restored the file");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn low_confidence_file_is_left_alone() {
        let root = temp_root("low");
        let file = root.join("mystery.bin");
        std::fs::write(&file, "unreadable thoughts").unwrap();
        let db = root.join("h.sqlite3");
        match process_file(&root, &file, &[], &[], &db).unwrap() {
            ProcessOutcome::NeedsReview(_) => {}
            ProcessOutcome::Moved(_, _) => panic!("low confidence must not auto-move"),
            ProcessOutcome::Skipped(why) => panic!("expected needs-review, got skip: {why}"),
        }
        assert!(file.exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
