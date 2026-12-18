//! Move history in SQLite (rusqlite, bundled) inside the app-data folder.
//! Every applied move is recorded with its batch id, old and new paths and
//! timestamp, so undo (one file or a whole batch) is exact.
//!
//! A `needs_review` table holds the low-confidence leftovers from the last
//! scan per folder, so the Sorter page can reach them without a rescan.

use std::path::{Path, PathBuf};

use rusqlite::{params, Connection};

pub fn open(path: &Path) -> Result<Connection, String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let conn = Connection::open(path).map_err(|e| e.to_string())?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS moves (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            batch_id TEXT NOT NULL,
            old_path TEXT NOT NULL,
            new_path TEXT NOT NULL,
            folder TEXT NOT NULL DEFAULT '',
            doc_type TEXT NOT NULL DEFAULT '',
            kind TEXT NOT NULL DEFAULT 'sort',
            ts_ms INTEGER NOT NULL,
            undone INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS needs_review (
            old_path TEXT PRIMARY KEY,
            new_name TEXT NOT NULL,
            folder TEXT NOT NULL DEFAULT '',
            doc_type TEXT NOT NULL DEFAULT '',
            confidence REAL NOT NULL DEFAULT 0,
            ts_ms INTEGER NOT NULL
        );",
    )
    .map_err(|e| e.to_string())?;
    Ok(conn)
}

