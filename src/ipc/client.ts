import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";

import {
  createMockSnapshot,
  mockCleanupScan,
  mockDaySheetState,
  mockRulesGet,
  mockRulesSet,
  mockSorterAuto,
  mockSorterApply,
  mockSorterScan,
  mockSorterSettings,
  mockSorterState,
  mockSorterUndo,
  mockUsageSettings,
} from "./mock";
import type {
  AppSnapshot,
  BluetoothState,
  DaySheetSettings,
  DaySheetState,
  FocusState,
  MediaAction,
  MediaState,
  NotchPrefs,
  NotchState,
  PowerState,
  Settings,
  CleanupResult,
  ShelfItem,
  SorterApplyResult,
  SorterAutoEvent,
  SorterHistoryRow,
  SorterPlanRow,
  SorterScanResult,
  SorterSettings,
  SorterState,
  UserRule,
  SystemState,
  TodoItem,
  UsageSettings,
  UsageState,
  VolumeState,
  WaterState,
  WifiState,
} from "./types";

function hasTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export const isTauri = hasTauri();

export async function getAppSnapshot(): Promise<AppSnapshot> {
  if (!isTauri) return createMockSnapshot();

  try {
    return await invoke<AppSnapshot>("app_snapshot");
  } catch (error) {
    if (import.meta.env.DEV) {
      console.warn("[miro] app_snapshot failed, using preview data", error);
      return createMockSnapshot();
    }
    throw error;
  }
}

export function onNotchState(
  handler: (state: NotchState) => void,
): Promise<UnlistenFn> {
  if (!isTauri) return Promise.resolve(() => {});
  return listen<NotchState>("notch:state", (event) => handler(event.payload));
}

export function onMediaUpdate(
  handler: (state: MediaState | null) => void,
): Promise<UnlistenFn> {
  if (!isTauri) return Promise.resolve(() => {});
  return listen<MediaState | null>("media:update", (event) =>
    handler(event.payload),
  );
}

export function onLyricsUpdate(
  handler: (state: AppSnapshot["lyrics"]) => void,
): Promise<UnlistenFn> {
  if (!isTauri) return Promise.resolve(() => {});
  return listen<AppSnapshot["lyrics"]>("lyrics:update", (event) =>
    handler(event.payload),
  );
}

export function onFocusUpdate(
  handler: (state: FocusState) => void,
): Promise<UnlistenFn> {
  if (!isTauri) return Promise.resolve(() => {});
  return listen<FocusState>("focus:update", (event) =>
    handler(event.payload),
  );
}

export function onWaterUpdate(
  handler: (state: WaterState) => void,
): Promise<UnlistenFn> {
  if (!isTauri) return Promise.resolve(() => {});
  return listen<WaterState>("water:update", (event) =>
    handler(event.payload),
  );
}

export function onShelfUpdate(
  handler: (state: ShelfItem[]) => void,
): Promise<UnlistenFn> {
  if (!isTauri) return Promise.resolve(() => {});
  return listen<ShelfItem[]>("shelf:update", (event) =>
    handler(event.payload),
  );
}

export function onTodoUpdate(
  handler: (state: TodoItem[]) => void,
): Promise<UnlistenFn> {
  if (!isTauri) return Promise.resolve(() => {});
  return listen<TodoItem[]>("todo:update", (event) => handler(event.payload));
}

export function onSettingsUpdate(
  handler: (state: Settings) => void,
): Promise<UnlistenFn> {
  if (!isTauri) return Promise.resolve(() => {});
  return listen<Settings>("settings:update", (event) =>
    handler(event.payload),
  );
}

export function onUsageUpdate(
  handler: (state: UsageState) => void,
): Promise<UnlistenFn> {
  if (!isTauri) return Promise.resolve(() => {});
  return listen<UsageState>("usage:update", (event) =>
    handler(event.payload),
  );
}

export function onSystemUpdate(
  handler: (state: SystemState) => void,
): Promise<UnlistenFn> {
  if (!isTauri) return Promise.resolve(() => {});
  return listen<SystemState>("system:update", (event) =>
    handler(event.payload),
  );
}

export function onPowerUpdate(
  handler: (state: PowerState) => void,
): Promise<UnlistenFn> {
  if (!isTauri) return Promise.resolve(() => {});
  return listen<PowerState>("power:update", (event) => handler(event.payload));
}

