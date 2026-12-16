use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager, Monitor, PhysicalPosition, PhysicalSize, WebviewWindow};
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject, HGDIOBJ, SetWindowRgn};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos,
    WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};
use windows::core::BOOL;

use super::fullscreen::{capture_overlay_active, cursor_position, foreground_is_fullscreen};
use super::hover::{HoverTracker, NotchPhase};
use super::monitor::top_center_rect;
use crate::ipc::types::NotchState;

const WINDOW_LABEL: &str = "notch";
/// State log path, set once at startup. Only phase, hold, visibility and
/// request changes are written, so the file stays small and readable.
static LOG_PATH: Mutex<Option<PathBuf>> = Mutex::new(None);
const LOG_MAX_BYTES: u64 = 1_000_000;

pub fn init_log(path: PathBuf) {
    if let Ok(mut slot) = LOG_PATH.lock() {
        *slot = Some(path);
    }
}


/// Append one line to `notch.log` in the app data folder. A failure here
/// never changes notch behaviour; logging is diagnostic only.
pub fn trace(message: &str) {
    let path = match LOG_PATH.lock() {
        Ok(slot) => slot.clone(),
        Err(_) => None,
    };
    let Some(path) = path else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if std::fs::metadata(&path).is_ok_and(|meta| meta.len() > LOG_MAX_BYTES) {
        let _ = std::fs::rename(&path, path.with_extension("log.old"));
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let _ = writeln!(file, "[{stamp}] {message}");
    }
}
const SLIVER_WIDTH: f64 = 150.0;
const SLIVER_HEIGHT: f64 = 4.0;
const COLLAPSED_WIDTH: f64 = 150.0;
const COLLAPSED_HEIGHT: f64 = 30.0;
/// The native window never changes size after it appears. Resizing a
/// WebView2 window forces its surface to be rebuilt, and the rebuild shows
/// for a frame or two as an empty (transparent) window — the blink. So the
/// window is always the largest rect any phase needs, the shell animates
/// inside it, and a window region limits clicks and painting to the drawn
/// shell (see `apply_region`).
const WINDOW_WIDTH: f64 = 520.0;
const WINDOW_HEIGHT: f64 = 640.0;
/// Transparent room kept around the shell in the window region for the two
/// top flares (20px out on each side, 16px tall). Only the drawn silhouette
/// is included, so the region never blocks tabs below the notch.
const FLARE_WIDTH: f64 = 20.0;
const FLARE_HEIGHT: f64 = 16.0;
/// Shell rects per phase, in logical px. These are what is drawn and what
/// the window region follows; the window itself stays WINDOW_WIDTH ×
/// WINDOW_HEIGHT and the frontend centres the shell in it.
/// Region while a volume flash holds the collapsed pill up: the HUD pill
/// is centred and runs up to ~300px wide on spring overshoot, so the
/// region must stay wide while the flash is up or it clips the reading.
const FLASH_WIDTH: f64 = 420.0;
const FLASH_HEIGHT: f64 = 80.0;
const EXPANDED_WIDTH: f64 = 420.0;
const EXPANDED_HEIGHT: f64 = 190.0;
/// The tallest the ask card may make the notch: deep enough for a long
/// command with its risk row, its checkbox and its buttons, and no taller.
const MAX_CARD_HEIGHT: f64 = 640.0;
const TICK_MS: u64 = 60;
const REGION_SETTLE_FALLBACK_MS: u64 = 600;
const HIDE_FADE_MS: u64 = 120;
const SLOW_TICK_EVERY: u32 = 8;
/// How often to look for a screenshot overlay. Faster than the fullscreen
/// poll so a capture freezes the hover machine before its 300 ms collapse
/// grace can fire.
const CAPTURE_POLL_EVERY: u32 = 3;
/// The invisible hover zone around the notch; the spec asks for ~8px past
/// the sliver, which this padding provides on every side.
const HOVER_PADDING: i32 = 8;

/// Height the open ask card asked the window for, in logical px × 100. Zero
/// means no card, and the expanded notch keeps its fixed height. Static
/// because the IPC command and the notch thread both read it and neither
/// owns the other; the thread folds it into the next layout it computes.
static CARD_HEIGHT: AtomicU32 = AtomicU32::new(0);

/// Make room for a card of `height` logical px; `None` hands the expanded
/// rect back to `EXPANDED_HEIGHT`. Clamped here as well as in the UI so a
/// bad measurement can never grow the window past the card's own cap.
pub fn set_card_height(height: Option<f64>) {
    let stored = height
        .filter(|value| value.is_finite())
        .map(|value| (value.clamp(EXPANDED_HEIGHT, MAX_CARD_HEIGHT) * 100.0).round() as u32)
        .unwrap_or(0);
    CARD_HEIGHT.store(stored, Ordering::Relaxed);
}

