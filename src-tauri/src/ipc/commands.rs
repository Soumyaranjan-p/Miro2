use std::path::Path;

use tauri::{AppHandle, Emitter, Manager, State};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{SW_SHOW, SW_SHOWNORMAL};

use crate::app::hover::NotchPhase;
use crate::app::notch::NotchRuntime;
use crate::audio::{VolumeCommand, VolumeRuntime};
use crate::focus::{FocusCommand, FocusRuntime, MAX_MINUTES, MIN_MINUTES};
use crate::media::{MediaCommand, MediaRuntime};
use crate::state::daysheet::{DaySheetRuntime, DaySheetSettings, DaySheetState};
use crate::state::{PersistedState, StateRuntime};
use crate::usage::{UsageRuntime, store};

use super::types::{
    AppSnapshot, NotchPrefsState, NotchState, ShelfItem, ShelfKind, TodoItem, UsageSettings,
    VolumeState, build_snapshot,
};

#[tauri::command]
pub fn notch_state(runtime: State<'_, NotchRuntime>) -> NotchState {
    NotchState {
        phase: runtime.phase(),
    }
}

/// Click-to-expand: the collapsed notch is clicked, the machine jumps to
/// expanded and the hover flow resumes from there.
#[tauri::command]
pub fn notch_expand(runtime: State<'_, NotchRuntime>, source: Option<String>) {
    let from = source.unwrap_or_else(|| String::from("unknown"));
    crate::app::notch::trace(&format!("command notch_expand from {from}"));
    runtime.request(NotchPhase::Expanded);
}

/// Dismiss-to-idle: let the notch sink back to its resting sliver after the
/// Day Sheet card closes, instead of staying expanded on the page behind it.
#[tauri::command]
pub fn notch_collapse(runtime: State<'_, NotchRuntime>, source: Option<String>) {
    let from = source.unwrap_or_else(|| String::from("unknown"));
    crate::app::notch::trace(&format!("command notch_collapse from {from}"));
    runtime.request(NotchPhase::Sliver);
}

/// Hold the collapsed pill up for `hold_ms`. The transient cards (charging,
/// Bluetooth) are drawn inside the window, and the resting notch is a 4px
/// sliver with no room for them, so each card asks the machine to rise and
/// stay risen until it has been read, the same flash a volume change or a
/// Wi-Fi join already makes. Extended on every queued card.
#[tauri::command]
pub fn notch_flash(runtime: State<'_, NotchRuntime>, hold_ms: u64) {
    runtime.flash(std::time::Duration::from_millis(hold_ms.clamp(500, 10_000)));
}

/// Report the shell size at spring rest. On a shrink the native clip waits
/// for this size so it does not cut the still-tall shell to the small rect.
#[tauri::command]
pub fn notch_shell_settled(runtime: State<'_, NotchRuntime>, width: u32, height: u32) {
    runtime.report_shell_settled(width, height);
}

/// The ask card measures itself and asks the notch to be that tall, so a
/// long command wraps into a card the window actually holds instead of
/// losing its buttons off the bottom edge. `None` when the card closes.
#[tauri::command]
pub fn notch_card_height(
    runtime: State<'_, NotchRuntime>,
    window: tauri::WebviewWindow,
    height: Option<f64>,
) {
    crate::app::notch::set_card_height(height);
    crate::app::notch::reflow(&window, runtime.phase());
}

/// Session preferences from the Settings page: fullscreen hiding and the
/// collapsed→sliver auto-hide delay.
#[tauri::command]
pub fn notch_prefs_set(
    runtime: State<'_, NotchRuntime>,
    hide_on_fullscreen: bool,
    auto_hide_delay_ms: u64,
) {
    runtime.set_prefs(hide_on_fullscreen, auto_hide_delay_ms);
}

/// The Settings page reads the live prefs back on mount so its segmented
/// control shows the delay that is actually in force.
#[tauri::command]
pub fn notch_prefs_get(runtime: State<'_, NotchRuntime>) -> NotchPrefsState {
    let prefs = runtime.prefs();
    NotchPrefsState {
        hide_on_fullscreen: prefs.hide_on_fullscreen,
        auto_hide_delay_ms: prefs.auto_hide_delay_ms,
    }
}

