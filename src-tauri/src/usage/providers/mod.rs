//! One adapter per provider. Each reads only its tool's local data — no
//! login, no network — and reports usage windows. Nothing here ever uploads
//! or logs file content; only token totals cross the boundary.

pub mod claude;
pub mod codex;
pub mod cursor;
pub mod devin;
pub mod gemini_cli;
pub mod github_copilot;
pub mod opencode;
pub mod zcode;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// One measured window straight from the source. `percent` is set only when
/// the provider publishes a rate-limit percentage itself (Codex); otherwise
/// the orchestrator divides `used_tokens` by the configured limit.
#[derive(Clone, Debug, Default)]
pub struct WindowSample {
    pub label: String,
    pub used_tokens: Option<u64>,
    pub direct_percent: Option<f64>,
    /// Epoch milliseconds when the window resets; None = unknown.
    pub resets_at_ms: Option<i64>,
}

#[derive(Clone, Debug, Default)]
pub struct AdapterOutput {
    pub windows: Vec<WindowSample>,
    /// Same length as `windows`: the highest past-window total, used as the
    /// default limit when the user has not set an override.
    pub past_maxima: Vec<Option<u64>>,
}

/// One agent's token usage for one sheet day, in the shape every token
/// adapter returns. `agent` is the display name ("Claude Code"), `model`
/// the model the session reported, `date` the sheet day (`YYYY-MM-DD`).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenEntry {
    pub user: String,
    pub agent: String,
    pub model: String,
    pub date: String,
    pub input: u64,
    pub output: u64,
    pub cached: u64,
    pub total: u64,
}

/// What a token adapter reads against: the sheet-day cutoff places each
/// session on the right day, and `user` names the local account.
pub struct TokenContext {
    pub now_ms: i64,
    pub cutoff_hour: u32,
    pub user: String,
}

impl TokenContext {
    pub fn date_for(&self, at_ms: i64) -> String {
        crate::state::daysheet::sheet_day_key_local(at_ms, self.cutoff_hour)
    }
}

/// An adapter that cannot expose token data says so instead of returning
/// zero, so the Day Sheet can show "Not available" for that agent.
#[derive(Clone, Debug, Default)]
pub enum TokenData {
    Available(Vec<TokenEntry>),
    #[default]
    NotAvailable,
}

/// Folds raw per-message usage into one line per (agent, model, date), the
/// shared output shape of every token adapter.
pub struct TokenAccumulator {
    lines: BTreeMap<(String, String, String), TokenEntry>,
}

impl TokenAccumulator {
    pub fn new() -> Self {
        Self {
            lines: BTreeMap::new(),
        }
    }

    /// Add one turn. `total` is the source's own total when it publishes
    /// one; otherwise the parts are summed. A turn with no tokens is
    /// skipped, so an empty session never becomes a zero line.
    #[allow(clippy::too_many_arguments)]
    pub fn add(
        &mut self,
        ctx: &TokenContext,
        agent: &str,
        model: &str,
        at_ms: i64,
        input: u64,
        output: u64,
        cached: u64,
        total: Option<u64>,
    ) {
        let total = total.unwrap_or(input.saturating_add(output).saturating_add(cached));
        if total == 0 {
            return;
        }
        let date = ctx.date_for(at_ms);
        if date.is_empty() {
            return;
        }
        let key = (date.clone(), agent.to_string(), model.to_string());
        let line = self.lines.entry(key).or_insert_with(|| TokenEntry {
            user: ctx.user.clone(),
            agent: agent.to_string(),
            model: model.to_string(),
            date,
            input: 0,
            output: 0,
            cached: 0,
            total: 0,
        });
        line.input = line.input.saturating_add(input);
        line.output = line.output.saturating_add(output);
        line.cached = line.cached.saturating_add(cached);
        line.total = line.total.saturating_add(total);
    }

    pub fn finish(self) -> Vec<TokenEntry> {
        self.lines.into_values().collect()
    }
}

/// The local account name, used as the `user` field on every local log.
/// Falls back to "local" when the environment does not name one.
pub fn local_user() -> String {
    for key in ["USERNAME", "USER", "LOGNAME"] {
        if let Ok(value) = std::env::var(key) {
            let value = value.trim();
            if !value.is_empty() {
                return value.to_string();
            }
        }
    }
    String::from("local")
}