fn card_height() -> f64 {
    match CARD_HEIGHT.load(Ordering::Relaxed) {
        0 => 0.0,
        stored => f64::from(stored) / 100.0,
    }
}

/// Apply the card height to the window right away rather than on the next
/// layout tick: half a second of a clipped footer is the bug, not the budget.
pub fn reflow(window: &WebviewWindow, phase: NotchPhase) {
    if phase == NotchPhase::Expanded {
        let _ = place(window, phase, false);
    }
}

/// Session preferences, set from the Settings page and the global hotkey.
#[derive(Clone, Copy)]
pub struct NotchPrefs {
    pub hide_on_fullscreen: bool,
    pub auto_hide_delay_ms: u64,
    pub disabled: bool,
}

impl Default for NotchPrefs {
    fn default() -> Self {
        Self {
            hide_on_fullscreen: true,
            auto_hide_delay_ms: 800,
            disabled: false,
        }
    }
}

#[derive(Default)]
pub struct NotchRuntime {
    phase: Mutex<NotchPhase>,
    prefs: Mutex<NotchPrefs>,
    /// One-shot phase requests from the frontend (click-to-expand); the
    /// notch thread consumes them so the machine and the window agree.
    request: Mutex<Option<NotchPhase>>,
    /// Set while the user is typing in a notch input: the machine holds the
    /// expanded phase and the window takes keyboard focus, however the mouse
    /// drifts. Released when the input blurs.
    hold: Mutex<bool>,
    /// Deadline of a system-volume flash. The HUD lives inside the window, so
    /// a change while the notch rests as a 4px sliver has to raise the
    /// collapsed pill first; the flash holds it up until the card is done.
    flash_until: Mutex<Option<Instant>>,
    /// Last shell size the frontend reported at spring rest, logical px.
    /// On a shrink the native clip waits for this size (or the fallback
    /// deadline) so it does not cut the still-tall shell to the small rect.
    settled_size: Mutex<Option<(u32, u32)>>,
}

impl NotchRuntime {
    pub fn phase(&self) -> NotchPhase {
        self.phase
            .lock()
            .map(|phase| *phase)
            .unwrap_or(NotchPhase::Sliver)
    }

    fn set_phase(&self, phase: NotchPhase) {
        if let Ok(mut current) = self.phase.lock() {
            *current = phase;
        }
    }

    pub fn prefs(&self) -> NotchPrefs {
        self.prefs.lock().map(|prefs| *prefs).unwrap_or_default()
    }

    pub fn set_prefs(&self, hide_on_fullscreen: bool, auto_hide_delay_ms: u64) {
        if let Ok(mut prefs) = self.prefs.lock() {
            prefs.hide_on_fullscreen = hide_on_fullscreen;
            prefs.auto_hide_delay_ms = auto_hide_delay_ms.clamp(200, 5_000);
        }
    }

    /// Typing mode: hold the expanded phase and make the window focusable so
    /// the input can take the keyboard. Releasing drops both again.
    pub fn set_typing(&self, window: &WebviewWindow, active: bool) {
        if let Ok(mut hold) = self.hold.lock() {
            *hold = active;
        }
        trace(&format!("hold -> {active}"));
        if window.set_focusable(active).is_ok() && active {
            let _ = window.set_focus();
        }
    }

    fn is_held(&self) -> bool {
        self.hold.lock().map(|hold| *hold).unwrap_or(false)
    }

    /// Ctrl+Alt+N: fully hide or bring back the notch.
    pub fn toggle_disabled(&self) -> bool {
        let mut disabled = false;
        if let Ok(mut prefs) = self.prefs.lock() {
            prefs.disabled = !prefs.disabled;
            disabled = prefs.disabled;
        }
        disabled
    }

    pub fn request(&self, phase: NotchPhase) {
        if let Ok(mut slot) = self.request.lock() {
            *slot = Some(phase);
        }
    }

    fn take_request(&self) -> Option<NotchPhase> {
        self.request.lock().ok().and_then(|mut slot| slot.take())
    }

    /// Ask the notch to hold the collapsed pill up for `hold`; every new
    /// system volume change pushes the deadline out, so a run of key presses
    /// reads as one continuous card.
    pub fn flash(&self, hold: Duration) {
        if let Ok(mut until) = self.flash_until.lock() {
            *until = Some(Instant::now() + hold);
        }
    }

    pub fn flash_active(&self) -> bool {
        self.flash_until
            .lock()
            .ok()
            .and_then(|until| *until)
            .is_some_and(|until| Instant::now() < until)
    }

    pub fn report_shell_settled(&self, width: u32, height: u32) {
        if let Ok(mut settled) = self.settled_size.lock() {
            *settled = Some((width.clamp(0, 1950), height.clamp(0, 1200)));
        }
    }

    pub fn shell_settled(&self) -> Option<(u32, u32)> {
        self.settled_size.lock().ok().and_then(|settled| *settled)
    }
}

