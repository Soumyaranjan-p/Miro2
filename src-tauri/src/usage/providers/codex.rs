//! Codex — reads local rollout files under `~/.codex/sessions/**/*.jsonl`
//! (or `$CODEX_HOME/sessions`).
//!
//! Gauge windows use the provider rate-limit percentages (`rate_limits`
//! buckets) when present. Token records come from the same rollout:
//! `event_msg` / `token_count` lines carry cumulative `total_token_usage`
//! (and `last_token_usage`), and `turn_context` lines name the active
//! `model`. Newer builds write a `token_usage_record` per response; when
//! those exist they are read instead of `token_count` so a response is
//! never counted twice. Deltas are taken between cumulative snapshots, so
//! repeated `token_count` lines for one response add nothing extra.
//! Anything the adapter cannot confidently parse is skipped: a wrong
//! number is worse than no number.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use super::{
    AdapterOutput, Provider, TokenAccumulator, TokenContext, TokenData, WindowSample,
    collect_jsonl, home_dir, timestamp_to_ms,
};

const FILE_MAX_AGE_DAYS: i64 = 8;
const TOKEN_MAX_AGE_DAYS: i64 = 60;
const AGENT: &str = "Codex";
const UNKNOWN_MODEL: &str = "Unknown model";

pub struct Codex;

impl Provider for Codex {
    fn id(&self) -> &'static str {
        "codex"
    }

    fn agent_name(&self) -> &'static str {
        AGENT
    }

    fn detect(&self) -> bool {
        codex_root()
            .map(|root| root.join("sessions").is_dir())
            .unwrap_or(false)
    }

    fn read(&self) -> AdapterOutput {
        let Some(root) = codex_root() else {
            return AdapterOutput::default();
        };

        let mut files = Vec::new();
        collect_jsonl(
            &root.join("sessions"),
            Duration::from_secs(FILE_MAX_AGE_DAYS as u64 * 86_400),
            &mut files,
        );
        // Most recent last, so later files win when both carry a snapshot.
        files.sort();

        let mut primary: Option<(f64, Option<i64>)> = None;
        let mut secondary: Option<(f64, Option<i64>)> = None;

        for file in files {
            let Ok(content) = std::fs::read_to_string(&file) else {
                continue;
            };

            for line in content.lines() {
                let Ok(value) = serde_json::from_str::<Value>(line) else {
                    continue;
                };
                let Some(limits) = find_key(&value, "rate_limits") else {
                    continue;
                };

                if let Some((percent, reset)) = bucket(&limits, "primary") {
                    primary = Some((percent, reset));
                }
                if let Some((percent, reset)) = bucket(&limits, "secondary") {
                    secondary = Some((percent, reset));
                }
            }
        }

        let mut windows = Vec::new();
        let mut past_maxima = Vec::new();
        for (label, bucket) in [("Current session", primary), ("All models", secondary)] {
            if let Some((percent, reset)) = bucket {
                windows.push(WindowSample {
                    label: String::from(label),
                    used_tokens: None,
                    direct_percent: Some(percent),
                    resets_at_ms: reset,
                });
                past_maxima.push(None);
            }
        }

        AdapterOutput {
            windows,
            past_maxima,
        }
    }

    fn tokens_in(&self, home: &Path, ctx: &TokenContext) -> TokenData {
        // The CODEX_HOME override applies only to the real home folder, so
        // fixture tests keep reading the temporary home they pass in.
        let root = if home_dir().as_deref() == Some(home) {
            codex_root().unwrap_or_else(|| home.join(".codex"))
        } else {
            home.join(".codex")
        };
        let mut files = Vec::new();
        collect_jsonl(
            &root.join("sessions"),
            Duration::from_secs(TOKEN_MAX_AGE_DAYS as u64 * 86_400),
            &mut files,
        );
        files.sort();

        let mut accumulator = TokenAccumulator::new();
        for file in files {
            let Ok(content) = std::fs::read_to_string(&file) else {
                continue;
            };
            let values: Vec<Value> = content
                .lines()
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .collect();
            let has_records = values
                .iter()
                .any(|value| value.get("type").and_then(Value::as_str) == Some("token_usage_record"));
            if has_records {
                add_usage_records(&values, ctx, &mut accumulator);
            } else {
                add_token_counts(&values, ctx, &mut accumulator);
            }
        }
        TokenData::Available(accumulator.finish())
    }
}

fn codex_root() -> Option<PathBuf> {
    let home = home_dir()?;
    Some(codex_root_for(&home))
}

fn codex_root_for(home: &Path) -> PathBuf {
    if let Some(value) = std::env::var_os("CODEX_HOME") {
        let path = PathBuf::from(value);
        if !path.as_os_str().is_empty() {
            return path;
        }
    }
    home.join(".codex")
}

