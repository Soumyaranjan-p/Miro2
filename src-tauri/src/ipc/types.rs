use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::app::hover::NotchPhase;

#[derive(Clone, Serialize)]
pub struct NotchState {
    pub phase: NotchPhase,
}

/// Mirrors `NotchPrefs` in `src/ipc/types.ts`.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotchPrefsState {
    pub hide_on_fullscreen: bool,
    pub auto_hide_delay_ms: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotchSnapshot {
    pub phase: NotchPhase,
    pub page: String,
    pub pages_order: Vec<String>,
    pub pages_hidden: Vec<String>,
    pub minimal: bool,
    pub show_clock_date: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsState {
    pub theme: String,
    pub language: String,
    pub start_with_windows: bool,
    pub hide_on_fullscreen: bool,
    pub expand_delay_ms: u64,
    pub collapse_delay_ms: u64,
}

/// Mirrors `MediaState` in `src/ipc/types.ts` field for field.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaState {
    pub session_id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_ms: u64,
    pub position_ms: u64,
    pub playing: bool,
    pub artwork_url: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricLine {
    pub at_ms: u64,
    pub text: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsState {
    pub track_key: Option<String>,
    pub status: String,
    pub lines: Vec<LyricLine>,
    pub active_index: u32,
}

/// The focus timer counts from timestamps: `end_at_ms` is the wall-clock
/// moment the running session ends, so throttling and PC sleep stay honest.
/// While paused, `paused_ms` holds the remaining time instead.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusState {
    pub running: bool,
    pub kind: String,
    pub round: u32,
    pub rounds_total: u32,
    pub end_at_ms: u64,
    pub paused_ms: u64,
    pub total_ms: u64,
    pub minutes: u32,
    pub completed_today: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaterEntry {
    pub at_ms: u64,
    pub ml: u32,
}

/// `goal_ml: None` = the user has not set a goal yet; the UI shows the goal
/// prompt instead of a silent default.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaterState {
    pub goal_ml: Option<u32>,
    pub bottle_ml: u32,
    pub today_ml: u32,
    pub entries: Vec<WaterEntry>,
    pub active_from: String,
    pub active_to: String,
}

/// What a shelf tile holds. Serialized lowercase to match the frontend's
/// `ShelfKind` union; an older state file without a kind loads as `File`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShelfKind {
    #[default]
    File,
    Dir,
    Link,
    Text,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShelfItem {
    pub id: String,
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub size_bytes: Option<u64>,
    pub added_at: u64,
    /// Computed at read time; a file that moved or vanished stays on the
    /// shelf, dimmed, until the user removes it.
    pub exists: bool,
    /// A file, a folder, a link or a text note.
    #[serde(default)]
    pub kind: ShelfKind,
    /// The payload of a link or text item.
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TodoItem {
    pub id: String,
    pub title: String,
    pub done: bool,
    pub due_at: Option<u64>,
    /// Sheet day (`YYYY-MM-DD`, Day Sheet cutoff) the task was completed
    /// on, so reopening it subtracts from the right day. `None` while open
    /// and for items completed before the Day Sheet log existed.
    #[serde(default)]
    pub completed_sheet_day: Option<String>,
}

/// Master audio output level, polled from Core Audio.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VolumeState {
    /// 0–100.
    pub volume: u32,
    pub muted: bool,
}

/// The joined Wi-Fi network, polled from the WinRT connectivity stack.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WifiState {
    pub connected: bool,
    /// The network's name; null while no Wi-Fi network is joined, or when
    /// Windows withholds the name.
    pub ssid: Option<String>,
}

/// Mirrors `AppSnapshot` in `src/ipc/types.ts`.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSnapshot {
    pub version: u8,
    pub notch: NotchSnapshot,
    pub settings: SettingsState,
    pub media: Option<MediaState>,
    pub lyrics: LyricsState,
    pub focus: FocusState,
    pub water: WaterState,
    pub shelf: Vec<ShelfItem>,
    pub todo: Vec<TodoItem>,
    pub volume: VolumeState,
}

