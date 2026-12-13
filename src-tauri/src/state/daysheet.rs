//! Day Sheet daily log: one versioned record per sheet day, saved on every
//! event so a crash or quit mid-day keeps the day. A sheet day runs from
//! `cutoffHour` local time to the next `cutoffHour`; metrics are `None`
//! until observed, never silently zero. Local only, in `day-sheet.json`
//! next to `state.json`, written with the same write-then-rename guard.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use chrono::{DateTime, Local, NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

pub const FORMAT_VERSION: u32 = 2;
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

/// One day's Claude tokens, split by kind. The card's single figure is
/// the sum of the four (see the Step 3 totals helper); the split is kept
/// so the breakdown stays available without re-reading transcripts,
/// which are deleted on a rolling basis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ClaudeTokens {
    pub input: u64,
    pub output: u64,
    pub cache_creation: u64,
    pub cache_read: u64,
}

impl ClaudeTokens {
    pub fn total(&self) -> u64 {
        self.input
            .saturating_add(self.output)
            .saturating_add(self.cache_creation)
            .saturating_add(self.cache_read)
    }

    pub fn added(&self, other: &ClaudeTokens) -> ClaudeTokens {
        ClaudeTokens {
            input: self.input.saturating_add(other.input),
            output: self.output.saturating_add(other.output),
            cache_creation: self.cache_creation.saturating_add(other.cache_creation),
            cache_read: self.cache_read.saturating_add(other.cache_read),
        }
    }

