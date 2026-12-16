//! Day Sheet daily log: one versioned record per sheet day, saved on every
//! event so a crash or quit mid-day keeps the day. A sheet day runs from
//! `cutoffHour` local time to the next `cutoffHour`; metrics are `None`
//! until observed, never silently zero. Local only, in `day-sheet.json`
//! next to `state.json`, written with the same write-then-rename guard.
//!
//! Format history: v1 stored Claude tokens as one total; v2 split them by
//! kind; v3 added the per-day `tasksTotal` snapshot; v4 replaced the Claude
//! only token block with agent-agnostic token lines (user, agent, model,
//! input, output, cached, total) from the usage adapters. A format change
//! always migrates existing records (see `load_file`): the original file
//! is backed up first and records are never reset.

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use chrono::{DateTime, Local, NaiveDate, TimeZone, Timelike};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

pub const FORMAT_VERSION: u32 = 4;
/// Days of history kept; older records are pruned on save.
pub const RETAIN_DAYS: i64 = 90;
const DEFAULT_CUTOFF_HOUR: u32 = 4;
const DEFAULT_SHOW_TIME: &str = "22:00";

fn default_cutoff_hour() -> u32 {
    DEFAULT_CUTOFF_HOUR
}

fn default_show_time() -> String {
    String::from(DEFAULT_SHOW_TIME)
}

fn default_enabled() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DaySheetSettings {
    pub enabled: bool,
    /// Local hour the sheet day rolls over, 0 to 23.
    pub cutoff_hour: u32,
    /// Local `HH:MM` the end-of-day card is due.
    pub show_time: String,
}

impl Default for DaySheetSettings {
    fn default() -> Self {
        Self {
            enabled: default_enabled(),
            cutoff_hour: default_cutoff_hour(),
            show_time: default_show_time(),
        }
    }
}

/// One agent's token usage on one sheet day, keyed by user, agent and
/// model. The shape matches `TokenEntry` from the usage adapters, so a new
/// agent needs no change here.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TokenRecord {
    pub user: String,
    pub agent: String,
    pub model: String,
    pub input: u64,
    pub output: u64,
    pub cached: u64,
    pub total: u64,
}

/// One sheet day. `None` means not observed, which is different from zero:
/// a day the app never ran, or Claude usage before readings existed.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DayRecord {
    /// Sheet day date, `YYYY-MM-DD` in local time at `cutoffHour`.
    pub date: String,
    pub focus_ms: Option<u64>,
    pub focus_rounds: Option<u32>,
    pub water_ml: Option<u32>,
    pub tasks_done: Option<u32>,
    /// List size when the day's card was computed (v3). `None` until a
    /// card snapshots it; days from before v3 stay unknown, never guessed.
    pub tasks_total: Option<u32>,
    pub tracks_played: Option<u32>,
    /// Token lines for this sheet day, one per (user, agent, model).
    /// Empty until an adapter reports usage for the day.
    #[serde(default)]
    pub tokens: Vec<TokenRecord>,
}

impl DayRecord {
    fn bare(date: &str) -> Self {
        Self {
            date: date.to_string(),
            ..Self::default()
        }
    }