struct Usage {
    input: u64,
    cached: u64,
    output: u64,
    total: u64,
}

fn parse_usage(value: &Value) -> Option<Usage> {
    let field = |name: &str| value.get(name).and_then(Value::as_u64).unwrap_or(0);
    let input = field("input_tokens");
    let cached = field("cached_input_tokens").saturating_add(field("cache_write_input_tokens"));
    let output = field("output_tokens");
    let total = value
        .get("total_tokens")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| input.saturating_add(output));
    if input == 0 && output == 0 && total == 0 {
        None
    } else {
        Some(Usage {
            input,
            cached,
            output,
            total,
        })
    }
}

fn line_timestamp(value: &Value) -> Option<i64> {
    value
        .get("timestamp")
        .and_then(timestamp_to_ms)
        .or_else(|| {
            value
                .get("payload")
                .and_then(|payload| payload.get("timestamp"))
                .and_then(timestamp_to_ms)
        })
}

/// Newer rollouts: one `token_usage_record` per response, deduped by
/// `response_id` so a replayed line never counts twice.
fn add_usage_records(values: &[Value], ctx: &TokenContext, accumulator: &mut TokenAccumulator) {
    let mut current_model = String::from(UNKNOWN_MODEL);
    let mut seen = HashSet::new();
    for value in values {
        match value.get("type").and_then(Value::as_str) {
            Some("turn_context") => {
                if let Some(model) = value
                    .get("payload")
                    .and_then(|payload| payload.get("model"))
                    .and_then(Value::as_str)
                {
                    current_model = model.to_string();
                }
            }
            Some("token_usage_record") => {
                let Some(payload) = value.get("payload") else {
                    continue;
                };
                if let Some(response_id) = payload.get("response_id").and_then(Value::as_str) {
                    if !seen.insert(response_id.to_string()) {
                        continue;
                    }
                }
                let usage_value = payload.get("usage").unwrap_or(payload);
                let Some(usage) = parse_usage(usage_value) else {
                    continue;
                };
                let Some(timestamp) = line_timestamp(value) else {
                    continue;
                };
                let model = payload
                    .get("model")
                    .and_then(Value::as_str)
                    .unwrap_or(current_model.as_str());
                accumulator.add(
                    ctx,
                    AGENT,
                    model,
                    timestamp,
                    usage.input,
                    usage.output,
                    usage.cached,
                    Some(usage.total),
                );
            }
            _ => {}
        }
    }
}

/// Older rollouts: cumulative `token_count` snapshots. The delta between
/// two snapshots is the usage; an unchanged snapshot adds nothing.
fn add_token_counts(values: &[Value], ctx: &TokenContext, accumulator: &mut TokenAccumulator) {
    let mut current_model = String::from(UNKNOWN_MODEL);
    let mut previous_total: Option<Usage> = None;
    let mut previous_last: Option<Value> = None;

    for value in values {
        match value.get("type").and_then(Value::as_str) {
            Some("turn_context") => {
                if let Some(model) = value
                    .get("payload")
                    .and_then(|payload| payload.get("model"))
                    .and_then(Value::as_str)
                {
                    current_model = model.to_string();
                }
            }
            Some("event_msg") => {
                let Some(payload) = value.get("payload") else {
                    continue;
                };
                if payload.get("type").and_then(Value::as_str) != Some("token_count") {
                    continue;
                }
                let Some(timestamp) = line_timestamp(value) else {
                    continue;
                };
                let info = payload.get("info").unwrap_or(payload);
                if let Some(total_value) = info.get("total_token_usage") {
                    let Some(total) = parse_usage(total_value) else {
                        continue;
                    };
                    let delta = match &previous_total {
                        Some(previous) => Usage {
                            input: total.input.saturating_sub(previous.input),
                            cached: total.cached.saturating_sub(previous.cached),
                            output: total.output.saturating_sub(previous.output),
                            total: total.total.saturating_sub(previous.total),
                        },
                        None => Usage {
                            input: total.input,
                            cached: total.cached,
                            output: total.output,
                            total: total.total,
                        },
                    };
                    previous_total = Some(total);
                    let model = info
                        .get("model")
                        .and_then(Value::as_str)
                        .unwrap_or(current_model.as_str());
                    accumulator.add(
                        ctx,
                        AGENT,
                        model,
                        timestamp,
                        delta.input,
                        delta.output,
                        delta.cached,
                        Some(delta.total),
                    );
                } else if let Some(last) = info.get("last_token_usage") {
                    if previous_last.as_ref() == Some(last) {
                        continue;
                    }
                    previous_last = Some(last.clone());
                    let Some(usage) = parse_usage(last) else {
                        continue;
                    };
                    let model = info
                        .get("model")
                        .and_then(Value::as_str)
                        .unwrap_or(current_model.as_str());
                    accumulator.add(
                        ctx,
                        AGENT,
                        model,
                        timestamp,
                        usage.input,
                        usage.output,
                        usage.cached,
                        Some(usage.total),
                    );
                }
            }
            _ => {}
        }
    }
}