export function onBluetoothUpdate(
  handler: (state: BluetoothState) => void,
): Promise<UnlistenFn> {
  if (!isTauri) return Promise.resolve(() => {});
  return listen<BluetoothState>("bluetooth:update", (event) =>
    handler(event.payload),
  );
}

export function onVolumeUpdate(
  handler: (state: VolumeState) => void,
): Promise<UnlistenFn> {
  if (!isTauri) return Promise.resolve(() => {});
  return listen<VolumeState>("volume:update", (event) => handler(event.payload));
}

/** State-only volume change (the default output switched), never a HUD event. */
export function onVolumeSync(
  handler: (state: VolumeState) => void,
): Promise<UnlistenFn> {
  if (!isTauri) return Promise.resolve(() => {});
  return listen<VolumeState>("volume:sync", (event) => handler(event.payload));
}

export function onWifiUpdate(
  handler: (state: WifiState) => void,
): Promise<UnlistenFn> {
  if (!isTauri) return Promise.resolve(() => {});
  return listen<WifiState>("wifi:update", (event) => handler(event.payload));
}

/** The focus thread fired a session-complete chime. Payload: the kind that ended. */
export function onFocusCompleted(
  handler: (kind: string) => void,
): Promise<UnlistenFn> {
  if (!isTauri) return Promise.resolve(() => {});
  return listen<string>("focus:completed", (event) => handler(event.payload));
}

export async function getUsageSettings(): Promise<UsageSettings> {
  if (!isTauri) return mockUsageSettings();
  return invoke<UsageSettings>("usage_settings_get");
}

export async function setUsageSettings(settings: UsageSettings): Promise<void> {
  if (!isTauri) return;
  await invoke("usage_settings_set", { settings });
}

export async function getDaySheet(): Promise<DaySheetState> {
  if (!isTauri) return mockDaySheetState();
  return invoke<DaySheetState>("day_sheet_get");
}

export async function dismissDaySheet(): Promise<DaySheetState> {
  if (!isTauri) return mockDaySheetState(null);
  return invoke<DaySheetState>("day_sheet_dismiss");
}

export async function setDaySheetSettings(
  settings: DaySheetSettings,
): Promise<DaySheetState> {
  if (!isTauri) return mockDaySheetState(undefined, settings);
  return invoke<DaySheetState>("day_sheet_settings_set", { settings });
}

export function onDaySheetUpdate(
  handler: (state: DaySheetState) => void,
): Promise<UnlistenFn> {
  if (!isTauri) return Promise.resolve(() => {});
  return listen<DaySheetState>("daysheet:update", (event) => handler(event.payload));
}

/* Preview sources for the System page and transient states live in mock.ts;
   the Tauri versions arrive as events from the Rust threads. */

export {
  mockSystemState,
  mockPowerState,
  mockBluetoothState,
  mockWifiState,
  driftSystemState,
} from "./mock";

/**
 * Frontend → YouTube. Best-effort: the Rust side commands the live SMTC
 * session (seek via `TryChangePlaybackPositionAsync`), and the next
 * `media:update` reports what actually happened.
 */
export async function controlMedia(
  action: MediaAction | "seek",
  targetMs?: number,
): Promise<void> {
  if (!isTauri) return;
  // The scrubber derives its target from a pixel ratio, so it arrives
  // fractional and sometimes negative. The Rust command takes a whole,
  // non-negative millisecond count and rejects the whole invoke otherwise —
  // the UI still paints, so the bug looks like a dead scrubber. Round at the
  // one boundary every caller crosses.
  const target =
    targetMs === undefined ? undefined : Math.max(0, Math.round(targetMs));
  try {
    await invoke("media_control", { action, targetMs: target });
  } catch (error) {
    console.error("[media] command failed", action, error);
  }
}

/** Click-to-expand: the machine jumps to expanded and hover flow resumes. */
export async function notchExpand(source = "unknown"): Promise<void> {
  if (!isTauri) return;
  await invoke("notch_expand", { source });
}

/** Dismiss-to-idle: after a card closes, sink back to the resting sliver. */
export async function notchCollapse(source = "unknown"): Promise<void> {
  if (!isTauri) return;
  await invoke("notch_collapse", { source });
}

