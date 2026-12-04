import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { focusRemaining, useModel } from "../../app/model";
import { springPresets } from "../../motion/spring";
import { useVarSpring } from "../../motion/useSpring";
import { Button } from "../../stageshow-kit/controls/Button";
import { TextField } from "../../ui/kit";
import { UndoIcon } from "../../ui/icons";

const PRESETS = [25, 50, 90];

/** What the ↺ key puts a fresh session back to. */
const DEFAULT_MINUTES = 25;

/** Date reads short on purpose — the row is 40px, not a heading. */
const dateFmt = new Intl.DateTimeFormat("en-GB", {
  weekday: "short",
  day: "numeric",
  month: "short",
});

/** mm:ss only: a 90-minute session reads 90:00, never 1:30:00. */
function formatTimer(ms: number): string {
  const total = Math.max(0, Math.round(ms / 1000));
  const minutes = Math.floor(total / 60);
  const seconds = total % 60;
  return `${minutes}:${String(seconds).padStart(2, "0")}`;
}

type Status = "READY" | "FOCUSING" | "PAUSED" | "DONE";

/**
 * Deep work. The countdown is the page: it derives from timestamps on every
 * beat (`endAtMs - now`), so throttling and sleep stay honest; pause holds,
 * stop resets. Idle shows the chosen length instead of zeros, because the
 * number is the thing you are about to commit to. The Rust thread owns the
 * round hand-over and the notification; the chime arrives as
 * `focus:completed`.
 *
 * The page keeps one shape only: the number. Nothing else draws a line across
 * the panel, so the digits stay the whole composition.
 */
export function FocusPage() {
  const {
    snapshot,
    clock,
    startFocus,
    pauseFocus,
    resumeFocus,
    stopFocus,
    rememberFocusMinutes,
    setTyping,
  } = useModel();
  const focus = snapshot.focus;

  const [custom, setCustom] = useState("");

  const running = focus.running;
  const paused = !running && focus.pausedMs > 0;
  const remaining = focusRemaining(focus);
  const minutes = focus.minutes;

  /** DONE is the beat right after a round lands; it rests back to READY. */
  const [done, setDone] = useState(false);
  const completedRef = useRef(focus.completedToday);
  const doneTimer = useRef(0);

  useEffect(() => {
    if (focus.completedToday === completedRef.current) return;
    const finished = focus.completedToday > completedRef.current;
    completedRef.current = focus.completedToday;
    if (!finished) return;
    setDone(true);
    window.clearTimeout(doneTimer.current);
    doneTimer.current = window.setTimeout(() => setDone(false), 5_000);
  }, [focus.completedToday]);

  useEffect(() => () => window.clearTimeout(doneTimer.current), []);

  const status: Status = running
    ? "FOCUSING"
    : paused
      ? "PAUSED"
      : done
        ? "DONE"
        : "READY";

  const shown =
    running || paused ? formatTimer(remaining) : formatTimer(minutes * 60_000);

  const date = dateFmt.format(clock).replace(", ", " ");
  const time = `${String(clock.getHours()).padStart(2, "0")}:${String(
    clock.getMinutes(),
  ).padStart(2, "0")}`;

  const countLabel = `${focus.completedToday} session${
    focus.completedToday === 1 ? "" : "s"
  } today`;

  const primary = running
    ? { label: "Pause", act: pauseFocus }
    : paused
      ? { label: "Resume", act: resumeFocus }
      : { label: `Start ${minutes} min`, act: () => startFocus(minutes) };

  const pick = (value: number) => {
    // A preset is chosen, so the typed length is no longer the one in play.
    setCustom("");
    rememberFocusMinutes(value);
  };

  const startCustom = (value: string) => {
    const parsed = Number.parseInt(value, 10);
    if (Number.isNaN(parsed)) return;
    const chosen = Math.min(240, Math.max(1, parsed));
    rememberFocusMinutes(chosen);
    startFocus(chosen);
  };

  /** ↺ ends a running or paused session; idle, it clears the custom length
   *  and returns the picker to the default. */
  const reset = () => {
    if (running || paused) {
      stopFocus();
      return;
    }
    setCustom("");
    rememberFocusMinutes(DEFAULT_MINUTES);
  };

  return (
    <div className="page focus-page">
      <div className="focus-top">
        <span className="focus-date">{date}</span>
        <span className="focus-clock">{time}</span>
      </div>

      <div className="focus-center">
        <div className="focus-countdown">{shown}</div>
        <div className="focus-status">{status}</div>
      </div>

      <div className="focus-bottom">
        <PresetPicker
          value={minutes}
          custom={custom}
          onPick={pick}
          onCustomChange={setCustom}
          onSubmitCustom={startCustom}
          onTyping={setTyping}
        />

        <div className="focus-meta">
          <span className="focus-count">{countLabel}</span>
          <button
            type="button"
            className="focus-reset"
            aria-label="Reset session"
            onClick={reset}
          >
            <UndoIcon size={16} />
          </button>
          <Button
            variant="primary"
            size="small"
            className="focus-start"
            onClick={primary.act}
          >
            {primary.label}
          </Button>
        </div>
      </div>
    </div>
  );
}