/// Read one rate-limit bucket: `{ used_percent, resets_in_seconds? }`.
fn bucket(limits: &Value, name: &str) -> Option<(f64, Option<i64>)> {
    let bucket = limits.get(name)?;
    let percent = bucket.get("used_percent").and_then(Value::as_f64)?;
    let reset = bucket
        .get("resets_in_seconds")
        .and_then(Value::as_i64)
        .map(|seconds| chrono::Utc::now().timestamp_millis() + seconds * 1000);
    Some((percent, reset))
}

/// Depth-limited recursive key search — rollout payloads nest event data a
/// couple of levels deep and the exact shape varies between versions.
fn find_key<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) => {
            if let Some(found) = map.get(key) {
                return Some(found);
            }
            map.values().find_map(|child| find_key(child, key))
        }
        Value::Array(items) => items.iter().find_map(|item| find_key(item, key)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> TokenContext {
        TokenContext {
            now_ms: 1_795_780_800_000,
            cutoff_hour: 0,
            user: String::from("tester"),
        }
    }

    #[test]
    fn cumulative_snapshots_become_one_delta_per_response() {
        let lines = [
            r#"{"timestamp":"2026-11-27T12:00:00Z","type":"turn_context","payload":{"model":"gpt-5-codex"}}"#,
            r#"{"timestamp":"2026-11-27T12:00:05Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":100,"cached_input_tokens":40,"output_tokens":20,"total_tokens":120},"last_token_usage":{"input_tokens":100,"cached_input_tokens":40,"output_tokens":20,"total_tokens":120}}}}"#,
            // Same snapshot repeated: adds nothing.
            r#"{"timestamp":"2026-11-27T12:00:06Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":100,"cached_input_tokens":40,"output_tokens":20,"total_tokens":120}}}}"#,
            r#"{"timestamp":"2026-11-27T12:01:00Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":250,"cached_input_tokens":90,"output_tokens":50,"total_tokens":300}}}}"#,
        ];
        let values: Vec<Value> = lines
            .iter()
            .map(|line| serde_json::from_str::<Value>(line).expect("json"))
            .collect();
        let mut accumulator = TokenAccumulator::new();
        add_token_counts(&values, &ctx(), &mut accumulator);
        let entries = accumulator.finish();
        assert_eq!(entries.len(), 1);
        let entry = &entries[0];
        assert_eq!(entry.agent, "Codex");
        assert_eq!(entry.model, "gpt-5-codex");
        assert_eq!(entry.input, 250);
        assert_eq!(entry.output, 50);
        assert_eq!(entry.cached, 90);
        assert_eq!(entry.total, 300);
    }

    #[test]
    fn usage_records_win_over_token_count_and_dedupe() {
        let lines = [
            r#"{"timestamp":"2026-11-27T12:00:00Z","type":"turn_context","payload":{"model":"gpt-5.4"}}"#,
            r#"{"timestamp":"2026-11-27T12:00:05Z","type":"token_usage_record","payload":{"response_id":"r1","usage":{"input_tokens":80,"cached_input_tokens":10,"output_tokens":20,"total_tokens":100}}}"#,
            r#"{"timestamp":"2026-11-27T12:00:05Z","type":"token_usage_record","payload":{"response_id":"r1","usage":{"input_tokens":80,"cached_input_tokens":10,"output_tokens":20,"total_tokens":100}}}"#,
            r#"{"timestamp":"2026-11-27T12:00:06Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":80,"cached_input_tokens":10,"output_tokens":20,"total_tokens":100}}}}"#,
        ];
        let values: Vec<Value> = lines
            .iter()
            .map(|line| serde_json::from_str::<Value>(line).expect("json"))
            .collect();
        let mut accumulator = TokenAccumulator::new();
        add_usage_records(&values, &ctx(), &mut accumulator);
        let entries = accumulator.finish();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].total, 100);
        assert_eq!(entries[0].model, "gpt-5.4");
    }
}

/// Depends on real data on this machine, so it is opt-in:
/// `cargo test -- --ignored --nocapture`.
#[test]
#[ignore]
fn reads_codex_usage() {
    let output = Codex.read();

    for window in &output.windows {
        eprintln!(
            "[codex] {} percent={:?}",
            window.label, window.direct_percent
        );
    }
}
