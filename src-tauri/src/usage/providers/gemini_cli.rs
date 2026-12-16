//! Gemini CLI — reads local chat recordings under
//! `.gemini/tmp/<project>/chats/session-*.jsonl` (current builds) and the
//! older `session-*.json` shape. A gemini message carries
//! `tokens: {input, output, cached, thoughts, tool, total}` and `model`.
//!
//! `GEMINI_CLI_HOME` or `GEMINI_DIR` replaces the `~/.gemini` root when the
//! user moved it. Token records use each message's own timestamp and model.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use super::{
    AdapterOutput, Provider, TokenAccumulator, TokenContext, TokenData, collect_with_ext, home_dir,
    timestamp_to_ms,
};

const FILE_MAX_AGE_DAYS: i64 = 60;
const AGENT: &str = "Gemini CLI";
const UNKNOWN_MODEL: &str = "Unknown model";

pub struct GeminiCli;

impl Provider for GeminiCli {
    fn id(&self) -> &'static str {
        "gemini_cli"
    }

    fn agent_name(&self) -> &'static str {
        AGENT
    }

    fn detect(&self) -> bool {
        gemini_root().is_some_and(|root| root.join("tmp").is_dir())
    }

    fn read(&self) -> AdapterOutput {
        AdapterOutput::default()
    }

    fn tokens_in(&self, home: &Path, ctx: &TokenContext) -> TokenData {
        let root = root_for_reading(home);
        let mut files = Vec::new();
        collect_with_ext(
            &root.join("tmp"),
            &["jsonl", "json"],
            Duration::from_secs(FILE_MAX_AGE_DAYS as u64 * 86_400),
            &mut files,
        );
        files.sort();

        let mut accumulator = TokenAccumulator::new();
        for file in files {
            let Ok(content) = std::fs::read_to_string(&file) else {
                continue;
            };
            if file.extension().is_some_and(|ext| ext == "json") {
                if let Ok(value) = serde_json::from_str::<Value>(&content) {
                    add_messages(&value, ctx, &mut accumulator);
                }
                continue;
            }
            let mut seen = HashSet::new();
            for line in content.lines() {
                let Ok(value) = serde_json::from_str::<Value>(line) else {
                    continue;
                };
                if value.get("messages").is_some() {
                    add_messages(&value, ctx, &mut accumulator);
                    continue;
                }
                add_message(&value, ctx, &mut accumulator, &mut seen);
            }
        }
        TokenData::Available(accumulator.finish())
    }
}

fn gemini_root() -> Option<PathBuf> {
    gemini_root_for(&home_dir()?)
}

fn gemini_root_for(home: &Path) -> Option<PathBuf> {
    for key in ["GEMINI_CLI_HOME", "GEMINI_DIR"] {
        if let Ok(value) = std::env::var(key) {
            let value = value.trim();
            if !value.is_empty() {
                let path = PathBuf::from(value);
                return Some(if path.ends_with(".gemini") {
                    path
                } else {
                    path.join(".gemini")
                });
            }
        }
    }
    Some(home.join(".gemini"))
}

/// Fixture tests pass a temporary home; the environment override applies
/// only when reading the real home folder.
fn root_for_reading(home: &Path) -> PathBuf {
    if home_dir().as_deref() == Some(home) {
        if let Some(root) = gemini_root() {
            return root;
        }
    }
    home.join(".gemini")
}

fn add_messages(value: &Value, ctx: &TokenContext, accumulator: &mut TokenAccumulator) {
    let Some(messages) = value.get("messages").and_then(Value::as_array) else {
        return;
    };
    let mut seen = HashSet::new();
    for message in messages {
        add_message(message, ctx, accumulator, &mut seen);
    }
}

fn add_message(
    message: &Value,
    ctx: &TokenContext,
    accumulator: &mut TokenAccumulator,
    seen: &mut HashSet<String>,
) {
    if message.get("type").and_then(Value::as_str) != Some("gemini") {
        return;
    }
    let Some(tokens) = message.get("tokens").and_then(Value::as_object) else {
        return;
    };
    let Some(timestamp) = message.get("timestamp").and_then(timestamp_to_ms) else {
        return;
    };
    if let Some(id) = message.get("id").and_then(Value::as_str) {
        if !seen.insert(id.to_string()) {
            return;
        }
    }
    let field = |name: &str| tokens.get(name).and_then(Value::as_u64).unwrap_or(0);
    let model = message
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(UNKNOWN_MODEL);
    let reported_total = tokens.get("total").and_then(Value::as_u64);
    accumulator.add(
        ctx,
        AGENT,
        model,
        timestamp,
        field("input"),
        field("output"),
        field("cached"),
        reported_total,
    );
}

/// Depends on real sessions on this machine, so it is opt-in:
/// `cargo test -- --ignored --nocapture`.
#[test]
#[ignore]
fn reads_gemini_usage() {
    let Some(home) = home_dir() else {
        return;
    };
    let ctx = TokenContext {
        now_ms: chrono::Utc::now().timestamp_millis(),
        cutoff_hour: 4,
        user: super::local_user(),
    };
    if let TokenData::Available(entries) = GeminiCli.tokens_in(&home, &ctx) {
        for entry in entries {
            eprintln!("[gemini] {:?}", entry);
        }
    }
}
