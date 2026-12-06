import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ComponentType,
  type CSSProperties,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
  type WheelEvent as ReactWheelEvent,
} from "react";
import type { LucideProps } from "lucide-react";

import { formatDuration } from "../app/format";
import { focusRemaining, useModel } from "../app/model";
import { PAGE_LABELS } from "../app/pages";
import { AgentPill } from "../agent-requests/AgentPill";
import { useRequestQueue } from "../agent-requests/useRequestQueue";
import type { MediaState, PageId } from "../ipc/types";
import {
  CaptionsIcon,
  FocusIcon,
  MusicIcon,
  NextIcon,
  PauseIcon,
  PlayIcon,
  PreviousIcon,
  SettingsIcon,
  ShelfIcon,
  SystemIcon,
  TodoIcon,
  UsageIcon,
  VolumeHighIcon,
  VolumeLowIcon,
  VolumeMutedIcon,
  WaterIcon,
  WidgetsIcon,
} from "../ui/icons";
import { FocusPage } from "./pages/FocusPage";
import { LyricsPage } from "./pages/LyricsPage";
import { SettingsPage } from "./pages/SettingsPage";
import { ShelfPage } from "./pages/ShelfPage";
import { SystemPage } from "./pages/SystemPage";
import { TodoPage } from "./pages/TodoPage";
import { UsagePage } from "./pages/UsagePage";
import { WaterPage } from "./pages/WaterPage";
import { WidgetsPage } from "./pages/WidgetsPage";

const clamp01 = (value: number) => Math.min(1, Math.max(0, value));

/* The title clip: a title that fits stays perfectly still. Only one that
   overflows scrolls, once, slowly, and pauses under the pointer so a
   glance can finish reading it. */
const MARQUEE_GAP = 24;
const MARQUEE_SPEED = 14;

const dateFmt = new Intl.DateTimeFormat("en-GB", {
  weekday: "short",
  day: "numeric",
  month: "short",
  year: "numeric",
});

const PAGE_ICONS: Record<PageId, ComponentType<LucideProps>> = {
  clock: MusicIcon,
  music: MusicIcon,
  widgets: WidgetsIcon,
  usage: UsageIcon,
  focus: FocusIcon,
  water: WaterIcon,
  shelf: ShelfIcon,
  todo: TodoIcon,
  system: SystemIcon,
  settings: SettingsIcon,
};

function IslandPageView({
  id,
  media,
  live,
}: {
  id: PageId;
  media: MediaState | null;
  live: boolean;
}): ReactNode {
  switch (id) {
    case "music":
      return <MediaPage media={media} live={live} />;
    case "widgets":
      return <WidgetsPage />;
    case "usage":
      return <UsagePage />;
    case "focus":
      return <FocusPage />;
    case "water":
      return <WaterPage />;
    case "shelf":
      return <ShelfPage />;
    case "todo":
      return <TodoPage />;
    case "system":
      return <SystemPage />;
    case "settings":
      return <SettingsPage />;
    default:
      return null;
  }
}

/**
 * The Dynamic Island notch: one black shell morphing between collapsed
 * (ring · time · visualizer) and expanded (header · pages · icon tabs). The
 * morph is the shell's own spring value --t, so width, height and radius
 * move as one continuous animation and stay interruptible mid-flight.
 * Media comes from the system media session, battery from the power thread,
 * and every page of the app lives in the swipeable strip — the icon row
 * doubles as wayfinding and tap-to-jump navigation.
 */