/// Typing mode for notch inputs: hold the expanded phase against the mouse
/// leaving, and give the window keyboard focus so the input can be typed in.
/// `false` on blur releases both.
#[tauri::command]
pub fn notch_typing(
    runtime: State<'_, NotchRuntime>,
    window: tauri::WebviewWindow,
    active: bool,
    source: Option<String>,
) {
    let from = source.unwrap_or_else(|| String::from("unknown"));
    crate::app::notch::trace(&format!("command notch_typing active={active} from {from}"));
    runtime.set_typing(&window, active);
}

/// The frontend's first read: persisted state fills the mutable blocks, the
/// focus thread answers with the live timer, audio with the current level.
#[tauri::command]
pub fn app_snapshot(
    app: AppHandle,
    runtime: State<'_, NotchRuntime>,
    state: State<'_, StateRuntime>,
    focus: State<'_, FocusRuntime>,
    volume: State<'_, VolumeRuntime>,
    lyrics: State<'_, crate::lyrics::LyricsRuntime>,
) -> AppSnapshot {
    let (persisted, _rolled) = state.snapshot(&app);
    let live_focus = focus.live(&app);
    let level = volume.last.lock().expect("volume cache mutex").clone();
    build_snapshot(
        runtime.phase(),
        &persisted,
        live_focus,
        level,
        lyrics.snapshot(),
    )
}

/// Frontend → YouTube: play/pause/next/previous via SMTC, seek via guarded
/// arrow keys (see media.rs). Best-effort; the next poll reports reality.
///
/// `target_ms` is `f64` on purpose: the scrubber computes a position from a
/// pixel ratio, so it arrives fractional and occasionally negative. A `u64`
/// parameter rejects the whole invoke ("invalid type: floating point,
/// expected u64") before the media thread ever sees it, which looks exactly
/// like a dead scrubber — the UI paints optimistically and playback never
/// moves. Rounding here keeps every caller honest.
#[tauri::command]
pub fn media_control(
    runtime: State<'_, MediaRuntime>,
    action: String,
    target_ms: Option<f64>,
) -> Result<(), String> {
    let command = match action.as_str() {
        "toggle" => MediaCommand::Toggle,
        "play" => MediaCommand::Play,
        "pause" => MediaCommand::Pause,
        "next" => MediaCommand::Next,
        "previous" => MediaCommand::Previous,
        "seek" => MediaCommand::Seek(target_ms.unwrap_or(0.0).max(0.0).round() as u64),
        other => return Err(format!("unknown media action: {other}")),
    };
    runtime.send(command)
}

/* ── master volume ── */

/// Read the master output level straight from the audio thread's cache.
#[tauri::command]
pub fn volume_get(runtime: State<'_, VolumeRuntime>) -> VolumeState {
    runtime.last.lock().expect("volume cache mutex").clone()
}

/// 0–100 → the endpoint's 0.0–1.0 scalar.
#[tauri::command]
pub fn volume_set(runtime: State<'_, VolumeRuntime>, percent: u32) -> Result<(), String> {
    runtime.send(VolumeCommand::Set(f64::from(percent.min(100)) / 100.0))
}

/// Mute remembers nothing here — the frontend keeps the pre-mute level and
/// restores it on unmute; this just flips the endpoint flag.
#[tauri::command]
pub fn volume_toggle_mute(runtime: State<'_, VolumeRuntime>) -> Result<(), String> {
    runtime.send(VolumeCommand::ToggleMute)
}

#[tauri::command]
pub fn volume_set_mute(runtime: State<'_, VolumeRuntime>, muted: bool) -> Result<(), String> {
    runtime.send(VolumeCommand::SetMute(muted))
}

/* ── deep work ── */

#[tauri::command]
pub fn focus_start(runtime: State<'_, FocusRuntime>, minutes: u32) -> Result<(), String> {
    let minutes = minutes.clamp(MIN_MINUTES, MAX_MINUTES);
    runtime.send(FocusCommand::Start(minutes))
}

#[tauri::command]
pub fn focus_pause(runtime: State<'_, FocusRuntime>) -> Result<(), String> {
    runtime.send(FocusCommand::Pause)
}

#[tauri::command]
pub fn focus_resume(runtime: State<'_, FocusRuntime>) -> Result<(), String> {
    runtime.send(FocusCommand::Resume)
}

#[tauri::command]
pub fn focus_stop(runtime: State<'_, FocusRuntime>) -> Result<(), String> {
    runtime.send(FocusCommand::Stop)
}

/// Remember the chosen session length; presets the input next time.
#[tauri::command]
pub fn focus_set_minutes(runtime: State<'_, FocusRuntime>, minutes: u32) -> Result<(), String> {
    let minutes = minutes.clamp(MIN_MINUTES, MAX_MINUTES);
    runtime.send(FocusCommand::SetMinutes(minutes))?;
    Ok(())
}