    /// The app is running this sheet day, so local counters are known:
    /// they start at zero and only grow from events.
    fn observed(date: &str) -> Self {
        Self {
            focus_ms: Some(0),
            focus_rounds: Some(0),
            water_ml: Some(0),
            tasks_done: Some(0),
            tracks_played: Some(0),
            ..Self::bare(date)
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DaySheetFile {
    pub version: u32,
    /// First sheet day the app ran with logging on; consistency counts
    /// only from here in the first week.
    pub installed_on: Option<String>,
    pub settings: DaySheetSettings,
    /// Sorted by date.
    pub days: Vec<DayRecord>,
    /// Track detector seed, so a restart mid-song neither recounts a
    /// finished play nor loses the current episode's counted flag.
    pub last_track_key: Option<String>,
    pub last_track_counted: bool,
    /// Sheet day whose card was last dismissed; written by the card in
    /// Step 3, kept here so the format does not change then.
    pub dismissed_date: Option<String>,
}

impl Default for DaySheetFile {
    fn default() -> Self {
        Self {
            version: FORMAT_VERSION,
            installed_on: None,
            settings: DaySheetSettings::default(),
            days: Vec::new(),
            last_track_key: None,
            last_track_counted: false,
            dismissed_date: None,
        }
    }
}

/// The sheet day containing `at_ms`: local date of (instant minus cutoff).
/// `offset_secs` is the UTC offset in force at that instant.
pub fn sheet_day_key(at_ms: i64, cutoff_hour: u32, offset_secs: i32) -> String {
    let cutoff_ms = i64::from(cutoff_hour.min(23)) * 3_600_000;
    let shifted = at_ms
        .saturating_add(i64::from(offset_secs) * 1_000)
        .saturating_sub(cutoff_ms);
    DateTime::from_timestamp_millis(shifted)
        .map(|time| time.date_naive().format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

/// [`sheet_day_key`] with the machine's local offset at that instant.
pub fn sheet_day_key_local(at_ms: i64, cutoff_hour: u32) -> String {
    let offset = match Local.timestamp_millis_opt(at_ms) {
        chrono::LocalResult::Single(time) => time.offset().local_minus_utc(),
        chrono::LocalResult::Ambiguous(first, _) => first.offset().local_minus_utc(),
        chrono::LocalResult::None => Local::now().offset().local_minus_utc(),
    };
    sheet_day_key(at_ms, cutoff_hour, offset)
}

fn record_mut<'a>(file: &'a mut DaySheetFile, date: &str, observed: bool) -> &'a mut DayRecord {
    let position = file
        .days
        .iter()
        .position(|record| record.date == date)
        .unwrap_or_else(|| {
            file.days.push(if observed {
                DayRecord::observed(date)
            } else {
                DayRecord::bare(date)
            });
            file.days.len() - 1
        });
    // Keep the file readable in date order regardless of event order.
    file.days.sort_by(|a, b| a.date.cmp(&b.date));
    let sorted = file
        .days
        .iter()
        .position(|record| record.date == date)
        .unwrap_or(position);
    &mut file.days[sorted]
}

/// Mark `day` as running-observed: local counters become known zeros.
pub fn ensure_current_day(file: &mut DaySheetFile, day: &str) {
    if file.installed_on.is_none() {
        file.installed_on = Some(day.to_string());
    }
    let record = record_mut(file, day, true);
    let _ = record.focus_ms.get_or_insert(0);
    let _ = record.focus_rounds.get_or_insert(0);
    let _ = record.water_ml.get_or_insert(0);
    let _ = record.tasks_done.get_or_insert(0);
    let _ = record.tracks_played.get_or_insert(0);
}

pub fn apply_focus(file: &mut DaySheetFile, day: &str, session_ms: u64) {
    let record = record_mut(file, day, false);
    *record.focus_ms.get_or_insert(0) += session_ms;
    *record.focus_rounds.get_or_insert(0) += 1;
}

/// `delta` is negative for a water undo, routed by the entry's own day.
pub fn apply_water(file: &mut DaySheetFile, day: &str, delta: i64) {
    let record = record_mut(file, day, false);
    let current = i64::from(*record.water_ml.get_or_insert(0));
    record.water_ml = Some((current + delta).max(0) as u32);
}

pub fn apply_task_completed(file: &mut DaySheetFile, day: &str) {
    let record = record_mut(file, day, false);
    *record.tasks_done.get_or_insert(0) += 1;
}

/// Reopening subtracts from the day the completion was recorded in.
pub fn apply_task_reopened(file: &mut DaySheetFile, day: &str) {
    let record = record_mut(file, day, false);
    let current = record.tasks_done.get_or_insert(0);
    *current = current.saturating_sub(1);
}

pub fn apply_track_play(file: &mut DaySheetFile, day: &str) {
    let record = record_mut(file, day, false);
    *record.tracks_played.get_or_insert(0) += 1;
}

/// Fold one poll of adapter token lines into the log. Each line is keyed
/// by (user, agent, model) inside its sheet day, so several agents in one
/// day each keep their own line. On a past day an existing line is frozen
/// once written: deleted logs cannot rewrite history, but a different
/// agent or model seen for that day still gets its own line. The current
/// day keeps the highest value per counter, so a shrinking log cannot pull
/// it down. An empty poll changes nothing, and an agent with no data never
/// writes a zero line.
pub fn apply_token_entries(
    file: &mut DaySheetFile,
    current_day: &str,
    entries: &[crate::usage::providers::TokenEntry],
) {
    for entry in entries {
        if entry.date.is_empty() || entry.date.as_str() > current_day || entry.total == 0 {
            continue;
        }
        let record = record_mut(file, &entry.date, false);
        let existing = record.tokens.iter_mut().find(|line| {
            line.user == entry.user && line.agent == entry.agent && line.model == entry.model
        });
        match existing {
            // Past day: the line is already final.
            Some(_) if entry.date.as_str() < current_day => {}
            Some(line) => {
                line.input = line.input.max(entry.input);
                line.output = line.output.max(entry.output);
                line.cached = line.cached.max(entry.cached);
                line.total = line.total.max(entry.total);
            }
            None => record.tokens.push(TokenRecord {
                user: entry.user.clone(),
                agent: entry.agent.clone(),
                model: entry.model.clone(),
                input: entry.input,
                output: entry.output,
                cached: entry.cached,
                total: entry.total,
            }),
        }
    }
}

pub fn prune(file: &mut DaySheetFile, current_day: &str) {
    let Ok(date) = NaiveDate::parse_from_str(current_day, "%Y-%m-%d") else {
        return;
    };
    let cutoff = (date - chrono::Duration::days(RETAIN_DAYS))
        .format("%Y-%m-%d")
        .to_string();
    file.days.retain(|record| record.date >= cutoff);
}

pub fn day_sheet_path(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_data_dir()
        .ok()
        .map(|dir| dir.join("day-sheet.json"))
}

pub fn load(app: &AppHandle) -> DaySheetFile {
    match day_sheet_path(app) {
        Some(path) => load_file(&path),
        None => DaySheetFile::default(),
    }
}

/// Copy the log aside before any rewrite of it (`day-sheet.json.v2.bak`
/// for a v2 original). The first backup wins: a later partial migration
/// must never overwrite the only pristine copy.
fn backup_before_rewrite(path: &std::path::Path, suffix: &str) {
    let backup = path.with_extension(format!("json.{suffix}.bak"));
    if backup.exists() {
        return;
    }
    if let Err(error) = fs::copy(path, &backup) {
        eprintln!("[day-sheet] backup failed: {error}");
    }
}

/// v1 to v2: a numeric `claudeTokens` total becomes a split record with
/// the total preserved under `input`, so `total()` still reads the same.
fn migrate_v1_to_v2(mut value: serde_json::Value) -> serde_json::Value {
    value["version"] = serde_json::json!(2);
    if let Some(days) = value
        .get_mut("days")
        .and_then(serde_json::Value::as_array_mut)
    {
        for day in days {
            let total = day.get("claudeTokens").and_then(serde_json::Value::as_u64);
            if let Some(total) = total {
                day["claudeTokens"] = serde_json::json!({
                    "input": total,
                    "output": 0,
                    "cacheCreation": 0,
                    "cacheRead": 0,
                });
            }
        }
    }
    value
}

/// v2 to v3: add `tasksTotal` as unknown. Past totals were never
/// snapshotted, and inventing one now would fabricate data.
fn migrate_v2_to_v3(mut value: serde_json::Value) -> serde_json::Value {
    value["version"] = serde_json::json!(3);
    if let Some(days) = value
        .get_mut("days")
        .and_then(serde_json::Value::as_array_mut)
    {
        for day in days {
            if day.get("tasksTotal").is_none() {
                day["tasksTotal"] = serde_json::Value::Null;
            }
        }
    }
    value
}

/// v3 to v4: the Claude-only `claudeTokens` split becomes one agent line in
/// the generic `tokens` list. The old log never recorded a model, so the
/// line says "Not recorded" instead of guessing one; cache creation and
/// cache read are both cached tokens.
fn migrate_v3_to_v4(mut value: serde_json::Value) -> serde_json::Value {
    value["version"] = serde_json::json!(4);
    let user = crate::usage::providers::local_user();
    if let Some(days) = value
        .get_mut("days")
        .and_then(serde_json::Value::as_array_mut)
    {
        for day in days {
            let Some(object) = day.as_object_mut() else {
                continue;
            };
            let old = object.remove("claudeTokens");
            object.remove("claudeFrozen");
            if object.contains_key("tokens") {
                continue;
            }
            let Some(old) = old.and_then(|value| value.as_object().cloned()) else {
                continue;
            };
            let number = |name: &str| old.get(name).and_then(serde_json::Value::as_u64).unwrap_or(0);
            let input = number("input");
            let output = number("output");
            let cached = number("cacheCreation").saturating_add(number("cacheRead"));
            let total = input.saturating_add(output).saturating_add(cached);
            object.insert(
                String::from("tokens"),
                serde_json::json!([{
                    "user": user,
                    "agent": "Claude Code",
                    "model": "Not recorded",
                    "input": input,
                    "output": output,
                    "cached": cached,
                    "total": total,
                }]),
            );
        }
    }
    value
}

fn migrate_to_current(mut value: serde_json::Value, from: u32) -> serde_json::Value {
    let mut version = from;
    while version < FORMAT_VERSION {
        value = match version {
            1 => migrate_v1_to_v2(value),
            2 => migrate_v2_to_v3(value),
            3 => migrate_v3_to_v4(value),
            _ => break,
        };
        version += 1;
    }
    value
}

/// Load the log, migrating older formats in place. Migration backs the
/// original file up first (`<name>.json.v<from>.bak` beside it), rewrites
/// the log at the current version, and preserves every record; a format
/// change must never reset history. Unreadable files are backed up as
/// `.corrupt.bak` and load as empty in memory only, so the original
/// bytes survive on disk for inspection.
pub fn load_file(path: &std::path::Path) -> DaySheetFile {
    let Ok(text) = fs::read_to_string(path) else {
        return DaySheetFile::default();
    };
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&text) else {
        backup_before_rewrite(path, "corrupt");
        return DaySheetFile::default();
    };
    let from = value
        .get("version")
        .and_then(serde_json::Value::as_u64)
        .map(|version| version as u32);
    match from {
        Some(version) if version == FORMAT_VERSION => {
            serde_json::from_value(value).unwrap_or_default()
        }
        Some(version) if version < FORMAT_VERSION => {
            backup_before_rewrite(path, &format!("v{version}"));
            value = migrate_to_current(value, version);
            let file: DaySheetFile = serde_json::from_value(value).unwrap_or_default();
            if let Err(error) = save_file(path, &file) {
                eprintln!("[day-sheet] migrated log save failed: {error}");
            }
            file
        }
        // Newer than this build, or no version at all: keep the file
        // untouched on disk and start empty in memory.
        _ => {
            backup_before_rewrite(path, "unknown-version");
            DaySheetFile::default()
        }
    }
}

pub fn save_file(path: &std::path::Path, file: &DaySheetFile) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(file).map_err(|error| error.to_string())?;
    fs::write(&tmp, text).map_err(|error| error.to_string())?;
    fs::rename(&tmp, path).map_err(|error| error.to_string())?;
    Ok(())
}

/// Managed handle, same shape as `StateRuntime`: mutate under the mutex,
/// then save the clone outside it.
pub struct DaySheetRuntime {
    pub inner: Mutex<DaySheetFile>,
    /// Detected agent names that do not expose token data, refreshed by
    /// the usage poll. The card shows "Not available" for each of them.
    unavailable: Mutex<Vec<String>>,
}

impl DaySheetRuntime {
    pub fn new(file: DaySheetFile) -> Self {
        Self {
            inner: Mutex::new(file),
            unavailable: Mutex::new(Vec::new()),
        }
    }

