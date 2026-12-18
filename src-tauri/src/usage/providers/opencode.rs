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

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

use super::{
    AdapterOutput, Provider, TokenAccumulator, TokenContext, TokenData, calendar_windows, home_dir,
};

/// Recent sessions are what daily/weekly windows can ever see.
const ROW_LIMIT: i64 = 2_000;
const LOOKBACK_DAYS: i64 = 60;
const AGENT: &str = "OpenCode";
const UNKNOWN_MODEL: &str = "Unknown model";

pub struct Opencode;

impl Provider for Opencode {
    fn id(&self) -> &'static str {
        "opencode"
    }

    fn agent_name(&self) -> &'static str {
        AGENT
    }

    fn detect(&self) -> bool {
        db_path().is_some_and(|path| path.is_file())
    }

    fn read(&self) -> AdapterOutput {
        let Some(path) = db_path() else {
            return AdapterOutput::default();
        };
        let Some(entries) = read_entries(&path) else {
            return AdapterOutput::default();
        };

        let (windows, past_maxima) = calendar_windows(&entries);
        AdapterOutput {
            windows,
            past_maxima,
        }
    }

    fn tokens_in(&self, home: &Path, ctx: &TokenContext) -> TokenData {
        let Some(connection) = open_db(&db_path_for(home)) else {
            return TokenData::Available(Vec::new());
        };
        let cutoff = ctx
            .now_ms
            .saturating_sub(LOOKBACK_DAYS * 24 * 3_600_000);
        let entries = read_message_usage(&connection, cutoff)
            .or_else(|| read_session_usage(&connection, cutoff))
            .unwrap_or_default();

        let mut accumulator = TokenAccumulator::new();
        for entry in entries {
            // Reasoning tokens are generated output: fold them into `output`
            // so input + output + cached still equals the line total.
            accumulator.add(
                ctx,
                AGENT,
                &entry.model,
                entry.timestamp_ms,
                entry.input,
                entry.output.saturating_add(entry.reasoning),
                entry.cache_read.saturating_add(entry.cache_write),
                Some(entry.total()),
            );
        }
        TokenData::Available(accumulator.finish())
    }
}

fn db_path() -> Option<PathBuf> {
    home_dir().map(|home| db_path_for(&home))
}

fn db_path_for(home: &Path) -> PathBuf {
    home.join(".local")
        .join("share")
        .join("opencode")
        .join("opencode.db")
}

fn open_db(path: &Path) -> Option<Connection> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    connection.busy_timeout(Duration::from_secs(2)).ok()?;
    Some(connection)
}

fn read_entries(path: &Path) -> Option<Vec<(i64, u64)>> {
    let connection = open_db(path)?;

    let cutoff = chrono::Utc::now().timestamp_millis() - LOOKBACK_DAYS * 24 * 3_600_000;

    // Newer stores: one row per assistant message, timestamped when it ran.
    // `None` means the table is absent (older store) or unreadable, in which
    // case the session aggregate below still works.
    read_message_usage(&connection, cutoff)
        .map(|rows| {
            rows.into_iter()
                .map(|row| (row.timestamp_ms, row.total()))
                .filter(|(_, tokens)| *tokens > 0)
                .collect()
        })
        .or_else(|| read_session_entries(&connection, cutoff))
}

#[derive(Clone, Debug)]
struct UsageRow {
    timestamp_ms: i64,
    model: String,
    input: u64,
    output: u64,
    reasoning: u64,
    cache_read: u64,
    cache_write: u64,
}

impl UsageRow {
    fn total(&self) -> u64 {
        self.input
            .saturating_add(self.output)
            .saturating_add(self.reasoning)
            .saturating_add(self.cache_read)
            .saturating_add(self.cache_write)
    }
}