/**
 * Rise from the silver sliver and hold the collapsed pill for `holdMs`.
 * The transient cards are drawn inside the fixed window, so without this
 * they have no room above the 4px sliver. Every show extends the hold.
 */
export async function notchFlash(holdMs: number): Promise<void> {
  if (!isTauri) return;
  await invoke("notch_flash", { holdMs: Math.round(holdMs) });
}

/** Report the shell size at spring rest so the native clip can follow a shrink. */
export async function notchShellSettled(widthPx: number, heightPx: number): Promise<void> {
  if (!isTauri) return;
  await invoke("notch_shell_settled", {
    width: Math.round(widthPx),
    height: Math.round(heightPx),
  });
}

/** Session prefs from Settings: fullscreen hiding + the auto-hide delay. */
export async function notchPrefsSet(
  hideOnFullscreen: boolean,
  autoHideDelayMs: number,
): Promise<void> {
  if (!isTauri) return;
  await invoke("notch_prefs_set", { hideOnFullscreen, autoHideDelayMs });
}

/** The live session prefs, read back by the Settings page. */
export async function notchPrefsGet(): Promise<NotchPrefs | null> {
  if (!isTauri) return null;
  return invoke<NotchPrefs>("notch_prefs_get");
}

/**
 * Typing mode: while a notch input is active the Rust machine holds the
 * expanded phase against the mouse leaving and lets the window take the
 * keyboard; on blur it releases both. `notch_typing` on the Rust side.
 */
export async function notchTyping(
  active: boolean,
  source = "unknown",
): Promise<void> {
  if (!isTauri) return;
  try {
    await invoke("notch_typing", { active, source });
  } catch (error) {
    if (import.meta.env.DEV) {
      console.warn("[miro] notch_typing failed", error);
    }
  }
}

/**
 * The ask card's own height: the notch grows to the card instead of clipping
 * its footer. `null` when the card closes hands the notch back its fixed
 * expanded height. `notch_card_height` on the Rust side.
 */
export async function notchCardHeight(height: number | null): Promise<void> {
  if (!isTauri) return;
  try {
    await invoke("notch_card_height", { height });
  } catch (error) {
    if (import.meta.env.DEV) {
      console.warn("[miro] notch_card_height failed", error);
    }
  }
}

/* ── board layouts ── */

/** What a layout did: panes asked for, windows found, windows moved.
 * `unfit` names apps whose minimum size still exceeds their cell after the
 * grid was adjusted — they may overlap a neighbour. */
export type LayoutApplyOutcome = {
  panes: number;
  found: number;
  moved: number;
  unfit?: string[];
};

export type LayoutPlacementDebug = {
  index: number;
  hwnd: number;
  title: string;
  target: { left: number; top: number; right: number; bottom: number };
  actual: { left: number; top: number; right: number; bottom: number };
  resized: boolean;
};

export type LayoutApplyDebugOutcome = LayoutApplyOutcome & {
  placements: LayoutPlacementDebug[];
};

/**
 * Hand the picked layout to the Rust side: the number (1–8) and its row
 * structure. `layout_apply` on the Rust side. The outcome comes back so the
 * picker can report it; a real failure throws, so nothing fails in silence.
 */
export async function applyLayout(
  layout: { x: number; y: number; w: number; h: number }[],
  gap: number = 8,
): Promise<LayoutApplyOutcome> {
  if (!isTauri) {
    throw new Error("Layouts work only in the Miro app.");
  }
  return invoke<LayoutApplyOutcome>("layout_apply", { layout, gap });
}

/** Debug variant: also returns each window's target and actual rect. */
export async function applyLayoutDebug(
  layout: { x: number; y: number; w: number; h: number }[],
  gap: number = 8,
): Promise<LayoutApplyDebugOutcome> {
  if (!isTauri) {
    throw new Error("Layouts work only in the Miro app.");
  }
  return invoke<LayoutApplyDebugOutcome>("layout_apply_debug", { layout, gap });
}

/** Restore windows to their pre-tiling state. */
export async function restoreLayout(): Promise<number> {
  if (!isTauri) return 0;
  return invoke<number>("layout_restore");
}

/* ── open windows (layout picker shelf) ── */

/** One open window, in the z-order the tiling engine sees. */
export type OpenWindow = {
  hwnd: number;
  title: string;
  process: string;
  minimized: boolean;
};