#[derive(Clone, Debug)]
pub struct MoveRecord {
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

#[derive(Clone, Debug)]
pub struct NeedsReview {
    pub old_path: String,
    pub new_name: String,
    pub folder: String,
    pub doc_type: String,
    pub confidence: f64,
}

pub fn record_move(
    conn: &Connection,
    batch_id: &str,
    old_path: &str,
    new_path: &str,
    folder: &str,
    doc_type: &str,
    kind: &str,
    ts_ms: i64,
) -> Result<i64, String> {
    conn.execute(
        "INSERT INTO moves (batch_id, old_path, new_path, folder, doc_type, kind, ts_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![batch_id, old_path, new_path, folder, doc_type, kind, ts_ms],
    )
    .map_err(|e| e.to_string())?;
    Ok(conn.last_insert_rowid())
}

pub fn list_moves(conn: &Connection, limit: i64) -> Result<Vec<MoveRecord>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, batch_id, old_path, new_path, folder, doc_type, kind, ts_ms, undone
             FROM moves ORDER BY id DESC LIMIT ?1",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![limit], |row| {
            Ok(MoveRecord {
                id: row.get(0)?,
                batch_id: row.get(1)?,
                old_path: row.get(2)?,
                new_path: row.get(3)?,
                folder: row.get(4)?,
                doc_type: row.get(5)?,
                kind: row.get(6)?,
                ts_ms: row.get(7)?,
                undone: row.get::<_, i64>(8)? != 0,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn last_batch_id(conn: &Connection) -> Option<String> {
    conn.query_row(
        "SELECT batch_id FROM moves WHERE undone = 0 ORDER BY id DESC LIMIT 1",
        [],
        |row| row.get::<_, String>(0),
    )
    .ok()
}

pub fn mark_undone(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute("UPDATE moves SET undone = 1 WHERE id = ?1", params![id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn batch_moves(conn: &Connection, batch_id: &str) -> Result<Vec<MoveRecord>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, batch_id, old_path, new_path, folder, doc_type, kind, ts_ms, undone
             FROM moves WHERE batch_id = ?1 AND undone = 0 ORDER BY id DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![batch_id], |row| {
            Ok(MoveRecord {
                id: row.get(0)?,
                batch_id: row.get(1)?,
                old_path: row.get(2)?,
                new_path: row.get(3)?,
                folder: row.get(4)?,
                doc_type: row.get(5)?,
                kind: row.get(6)?,
                ts_ms: row.get(7)?,
                undone: row.get::<_, i64>(8)? != 0,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

/// The most recent not-undone move of a file that started at `old_path`
/// (the Phase 2 card undo: it knows the file, not the batch position).
pub fn latest_move_for(conn: &Connection, old_path: &str) -> Result<Option<MoveRecord>, String> {
    let map_row = |row: &rusqlite::Row<'_>| -> Result<MoveRecord, rusqlite::Error> {
        Ok(MoveRecord {
            id: row.get(0)?,
            batch_id: row.get(1)?,
            old_path: row.get(2)?,
            new_path: row.get(3)?,
            folder: row.get(4)?,
            doc_type: row.get(5)?,
            kind: row.get(6)?,
            ts_ms: row.get(7)?,
            undone: row.get::<_, i64>(8)? != 0,
        })
    };
    match conn.query_row(
        "SELECT id, batch_id, old_path, new_path, folder, doc_type, kind, ts_ms, undone
         FROM moves WHERE old_path = ?1 AND undone = 0 ORDER BY id DESC LIMIT 1",
        params![old_path],
        map_row,
    ) {
        Ok(record) => Ok(Some(record)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

pub fn set_needs_review(conn: &Connection, rows: &[NeedsReview], ts_ms: i64) -> Result<(), String> {
    conn.execute("DELETE FROM needs_review", [])
        .map_err(|e| e.to_string())?;
    for row in rows {
        conn.execute(
            "INSERT OR REPLACE INTO needs_review (old_path, new_name, folder, doc_type, confidence, ts_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![row.old_path, row.new_name, row.folder, row.doc_type, row.confidence, ts_ms],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn list_needs_review(conn: &Connection) -> Result<Vec<NeedsReview>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT old_path, new_name, folder, doc_type, confidence
             FROM needs_review ORDER BY old_path",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(NeedsReview {
                old_path: row.get(0)?,
                new_name: row.get(1)?,
                folder: row.get(2)?,
                doc_type: row.get(3)?,
                confidence: row.get(4)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn db_path(app: &tauri::AppHandle) -> Option<PathBuf> {
    use tauri::Manager;
    app.path()
        .app_data_dir()
        .ok()
        .map(|dir| dir.join("sorter-history.sqlite3"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> (PathBuf, Connection) {
        let path = std::env::temp_dir().join(format!(
            "miro-sorter-history-{}.sqlite3",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let conn = open(&path).unwrap();
        (path, conn)
    }

    #[test]
    fn records_and_lists_moves() {
        let (path, conn) = temp_db();
        let id = record_move(&conn, "b1", r"C:\in\a.pdf", r"C:\in\Invoices\a.pdf", "Invoices", "invoice", "sort", 1000).unwrap();
        assert!(id > 0);
        let moves = list_moves(&conn, 10).unwrap();
        assert_eq!(moves.len(), 1);
        assert_eq!(moves[0].batch_id, "b1");
        assert_eq!(last_batch_id(&conn).as_deref(), Some("b1"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn undo_marks_and_empties_batch() {
        let (path, conn) = temp_db();
        let id = record_move(&conn, "b1", r"C:\in\a.pdf", r"C:\in\Invoices\a.pdf", "Invoices", "invoice", "sort", 1000).unwrap();
        mark_undone(&conn, id).unwrap();
        assert!(batch_moves(&conn, "b1").unwrap().is_empty());
        assert_eq!(last_batch_id(&conn), None);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn needs_review_round_trip() {
        let (path, conn) = temp_db();
        set_needs_review(
            &conn,
            &[NeedsReview {
                old_path: r"C:\in\x.bin".into(),
                new_name: "x.bin".into(),
                folder: "Other".into(),
                doc_type: "other".into(),
                confidence: 0.3,
            }],
            5,
        )
        .unwrap();
        let rows = list_needs_review(&conn).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].doc_type, "other");
        let _ = std::fs::remove_file(&path);
    }
}