/// Per-message usage, the accurate source. `json_valid` keeps a single
/// malformed row from aborting the whole query; missing token fields read as
/// zero, and `None` means the table is absent (older store).
fn read_message_usage(connection: &Connection, cutoff: i64) -> Option<Vec<UsageRow>> {
    let mut statement = connection
        .prepare(
            "SELECT time_created, data
             FROM session_message
             WHERE type = 'assistant' AND time_created >= ? AND json_valid(data)",
        )
        .ok()?;

    let mut rows = statement.query([cutoff]).ok()?;
    let mut entries = Vec::new();
    while let Ok(Some(row)) = rows.next() {
        let Some(timestamp_ms) = timestamp_ms(row.get(0).ok()?) else {
            continue;
        };
        let Ok(data) = row.get::<_, String>(1) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<Value>(&data) else {
            continue;
        };
        let tokens = value.get("tokens");
        let field = |name: &str| {
            tokens
                .and_then(|tokens| tokens.get(name))
                .and_then(Value::as_u64)
                .unwrap_or(0)
        };
        let cache = tokens.and_then(|tokens| tokens.get("cache"));
        let cache_field = |name: &str| {
            cache
                .and_then(|cache| cache.get(name))
                .and_then(Value::as_u64)
                .unwrap_or(0)
        };
        let entry = UsageRow {
            timestamp_ms,
            model: model_name(&value),
            input: field("input"),
            output: field("output"),
            reasoning: field("reasoning"),
            cache_read: cache_field("read"),
            cache_write: cache_field("write"),
        };
        if entry.total() > 0 {
            entries.push(entry);
        }
    }
    Some(entries)
}

/// Older stores: per-session aggregates, dated by session creation.
fn read_session_usage(connection: &Connection, cutoff: i64) -> Option<Vec<UsageRow>> {
    let mut statement = connection
        .prepare(
            "SELECT time_created, tokens_input, tokens_output, tokens_reasoning,
                    tokens_cache_read, tokens_cache_write, model
             FROM session ORDER BY rowid DESC LIMIT ?",
        )
        .ok()?;

    let mut rows = statement.query([ROW_LIMIT]).ok()?;
    let mut entries = Vec::new();
    while let Ok(Some(row)) = rows.next() {
        let Some(timestamp_ms) = timestamp_ms(row.get(0).ok()?) else {
            continue;
        };
        let number = |index: usize| -> u64 {
            row.get::<_, Option<i64>>(index)
                .ok()
                .flatten()
                .unwrap_or(0)
                .max(0) as u64
        };
        let entry = UsageRow {
            timestamp_ms,
            model: model_from_column(row.get::<_, Option<String>>(6).ok().flatten()),
            input: number(1),
            output: number(2),
            reasoning: number(3),
            cache_read: number(4),
            cache_write: number(5),
        };
        if timestamp_ms >= cutoff && entry.total() > 0 {
            entries.push(entry);
        }
    }
    Some(entries)
}

fn read_session_entries(connection: &Connection, cutoff: i64) -> Option<Vec<(i64, u64)>> {
    read_session_usage(connection, cutoff).map(|rows| {
        rows.into_iter()
            .map(|row| (row.timestamp_ms, row.total()))
            .collect()
    })
}

fn model_name(data: &Value) -> String {
    model_id(data.get("model"))
}

fn model_from_column(text: Option<String>) -> String {
    let Some(text) = text else {
        return UNKNOWN_MODEL.to_string();
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(value) => model_id(Some(&value)),
        Err(_) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                UNKNOWN_MODEL.to_string()
            } else {
                trimmed.to_string()
            }
        }
    }
}