    pub fn cutoff_hour(&self) -> u32 {
        self.inner
            .lock()
            .expect("day sheet mutex")
            .settings
            .cutoff_hour
            .min(23)
    }

    /// The sheet day containing `at_ms` under the current settings.
    pub fn current_day_key(&self, at_ms: i64) -> String {
        sheet_day_key_local(at_ms, self.cutoff_hour())
    }

    fn save(&self, app: &AppHandle, file: &DaySheetFile) {
        let Some(path) = day_sheet_path(app) else {
            return;
        };
        if let Err(error) = save_file(&path, file) {
            eprintln!("[day-sheet] save failed: {error}");
        }
    }

    /// Apply `change` for the sheet day containing `at_ms`, prune, save.
    fn update(&self, app: &AppHandle, at_ms: i64, change: impl FnOnce(&mut DaySheetFile, &str)) {
        let day = self.current_day_key(at_ms);
        let file = {
            let mut inner = self.inner.lock().expect("day sheet mutex");
            prune(&mut inner, &day);
            change(&mut inner, &day);
            inner.clone()
        };
        self.save(app, &file);
    }

    /// Startup: the current sheet day becomes observed from now on.
    pub fn ensure_today(&self, app: &AppHandle) {
        let now_ms = crate::focus::now_ms() as i64;
        self.update(app, now_ms, |file, day| ensure_current_day(file, day));
    }

    pub fn record_focus(&self, app: &AppHandle, at_ms: i64, session_ms: u64) {
        self.update(app, at_ms, |file, day| apply_focus(file, day, session_ms));
    }

    pub fn record_water(&self, app: &AppHandle, entry_at_ms: i64, delta_ml: i64) {
        self.update(app, entry_at_ms, |file, day| {
            apply_water(file, day, delta_ml)
        });
    }

    pub fn record_task_completed(&self, app: &AppHandle, at_ms: i64) {
        self.update(app, at_ms, |file, day| apply_task_completed(file, day));
    }

    pub fn record_task_reopened(&self, app: &AppHandle, completed_day: &str, at_ms: i64) {
        let completed = completed_day.to_string();
        self.update(app, at_ms, move |file, _today| {
            apply_task_reopened(file, &completed)
        });
    }

    /// One usage poll: every adapter's token lines in the shared record
    /// shape, folded into the log. The date is already on each entry.
    pub fn ingest_tokens(
        &self,
        app: &AppHandle,
        entries: &[crate::usage::providers::TokenEntry],
        now_ms: i64,
    ) {
        if entries.is_empty() {
            return;
        }
        self.update(app, now_ms, |file, today| {
            apply_token_entries(file, today, entries);
        });
    }

    /// Remember which detected agents reported no token data. Setting the
    /// same list again is a no-op, so the 30s card signature stays stable.
    pub fn set_unavailable_agents(&self, agents: Vec<String>) {
        if let Ok(mut current) = self.unavailable.lock() {
            *current = agents;
        }
    }

    fn unavailable_agents(&self) -> Vec<String> {
        self.unavailable
            .lock()
            .map(|agents| agents.clone())
            .unwrap_or_default()
    }

    pub fn last_track(&self) -> (Option<String>, bool) {
        let file = self.inner.lock().expect("day sheet mutex");
        (file.last_track_key.clone(), file.last_track_counted)
    }

    pub fn set_last_track(&self, app: &AppHandle, key: &str, counted: bool) {
        let now_ms = crate::focus::now_ms() as i64;
        self.update(app, now_ms, |file, _today| {
            file.last_track_key = Some(key.to_string());
            file.last_track_counted = counted;
        });
    }

    pub fn record_track_play(&self, app: &AppHandle, at_ms: i64) {
        self.update(app, at_ms, |file, day| apply_track_play(file, day));
    }
}

/* ── card payload ── */

/// Per-metric averages over previous days that have data. `None` means
/// fewer than 3 such days: the comparison stays hidden.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DaySheetAverages {
    pub focus_ms: Option<f64>,
    pub focus_rounds: Option<f64>,
    pub water_ml: Option<f64>,
    pub tasks_done: Option<f64>,
    /// Combined daily token total across all agents.
    pub token_total: Option<f64>,
    pub tracks_played: Option<f64>,
}

/// One agent and model line on the card, labeled with both names.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DaySheetTokenLine {
    pub user: String,
    pub agent: String,
    pub model: String,
    pub input: u64,
    pub output: u64,
    pub cached: u64,
    pub total: u64,
}

/// Everything the end-of-day card renders for one sheet day. Token usage
/// lists each agent (and model) separately, with a combined daily total;
/// agents that expose no token data ride along as `tokens_unavailable`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DaySheetCard {
    pub date: String,
    /// True while this sheet day is still running: label it "so far".
    pub is_current_day: bool,
    pub focus_ms: Option<u64>,
    pub focus_rounds: Option<u32>,
    pub water_ml: Option<u32>,
    pub tasks_done: Option<u32>,
    pub tasks_total: Option<u32>,
    /// One line per (user, agent, model) that reported tokens, largest first.
    pub tokens: Vec<DaySheetTokenLine>,
    /// Combined daily total across every agent; None when none reported.
    pub token_total: Option<u64>,
    /// Detected agents that do not expose token data, by display name.
    pub tokens_unavailable: Vec<String>,
    pub tracks_played: Option<u32>,
    pub averages: DaySheetAverages,
    pub consistency_active: u32,
    /// Days counted: 7 normally, fewer in the first week since install.
    pub consistency_total: u32,
    /// One entry per counted day, oldest first: active or not. Drawn as
    /// dots next to the consistency sentence.
    pub consistency_days: Vec<bool>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DaySheetState {
    pub settings: DaySheetSettings,
    pub card: Option<DaySheetCard>,
}

