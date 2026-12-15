//! OpenCode — reads the local SQLite store at
//! `~/.local/share/opencode/opencode.db`.
//!
//! Current OpenCode versions record per-message token counts in
//! `session_message` (`type = 'assistant'`, JSON `data.tokens`). That is the
//! preferred source: it timestamps each message, so a long-running session's
//! usage lands on the day it actually happened. Older stores only have the
//! per-session aggregate in `session` (dated by `time_created`), which is used
//! as a fallback when `session_message` does not exist.
//!
//! The DB is large (1.3+ GB) and live, so reads open read-only, filter by the
//! indexed `time_created` column, and set a busy timeout to coexist with the
//! running tool.

use std::path::PathBuf;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};

use super::{AdapterOutput, Provider, calendar_windows, home_dir};

/// Recent sessions are what daily/weekly windows can ever see.
const ROW_LIMIT: i64 = 2_000;
const LOOKBACK_DAYS: i64 = 60;

pub struct Opencode;

impl Provider for Opencode {
    fn id(&self) -> &'static str {
        "opencode"
    }

    fn detect(&self) -> bool {
        db_path().is_some_and(|path| path.is_file())
    }

    fn read(&self) -> AdapterOutput {
        let Some(path) = db_path() else {
            return AdapterOutput::default();
        };
        let Some(entries) = read_entries(&path) else {
            return AdapterOutput {
                windows: Vec::new(),
                past_maxima: Vec::new(),
                day_entries: Vec::new(),
            };
        };

        let (windows, past_maxima) = calendar_windows(&entries);
        AdapterOutput {
            windows,
            past_maxima,
            day_entries: Vec::new(),
        }
    }
}

fn db_path() -> Option<PathBuf> {
    home_dir().map(|home| {
        home.join(".local")
            .join("share")
            .join("opencode")
            .join("opencode.db")
    })
}

fn read_entries(path: &PathBuf) -> Option<Vec<(i64, u64)>> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    connection.busy_timeout(Duration::from_secs(2)).ok()?;

    let cutoff = chrono::Utc::now().timestamp_millis() - LOOKBACK_DAYS * 24 * 3_600_000;

    // Newer stores: one row per assistant message, timestamped when it ran.
    // `None` means the table is absent (older store) or unreadable, in which
    // case the session aggregate below still works.
    read_message_entries(&connection, cutoff).or_else(|| read_session_entries(&connection, cutoff))
}

/// Per-message usage, the accurate source. `json_valid` keeps a single
/// malformed row from aborting the whole query; missing token fields read as
/// zero.
fn read_message_entries(connection: &Connection, cutoff: i64) -> Option<Vec<(i64, u64)>> {
    let mut statement = connection
        .prepare(
            "SELECT time_created,
                    COALESCE(json_extract(data, '$.tokens.input'), 0),
                    COALESCE(json_extract(data, '$.tokens.output'), 0),
                    COALESCE(json_extract(data, '$.tokens.reasoning'), 0),
                    COALESCE(json_extract(data, '$.tokens.cache.read'), 0),
                    COALESCE(json_extract(data, '$.tokens.cache.write'), 0)
             FROM session_message
             WHERE type = 'assistant' AND time_created >= ? AND json_valid(data)",
        )
        .ok()?;

    let mut rows = statement.query([cutoff]).ok()?;
    let mut entries = Vec::new();
    while let Ok(Some(row)) = rows.next() {
        let timestamp = timestamp_ms(row.get(0).ok()?);
        let tokens: u64 = row.get::<_, i64>(1).ok()?.max(0) as u64
            + row.get::<_, i64>(2).ok()?.max(0) as u64
            + row.get::<_, i64>(3).ok()?.max(0) as u64
            + row.get::<_, i64>(4).ok()?.max(0) as u64
            + row.get::<_, i64>(5).ok()?.max(0) as u64;
        if let Some(ms) = timestamp {
            if tokens > 0 {
                entries.push((ms, tokens));
            }
        }
    }
    Some(entries)
}

/// Older stores: per-session aggregates, dated by session creation.
fn read_session_entries(connection: &Connection, cutoff: i64) -> Option<Vec<(i64, u64)>> {
    let mut statement = connection
        .prepare(
            "SELECT time_created, tokens_input, tokens_output, tokens_reasoning,
                    tokens_cache_read, tokens_cache_write
             FROM session ORDER BY rowid DESC LIMIT ?",
        )
        .ok()?;

    let mut rows = statement.query([ROW_LIMIT]).ok()?;

    let mut entries = Vec::new();
    while let Ok(Some(row)) = rows.next() {
        let timestamp = timestamp_ms(row.get(0).ok()?);
        let tokens: u64 = row.get::<_, i64>(1).ok()?.max(0) as u64
            + row.get::<_, i64>(2).ok()?.max(0) as u64
            + row.get::<_, i64>(3).ok()?.max(0) as u64
            + row.get::<_, i64>(4).ok()?.max(0) as u64
            + row.get::<_, i64>(5).ok()?.max(0) as u64;
        if timestamp.is_some_and(|ms| ms >= cutoff) && tokens > 0 {
            entries.push((timestamp.unwrap(), tokens));
        }
    }
    Some(entries)
}

/// `time_created` is a drizzle column: either an RFC 3339 string or an epoch
/// number in milliseconds.
fn timestamp_ms(value: rusqlite::types::Value) -> Option<i64> {
    match value {
        rusqlite::types::Value::Integer(ms) => Some(ms),
        rusqlite::types::Value::Real(ms) => Some(ms as i64),
        rusqlite::types::Value::Text(text) => chrono::DateTime::parse_from_rfc3339(&text)
            .ok()
            .map(|time| time.timestamp_millis()),
        _ => None,
    }
}

/// Depends on real data on this machine, so it is opt-in:
/// `cargo test -- --ignored --nocapture`.
#[test]
#[ignore]
fn reads_opencode_usage() {
    let output = Opencode.read();

    for (window, past_max) in output.windows.iter().zip(&output.past_maxima) {
        eprintln!(
            "[opencode] {} used={:?} past_max={:?}",
            window.label, window.used_tokens, past_max
        );
    }
}
