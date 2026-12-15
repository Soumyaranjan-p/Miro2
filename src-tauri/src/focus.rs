//! The deep work timer.
//!
//! Sessions count down from timestamps, never by decrementing a counter: the
//! runtime stores the wall-clock moment the session ends (`end_at_ms`), so a
//! throttled thread, a busy CPU or a sleeping PC all leave the clock honest —
//! when control returns, the countdown jumps straight to the truth.
//!
//! The thread ticks every 250 ms, publishes `focus:update` when the visible
//! state changes, and on completion fires the notification, bumps today's
//! session counter and hands the frontend a `focus:completed` event for the
//! chime. Focus rounds hand over to a short break (a long one after every
//! fourth round) the way the pomodoro flow expects.

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;

use crate::ipc::types::FocusState;
use crate::state::StateRuntime;

const TICK_MS: u64 = 250;
const MINUTES_MS: u64 = 60_000;
const SHORT_BREAK_MIN: u64 = 5;
const LONG_BREAK_MIN: u64 = 15;
const ROUNDS_TOTAL: u32 = 4;
/// Range the UI accepts for a custom session length.
pub const MIN_MINUTES: u32 = 1;
pub const MAX_MINUTES: u32 = 240;

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

fn saved_minutes(app: &AppHandle) -> u32 {
    app.state::<StateRuntime>()
        .inner
        .lock()
        .expect("state mutex")
        .focus
        .minutes
        .clamp(MIN_MINUTES, MAX_MINUTES)
}

/// The live timer state. Kept on the managed runtime so `app_snapshot` can
/// read it without racing the thread; the thread applies every command and
/// every completion under the same lock.
#[derive(Clone, Debug)]
struct FocusInner {
    running: bool,
    kind: String,
    round: u32,
    /// Epoch ms the running session ends; 0 when not running.
    end_at_ms: u64,
    /// Remaining ms while paused; 0 while running.
    paused_ms: u64,
    total_ms: u64,
}

impl FocusInner {
    fn idle(minutes: u32) -> Self {
        Self {
            running: false,
            kind: String::from("focus"),
            round: 1,
            end_at_ms: 0,
            paused_ms: 0,
            total_ms: u64::from(minutes) * MINUTES_MS,
        }
    }
}

/// Commands from the frontend, applied on the focus thread so the state and
/// the emitted updates never race.
#[derive(Clone, Debug)]
pub enum FocusCommand {
    /// Start a focus session of `minutes` (clamped to the accepted range).
    Start(u32),
    Pause,
    Resume,
    /// Stop and clear: back to an idle timer preset at the saved length.
    Stop,
    /// Remember the chosen length without starting.
    SetMinutes(u32),
}

pub struct FocusRuntime {
    tx: Mutex<Sender<FocusCommand>>,
    inner: Mutex<FocusInner>,
}

impl FocusRuntime {
    pub fn new(tx: Sender<FocusCommand>, minutes: u32) -> Self {
        Self {
            tx: Mutex::new(tx),
            inner: Mutex::new(FocusInner::idle(minutes)),
        }
    }

    pub fn send(&self, command: FocusCommand) -> Result<(), String> {
        self.tx
            .lock()
            .expect("focus command mutex")
            .send(command)
            .map_err(|error| error.to_string())
    }

    /// The wire view of the live timer, merged with today's counter.
    pub fn live(&self, app: &AppHandle) -> FocusState {
        let inner = self.inner.lock().expect("focus inner mutex").clone();
        let completed_today = app
            .state::<StateRuntime>()
            .inner
            .lock()
            .expect("state mutex")
            .focus
            .completed_today;
        FocusState {
            running: inner.running,
            kind: inner.kind,
            round: inner.round,
            rounds_total: ROUNDS_TOTAL,
            end_at_ms: inner.end_at_ms,
            paused_ms: inner.paused_ms,
            total_ms: inner.total_ms,
            minutes: saved_minutes(app),
            completed_today,
        }
    }
}

pub fn spawn(app: AppHandle, rx: Receiver<FocusCommand>) {
    thread::Builder::new()
        .name(String::from("miro-focus"))
        .spawn(move || run(app, rx))
        .expect("failed to start the focus thread");
}