/** List the open windows for the shelf. Empty outside the app. */
export async function listWindows(): Promise<OpenWindow[]> {
  if (!isTauri) return [];
  return invoke<OpenWindow[]>("windows_list");
}

/** Bring one shelf window to the front. */
export async function focusWindow(hwnd: number): Promise<void> {
  if (!isTauri) return;
  await invoke("window_focus", { hwnd });
}

/** Raise one window without taking focus, so shelf order stays the slot order. */
export async function raiseWindow(hwnd: number): Promise<void> {
  if (!isTauri) return;
  await invoke("window_raise", { hwnd });
}

/* ── master volume ── */

export async function setVolume(percent: number): Promise<void> {
  if (!isTauri) return;
  await invoke("volume_set", { percent: Math.round(percent) });
}

export async function toggleMute(): Promise<void> {
  if (!isTauri) return;
  await invoke("volume_toggle_mute");
}

export async function setMuted(muted: boolean): Promise<void> {
  if (!isTauri) return;
  await invoke("volume_set_mute", { muted });
}

export async function getVolume(): Promise<VolumeState> {
  if (!isTauri) return { volume: 42, muted: false };
  return invoke<VolumeState>("volume_get");
}

/* ── deep work ── */

export async function focusStart(minutes: number): Promise<void> {
  if (!isTauri) return;
  await invoke("focus_start", { minutes });
}

export async function focusPause(): Promise<void> {
  if (!isTauri) return;
  await invoke("focus_pause");
}

export async function focusResume(): Promise<void> {
  if (!isTauri) return;
  await invoke("focus_resume");
}

export async function focusStop(): Promise<void> {
  if (!isTauri) return;
  await invoke("focus_stop");
}

/** Remember the chosen length without starting a session. */
export async function focusSetMinutes(minutes: number): Promise<void> {
  if (!isTauri) return;
  await invoke("focus_set_minutes", { minutes });
}

/* ── to-do ── */

export async function todoAdd(title: string): Promise<void> {
  if (!isTauri) return;
  await invoke("todo_add", { title });
}

export async function todoToggle(id: string): Promise<void> {
  if (!isTauri) return;
  await invoke("todo_toggle", { id });
}

export async function todoDelete(id: string): Promise<void> {
  if (!isTauri) return;
  await invoke("todo_delete", { id });
}

export async function todoRename(id: string, title: string): Promise<void> {
  if (!isTauri) return;
  await invoke("todo_rename", { id, title });
}

/* ── water ── */

/** Goal in millilitres; Rust clamps to 500–10 000. */
export async function waterSetGoal(goalMl: number): Promise<void> {
  if (!isTauri) return;
  await invoke("water_set_goal", { goalMl: Math.round(goalMl) });
}

export async function waterAdd(ml: number): Promise<void> {
  if (!isTauri) return;
  await invoke("water_add", { ml: Math.round(ml) });
}

export async function waterUndo(): Promise<void> {
  if (!isTauri) return;
  await invoke("water_undo");
}

/* ── shelf ── */

export async function shelfAdd(paths: string[]): Promise<void> {
  if (!isTauri) return;
  await invoke("shelf_add", { paths });
}

export async function shelfRemove(id: string): Promise<void> {
  if (!isTauri) return;
  await invoke("shelf_remove", { id });
}

export async function shelfClear(): Promise<void> {
  if (!isTauri) return;
  await invoke("shelf_clear");
}

export async function shelfRefresh(): Promise<void> {
  if (!isTauri) return;
  await invoke("shelf_refresh");
}

export async function shelfOpen(path: string, reveal = false): Promise<void> {
  if (!isTauri) return;
  try {
    await invoke("shelf_open", { path, reveal });
  } catch (error) {
    if (import.meta.env.DEV) console.warn("[miro] shelf_open failed", error);
  }
}

/**
 * The OS drag-and-drop stream: `enter` (a drag is over the notch — the
 * machine switches to the shelf page), `drop` (paths land), `leave`.
 * Returns an unlisten function; a no-op outside Tauri.
 */
export async function onDragDrop(
  handlers: {
    onEnter: () => void;
    onDrop: (paths: string[]) => void;
    onLeave: () => void;
  },
): Promise<UnlistenFn> {
  if (!isTauri) return () => {};
  return getCurrentWebview().onDragDropEvent((event) => {
    if (event.payload.type === "enter") handlers.onEnter();
    else if (event.payload.type === "drop") handlers.onDrop(event.payload.paths);
    else if (event.payload.type === "leave") handlers.onLeave();
  });
}