/* ── to-do ── */

fn todo_id() -> String {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or_default();
    format!("t{unique}")
}

fn emit_todo(app: &AppHandle, state: &PersistedState) {
    let _ = app.emit("todo:update", state.todo.clone());
}

#[tauri::command]
pub fn todo_add(app: AppHandle, state: State<'_, StateRuntime>, title: String) {
    let title = title.trim().to_string();
    if title.is_empty() {
        return;
    }
    state.mutate(&app, |persisted| {
        persisted.todo.push(TodoItem {
            id: todo_id(),
            title,
            done: false,
            due_at: None,
            completed_sheet_day: None,
        });
        emit_todo(&app, persisted);
    });
}

#[tauri::command]
pub fn todo_toggle(app: AppHandle, state: State<'_, StateRuntime>, id: String) {
    let now_ms = crate::focus::now_ms() as i64;
    state.mutate(&app, |persisted| {
        for item in &mut persisted.todo {
            if item.id == id {
                let becoming_done = !item.done;
                item.done = becoming_done;
                if becoming_done {
                    // Day Sheet: stamp the completion day so a later
                    // reopen subtracts from the day that was credited.
                    let day_sheet = app.state::<DaySheetRuntime>();
                    item.completed_sheet_day = Some(day_sheet.current_day_key(now_ms));
                    day_sheet.record_task_completed(&app, now_ms);
                } else if let Some(day) = item.completed_sheet_day.take() {
                    app.state::<DaySheetRuntime>()
                        .record_task_reopened(&app, &day, now_ms);
                }
                break;
            }
        }
        emit_todo(&app, persisted);
    });
}

#[tauri::command]
pub fn todo_delete(app: AppHandle, state: State<'_, StateRuntime>, id: String) {
    state.mutate(&app, |persisted| {
        persisted.todo.retain(|item| item.id != id);
        emit_todo(&app, persisted);
    });
}

#[tauri::command]
pub fn todo_rename(app: AppHandle, state: State<'_, StateRuntime>, id: String, title: String) {
    let title = title.trim().to_string();
    if title.is_empty() {
        return;
    }
    state.mutate(&app, |persisted| {
        for item in &mut persisted.todo {
            if item.id == id {
                item.title = title;
                break;
            }
        }
        emit_todo(&app, persisted);
    });
}

/* ── water ── */

fn emit_water(app: &AppHandle, state: &PersistedState) {
    let _ = app.emit(
        "water:update",
        crate::state::water::water_state(&state.water),
    );
}

/// The user's own daily goal, in millilitres. 500–10 000 keeps decimals like
/// 2.5 L honest without letting a typo through.
#[tauri::command]
pub fn water_set_goal(app: AppHandle, state: State<'_, StateRuntime>, goal_ml: u32) {
    let goal_ml = goal_ml.clamp(500, 10_000);
    state.mutate(&app, |persisted| {
        persisted.water.goal_ml = Some(goal_ml);
        emit_water(&app, persisted);
    });
}

#[tauri::command]
pub fn water_set_bottle(app: AppHandle, state: State<'_, StateRuntime>, bottle_ml: u32) {
    let bottle_ml = bottle_ml.clamp(50, 2_000);
    state.mutate(&app, |persisted| {
        persisted.water.bottle_ml = bottle_ml;
        emit_water(&app, persisted);
    });
}

#[tauri::command]
pub fn water_add(app: AppHandle, state: State<'_, StateRuntime>, ml: u32) {
    let ml = ml.clamp(1, 5_000);
    state.mutate(&app, |persisted| {
        let goal = persisted.water.goal_ml.unwrap_or(0);
        let room = if goal > 0 {
            // Allow overshooting a little past the goal, never infinitely.
            (goal + 1_000).saturating_sub(persisted.water.today_ml)
        } else {
            ml
        };
        let added = ml.min(room);
        if added == 0 {
            return;
        }
        let at_ms = crate::focus::now_ms();
        persisted.water.today_ml += added;
        persisted
            .water
            .entries
            .push(crate::ipc::types::WaterEntry { at_ms, ml: added });
        app.state::<DaySheetRuntime>()
            .record_water(&app, at_ms as i64, i64::from(added));
        emit_water(&app, persisted);
    });
}