export function Island() {
  const { snapshot, clock, page, phase } = useModel();
  const { requests, open } = useRequestQueue();
  const media = snapshot.media;
  const pages = snapshot.notch.pagesOrder.filter(
    (id) => id !== "clock" && !snapshot.notch.pagesHidden.includes(id),
  );
  const [pageIndex, setPageIndex] = useState(() =>
    Math.max(0, pages.indexOf(page)),
  );

  useEffect(() => {
    const index = pages.indexOf(page);
    if (index >= 0) setPageIndex(index);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [page]);

  const playing = media?.playing ?? false;
  const time = `${String(clock.getHours()).padStart(2, "0")}:${String(
    clock.getMinutes(),
  ).padStart(2, "0")}`;
  const date = dateFmt.format(clock).replace(", ", " ");
  /* An agent is waiting and the card is down: the pill takes the clock's
     slot — floated over the inert collapsed layer, or beside the date in
     the header — and is how the queue comes back up. */
  const askWaiting = requests.length > 0 && !open;
  /* The page the strip is actually showing: swipes move the strip locally,
     so the shell's chrome has to follow the strip, not the stored page. */
  const activePage = pages[pageIndex] ?? page;

  return (
    <>
      <div className="island-collapsed" aria-hidden="true">
        <BatteryRing />
        <span className="island-collapsed-center">
          {askWaiting ? null : (
            <>
              <CollapsedFocusChip />
              <span className="island-clock-collapsed">{time}</span>
            </>
          )}
        </span>
        <Visualizer playing={playing} />
      </div>

      {/* The collapsed layer is inert chrome — the pill floats over it as
          its own sibling so it stays clickable and reachable. */}
      {askWaiting && phase === "collapsed" && (
        <div className="ask-pill-float">
          <AgentPill />
        </div>
      )}

      <div className="island-expanded" data-page={activePage}>
        <header className="island-header island-row" style={{ "--row": 0 } as CSSProperties}>
          <div className="island-header-left">
            <BatteryRing />
            <span className="island-date">{date}</span>
            <span className="island-time">{time}</span>
            {askWaiting && <AgentPill />}
          </div>
          <Visualizer playing={playing} />
        </header>

        <div className="island-strip-clip island-row" style={{ "--row": 1 } as CSSProperties}>
          <PageStrip pageIndex={pageIndex} pageCount={pages.length} setPageIndex={setPageIndex}>
            {pages.map((id) => (
              <IslandPageSlot key={id} id={id} media={media} live={isLive(media)} />
            ))}
          </PageStrip>
        </div>

        <footer
          className="island-tabs island-row"
          style={{ "--row": 2 } as CSSProperties}
        >
          {pages.map((id, i) => {
            const Icon = PAGE_ICONS[id] ?? MusicIcon;
            return (
              <button
                key={id}
                type="button"
                className="island-tab"
                data-active={i === pageIndex ? "true" : undefined}
                aria-label={PAGE_LABELS[id]}
                aria-current={i === pageIndex ? "page" : undefined}
                onClick={() => setPageIndex(i)}
              >
                <Icon />
              </button>
            );
          })}
        </footer>
      </div>
    </>
  );
}

function IslandPageSlot({
  id,
  media,
  live,
}: {
  id: PageId;
  media: MediaState | null;
  live: boolean;
}) {
  return (
    <section className="island-page" aria-label={PAGE_LABELS[id]}>
      <IslandPageView id={id} media={media} live={live} />
    </section>
  );
}

/* ── collapsed focus chip: a running or paused session stays readable without
   expanding — one accent dot and the remaining mm:ss beside the clock. The
   model's countdown beat re-renders it while a session runs. ── */

function CollapsedFocusChip(): ReactNode {
  const { snapshot, now } = useModel();
  const focus = snapshot.focus;
  if (!focus.running && focus.pausedMs <= 0) return null;
  void now; // the beat: re-rendered every 250 ms while the session runs
  return (
    <span
      className="island-focus-chip t-label tnum"
      data-running={focus.running ? "true" : undefined}
    >
      <i aria-hidden="true" />
      {formatDuration(focusRemaining(focus))}
    </span>
  );
}

/* ── battery ring ── */

function BatteryRing() {
  const { power } = useModel();
  const radius = 8; // (18 − 2) / 2
  const circumference = 2 * Math.PI * radius;
  const percent = power?.batteryPercent ?? null;
  const charging = power?.charging ?? false;
  const offset = circumference * (1 - clamp01((percent ?? 0) / 100));

  return (
    <div
      className="island-ring"
      data-charging={charging ? "true" : undefined}
      aria-hidden="true"
    >
      <svg viewBox="0 0 18 18">
        <circle cx="9" cy="9" r={radius} className="island-ring-track" />
        <circle
          cx="9"
          cy="9"
          r={radius}
          className="island-ring-fill"
          strokeDasharray={circumference}
          strokeDashoffset={offset}
        />
      </svg>
      <span className="island-bolt" data-charging={charging ? "true" : undefined}>
        <svg viewBox="0 0 24 24" fill="currentColor">
          <path d="M13 2 4.5 13.5H11L9.5 22 19 10h-6.5L13 2z" />
        </svg>
      </span>
    </div>
  );
}

/* ── audio visualizer ── */

const VIZ_PROFILE = [8, 12, 6, 14, 9];
const VIZ_DURATION = [900, 760, 1040, 680, 860];
const VIZ_DELAY = [-320, -610, -140, -480, -220];

function Visualizer({ playing }: { playing: boolean }) {
  return (
    <div className="island-visualizer" data-playing={playing ? "true" : undefined} aria-hidden="true">
      {VIZ_PROFILE.map((height, i) => (
        <i
          key={i}
          style={
            {
              "--h": `${height}px`,
              "--d": `${VIZ_DURATION[i]}ms`,
              animationDelay: `${VIZ_DELAY[i]}ms`,
            } as CSSProperties
          }
        />
      ))}
    </div>
  );
}

/* ── page strip: swipe with momentum; horizontal wheel flips pages so
   scrollable pages (usage) keep their vertical wheel ── */

function PageStrip({
  pageIndex,
  pageCount,
  setPageIndex,
  children,
}: {
  pageIndex: number;
  pageCount: number;
  setPageIndex: (index: number) => void;
  children: ReactNode;
}) {
  const stripRef = useRef<HTMLDivElement>(null);
  const drag = useRef({
    active: false,
    moved: false,
    startX: 0,
    startIndex: 0,
    history: [] as Array<{ t: number; x: number }>,
  });
  const wheelLock = useRef(0);
  const lastIndex = pageCount - 1;

  const clampIndex = useCallback(
    (index: number) => Math.min(lastIndex, Math.max(0, index)),
    [lastIndex],
  );

  const rubberband = (distance: number) => {
    const d = Math.abs(distance);
    return Math.sign(distance) * ((d * 160 * 0.55) / (160 + 0.55 * d));
  };

  const onPointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if ((event.target as HTMLElement).closest("button, input, .island-progress-track")) return;
    const state = drag.current;
    state.active = true;
    state.moved = false;
    state.startX = event.clientX;
    state.startIndex = pageIndex;
    state.history = [{ t: performance.now(), x: event.clientX }];
  };

  const onPointerMove = (event: ReactPointerEvent<HTMLDivElement>) => {
    const state = drag.current;
    if (!state.active) return;
    const dx = event.clientX - state.startX;
    if (!state.moved && Math.abs(dx) < 10) return;
    if (!state.moved) {
      state.moved = true;
      try {
        event.currentTarget.setPointerCapture(event.pointerId);
      } catch {
        // §2 — capture keeps tracking outside the strip; if the platform
        // refuses it, keep tracking inside instead of dropping the gesture.
      }
      if (stripRef.current) stripRef.current.dataset.dragging = "true";
    }

    const pageWidth = (stripRef.current?.getBoundingClientRect().width ?? 1) / pageCount;
    let offset = dx;
    const atStart = state.startIndex === 0 && dx > 0;
    const atEnd = state.startIndex === lastIndex && dx < 0;
    if (atStart || atEnd) offset = rubberband(dx);
    const progress = state.startIndex - offset / pageWidth;
    stripRef.current?.style.setProperty("--page", progress.toFixed(4));
    if (stripRef.current) stripRef.current.dataset.dragging = "true";

    state.history.push({ t: performance.now(), x: event.clientX });
    if (state.history.length > 5) state.history.shift();
  };

  const settle = (event: ReactPointerEvent<HTMLDivElement>, cancelled: boolean) => {
    const state = drag.current;
    if (!state.active) return;
    state.active = false;
    if (stripRef.current) {
      if (stripRef.current.hasPointerCapture?.(event.pointerId)) {
        stripRef.current.releasePointerCapture(event.pointerId);
      }
      stripRef.current.dataset.dragging = "false";
    }
    if (!state.moved) return;

    let velocity = 0;
    if (state.history.length >= 2) {
      const first = state.history[0];
      const last = state.history[state.history.length - 1];
      const seconds = (last.t - first.t) / 1000;
      if (seconds > 0.002) velocity = (last.x - first.x) / seconds;
    }

    // §6 — land on the page nearest the projected resting point; a cancelled
    // gesture returns to the page it started on.
    if (cancelled) {
      setPageIndex(state.startIndex);
      return;
    }
    const pageWidth = (stripRef.current?.getBoundingClientRect().width ?? 1) / pageCount;
    const releasePages = (event.clientX - state.startX) / pageWidth;
    const momentumPages = ((velocity / 1000) * (0.998 / (1 - 0.998))) / pageWidth;
    setPageIndex(clampIndex(state.startIndex - releasePages - momentumPages));
  };

  const onWheel = (event: ReactWheelEvent<HTMLDivElement>) => {
    if (Math.abs(event.deltaX) <= Math.abs(event.deltaY)) return;
    if (Math.abs(event.deltaX) < 25) return;
    const now = performance.now();
    if (now - wheelLock.current < 450) return;
    wheelLock.current = now;
    setPageIndex(clampIndex(pageIndex + (event.deltaX > 0 ? 1 : -1)));
  };

  return (
    <div
      ref={stripRef}
      className="island-strip"
      data-dragging="false"
      /* The settled page lives here; a drag rewrites --page imperatively
         while it owns the value, and this syncs again once it settles. */
      style={
        { "--page": pageIndex, "--i-pages": pageCount } as CSSProperties
      }
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={(event) => settle(event, false)}
      onPointerCancel={(event) => settle(event, true)}
      onWheel={onWheel}
    >
      {children}
    </div>
  );
}