/// One message's token counters, kept split so gauge windows can sum parts.
#[derive(Clone, Copy, Debug, Default)]
pub struct TokenCounts {
    pub input: u64,
    pub output: u64,
    pub cache_creation: u64,
    pub cache_read: u64,
}

impl TokenCounts {
    pub fn total(&self) -> u64 {
        self.input
            .saturating_add(self.output)
            .saturating_add(self.cache_creation)
            .saturating_add(self.cache_read)
    }
}

pub trait Provider: Send + Sync {
    fn id(&self) -> &'static str;
    /// Display name shown in the Day Sheet and Usage surfaces.
    fn agent_name(&self) -> &'static str {
        self.id()
    }
    /// Whether the tool's local data exists on this machine.
    fn detect(&self) -> bool;
    /// Read the usage windows. Must be cheap enough for a 60s cadence and
    /// must never panic on odd files — bad lines are skipped, not fatal.
    fn read(&self) -> AdapterOutput;
    /// Read token usage in the shared record shape. The default says the
    /// agent does not expose token data: the Day Sheet shows "Not available"
    /// for it instead of zero. A new agent only has to override this (and
    /// `tokens_in` for fixture tests) in its own adapter file.
    fn tokens(&self, ctx: &TokenContext) -> TokenData {
        match home_dir() {
            Some(home) => self.tokens_in(&home, ctx),
            None => TokenData::NotAvailable,
        }
    }
    fn tokens_in(&self, _home: &Path, _ctx: &TokenContext) -> TokenData {
        TokenData::NotAvailable
    }
}

pub fn all() -> Vec<Box<dyn Provider>> {
    vec![
        Box::new(claude::Claude),
        Box::new(codex::Codex),
        Box::new(cursor::Cursor),
        Box::new(devin::Devin),
        Box::new(gemini_cli::GeminiCli),
        Box::new(github_copilot::GithubCopilot),
        Box::new(opencode::Opencode),
        Box::new(zcode::Zcode),
    ]
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

/// Recursively collect files with one of `extensions` under `root`,
/// skipping anything older than `max_age` so large histories stay cheap.
pub fn collect_with_ext(
    root: &Path,
    extensions: &[&str],
    max_age: Duration,
    out: &mut Vec<PathBuf>,
) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_with_ext(&path, extensions, max_age, out);
        } else if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| extensions.contains(&ext))
        {
            let fresh = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|modified| modified.elapsed().ok())
                .is_some_and(|age| age <= max_age);
            if fresh {
                out.push(path);
            }
        }
    }
}

/// Recursively collect *.jsonl files under `root`, skipping anything older
/// than `max_age` so huge histories stay cheap to walk.
pub fn collect_jsonl(root: &Path, max_age: Duration, out: &mut Vec<PathBuf>) {
    collect_with_ext(root, &["jsonl"], max_age, out);
}

/// Parse a JSON value as an epoch-milliseconds timestamp. Handles RFC 3339
/// strings, integer milliseconds, and integer/floating seconds.
pub fn timestamp_to_ms(value: &serde_json::Value) -> Option<i64> {
    match value {
        serde_json::Value::String(text) => chrono::DateTime::parse_from_rfc3339(text)
            .ok()
            .map(|time| time.timestamp_millis()),
        serde_json::Value::Number(number) => {
            let millis = if let Some(ms) = number.as_i64() {
                // 1e12 ms ≈ 2001-09; anything smaller is seconds.
                if ms > 1_000_000_000_000 {
                    Some(ms)
                } else {
                    ms.checked_mul(1000)
                }
            } else {
                number
                    .as_f64()
                    .map(|seconds| (seconds * 1000.0) as i64)
                    .filter(|ms| *ms > 1_000_000_000_000)
            };
            millis
        }
        _ => None,
    }
}

/// Format epoch milliseconds as a local RFC 3339 stamp for the frontend.
pub fn ms_to_rfc3339(millis: i64) -> String {
    chrono::DateTime::from_timestamp_millis(millis)
        .map(|utc| utc.with_timezone(&chrono::Local).to_rfc3339())
        .unwrap_or_default()
}

/// Local midnight of the day containing `now_ms`, in epoch millis.
pub fn day_start_ms(now_ms: i64) -> i64 {
    boundary_ms(now_ms, |date| date)
}