fn parse_show_minutes(show_time: &str) -> Option<u32> {
    let (hour, minute) = show_time.split_once(':')?;
    let hour: u32 = hour.parse().ok()?;
    let minute: u32 = minute.parse().ok()?;
    if hour > 23 || minute > 59 {
        return None;
    }
    Some(hour * 60 + minute)
}

fn shift_day(date: &str, days: i64) -> Option<String> {
    let parsed = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    Some(
        (parsed + chrono::Duration::days(days))
            .format("%Y-%m-%d")
            .to_string(),
    )
}

/// Minutes since local midnight at `at_ms`, for the show-time check.
fn local_minutes(at_ms: i64) -> u32 {
    let fallback = Local::now();
    let time = match Local.timestamp_millis_opt(at_ms) {
        chrono::LocalResult::Single(time) => time,
        chrono::LocalResult::Ambiguous(first, _) => first,
        chrono::LocalResult::None => fallback,
    };
    time.hour() * 60 + time.minute()
}

/// Mean of the metric over the most recent 7 days before `target` that
/// have it; `None` when fewer than 3 such days exist.
fn average_prev(
    file: &DaySheetFile,
    target: &str,
    pick: impl Fn(&DayRecord) -> Option<f64>,
) -> Option<f64> {
    let mut days: Vec<&DayRecord> = file
        .days
        .iter()
        .filter(|r| r.date.as_str() < target)
        .collect();
    days.sort_by(|a, b| b.date.cmp(&a.date));
    let values: Vec<f64> = days
        .iter()
        .filter_map(|record| pick(record))
        .take(7)
        .collect();
    if values.len() < 3 {
        return None;
    }
    Some(values.iter().sum::<f64>() / values.len() as f64)
}

/// Active days in the window ending on `target`. The window starts at
/// install in the first week, so day two reads "of 3 days", not "of 7".
fn consistency(file: &DaySheetFile, target: &str) -> (u32, u32, Vec<bool>) {
    let Ok(end) = NaiveDate::parse_from_str(target, "%Y-%m-%d") else {
        return (0, 0, Vec::new());
    };
    let week_start = end - chrono::Duration::days(6);
    let installed = file
        .installed_on
        .as_deref()
        .and_then(|date| NaiveDate::parse_from_str(date, "%Y-%m-%d").ok());
    let start = match installed {
        Some(installed) if installed > week_start && installed <= end => installed,
        _ => week_start,
    };
    let total = (end - start).num_days() + 1;
    let mut days = Vec::with_capacity(total as usize);
    for offset in 0..total {
        let date = (start + chrono::Duration::days(offset))
            .format("%Y-%m-%d")
            .to_string();
        days.push(
            file.days
                .iter()
                .find(|r| r.date == date)
                .is_some_and(|record| {
                    record.focus_rounds.unwrap_or(0) > 0 || record.tasks_done.unwrap_or(0) > 0
                }),
        );
    }
    let active = days.iter().filter(|day| **day).count();
    (active as u32, total as u32, days)
}

/// Which sheet day's card is due, if any. After the show time the
/// current day is due (shown "so far"); before it, the last completed
/// day is due. A dismissed or record-less day is never due again.
pub fn pending_target_day(
    file: &DaySheetFile,
    current_day: &str,
    now_minutes: u32,
) -> Option<String> {
    if !file.settings.enabled {
        return None;
    }
    let dismissed = file.dismissed_date.as_deref().unwrap_or("");
    let eligible =
        |date: &str| date > dismissed && file.days.iter().any(|record| record.date == date);
    let show = parse_show_minutes(&file.settings.show_time).unwrap_or(22 * 60);
    if now_minutes >= show && eligible(current_day) {
        return Some(current_day.to_string());
    }
    let previous = shift_day(current_day, -1)?;
    eligible(&previous).then(|| previous)
}

pub fn build_card(
    file: &DaySheetFile,
    target: &str,
    current_day: &str,
    tasks_total_now: Option<u32>,
    tokens_unavailable: &[String],
) -> DaySheetCard {
    let bare = DayRecord::bare(target);
    let record = file.days.iter().find(|r| r.date == target).unwrap_or(&bare);
    let (consistency_active, consistency_total, consistency_days) = consistency(file, target);
    let mut tokens: Vec<DaySheetTokenLine> = record
        .tokens
        .iter()
        .map(|line| DaySheetTokenLine {
            user: line.user.clone(),
            agent: line.agent.clone(),
            model: line.model.clone(),
            input: line.input,
            output: line.output,
            cached: line.cached,
            total: line.total,
        })
        .collect();
    tokens.sort_by(|a, b| {
        b.total
            .cmp(&a.total)
            .then_with(|| a.agent.cmp(&b.agent))
            .then_with(|| a.model.cmp(&b.model))
    });
    let token_total = if tokens.is_empty() {
        None
    } else {
        Some(tokens.iter().map(|line| line.total).sum())
    };
    DaySheetCard {
        date: target.to_string(),
        is_current_day: target == current_day,
        focus_ms: record.focus_ms,
        focus_rounds: record.focus_rounds,
        water_ml: record.water_ml,
        tasks_done: record.tasks_done,
        tasks_total: record.tasks_total.or(tasks_total_now),
        tokens,
        token_total,
        tokens_unavailable: tokens_unavailable.to_vec(),
        tracks_played: record.tracks_played,
        averages: DaySheetAverages {
            focus_ms: average_prev(file, target, |r| r.focus_ms.map(|v| v as f64)),
            focus_rounds: average_prev(file, target, |r| r.focus_rounds.map(|v| v as f64)),
            water_ml: average_prev(file, target, |r| r.water_ml.map(|v| v as f64)),
            tasks_done: average_prev(file, target, |r| r.tasks_done.map(|v| v as f64)),
            token_total: average_prev(file, target, |r| {
                (!r.tokens.is_empty()).then(|| {
                    r.tokens.iter().map(|line| line.total).sum::<u64>() as f64
                })
            }),
            tracks_played: average_prev(file, target, |r| r.tracks_played.map(|v| v as f64)),
        },
        consistency_active,
        consistency_total,
        consistency_days,
    }
}

impl DaySheetRuntime {
    /// Current settings plus the due card, if any. Ensures today exists
    /// as observed, and snapshots `tasksTotal` into a completed day's
    /// record on first computation (the current day always reads live).
    pub fn pending_state(
        &self,
        app: &AppHandle,
        now_ms: i64,
        tasks_total_now: Option<u32>,
    ) -> DaySheetState {
        let (state, to_save) = {
            let mut inner = self.inner.lock().expect("day sheet mutex");
            let current_day = sheet_day_key_local(now_ms, inner.settings.cutoff_hour.min(23));
            let existed = inner.days.iter().any(|r| r.date == current_day);
            let installed_before = inner.installed_on.is_some();
            ensure_current_day(&mut inner, &current_day);
            let target = pending_target_day(&inner, &current_day, local_minutes(now_ms));
            let mut dirty = !existed || !installed_before;
            if let (Some(day), Some(total)) = (&target, tasks_total_now) {
                if day.as_str() != current_day.as_str() {
                    if let Some(record) = inner.days.iter_mut().find(|r| &r.date == day) {
                        if record.tasks_total.is_none() {
                            record.tasks_total = Some(total);
                            dirty = true;
                        }
                    }
                }
            }
            let unavailable = self.unavailable_agents();
            let card = target
                .as_ref()
                .map(|day| build_card(&inner, day, &current_day, tasks_total_now, &unavailable));
            let state = DaySheetState {
                settings: inner.settings.clone(),
                card,
            };
            (state, dirty.then(|| inner.clone()))
        };
        if let Some(file) = to_save {
            self.save(app, &file);
        }
        state
    }

