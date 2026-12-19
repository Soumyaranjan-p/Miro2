//! Sorter: offline, rule-based file sorting in three phases.
//! Phase 1 (this module): manual scan with a preview plan, apply, undo.
//! Nothing moves on scan. Apply records every move in SQLite history so a
//! single file or a whole batch can be put back exactly.

pub mod classify;
pub mod extract;
pub mod history;
pub mod mover;
pub mod namer;
pub mod rules;
pub mod watcher;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

pub const CATEGORY_FOLDERS: &[&str] = &[
    "Invoices",
    "Bills",
    "Bank Statements",
    "Receipts",
    "Travel",
    "Resumes",
    "Screenshots",
    "Installers",
    "Other",
    "Duplicates",
    "Needs Review",
    "Review for deletion",
];

const MARKER_FILES: &[&str] = &["package.json", "Cargo.toml"];
const SKIP_EXTS: &[&str] = &["exe", "lnk", "dll"];
const TEMP_EXTS: &[&str] = &["tmp", "part", "crdownload", "download", "partial"];
const MAX_FILES: usize = 3000;
const MAX_DEPTH: usize = 8;

/* ── settings (sorter-settings.json beside usage-settings.json) ── */

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SorterSettings {
    /// The folder the Sorter page last scanned.
    pub folder: Option<String>,
    /// Extra sender/company names recognised in document text.
    pub companies: Vec<String>,
    /// Phase 2: auto-sort watched folders. Default off.
    pub auto_sort: bool,
    /// Phase 2: folders the watcher watches.
    pub watched_folders: Vec<String>,
    /// Phase 3: user rules, applied before the built-in classifier.
    #[serde(default)]
    pub rules: Vec<rules::UserRule>,
}

impl Default for SorterSettings {
    fn default() -> Self {
        Self {
            folder: None,
            companies: Vec::new(),
            auto_sort: false,
            watched_folders: Vec::new(),
            rules: Vec::new(),
        }
    }
}

pub fn settings_path(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_data_dir()
        .ok()
        .map(|dir| dir.join("sorter-settings.json"))
}

