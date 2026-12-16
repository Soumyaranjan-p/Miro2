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

const PRESETS = [25, 50, 90];

/** mm:ss only: a 90-minute session reads 90:00, never 1:30:00. */
function formatTimer(ms: number): string {
  const total = Math.max(0, Math.round(ms / 1000));
  const minutes = Math.floor(total / 60);
  const seconds = total % 60;
  return `${minutes}:${String(seconds).padStart(2, "0")}`;
}

/**
 * Deep work, and the page carries one thing: the timer. The shell's header
 * stands down, so the countdown has nothing beside it to compete with.
 *
 * The number derives from timestamps on every beat (`endAtMs - now`), so
 * throttling and sleep stay honest; pause holds, stop ends. Idle shows the
 * chosen length instead of zeros, because the number is the thing you are
 * about to commit to. The Rust thread owns the round hand-over and the
 * notification; the chime arrives as `focus:completed`.
 *
 * One readout, one 28px control row. A length picked while the clock runs
 * would only apply to the next session, so the picker stands down for the
 * duration instead of quietly doing nothing.
 */
export function FocusPage() {
  const {
    snapshot,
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
  /** A session exists: the clock is either running or holding. */
  const live = running || paused;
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

  /* Leaving the page with the custom field focused must release the hold:
     removing a focused input does not fire blur, and a stuck hold pins the
     notch expanded forever. */
  useEffect(() => () => setTyping(false, "focus-unmount"), [setTyping]);

  const state = running
    ? "Focusing"
    : paused
      ? "Paused"
      : done
        ? "Done"
        : "Ready";

  /** A landed round has nothing left on the clock, so it reads 0:00 rather
   *  than the length of the session you have not started yet. */
  const shown = live
    ? formatTimer(remaining)
    : done
      ? formatTimer(0)
      : formatTimer(minutes * 60_000);

  const countLabel = `${focus.completedToday} session${
    focus.completedToday === 1 ? "" : "s"
  } today`;

  const primary = running
    ? { label: "Pause", act: pauseFocus }
    : paused
      ? { label: "Resume", act: resumeFocus }
      : { label: "Start", act: () => startFocus(minutes) };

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
    // The field disables itself once the session runs, so release the hold
    // here instead of trusting a blur that may never fire.
    setTyping(false, "focus-start");
  };

  return (
    <div className="page focus-page">
      <div className="focus-readout">
        <p className="focus-countdown tnum">{shown}</p>
        <p className="focus-state">
          <span>{state}</span>
          {focus.completedToday > 0 ? (
            <>
              <span className="focus-sep" aria-hidden="true">
                ·
              </span>
              <span className="tnum">{countLabel}</span>
            </>
          ) : null}
        </p>
      </div>

      <div className="focus-controls">
        <PresetPicker
          value={minutes}
          custom={custom}
          disabled={live}
          onPick={pick}
          onCustomChange={setCustom}
          onSubmitCustom={startCustom}
          onTyping={setTyping}
        />

        <div className="focus-actions">
          {live ? (
            <button type="button" className="focus-end" onClick={stopFocus}>
              End
            </button>
          ) : null}
          <Button
            variant="primary"
            size="medium"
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
 * all inside one raised track. §3 — the thumb is two independent springs
 * (position and width), and `useVarSpring` re-targets from the live value, so
 * clicking 90 while it is still sliding to 25 continues instead of jumping.
 * The field shares the track, so the control has nothing to its right and
 * fits the row at any width. Real `<button>`s and a real input, so every way
 * in is reachable by keyboard; while a session is live the whole track is
 * disabled, because the length it sets belongs to the next one.
 */
function PresetPicker({
  value,
  custom,
  disabled,
  onPick,
  onCustomChange,
  onSubmitCustom,
  onTyping,
}: {
  value: number;
  custom: string;
  disabled: boolean;
  onPick: (minutes: number) => void;
  onCustomChange: (value: string) => void;
  onSubmitCustom: (value: string) => void;
  onTyping: (active: boolean, source?: string) => void;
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
      data-disabled={disabled ? "true" : undefined}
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
          disabled={disabled}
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
          disabled={disabled}
          onChange={(event) =>
            onCustomChange(event.target.value.replace(/[^\d]/g, ""))
          }
          onFocus={() => onTyping(true, "focus-input")}
          onBlur={() => onTyping(false, "focus-input")}
          onSubmitValue={onSubmitCustom}
        />
      </span>
    </div>
  );
}