    /// Dismiss the due card for its day; it never shows again.
    pub fn dismiss_pending(
        &self,
        app: &AppHandle,
        now_ms: i64,
        tasks_total_now: Option<u32>,
    ) -> DaySheetState {
        {
            let mut inner = self.inner.lock().expect("day sheet mutex");
            let current_day = sheet_day_key_local(now_ms, inner.settings.cutoff_hour.min(23));
            ensure_current_day(&mut inner, &current_day);
            if let Some(target) = pending_target_day(&inner, &current_day, local_minutes(now_ms)) {
                inner.dismissed_date = Some(target);
            }
            let file = inner.clone();
            drop(inner);
            self.save(app, &file);
        }
        self.pending_state(app, now_ms, tasks_total_now)
    }

    /// Validate and persist settings; an invalid show time keeps the old one.
    pub fn update_settings(&self, app: &AppHandle, settings: DaySheetSettings) -> DaySheetSettings {
        let (saved, file) = {
            let mut inner = self.inner.lock().expect("day sheet mutex");
            let validated = DaySheetSettings {
                enabled: settings.enabled,
                cutoff_hour: settings.cutoff_hour.min(23),
                show_time: if parse_show_minutes(&settings.show_time).is_some() {
                    settings.show_time.clone()
                } else {
                    inner.settings.show_time.clone()
                },
            };
            inner.settings = validated.clone();
            (validated, inner.clone())
        };
        self.save(app, &file);
        saved
    }
}

/// Due-check ticker, same named-thread pattern as the usage poll: every
/// 30 s it recomputes the pending state and emits `daysheet:update`
/// when anything about it changed (due, dismissed, settings, numbers).
pub fn spawn(app: AppHandle) {
    std::thread::Builder::new()
        .name(String::from("miro-day-sheet"))
        .spawn(move || {
            let mut last_signature = String::new();
            loop {
                if let (Some(runtime), Some(state_runtime)) = (
                    app.try_state::<DaySheetRuntime>(),
                    app.try_state::<crate::state::StateRuntime>(),
                ) {
                    let tasks_total = state_runtime.snapshot(&app).0.todo.len() as u32;
                    let state = runtime.pending_state(
                        &app,
                        crate::focus::now_ms() as i64,
                        Some(tasks_total),
                    );
                    let signature = format!("{state:?}");
                    if signature != last_signature {
                        let _ = app.emit("daysheet:update", state);
                        last_signature = signature;
                    }
                }
                std::thread::sleep(std::time::Duration::from_secs(30));
            }
        })
        .expect("failed to start the day sheet thread");
}

/* ── track play detector ── */

/// One media poll, detached from SMTC so the counting rules stay testable.
pub struct TrackObservation<'a> {
    pub key: &'a str,
    pub playing: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrackOutcome {
    /// A new episode started; persist the key with `counted = false`.
    pub key_changed: bool,
    /// The current episode just reached its play threshold.
    pub counted_now: bool,
}

/// Counts a play only after 30 s of actual playback (half the track when
/// it is shorter than 60 s), so skips never count. Playback credit per
/// poll is the position advance capped by the poll's wall time: a seek
/// forward is not heard time, and a long gap (sleep) credits nothing.
#[derive(Clone, Debug, Default)]
pub struct TrackPlayTracker {
    key: Option<String>,
    played_ms: u64,
    counted: bool,
    last_position_ms: Option<u64>,
    last_now_ms: Option<i64>,
}

pub const PLAY_THRESHOLD_MS: u64 = 30_000;

impl TrackPlayTracker {
    /// Seed from the persisted seed on restart: same key plus its counted
    /// flag. Accumulated playback itself is not persisted, so an
    /// uncounted track needs a fresh threshold after restart.
    pub fn seed(&mut self, key: Option<String>, counted: bool) {
        self.key = key;
        self.counted = counted;
        self.played_ms = 0;
        self.last_position_ms = None;
        self.last_now_ms = None;
    }

    fn start_episode(&mut self, key: &str, position_ms: u64, now_ms: i64) -> TrackOutcome {
        self.key = Some(key.to_string());
        self.played_ms = 0;
        self.counted = false;
        self.last_position_ms = Some(position_ms);
        self.last_now_ms = Some(now_ms);
        TrackOutcome {
            key_changed: true,
            counted_now: false,
        }
    }

    pub fn observe(
        &mut self,
        observation: Option<TrackObservation<'_>>,
        now_ms: i64,
    ) -> TrackOutcome {
        let Some(obs) = observation.filter(|obs| !obs.key.is_empty()) else {
            self.key = None;
            self.played_ms = 0;
            self.counted = false;
            self.last_position_ms = None;
            self.last_now_ms = None;
            return TrackOutcome::default();
        };

        // Natural end followed by a replay of the same track: new episode.
        let wrapped = self.key.as_deref() == Some(obs.key)
            && obs.duration_ms > 0
            && self.last_position_ms.is_some_and(|last| {
                last >= obs.duration_ms.saturating_sub(2_000)
                    && obs.position_ms <= 2_000
                    && last > obs.position_ms
            });

        if self.key.as_deref() != Some(obs.key) || wrapped {
            return self.start_episode(obs.key, obs.position_ms, now_ms);
        }

        if obs.playing {
            if let (Some(last_position), Some(last_now)) = (self.last_position_ms, self.last_now_ms)
            {
                let wall_ms = (now_ms - last_now).max(0) as u64;
                let advanced = obs.position_ms.saturating_sub(last_position);
                // A gap longer than a poll cadence (sleep, stall) is not
                // playback. Otherwise credit at most the wall time plus
                // one poll of slack, so seeks cannot farm the threshold.
                let credit = if wall_ms > 5_000 {
                    0
                } else {
                    advanced.min(wall_ms + 1_000)
                };
                self.played_ms += credit;
            }
        }
        self.last_position_ms = Some(obs.position_ms);
        self.last_now_ms = Some(now_ms);

        let threshold = if obs.duration_ms > 0 && obs.duration_ms < 60_000 {
            obs.duration_ms / 2
        } else {
            PLAY_THRESHOLD_MS
        };
        let counted_now = !self.counted && self.played_ms >= threshold;
        if counted_now {
            self.counted = true;
        }
        TrackOutcome {
            key_changed: false,
            counted_now,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 2026-01-15T00:00:00Z in epoch ms (checked against a calendar).
    const MIDNIGHT_UTC: i64 = 1_768_435_200_000;

    fn day<'a>(file: &'a DaySheetFile, date: &str) -> &'a DayRecord {
        file.days
            .iter()
            .find(|record| record.date == date)
            .expect("day")
    }