/* ── page 1: media ── */

/* ── volume: the speaker icon opens a slider; double-click or right-click
   mutes; the wheel steps ±5 ── */

const VOLUME_HIDE_MS = 1_500;
const VOLUME_WHEEL_STEP = 5;

function VolumeIcon({ volume, muted }: { volume: number; muted: boolean }) {
  if (muted || volume === 0) return <VolumeMutedIcon />;
  return volume <= 33 ? <VolumeLowIcon /> : <VolumeHighIcon />;
}

function VolumeControl() {
  const { snapshot, setVolume, toggleMute } = useModel();
  const volume = snapshot.volume.volume;
  const muted = snapshot.volume.muted;

  const [open, setOpen] = useState(false);
  const hideTimer = useRef(0);
  const railRef = useRef<HTMLDivElement>(null);
  const dragging = useRef(false);
  const lastWheel = useRef(0);

  const cancelHide = useCallback(() => {
    window.clearTimeout(hideTimer.current);
  }, []);

  const scheduleHide = useCallback(() => {
    cancelHide();
    hideTimer.current = window.setTimeout(() => setOpen(false), VOLUME_HIDE_MS);
  }, [cancelHide]);

  useEffect(() => () => window.clearTimeout(hideTimer.current), []);

  const level = muted ? 0 : volume;

  const percentAt = (clientX: number) => {
    const rect = railRef.current?.getBoundingClientRect();
    if (!rect || rect.width === 0) return 0;
    return Math.round(Math.min(1, Math.max(0, (clientX - rect.left) / rect.width)) * 100);
  };

  const applyVolume = (clientX: number) => {
    setVolume(percentAt(clientX));
  };

  const onWheel = (event: ReactWheelEvent<HTMLElement>) => {
    const now = performance.now();
    // One step per notch; trackpads fire many small deltas, so gate on time.
    if (now - lastWheel.current < 60) return;
    lastWheel.current = now;
    const step = event.deltaY < 0 || event.deltaX < 0 ? VOLUME_WHEEL_STEP : -VOLUME_WHEEL_STEP;
    setVolume((muted ? 0 : volume) + step);
  };

  const label = muted ? "Unmute" : open ? "Hide volume" : "Show volume";

  return (
    <div
      className="vol-wrap"
      onPointerEnter={cancelHide}
      onPointerLeave={scheduleHide}
      onWheel={onWheel}
    >
      {open && (
        <div
          className="vol-pop"
          role="slider"
          aria-label="Volume"
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={level}
          aria-valuetext={`${level}%`}
          tabIndex={0}
          onKeyDown={(event) => {
            if (event.key === "ArrowRight") setVolume(level + 5);
            else if (event.key === "ArrowLeft") setVolume(level - 5);
            else if (event.key === "Escape") setOpen(false);
            else return;
            event.preventDefault();
          }}
        >
          <div
            ref={railRef}
            className="vol-rail"
            onPointerDown={(event) => {
              event.preventDefault();
              dragging.current = true;
              try {
                event.currentTarget.setPointerCapture(event.pointerId);
              } catch {
                // Track inside the popover; the drag still paints 1:1.
              }
              applyVolume(event.clientX);
            }}
            onPointerMove={(event) => {
              if (dragging.current) applyVolume(event.clientX);
            }}
            onPointerUp={(event) => {
              dragging.current = false;
              if (event.currentTarget.hasPointerCapture(event.pointerId)) {
                event.currentTarget.releasePointerCapture(event.pointerId);
              }
            }}
          >
            <div className="vol-track">
              <div
                className="vol-fill"
                style={{ "--p": (level / 100).toFixed(4) } as CSSProperties}
              />
            </div>
          </div>
          <span className="vol-value tnum" aria-hidden="true">
            {level}%
          </span>
        </div>
      )}

      <button
        type="button"
        className="island-control-side"
        data-active={open || muted ? "true" : undefined}
        aria-label={label}
        onClick={() => setOpen((value) => !value)}
        onDoubleClick={() => {
          setOpen(false);
          toggleMute();
        }}
        onContextMenu={(event) => {
          event.preventDefault();
          setOpen(false);
          toggleMute();
        }}
      >
        <VolumeIcon volume={volume} muted={muted} />
      </button>
    </div>
  );
}