/**
 * Segmented session lengths plus the custom "min" field as the fourth slot,
 * all inside one #141416 track. §3 — the thumb is two independent springs
 * (position and width), and `useVarSpring` re-targets from the live value, so
 * clicking 90 while it is still sliding to 25 continues instead of jumping.
 * The field shares the track, so the control has nothing to its right and
 * fits the row at any width. Real `<button>`s and a real input, so every way
 * in is reachable by keyboard.
 */
function PresetPicker({
  value,
  custom,
  onPick,
  onCustomChange,
  onSubmitCustom,
  onTyping,
}: {
  value: number;
  custom: string;
  onPick: (minutes: number) => void;
  onCustomChange: (value: string) => void;
  onSubmitCustom: (value: string) => void;
  onTyping: (active: boolean) => void;
}) {
  const listRef = useRef<HTMLDivElement>(null);
  const [geometry, setGeometry] = useState({ x: 0, width: 0 });

  /** A length outside the presets is a custom one: the field is the slot
   *  the thumb belongs to. */
  const customActive = !PRESETS.includes(value);

  useLayoutEffect(() => {
    const measure = () => {
      const active =
        listRef.current?.querySelector<HTMLElement>('[data-active="true"]');
      setGeometry(
        active
          ? { x: active.offsetLeft, width: active.offsetWidth }
          : { x: 0, width: 0 },
      );
    };

    measure();
    // §15 — the label is SF Pro, so measure again once the face is settled.
    void document.fonts?.ready.then(measure).catch(() => undefined);
    return () => undefined;
  }, [value]);

  const bindX = useVarSpring(
    geometry.x,
    springPresets.tab,
    "--seg-x",
    (v) => `${v.toFixed(2)}px`,
    geometry.x,
  );
  const bindWidth = useVarSpring(
    geometry.width,
    springPresets.tab,
    "--seg-w",
    (v) => `${v.toFixed(2)}px`,
    geometry.width,
  );
  const bindThumb = useMemo(
    () => (node: HTMLElement | null) => {
      bindX(node);
      bindWidth(node);
    },
    [bindX, bindWidth],
  );

  return (
    <div
      ref={listRef}
      className="focus-segments"
      role="group"
      aria-label="Session length"
    >
      {geometry.width > 0 ? (
        <span ref={bindThumb} className="focus-segment-thumb" aria-hidden="true" />
      ) : null}
      {PRESETS.map((preset) => (
        <button
          key={preset}
          type="button"
          className="focus-segment"
          data-active={value === preset ? "true" : undefined}
          aria-pressed={value === preset}
          onClick={() => onPick(preset)}
        >
          {preset}
        </button>
      ))}
      <span
        className="focus-custom"
        data-active={customActive ? "true" : undefined}
      >
        <TextField
          aria-label="Custom session length in minutes"
          placeholder="min"
          inputMode="numeric"
          value={custom}
          onChange={(event) =>
            onCustomChange(event.target.value.replace(/[^\d]/g, ""))
          }
          onFocus={() => onTyping(true)}
          onBlur={() => onTyping(false)}
          onSubmitValue={onSubmitCustom}
        />
      </span>
    </div>
  );
}