    fn entry(
        date: &str,
        agent: &str,
        model: &str,
        input: u64,
        output: u64,
        cached: u64,
    ) -> crate::usage::providers::TokenEntry {
        crate::usage::providers::TokenEntry {
            user: String::from("tester"),
            agent: String::from(agent),
            model: String::from(model),
            date: String::from(date),
            input,
            output,
            cached,
            total: input.saturating_add(output).saturating_add(cached),
        }
    }

    #[test]
    fn cutoff_splits_the_night_at_4am_by_default() {
        // 03:59 at offset 0 belongs to the previous sheet day.
        let before = MIDNIGHT_UTC + (3 * 60 + 59) * 60_000;
        let at = MIDNIGHT_UTC + 4 * 3_600_000;
        assert_eq!(sheet_day_key(before, 4, 0), "2026-01-14");
        assert_eq!(sheet_day_key(at, 4, 0), "2026-01-15");
        // Cutoff 0 is the plain calendar day.
        assert_eq!(sheet_day_key(before, 0, 0), "2026-01-15");
        // A custom cutoff of 22:00 moves yesterday evening back a day.
        let evening = MIDNIGHT_UTC + 21 * 3_600_000;
        assert_eq!(sheet_day_key(evening, 22, 0), "2026-01-14");
    }

    #[test]
    fn timezone_offset_changes_the_key_for_the_same_instant() {
        let instant = MIDNIGHT_UTC + 2 * 3_600_000; // 02:00 UTC
        // UTC+9 sees 11:00 on the 15th; UTC-5 sees 21:00 on the 14th,
        // still the 14th after the 4 a.m. cutoff shift.
        assert_eq!(sheet_day_key(instant, 4, 9 * 3_600), "2026-01-15");
        assert_eq!(sheet_day_key(instant, 4, -5 * 3_600), "2026-01-14");
        // The same date string from two zones is the same record key:
        // events merge by date, they never duplicate.
        let mut file = DaySheetFile::default();
        apply_water(&mut file, "2026-01-15", 250);
        apply_water(&mut file, "2026-01-15", 250);
        assert_eq!(file.days.len(), 1);
        assert_eq!(day(&file, "2026-01-15").water_ml, Some(500));
    }

    #[test]
    fn observed_days_start_at_zero_but_bare_days_stay_unknown() {
        let mut file = DaySheetFile::default();
        ensure_current_day(&mut file, "2026-01-15");
        let today = day(&file, "2026-01-15");
        assert_eq!(today.focus_rounds, Some(0));
        assert_eq!(today.water_ml, Some(0));
        // Tokens stay unknown until an adapter reports a line.
        assert!(today.tokens.is_empty());
        assert_eq!(file.installed_on.as_deref(), Some("2026-01-15"));

        apply_token_entries(
            &mut file,
            "2026-01-15",
            &[entry(
                "2026-01-10",
                "Claude Code",
                "claude-sonnet-4-5",
                10_000,
                2_000,
                30_000,
            )],
        );
        let past = day(&file, "2026-01-10");
        assert_eq!(past.tokens.len(), 1);
        assert_eq!(past.tokens[0].agent, "Claude Code");
        assert_eq!(past.tokens[0].model, "claude-sonnet-4-5");
        assert_eq!(past.tokens[0].total, 42_000);
        // A day reconstructed from adapter logs alone knows nothing else.
        assert_eq!(past.focus_rounds, None);
        assert_eq!(past.water_ml, None);
    }

    #[test]
    fn events_accumulate_and_undo_never_goes_negative() {
        let mut file = DaySheetFile::default();
        apply_focus(&mut file, "2026-01-15", 25 * 60_000);
        apply_focus(&mut file, "2026-01-15", 50 * 60_000);
        apply_water(&mut file, "2026-01-15", 500);
        apply_water(&mut file, "2026-01-15", -200);
        apply_water(&mut file, "2026-01-15", -999);
        apply_task_completed(&mut file, "2026-01-15");
        apply_task_completed(&mut file, "2026-01-15");
        apply_task_reopened(&mut file, "2026-01-15");
        apply_track_play(&mut file, "2026-01-15");
        let record = day(&file, "2026-01-15");
        assert_eq!(record.focus_ms, Some(75 * 60_000));
        assert_eq!(record.focus_rounds, Some(2));
        assert_eq!(record.water_ml, Some(0));
        assert_eq!(record.tasks_done, Some(1));
        assert_eq!(record.tracks_played, Some(1));

        // Reopening yesterday's completion subtracts from yesterday.
        apply_task_completed(&mut file, "2026-01-14");
        apply_task_reopened(&mut file, "2026-01-14");
        assert_eq!(day(&file, "2026-01-14").tasks_done, Some(0));
    }

    #[test]
    fn token_entries_freeze_past_days_and_ignore_empty_polls() {
        let mut file = DaySheetFile::default();
        let first = [
            entry("2026-01-14", "Claude Code", "claude-sonnet-4-5", 4_000, 1_000, 5_000),
            entry("2026-01-15", "Claude Code", "claude-sonnet-4-5", 200, 100, 200),
        ];
        apply_token_entries(&mut file, "2026-01-15", &first);
        assert_eq!(day(&file, "2026-01-14").tokens[0].total, 10_000);
        assert_eq!(day(&file, "2026-01-15").tokens[0].total, 500);

        // A later poll cannot rewrite the frozen past day; the current day
        // keeps the highest value per counter when a log shrinks.
        let changed = [
            entry("2026-01-14", "Claude Code", "claude-sonnet-4-5", 99_000, 0, 0),
            entry("2026-01-15", "Claude Code", "claude-sonnet-4-5", 100, 500, 200),
            entry("2026-01-15", "Codex", "gpt-5-codex", 300, 100, 50),
        ];
        apply_token_entries(&mut file, "2026-01-15", &changed);
        assert_eq!(day(&file, "2026-01-14").tokens[0].total, 10_000);
        let today = day(&file, "2026-01-15");
        assert_eq!(today.tokens.len(), 2);
        let claude = today
            .tokens
            .iter()
            .find(|line| line.agent == "Claude Code")
            .expect("claude line");
        assert_eq!(claude.input, 200);
        assert_eq!(claude.output, 500);
        assert_eq!(claude.cached, 200);
        let codex = today
            .tokens
            .iter()
            .find(|line| line.agent == "Codex")
            .expect("codex line");
        assert_eq!(codex.model, "gpt-5-codex");
        assert_eq!(codex.total, 450);

        // No entries at all (logs deleted, provider gone) changes nothing.
        let mut fresh = DaySheetFile::default();
        apply_token_entries(&mut fresh, "2026-01-15", &[]);
        assert!(fresh.days.is_empty());
    }

    #[test]
    fn tokens_stay_unknown_until_an_adapter_reports_a_line() {
        let mut file = DaySheetFile::default();
        ensure_current_day(&mut file, "2026-01-15");

        // A poll whose entries all fall on past days leaves today unknown.
        apply_token_entries(
            &mut file,
            "2026-01-15",
            &[entry("2026-01-14", "Codex", "gpt-5-codex", 1_000, 500, 0)],
        );
        assert!(day(&file, "2026-01-15").tokens.is_empty());

        // An empty poll leaves today unknown too.
        apply_token_entries(&mut file, "2026-01-15", &[]);
        assert!(day(&file, "2026-01-15").tokens.is_empty());

        // A zero-token line is skipped, never stored as a zero.
        apply_token_entries(
            &mut file,
            "2026-01-15",
            &[entry("2026-01-15", "Gemini CLI", "gemini-2.5-pro", 0, 0, 0)],
        );
        assert!(day(&file, "2026-01-15").tokens.is_empty());
    }