pub fn load_settings(app: &AppHandle) -> SorterSettings {
    let Some(path) = settings_path(app) else {
        return SorterSettings::default();
    };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_settings(app: &AppHandle, settings: &SorterSettings) -> Result<(), String> {
    let Some(path) = settings_path(app) else {
        return Err("no app data dir".to_string());
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(())
}

/* ── plan rows ── */

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanRow {
    pub id: String,
    pub old_path: String,
    pub old_name: String,
    pub new_name: String,
    /// Display folder ("Invoices", "Duplicates", ...).
    pub folder: String,
    /// Intended destination folder, absolute.
    pub dest_folder: String,
    /// Intended full destination path (preview; clashes get " (2)" on apply).
    pub dest_path: String,
    pub doc_type: String,
    pub confidence: f64,
    pub needs_review: bool,
    pub is_duplicate: bool,
    pub duplicate_of: Option<String>,
    pub size_bytes: u64,
    pub modified_ms: u64,
    pub reason: String,
    /// "sort" (manual/auto sort) or "cleanup" (Phase 3 review-folder move).
    #[serde(default = "default_kind")]
    pub kind: String,
}

fn default_kind() -> String {
    "sort".to_string()
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    pub folder: String,
    pub rows: Vec<PlanRow>,
    pub skipped: usize,
    pub needs_review: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyResult {
    pub batch_id: String,
    pub moved: Vec<PlanRow>,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryRowOut {
    pub id: i64,
    pub batch_id: String,
    pub old_path: String,
    pub new_path: String,
    pub folder: String,
    pub doc_type: String,
    pub kind: String,
    pub ts_ms: i64,
    pub undone: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SorterState {
    pub folder: Option<String>,
    pub auto_sort: bool,
    pub watched_folders: Vec<String>,
    pub last_batch_id: Option<String>,
    pub last_batch_count: usize,
    pub total_moved: usize,
    pub needs_review: Vec<PlanRow>,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn batch_id() -> String {
    format!("b{}", now_ms())
}

/* ── scanning ── */

fn has_marker(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if MARKER_FILES.contains(&name.as_str())
            || name.ends_with(".sln")
            || name.ends_with(".csproj")
            || name == ".git"
        {
            return true;
        }
    }
    false
}

#[cfg(windows)]
fn is_hidden_or_system(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    std::fs::metadata(path)
        .map(|m| m.file_attributes() & 0x06 != 0) // FILE_ATTRIBUTE_HIDDEN (2) | SYSTEM (4)
        .unwrap_or(false)
}

#[cfg(not(windows))]
fn is_hidden_or_system(_path: &Path) -> bool {
    false
}

fn modified_recently(path: &Path, now: SystemTime) -> bool {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .map(|t| now.duration_since(t).is_ok_and(|d| d.as_secs() < 2))
        .unwrap_or(false)
}

fn collect_files(root: &Path, now: SystemTime) -> (Vec<PathBuf>, usize) {
    let mut files = Vec::new();
    let mut skipped = 0usize;
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        if depth > 0 && has_marker(&dir) {
            skipped += 1;
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(meta) = entry.metadata() else {
                skipped += 1;
                continue;
            };
            if meta.is_dir() {
                let lower = name.to_lowercase();
                if name.starts_with('.')
                    || CATEGORY_FOLDERS.iter().any(|c| c.eq_ignore_ascii_case(&name))
                {
                    skipped += 1;
                    continue;
                }
                let _ = lower;
                if depth < MAX_DEPTH {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            if name.starts_with('.') || name.starts_with("~$") {
                skipped += 1;
                continue;
            }
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if SKIP_EXTS.contains(&ext.as_str()) || TEMP_EXTS.contains(&ext.as_str()) {
                skipped += 1;
                continue;
            }
            if is_hidden_or_system(&path) || modified_recently(&path, now) {
                skipped += 1;
                continue;
            }
            if files.len() >= MAX_FILES {
                skipped += 1;
                continue;
            }
            files.push(path);
        }
    }
    files.sort();
    (files, skipped)
}

/// Build a preview plan for `folder`. Purely read-only: nothing is created,
/// moved or renamed. This is the Phase 1 safety contract, covered by tests.
pub fn scan(folder: &str, companies: &[String]) -> Result<ScanResult, String> {
    scan_at(folder, companies, &[], SystemTime::now())
}

/// Scan as if `now` were the current time (tests backdate by passing a
/// later instant, since std cannot set a file's modification time).
pub fn scan_at(
    folder: &str,
    companies: &[String],
    user_rules: &[rules::UserRule],
    now: SystemTime,
) -> Result<ScanResult, String> {
    let root = Path::new(folder);
    if !root.is_dir() {
        return Err(format!("{folder} is not a folder"));
    }
    let root_abs = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let (files, skipped) = collect_files(&root_abs, now);

    let sized: Vec<(PathBuf, u64)> = files
        .iter()
        .map(|p| {
            (
                p.clone(),
                std::fs::metadata(p).map(|m| m.len()).unwrap_or(0),
            )
        })
        .collect();
    let duplicates = mover::duplicate_groups(&sized);

    let mut claimed: HashSet<PathBuf> = HashSet::new();
    let mut rows: Vec<PlanRow> = Vec::new();
    let mut needs_review_count = 0usize;

    for path in &files {
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let text = extract::extract_text(path);
        let c = classify::classify(&file_name, text.as_deref(), companies);
        let duplicate_of = duplicates.get(path).cloned();
        let is_duplicate = duplicate_of.is_some();

        let meta = std::fs::metadata(path).ok();
        let modified_ms = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        // User rules run before the built-in folder is trusted (but exact
        // duplicates still go to Duplicates: content wins over words).
        let rule_match = if is_duplicate {
            None
        } else {
            rules::apply_rules(
                user_rules,
                &file_name,
                text.as_deref(),
                c.doc_type,
                c.date.as_deref(),
                c.sender.as_deref(),
                modified_ms,
            )
        };
        let folder_label = if is_duplicate {
            "Duplicates".to_string()
        } else if let Some(m) = &rule_match {
            m.rel_path.replace('/', " / ")
        } else {
            c.doc_type.folder().to_string()
        };
        let dest_dir = if let Some(m) = &rule_match {
            let mut dir = root_abs.clone();
            for part in m.rel_path.split('/') {
                dir = dir.join(part);
            }
            dir
        } else {
            root_abs.join(&folder_label)
        };
        let proposed = if is_duplicate {
            namer::ProposedName {
                name: file_name.clone(),
                needs_review: false,
            }
        } else {
            namer::propose_name(
                &file_name,
                c.doc_type,
                c.sender.as_deref(),
                c.amount.as_deref(),
                c.date.as_deref(),
                c.confidence,
                dest_dir.to_string_lossy().chars().count(),
            )
        };
        let dest_path = mover::unique_path(&dest_dir, &proposed.name, &claimed);
        claimed.insert(dest_path.clone());
        let needs_review = rule_match.is_none()
            && (proposed.needs_review || c.confidence < classify::LOW_CONFIDENCE);
        if needs_review {
            needs_review_count += 1;
        }
        let confidence = if rule_match.is_some() { 0.9 } else { c.confidence };
        let reason = if is_duplicate {
            "Exact duplicate of an earlier file".to_string()
        } else if let Some(m) = &rule_match {
            m.reason.clone()
        } else if needs_review {
            "Low confidence: kept the original name for your review".to_string()
        } else {
            format!("{} ({:.0}%)", c.doc_type.label(), c.confidence * 100.0)
        };
        rows.push(PlanRow {
            id: path.to_string_lossy().into_owned(),
            old_path: path.to_string_lossy().into_owned(),
            old_name: file_name,
            new_name: dest_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            folder: folder_label,
            dest_folder: dest_dir.to_string_lossy().into_owned(),
            dest_path: dest_path.to_string_lossy().into_owned(),
            doc_type: c.doc_type.as_str().to_string(),
            confidence,
            needs_review,
            is_duplicate,
            duplicate_of,
            size_bytes: meta.as_ref().map(|m| m.len()).unwrap_or(0),
            modified_ms,
            reason,
            kind: "sort".to_string(),
        });
    }

    Ok(ScanResult {
        folder: root_abs.to_string_lossy().into_owned(),
        rows,
        skipped,
        needs_review: needs_review_count,
    })
}

/// Plan one file against `root` (Phase 2 watcher path). Duplicate when a
/// sibling in the same folder has identical content.
pub fn plan_single(
    root: &Path,
    path: &Path,
    companies: &[String],
    user_rules: &[rules::UserRule],
) -> Option<PlanRow> {
    let file_name = path.file_name()?.to_string_lossy().into_owned();
    let text = extract::extract_text(path);
    let c = classify::classify(&file_name, text.as_deref(), companies);

    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let mut duplicate_of: Option<String> = None;
    if let Some(hash) = mover::hash_file(path) {
        if let Ok(entries) = std::fs::read_dir(path.parent().unwrap_or(root)) {
            for entry in entries.flatten() {
                let sibling = entry.path();
                if sibling == path || !sibling.is_file() {
                    continue;
                }
                let same_size =
                    std::fs::metadata(&sibling).map(|m| m.len()).unwrap_or(0) == size;
                if same_size && mover::hash_file(&sibling).as_deref() == Some(hash.as_str()) {
                    duplicate_of = Some(sibling.to_string_lossy().into_owned());
                    break;
                }
            }
        }
    }
    let is_duplicate = duplicate_of.is_some();
    let modified_ms = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let rule_match = if is_duplicate {
        None
    } else {
        rules::apply_rules(
            user_rules,
            &file_name,
            text.as_deref(),
            c.doc_type,
            c.date.as_deref(),
            c.sender.as_deref(),
            modified_ms,
        )
    };
    let folder_label = if is_duplicate {
        "Duplicates".to_string()
    } else if let Some(m) = &rule_match {
        m.rel_path.replace('/', " / ")
    } else {
        c.doc_type.folder().to_string()
    };
    let dest_dir = if let Some(m) = &rule_match {
        let mut dir = root.to_path_buf();
        for part in m.rel_path.split('/') {
            dir = dir.join(part);
        }
        dir
    } else {
        root.join(&folder_label)
    };
    let proposed = if is_duplicate {
        namer::ProposedName { name: file_name.clone(), needs_review: false }
    } else {
        namer::propose_name(
            &file_name,
            c.doc_type,
            c.sender.as_deref(),
            c.amount.as_deref(),
            c.date.as_deref(),
            c.confidence,
            dest_dir.to_string_lossy().chars().count(),
        )
    };
    let dest_path = mover::unique_path(&dest_dir, &proposed.name, &HashSet::new());
    let needs_review = rule_match.is_none()
        && (proposed.needs_review || c.confidence < classify::LOW_CONFIDENCE);
    let confidence = if rule_match.is_some() { 0.9 } else { c.confidence };
    Some(PlanRow {
        id: path.to_string_lossy().into_owned(),
        old_path: path.to_string_lossy().into_owned(),
        old_name: file_name,
        new_name: dest_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        folder: folder_label,
        dest_folder: dest_dir.to_string_lossy().into_owned(),
        dest_path: dest_path.to_string_lossy().into_owned(),
        doc_type: c.doc_type.as_str().to_string(),
        confidence,
        needs_review,
        is_duplicate,
        duplicate_of,
        size_bytes: size,
        modified_ms,
        kind: "sort".to_string(),
        reason: if is_duplicate {
            "Exact duplicate of an earlier file".to_string()
        } else if let Some(m) = &rule_match {
            m.reason.clone()
        } else if needs_review {
            "Low confidence: kept the original name for your review".to_string()
        } else {
            format!("{} ({:.0}%)", c.doc_type.label(), c.confidence * 100.0)
        },
    })
}

/* ── apply / undo ── */

pub fn apply_rows(
    db: &Path,
    rows: &[PlanRow],
) -> Result<ApplyResult, String> {
    let conn = history::open(db)?;
    let batch = batch_id();
    let ts = now_ms();
    let mut moved = Vec::new();
    let mut errors = Vec::new();
    for row in rows {
        let old = Path::new(&row.old_path);
        let dest_dir = Path::new(&row.dest_folder);
        let new_name = Path::new(&row.dest_path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| row.new_name.clone());
        match mover::move_into(old, dest_dir, &new_name) {
            Ok(dest) => {
                history::record_move(
                    &conn,
                    &batch,
                    &row.old_path,
                    &dest.to_string_lossy(),
                    &row.folder,
                    &row.doc_type,
                    if row.kind.is_empty() { "sort" } else { &row.kind },
                    ts,
                )?;
                let mut done = row.clone();
                done.dest_path = dest.to_string_lossy().into_owned();
                done.dest_folder = dest_dir.to_string_lossy().into_owned();
                done.new_name = dest
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or(row.new_name.clone());
                moved.push(done);
            }
            Err(e) => errors.push(format!("{}: {e}", row.old_name)),
        }
    }
    Ok(ApplyResult { batch_id: batch, moved, errors })
}

fn undo_records(conn: &rusqlite::Connection, records: Vec<history::MoveRecord>) -> Vec<String> {
    let mut errors = Vec::new();
    for record in records {
        let current = Path::new(&record.new_path);
        let original = Path::new(&record.old_path);
        match mover::move_back(current, original) {
            Ok(_) => {
                let _ = history::mark_undone(conn, record.id);
            }
            Err(e) => errors.push(format!("{}: {e}", record.old_path)),
        }
    }
    errors
}

pub fn undo_batch(db: &Path, batch: &str) -> Result<Vec<String>, String> {
    let conn = history::open(db)?;
    let records = history::batch_moves(&conn, batch)?;
    Ok(undo_records(&conn, records))
}

pub fn undo_last(db: &Path) -> Result<Vec<String>, String> {
    let conn = history::open(db)?;
    let Some(batch) = history::last_batch_id(&conn) else {
        return Ok(Vec::new());
    };
    let records = history::batch_moves(&conn, &batch)?;
    Ok(undo_records(&conn, records))
}

pub fn undo_one_path(db: &Path, old_path: &str) -> Result<Vec<String>, String> {
    let conn = history::open(db)?;
    let Some(record) = history::latest_move_for(&conn, old_path)? else {
        return Ok(vec![format!("No move recorded for {old_path}")]);
    };
    Ok(undo_records(&conn, vec![record]))
}

/* ── clean up (Phase 3) ── */

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupGroup {
    pub id: String,
    pub label: String,
    pub rows: Vec<PlanRow>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupResult {
    pub folder: String,
    pub groups: Vec<CleanupGroup>,
}

#[derive(Clone, Debug)]
struct RawFile {
    path: PathBuf,
    name: String,
    size: u64,
    modified_ms: u64,
}

fn is_screenshot_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.contains("screenshot")
        || lower.contains("screen shot")
        || lower.contains("snip")
        || lower.contains("screencapture")
        || lower.contains("screen-capture")
}

const DAY_MS: u64 = 86_400_000;

/// Group raw files into cleanup candidates. Each file lands in at most one
/// group, in priority order: installers, old screenshots, untouched,
/// largest. Pure over (name, size, modified) so thresholds are testable
/// without touching real file times.
fn categorize(raw: Vec<RawFile>, root: &Path, now_ms: u64) -> Vec<CleanupGroup> {
    let dest_dir = root.join("Review for deletion");
    let mut groups: Vec<CleanupGroup> = vec![
        CleanupGroup { id: "installers".into(), label: "Installers you may have already run".into(), rows: Vec::new() },
        CleanupGroup { id: "screenshots".into(), label: "Screenshots older than 30 days".into(), rows: Vec::new() },
        CleanupGroup { id: "untouched".into(), label: "Not touched in 6 months".into(), rows: Vec::new() },
        CleanupGroup { id: "largest".into(), label: "Largest files".into(), rows: Vec::new() },
    ];
    let make_row = |f: &RawFile, reason: String| PlanRow {
        id: f.path.to_string_lossy().into_owned(),
        old_path: f.path.to_string_lossy().into_owned(),
        old_name: f.name.clone(),
        new_name: f.name.clone(),
        folder: "Review for deletion".to_string(),
        dest_folder: dest_dir.to_string_lossy().into_owned(),
        dest_path: dest_dir.join(&f.name).to_string_lossy().into_owned(),
        doc_type: "cleanup".to_string(),
        confidence: 1.0,
        needs_review: false,
        is_duplicate: false,
        duplicate_of: None,
        size_bytes: f.size,
        modified_ms: f.modified_ms,
        reason,
        kind: "cleanup".to_string(),
    };
    let age_days = |f: &RawFile| -> u64 {
        if now_ms > f.modified_ms {
            (now_ms - f.modified_ms) / DAY_MS
        } else {
            0
        }
    };
    let mut assigned: HashSet<PathBuf> = HashSet::new();
    for f in &raw {
        let ext = f
            .path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let age = age_days(f);
        if classify::is_installer_ext(&ext) && age > 7 {
            groups[0].rows.push(make_row(f, format!("Installer, untouched for {age} days")));
            assigned.insert(f.path.clone());
        } else if is_screenshot_name(&f.name) && age > 30 {
            groups[1].rows.push(make_row(f, format!("Screenshot from {age} days ago")));
            assigned.insert(f.path.clone());
        } else if age > 180 {
            groups[2].rows.push(make_row(f, format!("Not touched in {} days", age)));
            assigned.insert(f.path.clone());
        }
    }
    let mut rest: Vec<&RawFile> = raw
        .iter()
        .filter(|f| !assigned.contains(&f.path) && f.size >= 10 * 1024 * 1024)
        .collect();
    rest.sort_by(|a, b| b.size.cmp(&a.size));
    for f in rest.into_iter().take(10) {
        groups[3].rows.push(make_row(f, format!("{} bytes", f.size)));
    }
    groups.retain(|g| !g.rows.is_empty());
    groups
}

fn collect_cleanup_files(root: &Path, now: SystemTime) -> Vec<RawFile> {
    let mut out = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        if depth > 0 && has_marker(&dir) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                if name.starts_with('.') {
                    continue;
                }
                if depth < MAX_DEPTH {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            if name.starts_with('.') || name.starts_with("~$") {
                continue;
            }
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if TEMP_EXTS.contains(&ext.as_str()) || modified_recently(&path, now) {
                continue;
            }
            if out.len() >= 5000 {
                return out;
            }
            out.push(RawFile {
                modified_ms: meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0),
                size: meta.len(),
                path,
                name,
            });
        }
    }
    out
}

pub fn scan_cleanup(folder: &str) -> Result<CleanupResult, String> {
    scan_cleanup_at(folder, SystemTime::now())
}

pub fn scan_cleanup_at(folder: &str, now: SystemTime) -> Result<CleanupResult, String> {
    let root = Path::new(folder);
    if !root.is_dir() {
        return Err(format!("{folder} is not a folder"));
    }
    let root_abs = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let raw = collect_cleanup_files(&root_abs, now);
    let now_ms = now
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    Ok(CleanupResult {
        folder: root_abs.to_string_lossy().into_owned(),
        groups: categorize(raw, &root_abs, now_ms),
    })
}

/* ── commands ── */

fn db_for(app: &AppHandle) -> Result<PathBuf, String> {
    history::db_path(app).ok_or_else(|| "no app data dir".to_string())
}

#[tauri::command]
pub fn sorter_scan(app: AppHandle, folder: String) -> Result<ScanResult, String> {
    let mut settings = load_settings(&app);
    settings.folder = Some(folder.clone());
    let _ = save_settings(&app, &settings);
    let result = scan_at(
        &folder,
        &settings.companies,
        &settings.rules,
        SystemTime::now(),
    )?;
    if let Ok(db) = db_for(&app) {
        if let Ok(conn) = history::open(&db) {
            let review: Vec<history::NeedsReview> = result
                .rows
                .iter()
                .filter(|r| r.needs_review)
                .map(|r| history::NeedsReview {
                    old_path: r.old_path.clone(),
                    new_name: r.new_name.clone(),
                    folder: r.folder.clone(),
                    doc_type: r.doc_type.clone(),
                    confidence: r.confidence,
                })
                .collect();
            let _ = history::set_needs_review(&conn, &review, now_ms());
        }
    }
    Ok(result)
}

#[tauri::command]
pub fn sorter_apply(app: AppHandle, rows: Vec<PlanRow>) -> Result<ApplyResult, String> {
    let db = db_for(&app)?;
    let result = apply_rows(&db, &rows)?;
    // Applied files leave the needs-review list.
    if let Ok(conn) = history::open(&db) {
        if let Ok(existing) = history::list_needs_review(&conn) {
            let moved_paths: HashSet<String> =
                result.moved.iter().map(|r| r.old_path.clone()).collect();
            let remaining: Vec<_> = existing
                .into_iter()
                .filter(|r| !moved_paths.contains(&r.old_path))
                .collect();
            let _ = history::set_needs_review(&conn, &remaining, now_ms());
        }
    }
    Ok(result)
}

/// Undo a whole batch, or the last batch when `batchId` is omitted, or a
/// single file when `oldPath` is given.
#[tauri::command]
pub fn sorter_undo(
    app: AppHandle,
    batch_id: Option<String>,
    old_path: Option<String>,
) -> Result<Vec<String>, String> {
    let db = db_for(&app)?;
    if let Some(path) = old_path {
        return undo_one_path(&db, &path);
    }
    match batch_id {
        Some(batch) => undo_batch(&db, &batch),
        None => undo_last(&db),
    }
}

#[tauri::command]
pub fn sorter_history(app: AppHandle) -> Result<Vec<HistoryRowOut>, String> {
    let db = db_for(&app)?;
    let conn = history::open(&db)?;
    let rows = history::list_moves(&conn, 200)?;
    Ok(rows
        .into_iter()
        .map(|r| HistoryRowOut {
            id: r.id,
            batch_id: r.batch_id,
            old_path: r.old_path,
            new_path: r.new_path,
            folder: r.folder,
            doc_type: r.doc_type,
            kind: r.kind,
            ts_ms: r.ts_ms,
            undone: r.undone,
        })
        .collect())
}

#[tauri::command]
pub fn sorter_state(app: AppHandle) -> Result<SorterState, String> {
    let settings = load_settings(&app);
    let db = db_for(&app)?;
    let conn = history::open(&db)?;
    let last_batch_id = history::last_batch_id(&conn);
    let last_batch_count = match &last_batch_id {
        Some(batch) => history::batch_moves(&conn, batch).map(|v| v.len()).unwrap_or(0),
        None => 0,
    };
    let total_moved = history::list_moves(&conn, 100_000).map(|v| v.len()).unwrap_or(0);
    let review_rows = history::list_needs_review(&conn).unwrap_or_default();
    let needs_review = review_rows
        .into_iter()
        .map(|r| {
            let p = Path::new(&r.old_path);
            PlanRow {
                id: r.old_path.clone(),
                old_name: p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                new_name: r.new_name,
                folder: r.folder,
                dest_folder: String::new(),
                dest_path: r.old_path.clone(),
                doc_type: r.doc_type,
                confidence: r.confidence,
                needs_review: true,
                is_duplicate: false,
                duplicate_of: None,
                size_bytes: 0,
                modified_ms: 0,
                reason: "Low confidence: left in place for your review".to_string(),
                kind: "sort".to_string(),
                old_path: r.old_path,
            }
        })
        .collect();
    Ok(SorterState {
        folder: settings.folder,
        auto_sort: settings.auto_sort,
        watched_folders: settings.watched_folders,
        last_batch_id,
        last_batch_count,
        total_moved,
        needs_review,
    })
}

#[tauri::command]
pub fn sorter_settings_get(app: AppHandle) -> SorterSettings {
    load_settings(&app)
}

#[tauri::command]
pub fn sorter_settings_set(
    app: AppHandle,
    settings: SorterSettings,
) -> Result<(), String> {
    save_settings(&app, &settings)
}

#[tauri::command]
pub fn sorter_cleanup_scan(app: AppHandle, folder: String) -> Result<CleanupResult, String> {
    let _ = app;
    scan_cleanup(&folder)
}

#[tauri::command]
pub fn sorter_rules_get(app: AppHandle) -> Vec<rules::UserRule> {
    load_settings(&app).rules
}

/// Save user rules. Invalid rules are rejected with a plain-language reason
/// and nothing is written.
#[tauri::command]
pub fn sorter_rules_set(
    app: AppHandle,
    rules: Vec<rules::UserRule>,
) -> Result<(), String> {
    rules::validate_rules(&rules)?;
    let mut settings = load_settings(&app);
    settings.rules = rules;
    save_settings(&app, &settings)
}

/// Open (or focus) the standalone review window, the same pattern as the
/// layout chooser's `?view=layout` window.
///
/// The window is declared in `tauri.conf.json` (created hidden at startup,
/// the same path the notch window takes) because creating it at click time
/// with `WebviewWindowBuilder` left it stuck at `about:blank`: its
/// `build()` waited for a navigation that never finished, so the user got
/// a blank white window and the invoke never returned. Showing the
/// pre-created window works in both dev and the bundled asset server; an
/// event asks the mounted page to switch tab and rescan from disk.
#[tauri::command]
pub fn sorter_open_review(app: AppHandle, tab: Option<String>) -> Result<(), String> {
    let tab = match tab.as_deref() {
        Some("cleanup") => "cleanup",
        Some("rules") => "rules",
        _ => "sort",
    };
    let window = app
        .get_webview_window("sorter-review")
        .ok_or_else(|| "review window is not available".to_string())?;
    // The window loads the review route once at startup, so it may be
    // showing an older folder or batch. Tell the mounted page which tab to
    // show and let it rescan from disk before revealing the window.
    window
        .emit("sorter:open-review", tab)
        .map_err(|e| e.to_string())?;
    let _ = window.show();
    let _ = window.set_focus();
    Ok(())
}

/// Hide the review window without destroying it, so the next Review click
/// can reuse it. In-app button and the native close box both land here.
#[tauri::command]
pub fn sorter_close_review(app: AppHandle) {
    if let Some(window) = app.get_webview_window("sorter-review") {
        let _ = window.hide();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "miro-sorter-{tag}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        // Backdate files past the 2-second recency skip.
        dir
    }

    fn write_old(path: &Path, content: &str) {
        let mut f = std::fs::File::create(path).unwrap();
        f.write_all(content.as_bytes()).unwrap();
    }

    #[test]
    fn scan_changes_nothing_on_disk() {
        let root = temp_root("scan");
        write_old(
            &root.join("invoice.txt"),
            "Amazon\nTax Invoice\nInvoice No: 1\nTotal: $10.00\n12/01/2025",
        );
        let before: Vec<_> = std::fs::read_dir(&root)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        let result = scan_at(root.to_str().unwrap(), &[], &[], SystemTime::now() + std::time::Duration::from_secs(120)).unwrap();
        let after: Vec<_> = std::fs::read_dir(&root)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(before.len(), after.len());
        assert_eq!(result.rows.len(), 1);
        assert_eq!(result.rows[0].folder, "Invoices");
        // No category folders were created by scanning.
        assert!(!root.join("Invoices").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn apply_then_undo_restores_every_path() {
        let root = temp_root("roundtrip");
        let a = root.join("invoice.txt");
        let b = root.join("letter.txt");
        write_old(&a, "Amazon\nTax Invoice\nTotal: $10.00\n12/01/2025");
        write_old(&b, "Hello\nNo keywords here at all just a letter");
        let plan = scan_at(root.to_str().unwrap(), &[], &[], SystemTime::now() + std::time::Duration::from_secs(120)).unwrap();
        let db = root.join("history.sqlite3");
        let result = apply_rows(&db, &plan.rows).unwrap();
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert_eq!(result.moved.len(), 2);
        assert!(!a.exists() && !b.exists());
        let errors = undo_last(&db).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert!(a.exists(), "invoice restored");
        assert!(b.exists(), "letter restored to original name");
        assert_eq!(std::fs::read_to_string(&a).unwrap().contains("Amazon"), true);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn skips_project_folders_and_executables() {
        let root = temp_root("skip");
        let proj = root.join("myproj");
        std::fs::create_dir_all(&proj).unwrap();
        write_old(&proj.join("package.json"), "{}");
        write_old(&proj.join("data.txt"), "Total $5 invoice");
        write_old(&root.join("setup.exe"), "MZ");
        write_old(&root.join("setup.msi"), "installer");
        let plan = scan_at(root.to_str().unwrap(), &[], &[], SystemTime::now() + std::time::Duration::from_secs(120)).unwrap();
        let names: Vec<&str> = plan.rows.iter().map(|r| r.old_name.as_str()).collect();
        assert!(!names.iter().any(|n| n.contains("data.txt")), "{names:?}");
        assert!(!names.contains(&"setup.exe"));
        assert!(names.contains(&"setup.msi"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn user_rule_precedence_in_scan() {
        let root = temp_root("rule");
        write_old(
            &root.join("cafe-receipt.txt"),
            "Cafe Mocha\nReceipt\nPayment received\nTotal $18.50\n20/01/2025",
        );
        let rule = rules::UserRule {
            id: "r1".into(),
            name: "Cafe receipts".into(),
            keyword: "cafe".into(),
            doc_type: String::new(),
            folder: "Food".into(),
            subfolder: "year".into(),
        };
        let plan = scan_at(
            root.to_str().unwrap(),
            &[],
            &[rule],
            SystemTime::now() + std::time::Duration::from_secs(120),
        )
        .unwrap();
        assert_eq!(plan.rows.len(), 1);
        assert_eq!(plan.rows[0].folder, "Food / 2025");
        assert!(plan.rows[0].dest_path.contains("Food"), "{}", plan.rows[0].dest_path);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cleanup_thresholds_and_review_move_undo() {
        // Pure categorisation over synthetic ages (no real file times).
        let now_ms = 200 * DAY_MS;
        let raw = vec![
            RawFile { path: PathBuf::from("old-installer.msi"), name: "old-installer.msi".into(), size: 100, modified_ms: now_ms - 40 * DAY_MS },
            RawFile { path: PathBuf::from("new-installer.msi"), name: "new-installer.msi".into(), size: 100, modified_ms: now_ms - 2 * DAY_MS },
            RawFile { path: PathBuf::from("Screenshot a.png"), name: "Screenshot a.png".into(), size: 100, modified_ms: now_ms - 31 * DAY_MS },
            RawFile { path: PathBuf::from("Screenshot b.png"), name: "Screenshot b.png".into(), size: 100, modified_ms: now_ms - 10 * DAY_MS },
            RawFile { path: PathBuf::from("ancient.txt"), name: "ancient.txt".into(), size: 100, modified_ms: now_ms - 181 * DAY_MS },
            RawFile { path: PathBuf::from("recent.txt"), name: "recent.txt".into(), size: 100, modified_ms: now_ms - 5 * DAY_MS },
            RawFile { path: PathBuf::from("huge.bin"), name: "huge.bin".into(), size: 50 * 1024 * 1024, modified_ms: now_ms - 1 * DAY_MS },
        ];
        let groups = categorize(raw, Path::new("root"), now_ms);
        let by_id: std::collections::HashMap<&str, usize> =
            groups.iter().map(|g| (g.id.as_str(), g.rows.len())).collect();
        assert_eq!(by_id.get("installers"), Some(&1));
        assert_eq!(by_id.get("screenshots"), Some(&1));
        assert_eq!(by_id.get("untouched"), Some(&1));
        assert_eq!(by_id.get("largest"), Some(&1));

        // Moving a cleanup row to the review folder and undoing restores it.
        let root = temp_root("cleanupmove");
        let file = root.join("huge.bin");
        write_old(&file, "payload");
        let row = PlanRow {
            id: file.to_string_lossy().into_owned(),
            old_path: file.to_string_lossy().into_owned(),
            old_name: "huge.bin".into(),
            new_name: "huge.bin".into(),
            folder: "Review for deletion".into(),
            dest_folder: root.join("Review for deletion").to_string_lossy().into_owned(),
            dest_path: root.join("Review for deletion/huge.bin").to_string_lossy().into_owned(),
            doc_type: "cleanup".into(),
            confidence: 1.0,
            needs_review: false,
            is_duplicate: false,
            duplicate_of: None,
            size_bytes: 7,
            modified_ms: 0,
            reason: "Largest files".into(),
            kind: "cleanup".to_string(),
        };
        let db = root.join("h.sqlite3");
        let result = apply_rows(&db, &[row]).unwrap();
        assert_eq!(result.moved.len(), 1);
        assert!(root.join("Review for deletion/huge.bin").exists());
        let errors = undo_last(&db).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert!(file.exists(), "cleanup undo restored the file");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn duplicates_go_to_duplicates_folder() {
        let root = temp_root("dup");
        write_old(&root.join("one.txt"), "identical body");
        write_old(&root.join("two.txt"), "identical body");
        let plan = scan_at(root.to_str().unwrap(), &[], &[], SystemTime::now() + std::time::Duration::from_secs(120)).unwrap();
        let dups: Vec<_> = plan.rows.iter().filter(|r| r.is_duplicate).collect();
        assert_eq!(dups.len(), 1);
        assert_eq!(dups[0].folder, "Duplicates");
        let _ = std::fs::remove_dir_all(&root);
    }
}
