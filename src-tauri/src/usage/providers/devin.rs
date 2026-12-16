//! Devin — reads the quota snapshot Devin Desktop caches locally, not its API.
//!
//! Devin's account usage lives server-side, but Desktop is a VS Code-derived
//! app and keeps the last plan/quota payload in its key-value store:
//! `%APPDATA%\Devin\User\globalStorage\state.vscdb`, `ItemTable` key
//! `windsurf.reactSettings.cachedPlanInfoData:<user>`, whose `quota` object
//! carries `dailyRemainingPercent`, `weeklyRemainingPercent` and the matching
//! `*ResetAtUnix` seconds.
//!
//! The file is opened read-only, the percentage is inverted into "used" so the
//! engine's arithmetic stays the same everywhere, and nothing leaves the
//! machine: no token, no login, no request.

use std::path::PathBuf;

use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

use super::{AdapterOutput, Provider, WindowSample, home_dir};

pub struct Devin;

impl Provider for Devin {
    fn id(&self) -> &'static str {
        "devin"
    }

    fn agent_name(&self) -> &'static str {
        "Devin"
    }

    fn detect(&self) -> bool {
        candidates().iter().any(|path| path.is_file())
    }

    fn read(&self) -> AdapterOutput {
        let quota = candidates()
            .into_iter()
            .find_map(|path| cached_quota(&path));

        let Some(quota) = quota else {
            return AdapterOutput::default();
        };

        let mut windows = Vec::new();
        let mut past_maxima = Vec::new();

        for (label, remaining_key, reset_key, hidden_key) in [
            (
                "Today",
                "dailyRemainingPercent",
                "dailyResetAtUnix",
                "hideDailyQuota",
            ),
            (
                "This week",
                "weeklyRemainingPercent",
                "weeklyResetAtUnix",
                "hideWeeklyQuota",
            ),
        ] {
            if quota.get(hidden_key).and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let Some(remaining) = quota.get(remaining_key).and_then(Value::as_f64) else {
                continue;
            };

            windows.push(WindowSample {
                label: String::from(label),
                used_tokens: None,
                direct_percent: Some((100.0 - remaining).clamp(0.0, 100.0)),
                resets_at_ms: quota
                    .get(reset_key)
                    .and_then(Value::as_i64)
                    .filter(|seconds| *seconds > 0)
                    .map(|seconds| seconds * 1000),
            });
            past_maxima.push(None);
        }

        AdapterOutput {
            windows,
            past_maxima,
        }
    }
}

/// Desktop's user data dir, in the order VS Code tries them: the new
/// `Devin` folder first, then the legacy `Windsurf` one it migrated from.
fn candidates() -> Vec<PathBuf> {
    let Some(home) = home_dir() else {
        return Vec::new();
    };

    let roots: Vec<PathBuf> = if cfg!(windows) {
        let appdata = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData").join("Roaming"));
        vec![appdata]
    } else if cfg!(target_os = "macos") {
        vec![home.join("Library").join("Application Support")]
    } else {
        vec![home.join(".config")]
    };

    let mut paths = Vec::new();
    for root in roots {
        for product in ["Devin", "Windsurf"] {
            paths.push(
                root.join(product)
                    .join("User")
                    .join("globalStorage")
                    .join("state.vscdb"),
            );
        }
    }
    paths
}

/// The `quota` object of the newest cached plan payload.
fn cached_quota(path: &PathBuf) -> Option<Value> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    connection
        .busy_timeout(std::time::Duration::from_secs(2))
        .ok()?;

    let mut statement = connection
        .prepare(
            "SELECT value FROM ItemTable
             WHERE key LIKE 'windsurf.reactSettings.cachedPlanInfoData%'",
        )
        .ok()?;
    let mut rows = statement.query([]).ok()?;

    while let Ok(Some(row)) = rows.next() {
        let raw: rusqlite::types::Value = row.get(0).ok()?;
        let text = match raw {
            rusqlite::types::Value::Text(text) => text,
            rusqlite::types::Value::Blob(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            _ => continue,
        };
        let Ok(payload) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        if let Some(quota) = payload.get("quota") {
            return Some(quota.clone());
        }
    }
    None
}

/// Depends on real data on this machine, so it is opt-in:
/// `cargo test -- --ignored --nocapture`.
#[test]
#[ignore]
fn reads_devin_usage() {
    let output = Devin.read();

    for window in &output.windows {
        eprintln!(
            "[devin] {} used_percent={:?} resets_at={:?}",
            window.label, window.direct_percent, window.resets_at_ms
        );
    }
}