function isLive(media: MediaState | null): boolean {
  return media != null && media.durationMs <= 0;
}

/**
 * Long titles truncate mid-word inside a 420px notch. Overflow is measured,
 * never assumed, so a title that fits stays still and only a title that does
 * not fit scrolls — one direction, linear, paused on hover. Reduced motion
 * keeps the static ellipsis (the media query in notch.css drops it).
 */
function MarqueeTitle({ text }: { text: string }) {
  const clipRef = useRef<HTMLSpanElement>(null);
  const copyRef = useRef<HTMLSpanElement>(null);
  const [overflow, setOverflow] = useState(false);
  const [shift, setShift] = useState(0);

  useLayoutEffect(() => {
    const clip = clipRef.current;
    const copy = copyRef.current;
    if (!clip || !copy) return;

    // The text's own width, via a Range: immune to which box mode the track
    // is currently laid out in.
    const measure = () => {
      const range = document.createRange();
      range.selectNodeContents(copy);
      const width = range.getBoundingClientRect().width;
      if (width - clip.clientWidth > 1) {
        setOverflow(true);
        setShift(width + MARQUEE_GAP);
      } else {
        setOverflow(false);
      }
    };

    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(clip);
    observer.observe(copy);
    return () => observer.disconnect();
  }, [text]);

  const style = overflow
    ? ({
        "--marquee-shift": `${shift}px`,
        "--marquee-duration": `${(shift / MARQUEE_SPEED).toFixed(2)}s`,
      } as CSSProperties)
    : undefined;

  return (
    <span
      ref={clipRef}
      className="island-track-title"
      data-marquee={overflow ? "true" : undefined}
      style={style}
    >
      <span className="island-title-track">
        <span ref={copyRef} className="island-title-copy">
          {text}
        </span>
        {overflow && (
          <span className="island-title-copy" aria-hidden="true">
            {text}
          </span>
        )}
      </span>
    </span>
  );
}

