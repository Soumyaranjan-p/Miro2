export type PageId =
  | "clock"
  | "music"
  | "widgets"
  | "usage"
  | "focus"
  | "water"
  | "shelf"
  | "todo"
  | "sorter"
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
  /** Sheet day the task was completed on (Day Sheet log), null while open. */
  completedSheetDay: string | null;
}

/** Master output level, polled from Core Audio. */
export interface VolumeState {
  /** 0–100. */
  volume: number;
  muted: boolean;
}

/**
 * The Wi-Fi network Miro would report joined. There is no Rust thread yet, so
 * the browser preview supplies one and the app reports null.
 */
export interface WifiState {
  connected: boolean;
  /** The joined network's name; null while no network is joined. */
  ssid: string | null;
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

/** Mirrors `DaySheetSettings` in `src-tauri/src/state/daysheet.rs`. */
export interface DaySheetSettings {
  enabled: boolean;
  /** Local hour the sheet day ends, 0 to 23. */
  cutoffHour: number;
  /** Local `HH:MM` the card is due. */
  showTime: string;
}

/** One agent's token line for one day, in the shared adapter shape. */
export interface TokenEntry {
  user: string;
  /** Display name, e.g. "Claude Code" or "Codex". */
  agent: string;
  /** Model the sessions reported. */
  model: string;
  /** Sheet day, YYYY-MM-DD. */
  date: string;
  input: number;
  output: number;
  cached: number;
  total: number;
}

/** One planned move in a scan preview. Mirrors `PlanRow` in sorter/mod.rs. */
export interface SorterPlanRow {
  id: string;
  oldPath: string;
  oldName: string;
  newName: string;
  folder: string;
  destFolder: string;
  destPath: string;
  docType: string;
  confidence: number;
  needsReview: boolean;
  isDuplicate: boolean;
  duplicateOf: string | null;
  sizeBytes: number;
  modifiedMs: number;
  reason: string;
  /** "sort" or "cleanup" (Phase 3 review-folder move). */
  kind?: string;
}

export interface CleanupGroup {
  id: string;
  label: string;
  rows: SorterPlanRow[];
}

export interface CleanupResult {
  folder: string;
  groups: CleanupGroup[];
}

export type RuleSubfolder = "none" | "year" | "month" | "sender";

/** A plain-language user rule. Mirrors `UserRule` in sorter/rules.rs. */
export interface UserRule {
  id: string;
  name: string;
  keyword: string;
  docType: string;
  folder: string;
  subfolder: RuleSubfolder;
}

export interface SorterScanResult {
  folder: string;
  rows: SorterPlanRow[];
  skipped: number;
  needsReview: number;
}

export interface SorterApplyResult {
  batchId: string;
  moved: SorterPlanRow[];
  errors: string[];
}

export interface SorterHistoryRow {
  id: number;
  batchId: string;
  oldPath: string;
  newPath: string;
  folder: string;
  docType: string;
  kind: string;
  tsMs: number;
  undone: boolean;
}

export interface SorterState {
  folder: string | null;
  autoSort: boolean;
  watchedFolders: string[];
  lastBatchId: string | null;
  lastBatchCount: number;
  totalMoved: number;
  needsReview: SorterPlanRow[];
}

/** Payload of the `sorter:auto-sorted` event (Phase 2 watcher). */
export interface SorterAutoEvent {
  oldPath: string;
  newPath: string;
  newName: string;
  folder: string;
  batchId: string;
}

export interface SorterSettings {
  folder: string | null;
  companies: string[];
  autoSort: boolean;
  watchedFolders: string[];
}

/** One agent and model line on the Day Sheet card. */
export interface DaySheetTokenLine {
  user: string;
  agent: string;
  model: string;
  input: number;
  output: number;
  cached: number;
  total: number;
}

/** Per-metric 7-day averages; null hides that metric's comparison. */
export interface DaySheetAverages {
  focusMs: number | null;
  focusRounds: number | null;
  waterMl: number | null;
  tasksDone: number | null;
  /** Combined daily total across agents. */
  tokenTotal: number | null;
  tracksPlayed: number | null;
}

/** One sheet day as the card renders it. Null metric means unknown. */
export interface DaySheetCard {
  date: string;
  isCurrentDay: boolean;
  focusMs: number | null;
  focusRounds: number | null;
  waterMl: number | null;
  tasksDone: number | null;
  tasksTotal: number | null;
  /** One line per agent and model that reported tokens, largest first. */
  tokens: DaySheetTokenLine[];
  /** Combined daily total across every agent; null when none reported. */
  tokenTotal: number | null;
  /** Detected agents that do not expose token data. */
  tokensUnavailable: string[];
  tracksPlayed: number | null;
  averages: DaySheetAverages;
  consistencyActive: number;
  consistencyTotal: number;
  /** One entry per counted day, oldest first (drawn as dots). */
  consistencyDays: boolean[];
}

export interface DaySheetState {
  settings: DaySheetSettings;
  card: DaySheetCard | null;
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
