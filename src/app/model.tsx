import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";

import {
  getAppSnapshot,
  controlMedia,
  dismissDaySheet,
  driftSystemState,
  focusPause,
  focusResume,
  focusSetMinutes,
  focusStart,
  focusStop,
  getDaySheet,
  isTauri,
  mockBluetoothState,
  mockPowerState,
  mockWifiState,
  mockSystemState,
  notchCollapse,
  notchExpand,
  notchTyping,
  onBluetoothUpdate,
  onDaySheetUpdate,
  onFocusCompleted,
  onFocusUpdate,
  onLyricsUpdate,
  onMediaUpdate,
  onNotchState,
  onPowerUpdate,
  onSettingsUpdate,
  onShelfUpdate,
  onSystemUpdate,
  onTodoUpdate,
  onVolumeSync,
  onVolumeUpdate,
  onWaterUpdate,
  onWifiUpdate,
  onDragDrop,
  setDaySheetSettings as setDaySheetSettingsCommand,
  setMuted,
  setVolume as setVolumeCommand,
  shelfAdd,
  shelfClear,
  shelfOpen,
  shelfRefresh,
  shelfRemove,
  todoAdd,
  todoDelete,
  todoRename,
  todoToggle,
  waterAdd as waterAddCommand,
  waterSetGoal as waterSetGoalCommand,
  waterUndo as waterUndoCommand,
} from "../ipc/client";
import type {
  AppSnapshot,
  BluetoothState,
  DaySheetSettings,
  DaySheetState,
  FocusState,
  NotchPhase,
  PageId,
  PowerState,
  SystemState,
  WifiState,
} from "../ipc/types";
import { chime } from "./chime";
import { PAGE_IDS } from "./pages";

/** Remaining ms on the timer, from timestamps — never a stored counter. */
export function focusRemaining(focus: FocusState): number {
  if (focus.running) {
    return Math.max(0, focus.endAtMs - Date.now());
  }
  return Math.max(0, focus.pausedMs);
}

interface NotchModel {
  snapshot: AppSnapshot;
  phase: NotchPhase;
  page: PageId;
  clock: Date;
  isPreview: boolean;
  system: SystemState | null;
  power: PowerState | null;
  bluetooth: BluetoothState | null;
  /** The joined Wi-Fi network; null in the app until a Rust thread reports one. */
  wifi: WifiState | null;
  /** Bumps on every real volume event; state-only syncs leave it unchanged. */
  volumeEvent: number;
  /** A wall-clock beat (250 ms) while a session runs, so countdowns tick. */
  now: number;
  /** True while an OS drag is over the notch; the shelf page shows its drop target. */
  dragActive: boolean;
  /** Day Sheet settings plus the due end-of-day card, when one is due. */
  daySheet: DaySheetState;
  dismissDaySheetCard: () => void;
  saveDaySheetSettings: (settings: DaySheetSettings) => void;
  setPage: (page: PageId) => void;
  setPreviewPhase: (phase: NotchPhase | null) => void;
  togglePlay: () => void;
  seek: (ms: number) => void;
  nextTrack: () => void;
  previousTrack: () => void;
  setVolume: (percent: number) => void;
  toggleMute: () => void;
  startFocus: (minutes: number) => void;
  pauseFocus: () => void;
  resumeFocus: () => void;
  stopFocus: () => void;
  rememberFocusMinutes: (minutes: number) => void;
  addTodo: (title: string) => void;
  toggleTodo: (id: string) => void;
  deleteTodo: (id: string) => void;
  renameTodo: (id: string, title: string) => void;
  setWaterGoal: (litres: number) => void;
  drink: (ml: number) => void;
  undoDrink: () => void;
  removeShelfItem: (id: string) => void;
  clearShelf: () => void;
  openShelfItem: (path: string, reveal?: boolean) => void;
  setTyping: (active: boolean, source?: string) => void;
}

const ModelContext = createContext<NotchModel | null>(null);

const PHASES: NotchPhase[] = ["sliver", "collapsed", "expanded", "hidden"];

function readPhase(value: string | null): NotchPhase | null {
  return PHASES.find((phase) => phase === value) ?? null;
}

function readPage(value: string | null): PageId | null {
  return PAGE_IDS.find((page) => page === value) ?? null;
}

const query =
  typeof window === "undefined" ? null : new URLSearchParams(window.location.search);