/// Why the window is off-screen. Keeping the two reasons apart matters: a
/// fullscreen app must not look like a hotkey toggle (which would make the
/// notch pop back a tick later), and a capture overlay must not trigger
/// either path at all.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Visibility {
    Shown,
    HiddenByFullscreen,
    HiddenByHotkey,
}

pub fn spawn(app: AppHandle) {
    thread::Builder::new()
        .name(String::from("miro-notch"))
        .spawn(move || run(app))
        .expect("failed to start the notch thread");
}

fn hide_from_taskbar(window: &WebviewWindow) {
    let Ok(hwnd) = window.hwnd() else {
        return;
    };

    unsafe {
        let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let next = (current | WS_EX_TOOLWINDOW.0) & !WS_EX_APPWINDOW.0;
        if next == current {
            return;
        }

        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next as isize);
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

fn run(app: AppHandle) {
    let Some(window) = app.get_webview_window(WINDOW_LABEL) else {
        return;
    };

    if let Ok(dir) = app.path().app_data_dir() {
        init_log(dir.join("notch.log"));
    }
    trace("notch thread started");

    let runtime = app.state::<NotchRuntime>();
    let started = Instant::now();
    let mut tracker = HoverTracker::new();
    let mut visibility = Visibility::Shown;
    let mut capture_hold = false;
    let mut tick: u32 = 0;
    let mut last_flash = false;
    let mut last_fullscreen = false;
    let mut hide_at_ms: Option<u64> = None;

    hide_from_taskbar(&window);
    // A failed first placement or show must not end the thread: the notch
    // would stay off the screen with nothing left to bring it back.
    let mut warned_place = false;
    try_place(&window, NotchPhase::Sliver, false, &mut warned_place);
    if let Err(err) = window.show() {
        eprintln!("[notch] first show failed: {err}");
    }
    let _ = window.set_always_on_top(true);
    publish(&window, &runtime, NotchPhase::Sliver);

    loop {
        if app.get_webview_window(WINDOW_LABEL).is_none() {
            break;
        }

        let now_ms = started.elapsed().as_millis() as u64;
        let prefs = runtime.prefs();

        if let Some(hide_at) = hide_at_ms {
            if now_ms >= hide_at {
                let _ = window.hide();
                hide_at_ms = None;
            }
        }
        if visibility == Visibility::Shown {
            hide_at_ms = None;
        }
        apply_pending_shrink_if_ready(&window, &runtime);

        // Screenshot tools (PrtScn → Snipping Tool, ShareX, …) draw a
        // full-monitor overlay. Poll for one before the hover machine can
        // collapse the notch out from under the capture.
        if tick % CAPTURE_POLL_EVERY == 0 {
            let next_capture = capture_overlay_active(&window);
            if next_capture != capture_hold {
                trace(&format!("capture overlay -> {next_capture}"));
                capture_hold = next_capture;
            }
        }

        // Something outside the notch — the shell, an installer, another
        // app — can un-show the window. The machine would then lay out a
        // window nobody can see and never show it again, so put it back
        // whenever it is supposed to be up.
        if visibility == Visibility::Shown && !capture_hold && !window.is_visible().unwrap_or(true)
        {
            eprintln!("[notch] window was hidden outside the notch; showing it again");
            let _ = window.show();
            let _ = window.set_always_on_top(true);
        }

        // The hotkey wins over everything: fully off until toggled back —
        // except while an agent request is up, which shows over the switch
        // and hands the notch straight back the moment the card closes.
        if prefs.disabled {
            if visibility == Visibility::HiddenByHotkey {
                if runtime.is_held() {
                    trace("held: showing over hotkey switch, forced Expanded");
                    visibility = Visibility::Shown;
                    hide_at_ms = None;
                    tracker.force(NotchPhase::Expanded, now_ms);
                    let _ = place(&window, NotchPhase::Expanded, false);
                    let _ = window.show();
                    let _ = window.set_focusable(true);
                    let _ = window.set_focus();
                    publish(&window, &runtime, NotchPhase::Expanded);
                }
            } else if !runtime.is_held() {
                trace("hotkey off: hiding notch");
                visibility = Visibility::HiddenByHotkey;
                tracker.reset();
                hide_at_ms = Some(now_ms + HIDE_FADE_MS);
                publish(&window, &runtime, NotchPhase::Hidden);
            }
        } else if visibility == Visibility::HiddenByHotkey {
            trace("hotkey on: showing sliver");
            visibility = Visibility::Shown;
            hide_at_ms = None;
            tracker.reset();
            let _ = place(&window, NotchPhase::Sliver, false);
            let _ = window.show();
            publish(&window, &runtime, NotchPhase::Sliver);
        }

        if tick % SLOW_TICK_EVERY == 0 {
            // Refresh here too: this is the decision that can hide the notch,
            // so it must not use a capture state from before the overlay opened.
            let next_capture = capture_overlay_active(&window);
            if next_capture != capture_hold {
                trace(&format!("capture overlay -> {next_capture}"));
                capture_hold = next_capture;
            }

            if !capture_hold && !prefs.disabled {
                let fullscreen = foreground_is_fullscreen(&window);
                if fullscreen != last_fullscreen {
                    last_fullscreen = fullscreen;
                    trace(&format!("foreground fullscreen -> {fullscreen}"));
                }

                match visibility {
                    // Fullscreen lets go for three reasons: it ended, the
                    // person turned the hide off — or an agent request is
                    // up, which owns the screen until it is answered.
                    Visibility::HiddenByFullscreen
                        if !fullscreen || !prefs.hide_on_fullscreen || runtime.is_held() =>
                    {
                        visibility = Visibility::Shown;
                        hide_at_ms = None;
                        if runtime.is_held() {
                            // The card is waiting: straight back over the
                            // video, keyboard focus included.
                            trace("held: showing over fullscreen, forced Expanded");
                            tracker.force(NotchPhase::Expanded, now_ms);
                            let _ = place(&window, NotchPhase::Expanded, false);
                            let _ = window.show();
                            let _ = window.set_always_on_top(true);
                            let _ = window.set_focusable(true);
                            publish(&window, &runtime, NotchPhase::Expanded);
                        } else {
                            tracker.reset();
                            let _ = place(&window, NotchPhase::Sliver, false);
                            let _ = window.show();
                            publish(&window, &runtime, NotchPhase::Sliver);
                        }
                    }
                    Visibility::Shown
                        if fullscreen && prefs.hide_on_fullscreen && !runtime.is_held() =>
                    {
                        trace("fullscreen: hiding notch");
                        visibility = Visibility::HiddenByFullscreen;
                        tracker.reset();
                        hide_at_ms = Some(now_ms + HIDE_FADE_MS);
                        publish(&window, &runtime, NotchPhase::Hidden);
                    }
                    Visibility::Shown => {
                        ensure_layout(&window, tracker.phase(), runtime.flash_active());
                    }
                    _ => {}
                }
            }
        }

        // A click or a forced phase from the frontend lands here, so the
        // machine and the window move together. While a capture overlay is
        // open the notch holds its current phase: the user is framing a
        // screenshot, not interacting with the notch.
        if !capture_hold {
            if let Some(phase) = runtime.take_request() {
                // An agent request shows the notch over anything — fullscreen
                // apps and the off-switch alike. The hold (the card being
                // open) keeps it up; when the card closes, the blocks above
                // restore whatever state was there before.
                trace(&format!(
                    "request {phase:?}: from {:?} current {:?}",
                    visibility,
                    tracker.phase()
                ));
                if phase == NotchPhase::Expanded
                    && matches!(
                        visibility,
                        Visibility::HiddenByFullscreen | Visibility::HiddenByHotkey
                    )
                {
                    visibility = Visibility::Shown;
                    hide_at_ms = None;
                    tracker.force(phase, now_ms);
                    if let Err(err) = apply_phase(&window, phase, runtime.flash_active()) {
                        warn_place(&mut warned_place, &err);
                    }
                    let _ = window.show();
                    let _ = window.set_always_on_top(true);
                    publish(&window, &runtime, phase);
                } else if visibility == Visibility::Shown && phase != tracker.phase() {
                    // A click (or an OS drag entering the notch) expands once
                    // and then hands the machine straight back to the hover
                    // flow below. Holding here would pin the notch expanded
                    // forever: the hold reads as "cursor inside" on every
                    // tick and nothing on this path ever releases it.
                    tracker.force(phase, now_ms);
                    if let Err(err) = apply_phase(&window, tracker.phase(), runtime.flash_active())
                    {
                        warn_place(&mut warned_place, &err);
                    }
                    let _ = window.show();
                    let _ = window.set_always_on_top(true);
                    publish(&window, &runtime, tracker.phase());
                }
            }
        }

        if visibility == Visibility::Shown && !capture_hold {
            // A system volume change rises the pill even with the mouse away:
            // the volume HUD is drawn inside this window, so the 4px sliver
            // has no room for it. The flash holds the pill until its own
            // deadline, then the hover machine resumes and sinks it. A notch
            // already expanded (the user is looking at it) is left alone.
            let flashing = runtime.flash_active();
            if flashing && tracker.phase() == NotchPhase::Sliver {
                tracker.force(NotchPhase::Collapsed, now_ms);
            }

            // A held notch (user is typing) reads as hovered no matter where
            // the mouse went, so the machine never walks it down mid-input.
            let inside = cursor_inside(&window, tracker.phase(), flashing) || runtime.is_held();
            tracker.set_hide_delay(prefs.auto_hide_delay_ms);
            let phase = if flashing && tracker.phase() == NotchPhase::Collapsed && !inside {
                // The flash is not hover: the settings hide delay must not
                // sink the pill while the volume card is still being read.
                NotchPhase::Collapsed
            } else {
                tracker.step(inside, now_ms)
            };

            // A flash starting or ending while the pill stays up changes the
            // hit region without a phase change; refresh it now, not on the
            // next slow tick.
            if flashing != last_flash {
                last_flash = flashing;
                if phase == runtime.phase() {
                    ensure_layout(&window, phase, flashing);
                }
            }

            if phase != runtime.phase() {
                trace(&format!(
                    "hover machine {:?} -> {phase:?} (inside={inside}, held={})",
                    runtime.phase(),
                    runtime.is_held()
                ));
                if let Err(err) = apply_phase(&window, phase, flashing) {
                    warn_place(&mut warned_place, &err);
                }
                publish(&window, &runtime, phase);
            }
        }

        thread::sleep(Duration::from_millis(TICK_MS));
        tick = tick.wrapping_add(1);
    }
}

/// Place the window; a failure is logged once and retried on the next tick
/// instead of ending the thread.
fn try_place(window: &WebviewWindow, phase: NotchPhase, hud: bool, warned: &mut bool) {
    if let Err(err) = place(window, phase, hud) {
        warn_place(warned, &err);
    }
}

fn warn_place(warned: &mut bool, err: &tauri::Error) {
    if !*warned {
        eprintln!("[notch] place failed: {err}");
        *warned = true;
    }
}

fn publish(window: &WebviewWindow, runtime: &NotchRuntime, phase: NotchPhase) {
    runtime.set_phase(phase);
    let _ = window.emit("notch:state", NotchState { phase });
}

fn dimensions(phase: NotchPhase, hud: bool) -> (f64, f64) {
    match phase {
        NotchPhase::Sliver => (SLIVER_WIDTH, SLIVER_HEIGHT),
        NotchPhase::Expanded => (EXPANDED_WIDTH, card_height().max(EXPANDED_HEIGHT)),
        NotchPhase::Collapsed if hud => (FLASH_WIDTH, FLASH_HEIGHT),
        NotchPhase::Collapsed => (COLLAPSED_WIDTH, COLLAPSED_HEIGHT),
        NotchPhase::Hidden => (SLIVER_WIDTH, SLIVER_HEIGHT),
    }
}

/// The shell follows the phase instantly; the window itself never resizes.
/// `place` moves the fixed window once (position only, no size change), and
/// `apply_region` puts the click/paint area on the drawn shell. Growing
/// applies the large region at once. Shrinking keeps the old region until
/// the shell settles (or the fallback deadline), so the clip never cuts the
/// still-tall shell mid-spring.
fn apply_phase(window: &WebviewWindow, phase: NotchPhase, hud: bool) -> tauri::Result<()> {
    // Cancel any pending shrink when expanding: a new expand must win
    if phase == NotchPhase::Expanded {
        if let Ok(mut pending) = PENDING_SHRINK.lock() {
            *pending = None;
        }
    }
    if phase == NotchPhase::Hidden {
        return Ok(());
    }
    if target_is_shrink(window, phase, hud) {
        if let Ok(mut pending) = PENDING_SHRINK.lock() {
            *pending = Some(PendingShrink {
                phase,
                hud,
                deadline: Instant::now() + Duration::from_millis(REGION_SETTLE_FALLBACK_MS),
            });
        }
        return move_only(window, phase, hud);
    }
    place(window, phase, hud)
}

/// Apply a pending shrink region when the shell has settled near the target
/// size, or when the fallback deadline has passed. Called on the notch tick.
fn apply_pending_shrink_if_ready(window: &WebviewWindow, runtime: &NotchRuntime) {
    let Some(pending) = pending_shrink() else {
        return;
    };
    let settled_ready = runtime
        .shell_settled()
        .is_some_and(|size| settled_matches_target(size, pending.phase, pending.hud));
    if settled_ready || Instant::now() >= pending.deadline {
        if let Err(err) = place(window, pending.phase, pending.hud) {
            eprintln!("[notch] pending shrink place failed: {err}");
        }
    }
}

fn place(window: &WebviewWindow, phase: NotchPhase, hud: bool) -> tauri::Result<()> {
    let Some(monitor) = window.primary_monitor()? else {
        return Ok(());
    };

    let (x, y, width, height) = window_rect(&monitor);
    move_window(window, x, y, width, height)?;
    clear_pending_shrink();
    apply_region_if_changed(window, &monitor, phase, hud);
    Ok(())
}

/// A shrink whose small region waits for the shell spring to settle (or the
/// fallback deadline). The frontend phase flips at the start of the shrink,
/// so applying the small rect at once cuts the still-tall shell. Growing
/// applies at once, as before: the large rect first, then the CSS grows in it.
#[derive(Clone, Copy)]
struct PendingShrink {
    phase: NotchPhase,
    hud: bool,
    deadline: Instant,
}

static PENDING_SHRINK: Mutex<Option<PendingShrink>> = Mutex::new(None);

fn pending_shrink() -> Option<PendingShrink> {
    PENDING_SHRINK.lock().ok().and_then(|pending| *pending)
}

fn clear_pending_shrink() {
    if let Ok(mut pending) = PENDING_SHRINK.lock() {
        *pending = None;
    }
}

fn settled_matches_target(settled: (u32, u32), phase: NotchPhase, hud: bool) -> bool {
    let (width, height) = dimensions(phase, hud);
    (f64::from(settled.0) - width).abs() <= 2.0 && (f64::from(settled.1) - height).abs() <= 2.0
}

/// True when the target rect is smaller than the region now cut, in either
/// axis. The current region is logical px derived from the last rect applied.
fn target_is_shrink(window: &WebviewWindow, phase: NotchPhase, hud: bool) -> bool {
    let last = match LAST_REGION.lock() {
        Ok(last) => *last,
        Err(_) => return false,
    };
    let Some(last) = last else {
        return false;
    };
    let scale = window
        .primary_monitor()
        .ok()
        .flatten()
        .map(|monitor| monitor.scale_factor())
        .unwrap_or(1.0)
        .max(0.01);
    let target = region_rect(phase, hud, scale);
    let current_width = f64::from(last.right - last.left) / scale;
    let current_height = f64::from(last.bottom - last.top) / scale;
    let target_width = f64::from(target.right - target.left) / scale;
    let target_height = f64::from(target.bottom - target.top) / scale;
    target_width < current_width - 0.5 || target_height < current_height - 0.5
}

/// Move the fixed window without touching the region: used while a shrink
/// region is pending, so the shell keeps painting inside the old clip.
fn move_only(window: &WebviewWindow, phase: NotchPhase, hud: bool) -> tauri::Result<()> {
    let Some(monitor) = window.primary_monitor()? else {
        return Ok(());
    };
    let _ = (phase, hud);
    let (x, y, width, height) = window_rect(&monitor);
    move_window(window, x, y, width, height)
}

/// The fixed window rect: full width, top-centred on the primary monitor.
/// Only the position is ever applied after startup; the size is set once, so
/// the webview surface is never rebuilt while the notch is on screen.
fn window_rect(monitor: &Monitor) -> (i32, i32, u32, u32) {
    top_center_rect(
        monitor.position().x,
        monitor.position().y,
        monitor.size().width,
        monitor.scale_factor(),
        WINDOW_WIDTH,
        WINDOW_HEIGHT,
    )
}

/// Rect of the region cuts relative to the fixed window, in physical px. A
/// region is only reapplied when this tuple changes, so an unchanged phase
/// never repaints or re-clips the window.
#[derive(Clone, Copy, PartialEq, Eq)]
struct RegionRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

/// Last region actually applied. A phase change that leaves the rect the
/// same (Collapsed with the flash expiring) must not touch the window at
/// all, and a slow tick must not re-apply the rect it already set.
static LAST_REGION: Mutex<Option<RegionRect>> = Mutex::new(None);

/// Region rect for a phase, in physical px, clamped to the fixed window. The
/// shell rect includes the two top flares on the sides and, for the short
/// sliver, below the shell; the top stays at 0 because the tab sits flush
/// with the screen edge. No shadow or extra padding is included, so clicks
/// outside the drawn notch reach the window below.
fn region_rect(phase: NotchPhase, hud: bool, scale: f64) -> RegionRect {
    let (shell_width, shell_height) = dimensions(phase, hud);
    let flare_x = (FLARE_WIDTH * scale).round() as i32;
    let left = (((WINDOW_WIDTH - shell_width) / 2.0) * scale).round() as i32;
    let right = left + (shell_width * scale).round().max(1.0) as i32;
    // The flares are 16px tall, so the idle 4px sliver still needs room for
    // them; collapsed and expanded are already taller than the flares.
    let bottom = (shell_height.max(FLARE_HEIGHT) * scale).round().max(1.0) as i32;
    let window_right = (WINDOW_WIDTH * scale).round() as i32;
    let window_bottom = (WINDOW_HEIGHT * scale).round() as i32;
    let left_clamped = (left - flare_x).max(0);
    RegionRect {
        left: left_clamped,
        top: 0,
        right: (right + flare_x).clamp(left_clamped + 1, window_right),
        bottom: bottom.min(window_bottom),
    }
}

/// Remember the rect we last cut, so asking again is a no-op. The region is
/// part of the window's paint and hit-test state: reapplying an unchanged
/// rect forces a repaint for nothing, which read as a blink in its own
/// right.
fn apply_region_if_changed(
    window: &WebviewWindow,
    monitor: &Monitor,
    phase: NotchPhase,
    hud: bool,
) {
    let rect = region_rect(phase, hud, monitor.scale_factor());
    let changed = match LAST_REGION.lock() {
        Ok(mut last) => {
            let was = *last;
            *last = Some(rect);
            was != Some(rect)
        }
        Err(_) => true,
    };
    if changed {
        apply_region(window, rect);
    }
}

/// Restrict the window—and its WebView2 child—to the shell's rect inside
/// it. Points outside the region neither paint nor take clicks, so they
/// reach the window below; that is what lets one big transparent window act
/// like a small pill. WebView2 lives in a child HWND, and the parent's
/// region alone does not clip it, so the same rect is set on each child,
/// converted from parent-client coordinates to that child's own origin.
struct RegionTarget {
    parent: HWND,
    rect: RegionRect,
}

fn apply_region(window: &WebviewWindow, rect: RegionRect) {
    let Ok(hwnd) = window.hwnd() else {
        return;
    };

    unsafe {
        set_region(hwnd, rect);
        let target = RegionTarget { parent: hwnd, rect };
        let _ = EnumChildWindows(
            Some(hwnd),
            Some(clip_child_region),
            LPARAM(&target as *const _ as isize),
        );
    }
}

unsafe extern "system" fn clip_child_region(child: HWND, lparam: LPARAM) -> BOOL {
    let target = unsafe { &*(lparam.0 as *const RegionTarget) };
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(child, &mut rect) }.is_err() {
        return BOOL(1);
    }
    let mut parent_rect = RECT::default();
    if unsafe { GetWindowRect(target.parent, &mut parent_rect) }.is_err() {
        return BOOL(1);
    }
    // Skip children parked wholly outside the parent (IME helpers):
    // clipping them would be a no-op at best.
    let offscreen = rect.right <= parent_rect.left
        || rect.left >= parent_rect.right
        || rect.bottom <= parent_rect.top
        || rect.top >= parent_rect.bottom;
    if offscreen {
        return BOOL(1);
    }
    // Convert the parent's rect into this child's own client coordinates.
    let dx = rect.left - parent_rect.left;
    let dy = rect.top - parent_rect.top;
    unsafe {
        set_region(
            child,
            RegionRect {
                left: target.rect.left - dx,
                top: target.rect.top - dy,
                right: target.rect.right - dx,
                bottom: target.rect.bottom - dy,
            },
        )
    };
    BOOL(1)
}

