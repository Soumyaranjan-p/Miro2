export type PageId =
  | "clock"
  | "music"
  | "widgets"
  | "usage"
  | "focus"
  | "water"
  | "shelf"
  | "todo"
  | "system"
  | "settings";

export type NotchPhase = "sliver" | "collapsed" | "expanded" | "hidden";
export type ThemeMode = "dark" | "light" | "system";
export type Lang = "en" | "id";

/**
 * Mirrors `AppSnapshot` in `src-tauri/src/ipc/types.rs` field for field.
 * The mock backend (`mockBackend.ts`) produces the same shapes in a browser.
 */
export interface AppSnapshot {
  version: 1;
  notch: NotchState;
  settings: Settings;
  media: MediaState | null;
  lyrics: LyricsState;
  focus: FocusState;
  water: WaterState;
  shelf: ShelfItem[];
  todo: TodoItem[];
  volume: VolumeState;
}

export interface NotchState {
  phase: NotchPhase;
  page: PageId;
  pagesOrder: PageId[];
  pagesHidden: PageId[];
  minimal: boolean;
  showClockDate: boolean;
}

export interface NotchPrefs {
  hideOnFullscreen: boolean;
  autoHideDelayMs: number;
}

export interface Settings {
  theme: ThemeMode;
  language: Lang;
  startWithWindows: boolean;
  hideOnFullscreen: boolean;
  expandDelayMs: number;
  collapseDelayMs: number;
  /** Collapsed → sliver grace after the mouse leaves. */
  autoHideDelayMs: number;
  /** The soft chime when a deep-work session ends. */
  focusSound: boolean;
}

export interface MediaState {
  sessionId: string;
  title: string;
  artist: string;
  album: string | null;
  durationMs: number;
  positionMs: number;
  playing: boolean;
  artworkUrl: string | null;
}

export interface LyricLine {
  atMs: number;
  text: string;
}

export interface LyricsState {
  trackKey: string | null;
  status: "idle" | "loading" | "ready" | "empty" | "error";
  lines: LyricLine[];
  activeIndex: number;
}

export type FocusKind = "focus" | "short" | "long";

/**
 * The timer counts from timestamps: while running, `endAtMs` is the
 * wall-clock moment the session ends, so remaining time is derived from
 * `endAtMs - now` on every render and stays correct through throttling or
 * a sleeping PC. While paused, `pausedMs` holds the remainder instead.
 */
export interface FocusState {
  running: boolean;
  kind: FocusKind;
  round: number;
  roundsTotal: number;
  /** Epoch ms the running session ends; 0 when idle or paused. */
  endAtMs: number;
  /** Remaining ms while paused; 0 otherwise. */
  pausedMs: number;
  totalMs: number;
  /** The last chosen session length, in minutes. */
  minutes: number;
  completedToday: number;
}

export interface WaterEntry {
  atMs: number;
  ml: number;
}

export interface WaterState {
  /** `null` until the user sets a goal; nothing is applied silently. */
  goalMl: number | null;
  bottleMl: number;
  todayMl: number;
  entries: WaterEntry[];
  activeFrom: string;
  activeTo: string;
}

export type ShelfKind = "file" | "dir" | "link" | "text";

export interface ShelfItem {
  id: string;
  path: string;
  name: string;
  isDir: boolean;
  sizeBytes: number | null;
  addedAt: number;
  /** Re-checked at read time; a vanished file stays on the shelf, dimmed. */
  exists: boolean;
  kind: ShelfKind;
  /** The payload of a link or text item. */
  note: string | null;
}

export interface TodoItem {
  id: string;
  title: string;
  done: boolean;
  dueAt: number | null;
}

/** Master output level, polled from Core Audio. */
export interface VolumeState {
  /** 0–100. */
  volume: number;
  muted: boolean;
}

export type MediaAction = "toggle" | "play" | "pause" | "next" | "previous";

export interface UsageWindow {
  label: string;
  used: number;
  limit: number;
  percent: number;
  /** RFC 3339 local time; empty when the window never resets. */
  resetsAt: string;
}

export interface ProviderUsage {
  id: string;
  /** The tool's local data exists on this machine. */
  present: boolean;
  /** The user enabled it in Settings. */
  enabled: boolean;
  windows: UsageWindow[];
}

export interface UsageState {
  providers: ProviderUsage[];
}

export interface ProviderSetting {
  enabled: boolean;
  limitOverride: number | null;
}

export interface UsageSettings {
  providers: Record<string, ProviderSetting>;
}

/** Live machine readout for the System page. */
export interface SystemState {
  cpuPercent: number;
  ramUsedBytes: number;
  ramTotalBytes: number;
  diskUsedBytes: number;
  diskTotalBytes: number;
}

export interface PowerState {
  /** True while the charger is connected. */
  charging: boolean;
  /** 0-100; null when the machine has no battery (desktop). */
  batteryPercent: number | null;
}

export interface BluetoothDeviceState {
  id: string;
  name: string;
  /** 0-100 when the device reports it; null when it does not. */
  batteryPercent: number | null;
  connected: boolean;
}

export interface BluetoothState {
  devices: BluetoothDeviceState[];
}

/** One coding agent Miro knows how to wire itself into. */
export interface AgentStatus {
  id: string;
  name: string;
  /** The agent's own config exists on this machine (or it is on PATH). */
  installed: boolean;
  /** Miro's hook is in that config right now. */
  wired: boolean;
  /** `connected` | `installed` | `notInstalled` | `limited` | `unsupported`. */
  state: string;
}

/** Mirrors `AgentsState` in `src-tauri/src/agents/install.rs`. */
export interface AgentsState {
  enabled: boolean;
  agents: AgentStatus[];
}