    #[test]
    fn prune_drops_only_days_older_than_the_retention_window() {
        let mut file = DaySheetFile::default();
        for date in ["2025-10-01", "2026-01-15"] {
            apply_track_play(&mut file, date);
        }
        prune(&mut file, "2026-01-15");
        assert_eq!(file.days.len(), 1);
        assert_eq!(file.days[0].date, "2026-01-15");
    }

    #[test]
    fn save_and_load_round_trip_a_versioned_file() {
        let dir = std::env::temp_dir().join(format!("miro-day-sheet-test-{}", std::process::id()));
        let path = dir.join("day-sheet.json");
        let mut file = DaySheetFile::default();
        ensure_current_day(&mut file, "2026-01-15");
        apply_focus(&mut file, "2026-01-15", 25 * 60_000);
        save_file(&path, &file).expect("save");

        let loaded = load_file(&path);
        assert_eq!(loaded.version, FORMAT_VERSION);
        assert_eq!(day(&loaded, "2026-01-15").focus_rounds, Some(1));
        let text = fs::read_to_string(&path).expect("written file");
        eprintln!("[day-sheet demo]\n{text}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn v2_log_migrates_to_current_preserving_real_data() {
        let dir = std::env::temp_dir().join(format!(
            "miro-day-sheet-migrate-test-{}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("day-sheet.json");
        let v2 = r#"{
  "version": 2,
  "installedOn": "2026-01-10",
  "settings": { "enabled": true, "cutoffHour": 4, "showTime": "22:00" },
  "days": [
    {
      "date": "2026-01-11",
      "focusMs": 3000000,
      "focusRounds": 2,
      "waterMl": 1250,
      "tasksDone": 3,
      "claudeTokens": { "input": 12000, "output": 4000, "cacheCreation": 1000, "cacheRead": 30000 },
      "tracksPlayed": 9,
      "claudeFrozen": true
    },
    {
      "date": "2026-01-12",
      "focusMs": 1500000,
      "focusRounds": 1,
      "waterMl": 250,
      "tasksDone": 1,
      "claudeTokens": { "input": 500, "output": 250, "cacheCreation": 0, "cacheRead": 750 },
      "tracksPlayed": 2,
      "claudeFrozen": false
    }
  ],
  "lastTrackKey": "brave|Slow Arc|Hospitality",
  "lastTrackCounted": true,
  "dismissedDate": "2026-01-11"
}"#;
        fs::write(&path, v2).expect("write v2 fixture");

        let loaded = load_file(&path);

        // Every record and setting survived; only the new field is unknown.
        assert_eq!(loaded.version, FORMAT_VERSION);
        assert_eq!(loaded.installed_on.as_deref(), Some("2026-01-10"));
        assert_eq!(loaded.settings.cutoff_hour, 4);
        assert_eq!(loaded.days.len(), 2);
        let first = day(&loaded, "2026-01-11");
        assert_eq!(first.focus_ms, Some(3_000_000));
        assert_eq!(first.focus_rounds, Some(2));
        assert_eq!(first.water_ml, Some(1_250));
        assert_eq!(first.tasks_done, Some(3));
        assert_eq!(first.tasks_total, None);
        assert_eq!(first.tokens.len(), 1);
        assert_eq!(first.tokens[0].agent, "Claude Code");
        assert_eq!(first.tokens[0].model, "Not recorded");
        assert_eq!(first.tokens[0].input, 12_000);
        assert_eq!(first.tokens[0].output, 4_000);
        assert_eq!(first.tokens[0].cached, 31_000);
        assert_eq!(first.tokens[0].total, 47_000);
        assert_eq!(first.tracks_played, Some(9));
        let second = day(&loaded, "2026-01-12");
        assert_eq!(second.tokens[0].cached, 750);
        assert_eq!(second.tokens[0].total, 1_500);
        assert_eq!(
            loaded.last_track_key.as_deref(),
            Some("brave|Slow Arc|Hospitality")
        );
        assert!(loaded.last_track_counted);
        assert_eq!(loaded.dismissed_date.as_deref(), Some("2026-01-11"));

        // The original bytes were backed up before the rewrite, and the
        // file on disk is now the current version with the same records.
        let backup = path.with_extension("json.v2.bak");
        assert_eq!(fs::read_to_string(&backup).expect("backup"), v2);
        let on_disk: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).expect("migrated")).expect("json");
        assert_eq!(on_disk["version"], FORMAT_VERSION);
        assert_eq!(on_disk["days"].as_array().expect("days").len(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn v1_log_migrates_through_v2_without_losing_totals() {
        let dir = std::env::temp_dir().join(format!(
            "miro-day-sheet-migrate-v1-test-{}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("day-sheet.json");
        fs::write(
            &path,
            r#"{"version":1,"installedOn":"2026-01-10","settings":{"enabled":true,"cutoffHour":4,"showTime":"22:00"},"days":[{"date":"2026-01-11","focusMs":1500000,"focusRounds":1,"waterMl":null,"tasksDone":2,"claudeTokens":42000,"tracksPlayed":3,"claudeFrozen":true}],"lastTrackKey":null,"lastTrackCounted":false,"dismissedDate":null}"#,
        )
        .expect("write v1 fixture");

        let loaded = load_file(&path);
        let record = day(&loaded, "2026-01-11");
        assert_eq!(record.focus_rounds, Some(1));
        assert_eq!(record.tasks_done, Some(2));
        assert_eq!(record.tasks_total, None);
        // The v1 total survives as one migrated agent line.
        assert_eq!(record.tokens.len(), 1);
        assert_eq!(record.tokens[0].agent, "Claude Code");
        assert_eq!(record.tokens[0].total, 42_000);
        assert!(path.with_extension("json.v1.bak").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    fn seeded_file() -> DaySheetFile {
        let mut file = DaySheetFile::default();
        file.installed_on = Some(String::from("2026-01-05"));
        // Three earlier days with focus minutes, two with water.
        for (date, minutes, water) in [
            ("2026-01-09", 60, Some(1_000)),
            ("2026-01-10", 120, Some(2_000)),
            ("2026-01-11", 180, None),
        ] {
            apply_focus(&mut file, date, minutes * 60_000);
            if let Some(ml) = water {
                apply_water(&mut file, date, i64::from(ml));
            }
        }
        apply_token_entries(
            &mut file,
            "2026-01-12",
            &[entry(
                "2026-01-11",
                "Claude Code",
                "claude-sonnet-4-5",
                1_000,
                1_000,
                2_000,
            )],
        );
        file
    }

    #[test]
    fn card_averages_hide_below_three_days_and_use_token_totals() {
        let mut file = seeded_file();
        ensure_current_day(&mut file, "2026-01-12");
        let card = build_card(&file, "2026-01-12", "2026-01-12", Some(6), &[]);
        assert!(card.is_current_day);
        assert_eq!(card.tasks_total, Some(6));
        assert_eq!(card.averages.focus_ms, Some(120.0 * 60_000.0));
        // Only two days have water: comparison hidden.
        assert_eq!(card.averages.water_ml, None);
        // One token day is not enough either.
        assert_eq!(card.averages.token_total, None);

        let past = build_card(&file, "2026-01-11", "2026-01-12", Some(6), &[]);
        assert!(!past.is_current_day);
        assert_eq!(past.token_total, Some(4_000));
        assert_eq!(past.tokens.len(), 1);
        assert_eq!(past.tokens[0].agent, "Claude Code");
        assert_eq!(past.tokens[0].model, "claude-sonnet-4-5");
    }

    #[test]
    fn card_lists_each_agent_with_a_combined_total_and_unavailable_agents() {
        let mut file = DaySheetFile::default();
        apply_token_entries(
            &mut file,
            "2026-01-12",
            &[
                entry("2026-01-12", "Claude Code", "claude-sonnet-4-5", 700, 300, 0),
                entry("2026-01-12", "Codex", "gpt-5-codex", 400, 100, 50),
                entry("2026-01-12", "Gemini CLI", "gemini-2.5-pro", 200, 100, 0),
            ],
        );
        let card = build_card(
            &file,
            "2026-01-12",
            "2026-01-12",
            None,
            &[String::from("Cursor"), String::from("GitHub Copilot")],
        );
        assert_eq!(card.tokens.len(), 3);
        // Largest line first.
        assert_eq!(card.tokens[0].agent, "Claude Code");
        assert_eq!(card.tokens[0].total, 1_000);
        assert_eq!(card.tokens[1].agent, "Codex");
        assert_eq!(card.tokens[1].model, "gpt-5-codex");
        assert_eq!(card.tokens[2].agent, "Gemini CLI");
        assert_eq!(card.token_total, Some(1_850));
        assert_eq!(card.tokens_unavailable, ["Cursor", "GitHub Copilot"]);
    }

    #[test]
    fn consistency_counts_from_install_in_the_first_week() {
        let mut file = DaySheetFile::default();
        file.installed_on = Some(String::from("2026-01-10"));
        apply_task_completed(&mut file, "2026-01-10");
        ensure_current_day(&mut file, "2026-01-11");
        apply_focus(&mut file, "2026-01-12", 25 * 60_000);
        let card = build_card(&file, "2026-01-12", "2026-01-12", None, &[]);
        assert_eq!((card.consistency_active, card.consistency_total), (2, 3));
        assert_eq!(card.consistency_days, [true, false, true]);

        // Past the first week the window is the full 7 days.
        let later = build_card(&file, "2026-01-20", "2026-01-20", None, &[]);
        assert_eq!((later.consistency_active, later.consistency_total), (0, 7));
        assert_eq!(later.consistency_days, [false; 7]);
    }

    #[test]
    fn pending_target_follows_show_time_and_dismissal() {
        let mut file = seeded_file();
        ensure_current_day(&mut file, "2026-01-12");
        // Before show time: last completed day. At show time: today.
        assert_eq!(
            pending_target_day(&file, "2026-01-12", 21 * 60).as_deref(),
            Some("2026-01-11")
        );
        assert_eq!(
            pending_target_day(&file, "2026-01-12", 22 * 60).as_deref(),
            Some("2026-01-12")
        );
        // Dismissing today suppresses both candidates.
        file.dismissed_date = Some(String::from("2026-01-12"));
        assert_eq!(pending_target_day(&file, "2026-01-12", 22 * 60), None);
        // Disabled means never due.
        file.dismissed_date = None;
        file.settings.enabled = false;
        assert_eq!(pending_target_day(&file, "2026-01-12", 23 * 60), None);
        // No record for yesterday means nothing to show for it.
        file.settings.enabled = true;
        let mut sparse = DaySheetFile::default();
        ensure_current_day(&mut sparse, "2026-01-12");
        assert_eq!(pending_target_day(&sparse, "2026-01-12", 10 * 60), None);
    }

    fn obs<'a>(
        key: &'a str,
        playing: bool,
        position_ms: u64,
        duration_ms: u64,
    ) -> TrackObservation<'a> {
        TrackObservation {
            key,
            playing,
            position_ms,
            duration_ms,
        }
    }

    #[test]
    fn a_play_needs_30_seconds_of_playback() {
        let mut tracker = TrackPlayTracker::default();
        // Skips: ten seconds on each of three tracks, none count.
        for key in ["a", "b", "c"] {
            tracker.observe(Some(obs(key, true, 0, 200_000)), 0);
            let outcome = tracker.observe(Some(obs(key, true, 10_000, 200_000)), 10_000);
            // Wall clock 10 s exceeds one poll cadence credit cap via the
            // gap rule, so feed the remaining polls at 1 s cadence below.
            assert!(!outcome.counted_now);
        }

        let mut tracker = TrackPlayTracker::default();
        tracker.observe(Some(obs("song", true, 0, 200_000)), 0);
        let mut counted_at = None;
        for second in 1..=35u64 {
            let now = second as i64 * 1_000;
            let outcome = tracker.observe(Some(obs("song", true, second * 1_000, 200_000)), now);
            if outcome.counted_now {
                counted_at = Some(second);
            }
        }
        assert_eq!(counted_at, Some(30));
        // Same episode never counts twice.
        let again = tracker.observe(Some(obs("song", true, 40_000, 200_000)), 36_000);
        assert!(!again.counted_now);
    }

    #[test]
    fn pauses_and_seeks_do_not_farm_the_threshold() {
        let mut tracker = TrackPlayTracker::default();
        tracker.observe(Some(obs("song", true, 0, 200_000)), 0);
        // Paused for a minute: position frozen, no credit.
        tracker.observe(Some(obs("song", false, 0, 200_000)), 60_000);
        let outcome = tracker.observe(Some(obs("song", true, 1_000, 200_000)), 61_000);
        assert!(!outcome.counted_now);
        // Seek forward 60 s within one poll: credit is the wall time,
        // not the skipped minute.
        let mut seeker = TrackPlayTracker::default();
        seeker.observe(Some(obs("song", true, 0, 200_000)), 0);
        let outcome = seeker.observe(Some(obs("song", true, 60_000, 200_000)), 1_000);
        assert!(!outcome.counted_now);
    }

    #[test]
    fn short_tracks_count_at_half_and_restarts_do_not_recount() {
        let mut tracker = TrackPlayTracker::default();
        tracker.observe(Some(obs("clip", true, 0, 20_000)), 0);
        let mut counted = false;
        for second in 1..=12u64 {
            let outcome = tracker.observe(
                Some(obs("clip", true, second * 1_000, 20_000)),
                second as i64 * 1_000,
            );
            counted = counted || outcome.counted_now;
        }
        assert!(counted, "10 s into a 20 s clip is a play");

        // Restart with the persisted seed: already counted stays counted.
        let mut restarted = TrackPlayTracker::default();
        restarted.seed(Some(String::from("clip")), true);
        restarted.observe(Some(obs("clip", true, 12_000, 20_000)), 100_000);
        let outcome = restarted.observe(Some(obs("clip", true, 13_000, 20_000)), 101_000);
        assert!(!outcome.counted_now);
    }
}