// Preview-only deep links, so each page can be reviewed in a browser tab.
// Tauri always loads the app without a query string, so this never fires there.
const forcedPhase = import.meta.env.DEV ? readPhase(query?.get("phase") ?? null) : null;
const forcedPage = import.meta.env.DEV ? readPage(query?.get("page") ?? null) : null;

/** §1 — the clock should flip on the minute, not up to half a minute late. */
function useMinuteClock(): Date {
  const [now, setNow] = useState(() => new Date());

  useEffect(() => {
    let timer = 0;

    const schedule = () => {
      const current = new Date();
      const elapsed = current.getSeconds() * 1000 + current.getMilliseconds();
      timer = window.setTimeout(
        () => {
          setNow(new Date());
          schedule();
        },
        Math.max(250, 60_000 - elapsed),
      );
    };

    schedule();
    return () => window.clearTimeout(timer);
  }, []);

  return now;
}

/**
 * A wall-clock tick while something counts down. The timestamp maths lives in
 * the pages; this just supplies the beat so a render happens — throttled
 * tabs, sleeping PCs and background throttling all stay honest because the
 * truth is recomputed from `endAtMs - now` on every tick.
 */
function useCountdownBeat(active: boolean): number {
  const [now, setNow] = useState(() => Date.now());

  useEffect(() => {
    if (!active) return;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), 250);
    return () => window.clearInterval(timer);
  }, [active]);

  return now;
}

function patchSnapshot(
  update: (snapshot: AppSnapshot) => AppSnapshot,
): (snapshot: AppSnapshot | null) => AppSnapshot | null {
  return (snapshot) => (snapshot ? update(snapshot) : snapshot);
}