/// Local Monday 00:00 of the week containing `now_ms`, in epoch millis.
pub fn week_start_ms(now_ms: i64) -> i64 {
    boundary_ms(now_ms, |date| {
        use chrono::Datelike;
        date - chrono::Duration::days(date.weekday().num_days_from_monday() as i64)
    })
}

fn boundary_ms(now_ms: i64, shift: impl Fn(chrono::NaiveDate) -> chrono::NaiveDate) -> i64 {
    use chrono::TimeZone;
    let local = match chrono::Local.timestamp_millis_opt(now_ms) {
        chrono::LocalResult::Single(time) => time,
        _ => chrono::Local::now(),
    };
    let boundary = shift(local.date_naive())
        .and_hms_opt(0, 0, 0)
        .and_then(|midnight| chrono::Local.from_local_datetime(&midnight).single());
    boundary
        .map(|time| time.timestamp_millis())
        .unwrap_or(now_ms)
}

/// Today / This week windows over a `(timestamp_ms, tokens)` log, plus the
/// highest past day and past week totals for default limits. This is the
/// shared shape for tools that have no rate-limit concept of their own.
pub fn calendar_windows(entries: &[(i64, u64)]) -> (Vec<WindowSample>, Vec<Option<u64>>) {
    const DAY_MS: i64 = 24 * 60 * 60 * 1000;
    const WEEK_MS: i64 = 7 * DAY_MS;

    let now = chrono::Utc::now().timestamp_millis();
    let day = day_start_ms(now);
    let week = week_start_ms(now);

    let mut day_buckets: std::collections::HashMap<i64, u64> = std::collections::HashMap::new();
    let mut week_buckets: std::collections::HashMap<i64, u64> = std::collections::HashMap::new();
    for (timestamp, tokens) in entries {
        *day_buckets.entry(day_start_ms(*timestamp)).or_default() += tokens;
        *week_buckets.entry(week_start_ms(*timestamp)).or_default() += tokens;
    }

    let today = day_buckets.get(&day).copied().unwrap_or(0);
    let this_week = week_buckets.get(&week).copied().unwrap_or(0);
    let past_day_max = day_buckets
        .iter()
        .filter(|(bucket, _)| **bucket != day)
        .map(|(_, total)| *total)
        .max();
    let past_week_max = week_buckets
        .iter()
        .filter(|(bucket, _)| **bucket != week)
        .map(|(_, total)| *total)
        .max();

    (
        vec![
            WindowSample {
                label: String::from("Today"),
                used_tokens: Some(today),
                direct_percent: None,
                resets_at_ms: Some(day + DAY_MS),
            },
            WindowSample {
                label: String::from("This week"),
                used_tokens: Some(this_week),
                direct_percent: None,
                resets_at_ms: Some(week + WEEK_MS),
            },
        ],
        vec![past_day_max, past_week_max],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::claude::Claude;
    use super::codex::Codex;
    use super::cursor::Cursor;
    use super::gemini_cli::GeminiCli;
    use super::github_copilot::GithubCopilot;

    #[test]
    fn parses_rfc3339_numbers_and_strings() {
        // 2026-11-27T12:00:00Z == 1_795_780_800 seconds (verified independently).
        let value = serde_json::Value::String(String::from("2026-11-27T12:00:00Z"));
        let ms = timestamp_to_ms(&value).expect("string timestamp");
        assert_eq!(ms, 1_795_780_800_000);

        let seconds = serde_json::Value::Number(1_795_780_800u64.into());
        assert_eq!(timestamp_to_ms(&seconds), Some(1_795_780_800_000));

        let millis = serde_json::Value::Number(1_795_780_800_123i64.into());
        assert_eq!(timestamp_to_ms(&millis), Some(1_795_780_800_123));
    }

    /// Every adapter returns the same record shape. Fixture logs for two
    /// different agents (Claude Code, Codex) plus Gemini CLI are written to
    /// a temporary home; Cursor and Copilot say NotAvailable instead of zero.
    #[test]
    fn adapters_return_the_same_token_record_shape_for_two_agents() {
        let root = std::env::temp_dir().join(format!(
            "miro-token-adapters-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);

        let claude_dir = root.join(".claude").join("projects").join("demo");
        std::fs::create_dir_all(&claude_dir).expect("claude dir");
        std::fs::write(
            claude_dir.join("session.jsonl"),
            concat!(
                r#"{"type":"assistant","requestId":"r1","timestamp":"2026-11-27T12:00:00Z","message":{"id":"m1","model":"claude-sonnet-4-5","usage":{"input_tokens":100,"output_tokens":40,"cache_creation_input_tokens":10,"cache_read_input_tokens":50}}}"#,
                "\n",
                r#"{"type":"assistant","requestId":"r2","timestamp":"2026-11-27T12:05:00Z","message":{"id":"m2","model":"claude-sonnet-4-5","usage":{"input_tokens":20,"output_tokens":10,"cache_creation_input_tokens":0,"cache_read_input_tokens":30}}}"#,
                "\n"
            ),
        )
        .expect("claude fixture");

        let codex_dir = root
            .join(".codex")
            .join("sessions")
            .join("2026")
            .join("11")
            .join("27");
        std::fs::create_dir_all(&codex_dir).expect("codex dir");
        std::fs::write(
            codex_dir.join("rollout-test.jsonl"),
            concat!(
                r#"{"timestamp":"2026-11-27T13:00:00Z","type":"turn_context","payload":{"model":"gpt-5-codex"}}"#,
                "\n",
                r#"{"timestamp":"2026-11-27T13:00:05Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":200,"cached_input_tokens":50,"output_tokens":80,"total_tokens":280}}}}"#,
                "\n"
            ),
        )
        .expect("codex fixture");

        let gemini_dir = root
            .join(".gemini")
            .join("tmp")
            .join("proj")
            .join("chats");
        std::fs::create_dir_all(&gemini_dir).expect("gemini dir");
        std::fs::write(
            gemini_dir.join("session-1.jsonl"),
            concat!(
                r#"{"sessionId":"s1","projectHash":"proj","startTime":"2026-11-27T14:00:00Z","kind":"main"}"#,
                "\n",
                r#"{"id":"g1","timestamp":"2026-11-27T14:00:10Z","type":"gemini","model":"gemini-2.5-pro","tokens":{"input":300,"output":60,"cached":40,"total":400}}"#,
                "\n"
            ),
        )
        .expect("gemini fixture");

        let ctx = TokenContext {
            now_ms: 1_795_780_800_000,
            cutoff_hour: 0,
            user: String::from("tester"),
        };

        let TokenData::Available(claude) = Claude.tokens_in(&root, &ctx) else {
            panic!("claude tokens expected");
        };
        assert_eq!(claude.len(), 1);
        let line = &claude[0];
        assert_eq!(line.user, "tester");
        assert_eq!(line.agent, "Claude Code");
        assert_eq!(line.model, "claude-sonnet-4-5");
        assert_eq!(line.input, 120);
        assert_eq!(line.output, 50);
        assert_eq!(line.cached, 90);
        assert_eq!(line.total, 260);
        assert_eq!(line.date, ctx.date_for(1_795_780_800_000));

        let TokenData::Available(codex) = Codex.tokens_in(&root, &ctx) else {
            panic!("codex tokens expected");
        };
        assert_eq!(codex.len(), 1);
        let line = &codex[0];
        assert_eq!(line.user, "tester");
        assert_eq!(line.agent, "Codex");
        assert_eq!(line.model, "gpt-5-codex");
        assert_eq!(line.input, 200);
        assert_eq!(line.output, 80);
        assert_eq!(line.cached, 50);
        assert_eq!(line.total, 280);

        let TokenData::Available(gemini) = GeminiCli.tokens_in(&root, &ctx) else {
            panic!("gemini tokens expected");
        };
        assert_eq!(gemini.len(), 1);
        let line = &gemini[0];
        assert_eq!(line.agent, "Gemini CLI");
        assert_eq!(line.model, "gemini-2.5-pro");
        assert_eq!(line.input, 300);
        assert_eq!(line.output, 60);
        assert_eq!(line.cached, 40);
        assert_eq!(line.total, 400);

        // Agents that expose no token data say so, never zero.
        let empty = root.join("empty-home");
        std::fs::create_dir_all(&empty).expect("empty home");
        assert!(matches!(
            Cursor.tokens_in(&empty, &ctx),
            TokenData::NotAvailable
        ));
        assert!(matches!(
            GithubCopilot.tokens_in(&empty, &ctx),
            TokenData::NotAvailable
        ));

        let _ = std::fs::remove_dir_all(&root);
    }
}