function MediaPage({
  media,
  live,
}: {
  media: MediaState | null;
  live: boolean;
}) {
  const { togglePlay, seek, nextTrack, previousTrack } = useModel();
  const trackRef = useRef<HTMLDivElement>(null);
  const seeking = useRef(false);
  /** §16 agency — the lyrics button swaps the page between the player and
      the synced lyric strip; the transport stays underneath either way. */
  const [view, setView] = useState<"player" | "lyrics">("player");

  const duration = media?.durationMs ?? 0;
  const position = media?.positionMs ?? 0;
  const ratio = duration > 0 ? clamp01(position / duration) : 0;

  const ratioAt = (clientX: number) => {
    const rect = trackRef.current?.getBoundingClientRect();
    if (!rect || rect.width === 0) return 0;
    return clamp01((clientX - rect.left) / rect.width);
  };

  const applySeek = (clientX: number) => {
    if (duration <= 0) return;
    seek(ratioAt(clientX) * duration);
  };

  return (
    <div className="island-media-wrap">
      <div className="island-media-body">
        {view === "lyrics" ? (
          <div className="island-lyrics">
            <LyricsPage />
          </div>
        ) : (
          <div className="island-media-row">
            <div className="island-artwork" aria-hidden="true">
              {media && (
                <span className="island-art-face">
                  <i />
                  <i />
                  <i />
                </span>
              )}
              {media?.artworkUrl && <img src={media.artworkUrl} alt="" />}
              {!media && <MusicIcon />}
            </div>
            <div className="island-media-text">
              {media ? (
                <MarqueeTitle text={media.title} />
              ) : (
                <span className="island-track-title" data-idle="true">
                  Not Playing
                </span>
              )}
              <span className="island-track-artist">{media?.artist ?? ""}</span>
            </div>
          </div>
        )}

        {/* The progress row stays under the player and the lyrics alike: reading
            a lyric is no reason to lose the time or the scrubber. */}
        {live ? (
          <div className="island-live" role="status" aria-label="Live stream">
            <span className="island-live-pill">
              <span className="island-live-dot" aria-hidden="true" />
              Live
            </span>
          </div>
        ) : (
          <div className="island-progress">
            <span className="island-progress-time">{formatDuration(position)}</span>
            <div
              ref={trackRef}
              className="island-progress-track"
              role="slider"
              tabIndex={0}
              aria-label="Seek"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={Math.round(ratio * 100)}
              aria-valuetext={`${formatDuration(position)} of ${formatDuration(duration)}`}
              aria-disabled={media ? undefined : "true"}
              onPointerDown={(event) => {
                if (!media) return;
                event.preventDefault();
                seeking.current = true;
                try {
                  event.currentTarget.setPointerCapture(event.pointerId);
                } catch {
                  // Track inside the strip; the seek still paints 1:1.
                }
                applySeek(event.clientX);
              }}
              onPointerMove={(event) => {
                if (!seeking.current || !media) return;
                applySeek(event.clientX);
              }}
              onPointerUp={(event) => {
                if (!seeking.current) return;
                seeking.current = false;
                if (event.currentTarget.hasPointerCapture(event.pointerId)) {
                  event.currentTarget.releasePointerCapture(event.pointerId);
                }
                applySeek(event.clientX);
              }}
              onKeyDown={(event) => {
                if (!media) return;
                if (event.key === "ArrowRight") seek(position + 5000);
                else if (event.key === "ArrowLeft") seek(position - 5000);
                else if (event.key === "Home") seek(0);
                else if (event.key === "End") seek(duration - 1);
                else return;
                event.preventDefault();
              }}
            >
              <div className="island-progress-rail">
                <div
                  className="island-progress-fill"
                  style={{ "--p": ratio.toFixed(4) } as CSSProperties}
                />
              </div>
            </div>
            <span className="island-progress-time" data-remaining="true">
              -{formatDuration(Math.max(0, duration - position))}
            </span>
          </div>
        )}
      </div>

      <div className="island-controls">
        <button
          className="island-control-side"
          aria-label={view === "lyrics" ? "Show player only" : "Show lyrics"}
          aria-pressed={view === "lyrics"}
          onClick={() => setView(view === "lyrics" ? "player" : "lyrics")}
        >
          <CaptionsIcon />
        </button>

        <div className="island-controls-main">
          <button className="island-transport" aria-label="Previous track" onClick={previousTrack}>
            <PreviousIcon />
          </button>
          <button
            className="island-transport"
            data-primary="true"
            aria-label={media?.playing ? "Pause" : "Play"}
            data-playing={media?.playing ? "true" : undefined}
            onClick={togglePlay}
          >
            <PlayIcon className="island-glyph island-glyph-play" />
            <PauseIcon className="island-glyph island-glyph-pause" />
          </button>
          <button className="island-transport" aria-label="Next track" onClick={nextTrack}>
            <NextIcon />
          </button>
        </div>

        <VolumeControl />
      </div>
    </div>
  );
}