/// Undo the last pour: pop the most recent entry and subtract its amount.
#[tauri::command]
pub fn water_undo(app: AppHandle, state: State<'_, StateRuntime>) {
    state.mutate(&app, |persisted| {
        if let Some(last) = persisted.water.entries.pop() {
            persisted.water.today_ml = persisted.water.today_ml.saturating_sub(last.ml);
            // Undo comes off the sheet day the pour was logged to.
            app.state::<DaySheetRuntime>().record_water(
                &app,
                last.at_ms as i64,
                -i64::from(last.ml),
            );
        }
        emit_water(&app, persisted);
    });
}

/* ── shelf ── */

const SHELF_MAX: usize = 20;

/// Monotonic shelf ids: two drops can land in the same millisecond.
static SHELF_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn shelf_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

fn emit_shelf(app: &AppHandle, state: &PersistedState) {
    let _ = app.emit("shelf:update", state.shelf.clone());
}

/// Files the OS dropped on the notch. Paths are stat'ed now so the tile
/// knows its size; missing files are refused, not remembered as broken.
#[tauri::command]
pub fn shelf_add(app: AppHandle, state: State<'_, StateRuntime>, paths: Vec<String>) {
    state.mutate(&app, |persisted| {
        for path in paths {
            let path = Path::new(&path);
            let Ok(metadata) = path.metadata() else {
                continue;
            };
            let full = path.to_string_lossy().into_owned();
            // A re-dropped file moves to the end instead of duplicating.
            persisted.shelf.retain(|item| item.path != full);
            persisted.shelf.push(ShelfItem {
                id: format!(
                    "s{}",
                    SHELF_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                ),
                path: full,
                name: shelf_name(path),
                is_dir: metadata.is_dir(),
                size_bytes: (!metadata.is_dir()).then_some(metadata.len()),
                added_at: crate::focus::now_ms(),
                exists: true,
                kind: if metadata.is_dir() {
                    ShelfKind::Dir
                } else {
                    ShelfKind::File
                },
                note: None,
            });
        }
        if persisted.shelf.len() > SHELF_MAX {
            persisted.shelf.drain(0..persisted.shelf.len() - SHELF_MAX);
        }
        emit_shelf(&app, persisted);
    });
}

/// Files already on the shelf are re-checked at read time; a file that moved
/// or vanished stays until removed, flagged so the UI can show it dimmed.
#[tauri::command]
pub fn shelf_refresh(app: AppHandle, state: State<'_, StateRuntime>) {
    state.mutate(&app, |persisted| {
        for item in &mut persisted.shelf {
            item.exists = Path::new(&item.path).exists();
            // A shelf written before kinds existed defaulted to File: repair
            // folders on the way through. Link/text kinds are left alone.
            if item.is_dir && item.kind != ShelfKind::Dir {
                item.kind = ShelfKind::Dir;
            } else if !item.is_dir && item.kind == ShelfKind::Dir {
                item.kind = ShelfKind::File;
            }
        }
        emit_shelf(&app, persisted);
    });
}

#[tauri::command]
pub fn shelf_remove(app: AppHandle, state: State<'_, StateRuntime>, id: String) {
    state.mutate(&app, |persisted| {
        persisted.shelf.retain(|item| item.id != id);
        emit_shelf(&app, persisted);
    });
}

#[tauri::command]
pub fn shelf_clear(app: AppHandle, state: State<'_, StateRuntime>) {
    state.mutate(&app, |persisted| {
        persisted.shelf.clear();
        emit_shelf(&app, persisted);
    });
}

/// Click a tile: open with the default app; right-click reveals it in
/// Explorer instead.
#[tauri::command]
pub fn shelf_open(path: String, reveal: bool) -> Result<(), String> {
    let wide: Vec<u16> = path
        .replace('/', "\\")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        if reveal {
            let select: Vec<u16> = format!("/select,\"{}\"", path.replace('/', "\\"))
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let explorer: Vec<u16> = "explorer.exe"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            ShellExecuteW(
                None,
                windows::core::PCWSTR::from_raw(explorer.as_ptr()),
                windows::core::PCWSTR::from_raw(explorer.as_ptr()),
                windows::core::PCWSTR::from_raw(select.as_ptr()),
                None,
                SW_SHOWNORMAL,
            );
        } else {
            ShellExecuteW(
                None,
                windows::core::PCWSTR::null(),
                windows::core::PCWSTR::from_raw(wide.as_ptr()),
                None,
                None,
                SW_SHOW,
            );
        }
    }
    Ok(())
}