fn model_id(model: Option<&Value>) -> String {
    let name = model
        .and_then(|model| {
            model
                .get("id")
                .and_then(Value::as_str)
                .or_else(|| model.as_str())
        })
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(UNKNOWN_MODEL);
    name.to_string()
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

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    fn fixture_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "miro-opencode-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".local").join("share").join("opencode"))
            .expect("fixture dir");
        root
    }

    #[test]
    fn reads_per_message_tokens_by_model_and_sheet_day() {
        let root = fixture_root("tokens");
        let path = db_path_for(&root);
        let connection = Connection::open(&path).expect("fixture db");
        connection
            .execute_batch(
                "CREATE TABLE session_message (
                    id TEXT PRIMARY KEY,
                    session_id TEXT NOT NULL,
                    type TEXT NOT NULL,
                    seq INTEGER NOT NULL,
                    time_created INTEGER NOT NULL,
                    time_updated INTEGER NOT NULL,
                    data TEXT NOT NULL
                );",
            )
            .expect("schema");

        // 2026-11-27T12:00:00Z, safely mid-day in every local timezone.
        let base = 1_795_780_800_000i64;
        let insert = |id: &str,
                      kind: &str,
                      at: i64,
                      data: &str| {
            connection
                .execute(
                    "INSERT INTO session_message
                     (id, session_id, type, seq, time_created, time_updated, data)
                     VALUES (?1, 'ses', ?2, 0, ?3, ?3, ?4)",
                    params![id, kind, at, data],
                )
                .expect("insert");
        };
        insert(
            "m1",
            "assistant",
            base,
            r#"{"model":{"id":"deepseek"},"tokens":{"input":100,"output":40,"reasoning":10,"cache":{"read":50,"write":5}}}"#,
        );
        insert(
            "m2",
            "assistant",
            base + 1_000,
            r#"{"model":{"id":"deepseek"},"tokens":{"input":20,"output":10,"reasoning":2,"cache":{"read":30,"write":0}}}"#,
        );
        insert(
            "m3",
            "assistant",
            base + 86_400_000,
            r#"{"model":{"id":"muse"},"tokens":{"input":300,"output":60,"cache":{"read":40,"write":0}}}"#,
        );
        insert("u1", "user", base + 2_000, r#"{"tokens":{"input":999}}"#);
        insert("m4", "assistant", base + 3_000, "{not json");
        insert("m5", "assistant", base + 4_000, r#"{"model":{"id":"muse"}}"#);
        drop(connection);

        let ctx = TokenContext {
            now_ms: base + 2 * 86_400_000,
            cutoff_hour: 0,
            user: String::from("tester"),
        };
        let TokenData::Available(entries) = Opencode.tokens_in(&root, &ctx) else {
            panic!("opencode tokens expected");
        };
        assert_eq!(entries.len(), 2);

        let deepseek = entries
            .iter()
            .find(|line| line.model == "deepseek")
            .expect("deepseek line");
        assert_eq!(deepseek.user, "tester");
        assert_eq!(deepseek.agent, "OpenCode");
        assert_eq!(deepseek.date, ctx.date_for(base));
        assert_eq!(deepseek.input, 120);
        assert_eq!(deepseek.output, 62);
        assert_eq!(deepseek.cached, 85);
        assert_eq!(deepseek.total, 267);

        let muse = entries
            .iter()
            .find(|line| line.model == "muse")
            .expect("muse line");
        assert_eq!(muse.agent, "OpenCode");
        assert_eq!(muse.date, ctx.date_for(base + 86_400_000));
        assert_eq!(muse.input, 300);
        assert_eq!(muse.output, 60);
        assert_eq!(muse.cached, 40);
        assert_eq!(muse.total, 400);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn falls_back_to_session_aggregates_for_older_stores() {
        let root = fixture_root("legacy");
        let path = db_path_for(&root);
        let connection = Connection::open(&path).expect("fixture db");
        connection
            .execute_batch(
                "CREATE TABLE session (
                    id TEXT PRIMARY KEY,
                    time_created INTEGER NOT NULL,
                    model TEXT,
                    tokens_input INTEGER,
                    tokens_output INTEGER,
                    tokens_reasoning INTEGER,
                    tokens_cache_read INTEGER,
                    tokens_cache_write INTEGER
                );",
            )
            .expect("schema");
        let base = 1_795_780_800_000i64;
        connection
            .execute(
                "INSERT INTO session VALUES
                 ('s1', ?1, '\"legacy-model\"', 10, 5, 0, 2, 1),
                 ('s2', ?1, NULL, 0, 0, 0, 0, 0)",
                params![base],
            )
            .expect("insert");
        drop(connection);

        let ctx = TokenContext {
            now_ms: base + 1_000,
            cutoff_hour: 0,
            user: String::from("tester"),
        };
        let TokenData::Available(entries) = Opencode.tokens_in(&root, &ctx) else {
            panic!("opencode tokens expected");
        };
        assert_eq!(entries.len(), 1);
        let line = &entries[0];
        assert_eq!(line.agent, "OpenCode");
        assert_eq!(line.model, "legacy-model");
        assert_eq!(line.input, 10);
        assert_eq!(line.output, 5);
        assert_eq!(line.cached, 3);
        assert_eq!(line.total, 18);

        let _ = std::fs::remove_dir_all(&root);
    }
}
