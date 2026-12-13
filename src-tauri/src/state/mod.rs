//! Persisted app state: to-do items, water intake, shelf items and the deep
//! work counter. One JSON file in the app data dir, written with the same
//! write-then-rename guard the usage settings use.
//!
//! Every mutation goes through a command, updates the in-memory copy under a
//! mutex, saves the file and emits the matching `*:update` event, so all open
//! surfaces agree. Day-scoped values (water intake, focus sessions) roll over
//! when the local date changes — the goal survives, today's numbers reset.

pub mod daysheet;
pub mod focus;
pub mod water;

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use chrono::Local;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::ipc::types::{ShelfItem, TodoItem};
use focus::FocusPersist;
use water::WaterPersist;

/// The shape on disk. New fields must carry `#[serde(default)]` so a file
/// from an older build still loads.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PersistedState {
    pub todo: Vec<TodoItem>,
    pub water: WaterPersist,
    pub shelf: Vec<ShelfItem>,
    pub focus: FocusPersist,
}

impl Default for PersistedState {
    fn default() -> Self {
        Self {
            todo: Vec::new(),
            water: WaterPersist::default(),
            shelf: Vec::new(),
            focus: FocusPersist::default(),
        }
    }
}

impl PersistedState {
    /// Fold today's date into the day-scoped blocks; `true` when something
    /// actually rolled over.
    fn roll_day(&mut self) -> bool {
        let today = Local::now().format("%Y-%m-%d").to_string();
        let mut changed = false;
        if self.water.day != today {
            self.water.day = today.clone();
            self.water.today_ml = 0;
            self.water.entries.clear();
            changed = true;
        }
        if self.focus.day != today {
            self.focus.day = today;
            self.focus.completed_today = 0;
            changed = true;
        }
        changed
    }
}

pub fn state_path(app: &tauri::AppHandle) -> Option<PathBuf> {
    app.path()
        .app_data_dir()
        .ok()
        .map(|dir| dir.join("state.json"))
}

pub fn load(app: &tauri::AppHandle) -> PersistedState {
    let Some(path) = state_path(app) else {
        return PersistedState::default();
    };

    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .map(|mut state: PersistedState| {
            state.roll_day();
            state
        })
        .unwrap_or_default()
}

pub fn save(app: &tauri::AppHandle, state: &PersistedState) -> Result<(), String> {
    let Some(path) = state_path(app) else {
        return Err(String::from("no app data dir"));
    };

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }

    // Write-then-rename: a crash mid-write must not lose the state.
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(state).map_err(|error| error.to_string())?;
    fs::write(&tmp, text).map_err(|error| error.to_string())?;
    fs::rename(&tmp, &path).map_err(|error| error.to_string())?;
    Ok(())
}

/// Managed handle: the commands read and mutate through it; the focus thread
/// bumps the session counter through it.
pub struct StateRuntime {
    pub inner: Mutex<PersistedState>,
}

impl StateRuntime {
    /// Read a clone with today's rollover applied. `rolled` is `true` when
    /// the date just changed, so callers can emit extra updates.
    pub fn snapshot(&self, app: &AppHandle) -> (PersistedState, bool) {
        let mut rolled = false;
        let state = {
            let mut inner = self.inner.lock().expect("state mutex");
            rolled = inner.roll_day();
            inner.clone()
        };
        if rolled {
            let _ = save(app, &state);
            let _ = app.emit("water:update", water::water_state(&state.water));
            // The session counter rolled to zero; the focus page needs the
            // live timer with the fresh count, not a bare stats block.
            let live = app
                .state::<crate::focus::FocusRuntime>()
                .live(app);
            let _ = app.emit("focus:update", live);
        }
        (state, rolled)
    }

    pub fn mutate(&self, app: &tauri::AppHandle, change: impl FnOnce(&mut PersistedState)) {
        let state = {
            let mut inner = self.inner.lock().expect("state mutex");
            change(&mut inner);
            inner.clone()
        };
        if let Err(error) = save(app, &state) {
            eprintln!("[state] save failed: {error}");
        }
    }
}