/* ── layouts ── */

/// Move the open windows into the picked layout: panes per row, top to bottom.
/// Returns what happened — panes asked for, windows found, windows moved — so
/// the picker can show a count or a reason instead of failing silently.
#[tauri::command]
pub fn layout_apply(
    layout: Vec<crate::tiling::NormRect>,
    gap: Option<i32>,
) -> Result<crate::tiling::Applied, String> {
    crate::tiling::apply(&layout, gap)
}

/// Debug variant of `layout_apply`: also returns each window's target rect and
/// its actual rect after placement, so the user can see which apps refuse to
/// resize. Logs the same data to stderr.
#[derive(serde::Serialize)]
pub struct LayoutApplyDebugOutcome {
    pub panes: usize,
    pub found: usize,
    pub moved: usize,
    pub placements: Vec<crate::tiling::PlacementDebug>,
}

#[tauri::command]
pub fn layout_apply_debug(
    layout: Vec<crate::tiling::NormRect>,
    gap: Option<i32>,
) -> Result<LayoutApplyDebugOutcome, String> {
    let (applied, placements) = crate::tiling::apply_debug(&layout, gap)?;
    Ok(LayoutApplyDebugOutcome {
        panes: applied.panes,
        found: applied.found,
        moved: applied.moved,
        placements,
    })
}

#[tauri::command]
pub fn layout_restore() -> Result<usize, String> {
    crate::tiling::restore()
}

/* ── open windows (picker shelf) ── */

/// The open windows, in z-order, for the layout picker's app shelf. This is a
/// read-only view; the tiling engine keeps its own enumeration.
#[tauri::command]
pub fn windows_list() -> Vec<crate::windows::WindowInfo> {
    crate::windows::list()
}

/// Click a shelf tile: bring that window to the front.
#[tauri::command]
pub fn window_focus(hwnd: i64) -> Result<(), String> {
    crate::windows::focus(hwnd)
}

/// Reorder the shelf: raise a window without stealing focus.
#[tauri::command]
pub fn window_raise(hwnd: i64) {
    crate::windows::raise(hwnd);
}

/* ── day sheet ── */

fn day_sheet_now(app: &AppHandle, state: &StateRuntime) -> (i64, Option<u32>) {
    let tasks_total = state.snapshot(app).0.todo.len() as u32;
    (crate::focus::now_ms() as i64, Some(tasks_total))
}

fn emit_day_sheet(app: &AppHandle, state: &DaySheetState) {
    let _ = app.emit("daysheet:update", state.clone());
}

/// Settings plus the due card, if any. The frontend polls this on load
/// and listens for `daysheet:update` afterwards.
#[tauri::command]
pub fn day_sheet_get(app: AppHandle, state: State<'_, StateRuntime>) -> DaySheetState {
    let (now_ms, tasks_total) = day_sheet_now(&app, &state);
    app.state::<DaySheetRuntime>()
        .pending_state(&app, now_ms, tasks_total)
}

/// "Not today": the due card's day is marked dismissed in the log.
#[tauri::command]
pub fn day_sheet_dismiss(app: AppHandle, state: State<'_, StateRuntime>) -> DaySheetState {
    let (now_ms, tasks_total) = day_sheet_now(&app, &state);
    let next = app
        .state::<DaySheetRuntime>()
        .dismiss_pending(&app, now_ms, tasks_total);
    emit_day_sheet(&app, &next);
    next
}

#[tauri::command]
pub fn day_sheet_settings_set(
    app: AppHandle,
    state: State<'_, StateRuntime>,
    settings: DaySheetSettings,
) -> DaySheetState {
    app.state::<DaySheetRuntime>()
        .update_settings(&app, settings);
    let (now_ms, tasks_total) = day_sheet_now(&app, &state);
    let next = app
        .state::<DaySheetRuntime>()
        .pending_state(&app, now_ms, tasks_total);
    emit_day_sheet(&app, &next);
    next
}

/* ── usage ── */

#[tauri::command]
pub fn usage_settings_get(runtime: State<'_, UsageRuntime>) -> UsageSettings {
    runtime.settings.lock().expect("settings mutex").clone()
}

#[tauri::command]
pub fn usage_settings_set(
    app: AppHandle,
    runtime: State<'_, UsageRuntime>,
    settings: UsageSettings,
) -> Result<(), String> {
    store::save(&app, &settings)?;
    *runtime.settings.lock().expect("settings mutex") = settings;
    Ok(())
}