fn run(app: AppHandle, rx: Receiver<FocusCommand>) {
    // The end moment whose completion has been announced; a tick must never
    // announce the same end twice.
    let mut announced_end: u64 = 0;
    let mut last_second: Option<u64> = None;

    loop {
        let mut dirty = false;

        // Drain every queued command before the next tick, so a burst of
        // clicks settles into one consistent state.
        while let Ok(command) = rx.try_recv() {
            let runtime = app.state::<FocusRuntime>();
            let mut inner = runtime.inner.lock().expect("focus inner mutex");
            match command {
                FocusCommand::Start(min) => {
                    let min = (min.clamp(MIN_MINUTES, MAX_MINUTES) as u64) * MINUTES_MS;
                    if inner.kind != "focus" {
                        // Starting work from a break closes the round it ended.
                        if inner.kind == "long" {
                            inner.round = 1;
                        } else if inner.round < ROUNDS_TOTAL {
                            inner.round += 1;
                        }
                    }
                    inner.kind = String::from("focus");
                    inner.running = true;
                    inner.end_at_ms = now_ms() + min;
                    inner.paused_ms = 0;
                    inner.total_ms = min;
                    dirty = true;
                }
                FocusCommand::Pause => {
                    if inner.running {
                        inner.paused_ms = inner.end_at_ms.saturating_sub(now_ms());
                        inner.running = false;
                        inner.end_at_ms = 0;
                        dirty = true;
                    }
                }
                FocusCommand::Resume => {
                    if !inner.running && inner.paused_ms > 0 {
                        inner.running = true;
                        inner.end_at_ms = now_ms() + inner.paused_ms;
                        inner.paused_ms = 0;
                        dirty = true;
                    }
                }
                FocusCommand::Stop => {
                    *inner = FocusInner::idle(saved_minutes(&app));
                    dirty = true;
                }
                FocusCommand::SetMinutes(min) => {
                    let min = min.clamp(MIN_MINUTES, MAX_MINUTES);
                    app.state::<StateRuntime>()
                        .mutate(&app, |state| state.focus.minutes = min);
                    if !inner.running && inner.paused_ms == 0 {
                        inner.total_ms = u64::from(min) * MINUTES_MS;
                    }
                    dirty = true;
                }
            }
            drop(inner);
            drop(runtime);
        }

        // Completion: the wall clock ran past the end of a running session.
        let runtime = app.state::<FocusRuntime>();
        let mut inner = runtime.inner.lock().expect("focus inner mutex");
        if inner.running && inner.end_at_ms <= now_ms() && announced_end != inner.end_at_ms {
            announced_end = inner.end_at_ms;
            complete(&app, &mut inner);
            dirty = true;
            last_second = None;
        }

        // Publish on change; while a session runs, one update per visible
        // second keeps listeners honest without flooding the bridge.
        let visible_second = if inner.running {
            Some(inner.end_at_ms.saturating_sub(now_ms()) / 1_000)
        } else {
            None
        };
        if dirty || visible_second != last_second {
            last_second = visible_second;
            let state = wire_state(&app, &inner);
            drop(inner);
            drop(runtime);
            let _ = app.emit("focus:update", state);
        }

        thread::sleep(Duration::from_millis(TICK_MS));
    }
}

/// A session just ended: count focus completions, hand over to the break,
/// notify and tell the frontend to chime.
fn complete(app: &AppHandle, inner: &mut FocusInner) {
    let finished_kind = inner.kind.clone();
    inner.running = false;
    inner.end_at_ms = 0;
    inner.paused_ms = 0;

    if finished_kind == "focus" {
        app.state::<StateRuntime>()
            .mutate(app, |state| state.focus.completed_today += 1);

        // Day Sheet: credit the planned session length to the sheet day
        // the completion lands in.
        app.state::<crate::state::daysheet::DaySheetRuntime>()
            .record_focus(app, now_ms() as i64, inner.total_ms);

        let _ = app.emit("focus:completed", finished_kind);
        let _ = app
            .notification()
            .builder()
            .title("Miro · Deep work")
            .body("Focus session complete — take a break.")
            .show();

        // Hand over to the break the round just earned.
        let long = inner.round % ROUNDS_TOTAL == 0;
        let minutes = if long {
            LONG_BREAK_MIN
        } else {
            SHORT_BREAK_MIN
        };
        inner.kind = String::from(if long { "long" } else { "short" });
        inner.running = true;
        inner.end_at_ms = now_ms() + minutes * MINUTES_MS;
        inner.total_ms = minutes * MINUTES_MS;
    } else {
        let _ = app.emit("focus:completed", finished_kind);
        let _ = app
            .notification()
            .builder()
            .title("Miro · Deep work")
            .body("Break's over — ready for the next round.")
            .show();

        if inner.kind == "long" {
            inner.round = 1;
        } else if inner.round < ROUNDS_TOTAL {
            inner.round += 1;
        }
        inner.kind = String::from("focus");
        inner.total_ms = saved_minutes(app) as u64 * MINUTES_MS;
    }
}

pub fn wire_state(app: &AppHandle, inner: &FocusInner) -> FocusState {
    let completed_today = app
        .state::<StateRuntime>()
        .inner
        .lock()
        .expect("state mutex")
        .focus
        .completed_today;
    FocusState {
        running: inner.running,
        kind: inner.kind.clone(),
        round: inner.round,
        rounds_total: ROUNDS_TOTAL,
        end_at_ms: inner.end_at_ms,
        paused_ms: inner.paused_ms,
        total_ms: inner.total_ms,
        minutes: saved_minutes(app),
        completed_today,
    }
}