const PAGES: [&str; 8] = [
    "music",
    "widgets",
    "usage",
    "focus",
    "water",
    "shelf",
    "todo",
    "settings",
];

/// The first snapshot the frontend asks for. The persisted state fills the
/// mutable blocks; everything else starts from a sensible, empty state.
pub fn build_snapshot(
    phase: NotchPhase,
    persisted: &crate::state::PersistedState,
    focus: FocusState,
    volume: VolumeState,
    lyrics: LyricsState,
) -> AppSnapshot {
    AppSnapshot {
        version: 1,
        notch: NotchSnapshot {
            phase,
            page: String::from("music"),
            pages_order: PAGES.iter().map(|page| String::from(*page)).collect(),
            pages_hidden: Vec::new(),
            minimal: false,
            show_clock_date: true,
        },
        settings: SettingsState {
            theme: String::from("system"),
            language: String::from("en"),
            start_with_windows: false,
            hide_on_fullscreen: true,
            expand_delay_ms: 140,
            collapse_delay_ms: 320,
        },
        media: None,
        lyrics,
        focus,
        water: crate::state::water::water_state(&persisted.water),
        shelf: persisted.shelf.clone(),
        todo: persisted.todo.clone(),
        volume,
    }
}

/// Mirrors `SystemState` in `src/ipc/types.ts`. Instantaneous values; the
/// frontend smooths the meters.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemState {
    pub cpu_percent: f32,
    pub ram_used_bytes: u64,
    pub ram_total_bytes: u64,
    pub disk_used_bytes: u64,
    pub disk_total_bytes: u64,
}

/// Mirrors `PowerState` in `src/ipc/types.ts`.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PowerState {
    pub charging: bool,
    pub battery_percent: Option<u32>,
}

/// Mirrors `BluetoothDeviceState` in `src/ipc/types.ts`.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BluetoothDeviceState {
    pub id: String,
    pub name: String,
    pub battery_percent: Option<u32>,
    pub connected: bool,
}

/// Mirrors `BluetoothState` in `src/ipc/types.ts`.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BluetoothState {
    pub devices: Vec<BluetoothDeviceState>,
}

/// One measured window of a provider ("Current session", "Today", ...).
/// Mirrors `UsageWindow` in `src/ipc/types.ts`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageWindow {
    pub label: String,
    pub used: u64,
    pub limit: u64,
    pub percent: f64,
    /// RFC 3339 local time; empty when the window never resets.
    pub resets_at: String,
}

/// Mirrors `ProviderUsage` in `src/ipc/types.ts`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderUsage {
    pub id: String,
    /// The tool's local data exists on this machine. Read by the frontend,
    /// which decides whether a ring shows at all.
    #[allow(dead_code)]
    pub present: bool,
    /// The user enabled it in the dock settings.
    #[allow(dead_code)]
    pub enabled: bool,
    pub windows: Vec<UsageWindow>,
}

/// Mirrors `UsageState` in `src/ipc/types.ts`.
#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UsageState {
    pub providers: Vec<ProviderUsage>,
}

/// Per-provider dock settings. Mirrors `ProviderSetting` in `src/ipc/types.ts`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProviderSetting {
    pub enabled: bool,
    pub limit_override: Option<u64>,
}

impl Default for ProviderSetting {
    fn default() -> Self {
        Self {
            enabled: true,
            limit_override: None,
        }
    }
}

/// Mirrors `UsageSettings` in `src/ipc/types.ts`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UsageSettings {
    pub providers: HashMap<String, ProviderSetting>,
}

impl Default for UsageSettings {
    fn default() -> Self {
        Self {
            providers: HashMap::new(),
        }
    }
}

impl UsageSettings {
    pub fn provider(&self, id: &str) -> ProviderSetting {
        self.providers.get(id).cloned().unwrap_or_default()
    }
}