export function NotchProvider({ children }: { children: ReactNode }) {
  const [snapshot, setSnapshot] = useState<AppSnapshot | null>(null);
  const [previewPhase, setPreviewPhase] = useState<NotchPhase | null>(null);
  const [system, setSystem] = useState<SystemState | null>(null);
  const [power, setPower] = useState<PowerState | null>(null);
  const [bluetooth, setBluetooth] = useState<BluetoothState | null>(null);
  const [wifi, setWifi] = useState<WifiState | null>(null);
  const [volumeEvent, setVolumeEvent] = useState(0);
  const [dragActive, setDragActive] = useState(false);
  const [daySheetState, setDaySheetState] = useState<DaySheetState | null>(null);
  const clock = useMinuteClock();
  // A seek races the next poll: SMTC reports the old position for a beat
  // after the command, and painting it would yank the scrubber backwards.
  const seekGuardRef = useRef<{ targetMs: number; at: number } | null>(null);
  // Mute remembers the level before the mute so unmute restores it.
  const preMuteVolumeRef = useRef<number | null>(null);

  useEffect(() => {
    let cancelled = false;
    const stops: Array<() => void> = [];

    getAppSnapshot().then((initial) => {
      if (!cancelled) setSnapshot(initial);
    });

    const watch = <T,>(
      subscribe: (handler: (value: T) => void) => Promise<() => void>,
      apply: (current: AppSnapshot, value: T) => AppSnapshot,
      onReceived?: () => void,
    ) => {
      subscribe((value) => {
        setSnapshot((current) => (current ? apply(current, value) : current));
        onReceived?.();
      }).then((stop) => {
        if (cancelled) stop();
        else stops.push(stop);
      });
    };

    watch(onNotchState, (current, notch) => ({
      ...current,
      notch: { ...current.notch, ...notch },
    }));
    watch(onMediaUpdate, (current, media) => {
      const guard = seekGuardRef.current;
      if (guard && media) {
        const arrived = Math.abs(media.positionMs - guard.targetMs) <= 2_500;
        if (arrived) {
          seekGuardRef.current = null;
        } else if (Date.now() - guard.at < 1_000) {
          // The player still reports the pre-seek position; hold ours and
          // take the rest of the report (title, playing, artwork).
          return {
            ...current,
            media: { ...media, positionMs: current.media?.positionMs ?? media.positionMs },
          };
        } else {
          seekGuardRef.current = null;
        }
      }
      return { ...current, media };
    });
    watch(onLyricsUpdate, (current, lyrics) => ({ ...current, lyrics }));
    watch(onFocusUpdate, (current, focus) => ({ ...current, focus }));
    watch(onWaterUpdate, (current, water) => ({ ...current, water }));
    watch(onShelfUpdate, (current, shelf) => ({ ...current, shelf }));
    watch(onTodoUpdate, (current, todo) => ({ ...current, todo }));
    watch(onSettingsUpdate, (current, settings) => ({ ...current, settings }));
    watch(
      onVolumeUpdate,
      (current, volume) => ({ ...current, volume }),
      () => setVolumeEvent((event) => event + 1),
    );
    // State-only sync: the default output switched, so the numbers move but
    // the volume HUD must not open.
    watch(onVolumeSync, (current, volume) => ({ ...current, volume }));

    const subscribeSide = <T,>(
      subscribe: (handler: (value: T) => void) => Promise<() => void>,
      set: (value: T) => void,
    ) => {
      subscribe(set).then((stop) => {
        if (cancelled) stop();
        else stops.push(stop);
      });
    };
    subscribeSide(onDaySheetUpdate, setDaySheetState);
    subscribeSide(onSystemUpdate, setSystem);
    subscribeSide(onPowerUpdate, setPower);
    subscribeSide(onBluetoothUpdate, setBluetooth);
    subscribeSide(onWifiUpdate, setWifi);

    // A session just ended somewhere: the chime plays unless the user turned
    // it off in Settings.
    subscribeSide(onFocusCompleted, (kind) => {
      setSnapshot((current) => {
        if (current?.settings.focusSound !== false) chime(kind === "focus");
        return current;
      });
    });

    // OS drag-and-drop: a drag entering the notch expands it onto the shelf
    // page and lights the drop target; the drop lands its paths on the shelf.
    if (isTauri) {
      onDragDrop({
        onEnter: () => {
          setDragActive(true);
          setSnapshot((current) =>
            current ? { ...current, notch: { ...current.notch, page: "shelf" } } : current,
          );
          void notchExpand("drag-enter");
        },
        onDrop: (paths) => {
          setDragActive(false);
          void shelfAdd(paths);
        },
        onLeave: () => setDragActive(false),
      }).then((stop) => {
        if (cancelled) stop();
        else stops.push(stop);
      });

      // Re-check stored paths once at startup: vanished files dim instead of
      // vanishing silently.
      void shelfRefresh();
    }

    return () => {
      cancelled = true;
      stops.forEach((stop) => stop());
    };
  }, []);

  const focusRunning = snapshot?.focus.running ?? false;
  const now = useCountdownBeat(focusRunning);

  // Preview clock: keep the mock timeline moving so motion can be judged live.
  useEffect(() => {
    if (isTauri || !snapshot?.media?.playing) return;
    const timer = window.setInterval(() => {
      setSnapshot(
        patchSnapshot((current) => {
          const media = current.media;
          if (!media?.playing) return current;
          // Live streams have no clock to tick; their playing state just holds.
          if (media.durationMs <= 0) return current;
          const positionMs = Math.min(media.durationMs, media.positionMs + 1000);
          return {
            ...current,
            media: {
              ...media,
              positionMs,
              playing: positionMs < media.durationMs,
            },
          };
        }),
      );
    }, 1000);
    return () => window.clearInterval(timer);
  }, [snapshot?.media?.playing]);

  // Preview system stats: the meters drift like a real machine so the
  // smooth-update motion can be judged in a browser tab.
  useEffect(() => {
    if (isTauri) return;
    const timer = window.setInterval(() => {
      setSystem((current) => (current ? driftSystemState(current) : current));
    }, 2000);
    return () => window.clearInterval(timer);
  }, []);

  // Preview session completion: when the wall clock passes the end, count the
  // round, chime, and rest the timer — the same visible outcome the Rust
  // thread produces with its notification.
  useEffect(() => {
    if (isTauri) return;
    if (!snapshot?.focus.running) return;
    const focus = snapshot.focus;
    if (focus.endAtMs <= now) {
      setSnapshot(
        patchSnapshot((current) => ({
          ...current,
          focus: {
            ...current.focus,
            running: false,
            endAtMs: 0,
            pausedMs: 0,
            completedToday:
              current.focus.kind === "focus"
                ? current.focus.completedToday + 1
                : current.focus.completedToday,
          },
        })),
      );
      if (snapshot.settings.focusSound !== false) chime(focus.kind === "focus");
    }
  }, [now, snapshot?.focus, snapshot?.settings.focusSound, isTauri, snapshot]);

  const setPage = useCallback((page: PageId) => {
    setSnapshot(
      patchSnapshot((current) => ({
        ...current,
        notch: { ...current.notch, page },
      })),
    );
  }, []);

  // §1 — optimistic first: the button reacts instantly, then the command goes
  // out and the next SMTC poll (≤1 s) reports what YouTube actually did.
  const togglePlay = useCallback(() => {
    setSnapshot(
      patchSnapshot((current) => {
        const media = current.media;
        if (!media) return current;
        return { ...current, media: { ...media, playing: !media.playing } };
      }),
    );
    void controlMedia("toggle");
  }, []);

  const seek = useCallback((ms: number) => {
    // Whole milliseconds: the scrubber's pixel ratio rarely lands on one, and
    // the IPC boundary rejects a fractional target before it ever seeks.
    const targetMs = Math.round(ms);
    setSnapshot(
      patchSnapshot((current) => {
        const media = current.media;
        if (!media) return current;
        const positionMs = Math.min(media.durationMs, Math.max(0, targetMs));
        return { ...current, media: { ...media, positionMs } };
      }),
    );
    seekGuardRef.current = { targetMs, at: Date.now() };
    void controlMedia("seek", targetMs);
  }, []);

  const nextTrack = useCallback(() => {
    void controlMedia("next");
  }, []);

  const previousTrack = useCallback(() => {
    void controlMedia("previous");
  }, []);

  /* ── volume ── */

  const setVolume = useCallback((percent: number) => {
    const clamped = Math.min(100, Math.max(0, Math.round(percent)));
    setSnapshot(
      patchSnapshot((current) => ({
        ...current,
        volume: { volume: clamped, muted: false },
      })),
    );
    setVolumeEvent((event) => event + 1);
    preMuteVolumeRef.current = clamped;
    void setVolumeCommand(clamped);
  }, []);

  const toggleMute = useCallback(() => {
    let muting = false;
    setSnapshot(
      patchSnapshot((current) => {
        const muted = !current.volume.muted;
        muting = muted;
        // Remember the current volume level before mute so unmute can restore it.
        // Use a ref so the value is captured at the time of muting, not at call time.
        preMuteVolumeRef.current = current.volume.volume;
        return {
          ...current,
          volume: {
            volume: muted ? 0 : current.volume.volume,
            muted,
          },
        };
      }),
    );
    setVolumeEvent((event) => event + 1);
    if (muting) {
      void setMuted(true);
    } else {
      const restore = preMuteVolumeRef.current ?? 40;
      void setVolumeCommand(restore);
      void setMuted(false);
    }
  }, []);

  /* ── deep work ── */

  const startFocus = useCallback((minutes: number) => {
    if (isTauri) {
      void focusStart(minutes);
      return;
    }
    const totalMs = minutes * 60_000;
    setSnapshot(
      patchSnapshot((current) => ({
        ...current,
        focus: {
          ...current.focus,
          running: true,
          kind: "focus",
          endAtMs: Date.now() + totalMs,
          pausedMs: 0,
          totalMs,
          minutes,
        },
      })),
    );
  }, []);

  const pauseFocus = useCallback(() => {
    if (isTauri) {
      void focusPause();
      return;
    }
    setSnapshot(
      patchSnapshot((current) => {
        const focus = current.focus;
        if (!focus.running) return current;
        return {
          ...current,
          focus: {
            ...focus,
            running: false,
            pausedMs: Math.max(0, focus.endAtMs - Date.now()),
            endAtMs: 0,
          },
        };
      }),
    );
  }, []);

  const resumeFocus = useCallback(() => {
    if (isTauri) {
      void focusResume();
      return;
    }
    setSnapshot(
      patchSnapshot((current) => {
        const focus = current.focus;
        if (focus.running || focus.pausedMs <= 0) return current;
        return {
          ...current,
          focus: { ...focus, running: true, endAtMs: Date.now() + focus.pausedMs, pausedMs: 0 },
        };
      }),
    );
  }, []);

  const stopFocus = useCallback(() => {
    if (isTauri) {
      void focusStop();
      return;
    }
    setSnapshot(
      patchSnapshot((current) => ({
        ...current,
        focus: {
          ...current.focus,
          running: false,
          kind: "focus",
          endAtMs: 0,
          pausedMs: 0,
          totalMs: current.focus.minutes * 60_000,
        },
      })),
    );
  }, []);

  const rememberFocusMinutes = useCallback((minutes: number) => {
    if (isTauri) {
      void focusSetMinutes(minutes);
      return;
    }
    setSnapshot(
      patchSnapshot((current) => ({
        ...current,
        focus: {
          ...current.focus,
          minutes,
          totalMs:
            !current.focus.running && current.focus.pausedMs === 0
              ? minutes * 60_000
              : current.focus.totalMs,
        },
      })),
    );
  }, []);

  /* ── to-do ── */

  const addTodo = useCallback((title: string) => {
    const clean = title.trim();
    if (!clean) return;
    if (isTauri) {
      void todoAdd(clean);
      return;
    }
    setSnapshot(
      patchSnapshot((current) => ({
        ...current,
        todo: [
          ...current.todo,
          {
            id: `todo-${Date.now()}`,
            title: clean,
            done: false,
            dueAt: null,
            completedSheetDay: null,
          },
        ],
      })),
    );
  }, []);

  const toggleTodo = useCallback((id: string) => {
    if (isTauri) {
      void todoToggle(id);
      return;
    }
    setSnapshot(
      patchSnapshot((current) => ({
        ...current,
        todo: current.todo.map((item) => {
          if (item.id !== id) return item;
          const done = !item.done;
          return {
            ...item,
            done,
            completedSheetDay: done
              ? new Date().toISOString().slice(0, 10)
              : null,
          };
        }),
      })),
    );
  }, []);

  const deleteTodo = useCallback((id: string) => {
    if (isTauri) {
      void todoDelete(id);
      return;
    }
    setSnapshot(
      patchSnapshot((current) => ({
        ...current,
        todo: current.todo.filter((item) => item.id !== id),
      })),
    );
  }, []);

  const renameTodo = useCallback((id: string, title: string) => {
    const clean = title.trim();
    if (!clean) return;
    if (isTauri) {
      void todoRename(id, clean);
      return;
    }
    setSnapshot(
      patchSnapshot((current) => ({
        ...current,
        todo: current.todo.map((item) =>
          item.id === id ? { ...item, title: clean } : item,
        ),
      })),
    );
  }, []);

  /* ── water ── */

  const setWaterGoal = useCallback((litres: number) => {
    // Litres in, millilitres out; the prompt validates the range first.
    const goalMl = Math.round(litres * 1000);
    if (goalMl < 500 || goalMl > 10_000) return;
    if (isTauri) {
      void waterSetGoalCommand(goalMl);
      return;
    }
    setSnapshot(
      patchSnapshot((current) => ({
        ...current,
        water: { ...current.water, goalMl },
      })),
    );
  }, []);

  const drink = useCallback((ml: number) => {
    const amount = Math.round(ml);
    if (amount <= 0) return;
    if (isTauri) {
      void waterAddCommand(amount);
      return;
    }
    setSnapshot(
      patchSnapshot((current) => {
        const water = current.water;
        const goal = water.goalMl ?? Infinity;
        // A little over the goal is allowed; the ring just fills past 100%.
        const room = goal === Infinity ? amount : goal + 1_000 - water.todayMl;
        const added = Math.min(amount, room);
        if (added <= 0) return current;
        return {
          ...current,
          water: {
            ...water,
            todayMl: water.todayMl + added,
            entries: [...water.entries, { atMs: Date.now(), ml: added }],
          },
        };
      }),
    );
  }, []);

  const undoDrink = useCallback(() => {
    if (isTauri) {
      void waterUndoCommand();
      return;
    }
    setSnapshot(
      patchSnapshot((current) => {
        const entries = [...current.water.entries];
        const last = entries.pop();
        if (!last) return current;
        return {
          ...current,
          water: {
            ...current.water,
            entries,
            todayMl: Math.max(0, current.water.todayMl - last.ml),
          },
        };
      }),
    );
  }, []);

  /* ── shelf ── */

  const removeShelfItem = useCallback((id: string) => {
    if (isTauri) {
      void shelfRemove(id);
      return;
    }
    setSnapshot(
      patchSnapshot((current) => ({
        ...current,
        shelf: current.shelf.filter((item) => item.id !== id),
      })),
    );
  }, []);

  const clearShelf = useCallback(() => {
    if (isTauri) {
      void shelfClear();
      return;
    }
    setSnapshot(
      patchSnapshot((current) => ({ ...current, shelf: [] })),
    );
  }, []);

  const openShelfItem = useCallback((path: string, reveal = false) => {
    if (isTauri) {
      void shelfOpen(path, reveal);
      return;
    }
    // Preview: nothing to open in a browser tab.
    if (import.meta.env.DEV) console.info("[preview] open", path, reveal);
  }, []);

  const setTyping = useCallback((active: boolean, source = "input") => {
    void notchTyping(active, source);
  }, []);

  /* ── day sheet ── */

  // Initial read on mount; the Rust ticker pushes `daysheet:update`
  // afterwards whenever the due card or settings change.
  useEffect(() => {
    let cancelled = false;
    void getDaySheet()
      .then((loaded) => {
        if (!cancelled) setDaySheetState(loaded);
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, []);

  const dismissDaySheetCard = useCallback(() => {
    void dismissDaySheet()
      .then((next) => {
        setDaySheetState(next);
        if (isTauri) void notchCollapse("daysheet-dismiss");
        else setPreviewPhase((current) => (current === "expanded" ? "sliver" : current));
      })
      .catch(() => undefined);
  }, []);

  const saveDaySheetSettings = useCallback((settings: DaySheetSettings) => {
    setDaySheetState((current) =>
      current
        ? { settings, card: settings.enabled ? current.card : null }
        : current,
    );
    void setDaySheetSettingsCommand(settings)
      .then(setDaySheetState)
      .catch(() => undefined);
  }, []);

  // A fresh expansion always opens on Music, first in the page order.
  // The user's last page still wins while already expanded, and a
  // hidden Music page is never forced.
  const prevPhaseRef = useRef<NotchPhase | null>(null);
  const phase: NotchPhase =
    forcedPhase ?? previewPhase ?? snapshot?.notch.phase ?? "sliver";

  useEffect(() => {
    const prev = prevPhaseRef.current;
    prevPhaseRef.current = phase;
    if (!snapshot) return;
    if (prev !== null && prev !== "expanded" && phase === "expanded") {
      const musicHidden = snapshot.notch.pagesHidden.includes("music");
      if (!musicHidden && snapshot.notch.page !== "music") {
        setPage("music");
      }
    }
  }, [phase, snapshot, setPage]);

  const value = useMemo<NotchModel | null>(() => {
    if (!snapshot) return null;
    return {
      snapshot,
      phase,
      page: forcedPage ?? snapshot.notch.page,
      clock,
      isPreview: !isTauri,
      system: isTauri ? system : mockSystemState(),
      power: isTauri ? power : mockPowerState(),
      bluetooth: isTauri ? bluetooth : mockBluetoothState(),
      wifi: isTauri ? wifi : mockWifiState(),
      volumeEvent,
      now,
      dragActive,
      daySheet: daySheetState ?? {
        settings: { enabled: true, cutoffHour: 4, showTime: "22:00" },
        card: null,
      },
      dismissDaySheetCard,
      saveDaySheetSettings,
      setPage,
      setPreviewPhase,
      togglePlay,
      seek,
      nextTrack,
      previousTrack,
      setVolume,
      toggleMute,
      startFocus,
      pauseFocus,
      resumeFocus,
      stopFocus,
      rememberFocusMinutes,
      addTodo,
      toggleTodo,
      deleteTodo,
      renameTodo,
      setWaterGoal,
      drink,
      undoDrink,
      removeShelfItem,
      clearShelf,
      openShelfItem,
      setTyping,
    };
  }, [
    snapshot,
    phase,
    clock,
    now,
    system,
    power,
    bluetooth,
    wifi,
    volumeEvent,
    dragActive,
    daySheetState,
    dismissDaySheetCard,
    saveDaySheetSettings,
    setPage,
    togglePlay,
    seek,
    nextTrack,
    previousTrack,
    setVolume,
    toggleMute,
    startFocus,
    pauseFocus,
    resumeFocus,
    stopFocus,
    rememberFocusMinutes,
    addTodo,
    toggleTodo,
    deleteTodo,
    renameTodo,
    setWaterGoal,
    drink,
    undoDrink,
    removeShelfItem,
    clearShelf,
    openShelfItem,
    setTyping,
  ]);

  if (!value) return null;

  return <ModelContext.Provider value={value}>{children}</ModelContext.Provider>;
}

export function useModel(): NotchModel {
  const model = useContext(ModelContext);
  if (!model) throw new Error("useModel must be used inside NotchProvider");
  return model;
}