/* -- sorter --
   Offline and rule-based: scan is preview-only, apply moves exactly the
   rows the user checked, undo puts them back from SQLite history. */

export async function sorterScan(folder: string): Promise<SorterScanResult> {
  if (!isTauri) return mockSorterScan(folder);
  return invoke<SorterScanResult>("sorter_scan", { folder });
}

export async function sorterApply(rows: SorterPlanRow[]): Promise<SorterApplyResult> {
  if (!isTauri) return mockSorterApply(rows);
  return invoke<SorterApplyResult>("sorter_apply", { rows });
}

export async function sorterUndo(opts: {
  batchId?: string;
  oldPath?: string;
} = {}): Promise<string[]> {
  if (!isTauri) return mockSorterUndo();
  return invoke<string[]>("sorter_undo", {
    batchId: opts.batchId ?? null,
    oldPath: opts.oldPath ?? null,
  });
}

export async function sorterHistory(): Promise<SorterHistoryRow[]> {
  if (!isTauri) return [];
  return invoke<SorterHistoryRow[]>("sorter_history");
}

export async function sorterState(): Promise<SorterState> {
  if (!isTauri) return mockSorterState();
  return invoke<SorterState>("sorter_state");
}

export async function sorterSettingsGet(): Promise<SorterSettings> {
  if (!isTauri) return mockSorterSettings();
  return invoke<SorterSettings>("sorter_settings_get");
}

export async function sorterSettingsSet(settings: SorterSettings): Promise<void> {
  if (!isTauri) return;
  await invoke("sorter_settings_set", { settings });
}

export async function sorterCloseReview(): Promise<void> {
  if (!isTauri) {
    window.close();
    return;
  }
  await invoke("sorter_close_review");
}

/** Open the standalone review window (Tauri), or the same route in a tab. */
export async function sorterOpenReview(tab?: "sort" | "cleanup" | "rules"): Promise<void> {
  if (!isTauri) {
    window.open(`?view=sorter-review${tab && tab !== "sort" ? `&tab=${tab}` : ""}`, "_blank");
    return;
  }
  await invoke("sorter_open_review", { tab: tab ?? null });
}

export async function sorterCleanupScan(folder: string): Promise<CleanupResult> {
  if (!isTauri) return mockCleanupScan(folder);
  return invoke<CleanupResult>("sorter_cleanup_scan", { folder });
}

export async function sorterRulesGet(): Promise<UserRule[]> {
  if (!isTauri) return mockRulesGet();
  return invoke<UserRule[]>("sorter_rules_get");
}

/** Save user rules. The Rust side validates and rejects invalid rules with
 *  a plain-language reason; nothing is written on rejection. */
export async function sorterRulesSet(rules: UserRule[]): Promise<void> {
  if (!isTauri) {
    mockRulesSet(rules);
    return;
  }
  await invoke("sorter_rules_set", { rules });
}

/** The Phase 2 watcher reports each auto-move here; the transient card
 *  (not the page) is what plays it, and only while the notch is shown. */
export function onSorterAutoSorted(
  handler: (event: SorterAutoEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauri) return Promise.resolve(() => {});
  return listen<SorterAutoEvent>("sorter:auto-sorted", (event) => handler(event.payload));
}

/** The review window is created once at startup; opening it emits this so
 *  the mounted page switches to the requested tab and rescans from disk. */
export function onSorterReviewOpen(
  handler: (tab: "sort" | "cleanup" | "rules") => void,
): Promise<UnlistenFn> {
  if (!isTauri) return Promise.resolve(() => {});
  return listen<"sort" | "cleanup" | "rules">("sorter:open-review", (event) =>
    handler(event.payload),
  );
}

/** Turn the watcher on/off and set its folders. Persists both sides. */
export async function sorterWatcherSet(
  enabled: boolean,
  folders: string[],
): Promise<void> {
  if (!isTauri) {
    mockSorterAuto.enabled = enabled;
    mockSorterAuto.folders = folders;
    return;
  }
  await invoke("sorter_watcher_set", { enabled, folders });
}