/// Set one window's region from a client-space rect. On success the system
/// owns the region; on failure we still own it and delete it.
unsafe fn set_region(hwnd: HWND, rect: RegionRect) {
    let region = unsafe { CreateRectRgn(rect.left, rect.top, rect.right, rect.bottom) };
    if unsafe { SetWindowRgn(hwnd, Some(region), true) } == 0 {
        let _ = unsafe { DeleteObject(HGDIOBJ(region.0)) };
    }
}

/// Move (and size, once) the window. The size is set by the first placement
/// and never changes afterwards, so a later call with the same rect — which
/// is every phase change — must not touch the window at all: a redundant
/// `SetWindowPos` is what showed the empty frame before. A refused call
/// falls back to the two-call path rather than skipping the move.
fn move_window(
    window: &WebviewWindow,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) -> tauri::Result<()> {
    let matches = matches!(
        (window.outer_position(), window.outer_size()),
        (Ok(position), Ok(size))
            if position.x == x
                && position.y == y
                && size.width == width
                && size.height == height
    );
    if matches {
        return Ok(());
    }

    let hwnd = window.hwnd()?;
    let moved = unsafe {
        SetWindowPos(
            hwnd,
            None,
            x,
            y,
            width as i32,
            height as i32,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
    };

    if moved.is_err() {
        window.set_size(PhysicalSize::new(width, height))?;
        window.set_position(PhysicalPosition::new(x, y))?;
    }

    Ok(())
}

fn ensure_layout(window: &WebviewWindow, phase: NotchPhase, hud: bool) {
    // While a shrink waits for the shell to settle, the periodic refresh
    // must not cut the region early. It still keeps the window position.
    if pending_shrink().is_some() {
        let _ = move_only(window, phase, hud);
        return;
    }
    let Ok(Some(monitor)) = window.primary_monitor() else {
        return;
    };

    let (x, y, width, height) = window_rect(&monitor);
    let matches = match (window.outer_position(), window.outer_size()) {
        (Ok(position), Ok(size)) => {
            position.x == x && position.y == y && size.width == width && size.height == height
        }
        _ => false,
    };

    if !matches {
        let _ = move_window(window, x, y, width, height);
    }
    apply_region_if_changed(window, &monitor, phase, hud);
}

/// Is the cursor over the drawn shell? The fixed window is far bigger than
/// the pill, so the check is against the shell rect inside it — the same
/// rect the window region uses — not the whole window.
fn cursor_inside(window: &WebviewWindow, phase: NotchPhase, hud: bool) -> bool {
    let (Ok(position), Ok(Some(monitor)), Some(cursor)) = (
        window.outer_position(),
        window.primary_monitor(),
        cursor_position(),
    ) else {
        return false;
    };

    let scale = monitor.scale_factor();
    let (shell_width, shell_height) = dimensions(phase, hud);
    let shell_left = position.x + (((WINDOW_WIDTH - shell_width) / 2.0) * scale).round() as i32;
    let shell_height_px = (shell_height * scale).round() as i32;

    let left = shell_left - HOVER_PADDING;
    let top = position.y - HOVER_PADDING;
    let right = shell_left + (shell_width * scale).round() as i32 + HOVER_PADDING;
    let bottom = position.y + shell_height_px + HOVER_PADDING;

    (left..right).contains(&cursor.x) && (top..bottom).contains(&cursor.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The card's height is global state the notch thread and the IPC command
    /// share, so every assertion lives in one test: one ordering, one reset.
    #[test]
    fn a_volume_flash_holds_the_pill_until_its_deadline() {
        let runtime = NotchRuntime::default();
        assert!(!runtime.flash_active());
        runtime.flash(Duration::from_millis(0));
        assert!(!runtime.flash_active());
        runtime.flash(Duration::from_secs(1));
        assert!(runtime.flash_active());
    }

    #[test]
    fn a_card_grows_the_expanded_rect_and_lets_it_back_down() {
        set_card_height(None);
        assert_eq!(
            dimensions(NotchPhase::Expanded, false),
            (EXPANDED_WIDTH, EXPANDED_HEIGHT)
        );

        set_card_height(Some(312.0));
        assert_eq!(dimensions(NotchPhase::Expanded, false).1, 312.0);

        // Never shorter than the notch itself, never taller than the cap.
        set_card_height(Some(40.0));
        assert_eq!(dimensions(NotchPhase::Expanded, false).1, EXPANDED_HEIGHT);
        set_card_height(Some(4_000.0));
        assert_eq!(dimensions(NotchPhase::Expanded, false).1, MAX_CARD_HEIGHT);

        // Other phases keep their fixed rects whatever the card last asked for.
        assert_eq!(dimensions(NotchPhase::Collapsed, false).1, COLLAPSED_HEIGHT);
        assert_eq!(dimensions(NotchPhase::Sliver, false).1, SLIVER_HEIGHT);

        // A closed card hands the expanded rect back.
        set_card_height(None);
        assert_eq!(dimensions(NotchPhase::Expanded, false).1, EXPANDED_HEIGHT);
    }

    #[test]
    fn a_volume_flash_widens_only_the_collapsed_rect() {
        // The HUD pill is centred in the window viewport, so the flash
        // rect must fit it whole, reading included.
        assert_eq!(
            dimensions(NotchPhase::Collapsed, true),
            (FLASH_WIDTH, FLASH_HEIGHT)
        );
        assert_eq!(
            dimensions(NotchPhase::Collapsed, false),
            (COLLAPSED_WIDTH, COLLAPSED_HEIGHT)
        );
        assert_eq!(
            dimensions(NotchPhase::Sliver, true),
            (SLIVER_WIDTH, SLIVER_HEIGHT)
        );
        assert_eq!(
            dimensions(NotchPhase::Expanded, true),
            (EXPANDED_WIDTH, EXPANDED_HEIGHT)
        );
    }

    #[test]
    fn settled_size_matches_only_near_the_target() {
        assert!(settled_matches_target(
            (150, 30),
            NotchPhase::Collapsed,
            false
        ));
        assert!(settled_matches_target(
            (152, 28),
            NotchPhase::Collapsed,
            false
        ));
        assert!(!settled_matches_target(
            (420, 190),
            NotchPhase::Collapsed,
            false
        ));
        assert!(!settled_matches_target(
            (150, 45),
            NotchPhase::Collapsed,
            false
        ));
        assert!(settled_matches_target((150, 4), NotchPhase::Sliver, false));
    }

    #[test]
    fn region_includes_the_top_flares_without_extra_bottom_padding() {
        let sliver = region_rect(NotchPhase::Sliver, false, 1.0);
        assert_eq!((sliver.left, sliver.top, sliver.right, sliver.bottom), (165, 0, 355, 16));

        let collapsed = region_rect(NotchPhase::Collapsed, false, 1.0);
        assert_eq!(
            (collapsed.left, collapsed.top, collapsed.right, collapsed.bottom),
            (165, 0, 355, 30)
        );

        let expanded = region_rect(NotchPhase::Expanded, false, 1.0);
        assert_eq!(
            (expanded.left, expanded.top, expanded.right, expanded.bottom),
            (30, 0, 490, 190)
        );
    }
}