    /// Per-kind maximum: a deleted transcript file mid-day can shrink a
    /// recomputed sum, and the saved day must never shrink with it.
    pub fn raised_to(&self, other: &ClaudeTokens) -> ClaudeTokens {
        ClaudeTokens {
            input: self.input.max(other.input),
            output: self.output.max(other.output),
            cache_creation: self.cache_creation.max(other.cache_creation),
            cache_read: self.cache_read.max(other.cache_read),
        }
    }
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
    /// `None` until at least one Claude entry falls on this sheet day.
    pub claude_tokens: Option<ClaudeTokens>,
    pub tracks_played: Option<u32>,
    /// Past days freeze once their total is taken from the Claude logs;
    /// transcript files can be deleted later and must not rewrite history.
    pub claude_frozen: bool,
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
    let sorted =
        file.days.iter().position(|record| record.date == date).unwrap_or(position);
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

/// Fold one Claude poll into the log. `sums` maps sheet day to the direct
/// per-kind token sums over the deduped transcript entries. Past days
/// freeze after their first final sum; the current day takes the highest
/// sum seen per kind, so a deleted transcript file mid-day cannot shrink
/// it. A day becomes known only when an entry falls on it: an empty poll
/// (provider missing or disabled, or no entries anywhere) changes
/// nothing, and a poll whose entries all fall on past days leaves today
/// unknown rather than writing a zero.
pub fn apply_claude_totals(
    file: &mut DaySheetFile,
    current_day: &str,
    sums: &BTreeMap<String, ClaudeTokens>,
    entries_present: bool,
) {
    if !entries_present {
        return;
    }
    for (day, total) in sums {
        if day.as_str() > current_day {
            continue;
        }
        let record = record_mut(file, day, false);
        if record.claude_frozen {
            continue;
        }
        record.claude_tokens = Some(match record.claude_tokens {
            Some(known) => known.raised_to(total),
            None => *total,
        });
        if day.as_str() < current_day {
            record.claude_frozen = true;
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

pub fn load_file(path: &std::path::Path) -> DaySheetFile {
    let parsed = fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<DaySheetFile>(&text).ok());
    match parsed {
        Some(file) if file.version == FORMAT_VERSION => file,
        _ => DaySheetFile::default(),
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
}

impl DaySheetRuntime {
    pub fn new(file: DaySheetFile) -> Self {
        Self {
            inner: Mutex::new(file),
        }
    }

    fn cutoff_hour(&self) -> u32 {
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
    fn update(
        &self,
        app: &AppHandle,
        at_ms: i64,
        change: impl FnOnce(&mut DaySheetFile, &str),
    ) {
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

    /// One Claude poll: direct per-day sums over deduped transcript
    /// entries `(timestamp_ms, tokens)`, bucketed by the sheet cutoff.
    pub fn ingest_claude(
        &self,
        app: &AppHandle,
        entries: &[(i64, ClaudeTokens)],
        now_ms: i64,
    ) {
        let cutoff = self.cutoff_hour();
        let mut sums: BTreeMap<String, ClaudeTokens> = BTreeMap::new();
        for (at_ms, tokens) in entries {
            let day = sheet_day_key_local(*at_ms, cutoff);
            let entry = sums.entry(day).or_default();
            *entry = entry.added(tokens);
        }
        let present = !entries.is_empty();
        self.update(app, now_ms, |file, today| {
            apply_claude_totals(file, today, &sums, present);
        });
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
            && self
                .last_position_ms
                .is_some_and(|last| {
                    last >= obs.duration_ms.saturating_sub(2_000)
                        && obs.position_ms <= 2_000
                        && last > obs.position_ms
                });

        if self.key.as_deref() != Some(obs.key) || wrapped {
            return self.start_episode(obs.key, obs.position_ms, now_ms);
        }

        if obs.playing {
            if let (Some(last_position), Some(last_now)) =
                (self.last_position_ms, self.last_now_ms)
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
        file.days.iter().find(|record| record.date == date).expect("day")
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
        // Claude is unknown until transcript sums exist.
        assert_eq!(today.claude_tokens, None);
        assert_eq!(file.installed_on.as_deref(), Some("2026-01-15"));

        apply_claude_totals(
            &mut file,
            "2026-01-15",
            &BTreeMap::from([(String::from("2026-01-10"), 42_000)]),
            true,
        );
        let past = day(&file, "2026-01-10");
        assert_eq!(past.claude_tokens, Some(42_000));
        // A day reconstructed from Claude logs alone knows nothing else.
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
    fn claude_totals_freeze_past_days_and_ignore_empty_polls() {
        let mut file = DaySheetFile::default();
        let sums = BTreeMap::from([
            (String::from("2026-01-14"), 10_000),
            (String::from("2026-01-15"), 500),
        ]);
        apply_claude_totals(&mut file, "2026-01-15", &sums, true);
        assert_eq!(day(&file, "2026-01-14").claude_tokens, Some(10_000));
        assert_eq!(day(&file, "2026-01-15").claude_tokens, Some(500));

        // A later poll with different sums cannot rewrite the frozen day,
        // and the current day never shrinks when files disappear.
        let changed = BTreeMap::from([
            (String::from("2026-01-14"), 99_000),
            (String::from("2026-01-15"), 100),
        ]);
        apply_claude_totals(&mut file, "2026-01-15", &changed, true);
        assert_eq!(day(&file, "2026-01-14").claude_tokens, Some(10_000));
        assert_eq!(day(&file, "2026-01-15").claude_tokens, Some(500));

        // No entries at all (logs deleted, provider gone) stays unknown
        // rather than overwriting a saved total with zero.
        let mut fresh = DaySheetFile::default();
        apply_claude_totals(&mut fresh, "2026-01-15", &BTreeMap::new(), false);
        assert!(fresh.days.is_empty());

        // Entries with entries present but none today mean a known zero.
        let past_only = BTreeMap::from([(String::from("2026-01-14"), 7_000)]);
        apply_claude_totals(&mut fresh, "2026-01-15", &past_only, true);
        assert_eq!(day(&fresh, "2026-01-15").claude_tokens, Some(0));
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
        let dir = std::env::temp_dir().join(format!(
            "miro-day-sheet-test-{}",
            std::process::id()
        ));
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

    fn obs<'a>(key: &'a str, playing: bool, position_ms: u64, duration_ms: u64) -> TrackObservation<'a> {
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
            let outcome =
                tracker.observe(Some(obs("song", true, second * 1_000, 200_000)), now);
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
