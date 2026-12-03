import {
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { focusRemaining, useModel } from "../../app/model";
import { formatDuration } from "../../app/format";
import { springPresets } from "../../motion/spring";
import { useVarSpring } from "../../motion/useSpring";
import { Button } from "../../stageshow-kit/controls/Button";
import { TextField } from "../../ui/kit";
import { CheckIcon, PauseIcon, PlayIcon } from "../../ui/icons";
import { IconButton } from "../controls/IconButton";

const KIND_LABEL: Record<string, string> = {
  focus: "Deep work",
  short: "Short break",
  long: "Long break",
};

const PRESETS = [25, 50, 90];

/** Ring geometry: 96px box, r43, 5px stroke — the arc is the session. */
const RING_RADIUS = 43;
const RING_CIRCUMFERENCE = 2 * Math.PI * RING_RADIUS;

/**
 * Deep work. Running or paused: the ring is the page — the countdown sits in
 * its middle and derives from timestamps on every beat (`endAtMs - now`), so
 * throttling and sleep stay honest; pause holds, stop resets. Idle: a
 * segmented length picker whose thumb springs between choices, a custom field
 * that starts on Enter, and one Start key. The Rust thread owns the round
 * hand-over and the notification; the chime arrives as `focus:completed`.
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
  const remaining = focusRemaining(focus);
  const minutes = focus.minutes;

  const progress =
    running || paused
      ? Math.min(1, Math.max(0, 1 - remaining / Math.max(1, focus.totalMs)))
      : 0;

  const pick = (value: number) => {
    rememberFocusMinutes(value);
  };

  const startCustom = (value: string) => {
    const parsed = Number.parseInt(value, 10);
    if (Number.isNaN(parsed)) return;
    const chosen = Math.min(240, Math.max(1, parsed));
    rememberFocusMinutes(chosen);
    startFocus(chosen);
  };

  const caption = running
    ? `${KIND_LABEL[focus.kind] ?? "Deep work"} · Round ${focus.round} of ${focus.roundsTotal}`
    : paused
      ? "Paused — resume when ready"
      : `${KIND_LABEL[focus.kind] ?? "Deep work"} · ${formatDuration(minutes * 60_000)} ready`;

  const doneLabel = `${focus.completedToday} session${
    focus.completedToday === 1 ? "" : "s"
  } done today`;

  const next =
    running && focus.kind === "focus"
      ? "Break after this round"
      : running
        ? "Back to work after this break"
        : null;

  return (
    <div className="page focus-page">
      {running || paused ? (
        <div className="focus-run">
          <div
            className="focus-ring"
            role="progressbar"
            aria-label="Session progress"
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={Math.round(progress * 100)}
            data-paused={paused ? "true" : undefined}
          >
            <svg viewBox="0 0 96 96" aria-hidden="true">
              <circle cx="48" cy="48" r={RING_RADIUS} className="focus-ring-track" />
              <circle
                cx="48"
                cy="48"
                r={RING_RADIUS}
                className="focus-ring-fill"
                strokeDasharray={RING_CIRCUMFERENCE}
                strokeDashoffset={RING_CIRCUMFERENCE * (1 - progress)}
              />
            </svg>
            <span className="focus-ring-time t-display tnum">
              {formatDuration(remaining)}
            </span>
          </div>

          <div className="focus-run-side">
            <p className="t-label focus-caption">{caption}</p>
            {next ? <p className="t-label focus-next">{next}</p> : null}
            <div className="focus-keys">
              {running ? (
                <IconButton tone="quiet" label="Pause" onClick={pauseFocus}>
                  <PauseIcon />
                </IconButton>
              ) : (
                <IconButton tone="quiet" label="Resume" onClick={resumeFocus}>
                  <PlayIcon />
                </IconButton>
              )}
              <IconButton
                tone="accent"
                label="Stop this session"
                onClick={stopFocus}
              >
                <CheckIcon />
              </IconButton>
            </div>
          </div>
        </div>
      ) : (
        <div className="focus-idle">
          <div className="focus-picker">
            <PresetPicker value={minutes} onPick={pick} />
            <TextField
              className="focus-custom"
              width={64}
              aria-label="Custom session length in minutes"
              placeholder="min"
              inputMode="numeric"
              value={custom}
              onChange={(event) =>
                setCustom(event.target.value.replace(/[^\d]/g, ""))
              }
              onFocus={() => setTyping(true)}
              onBlur={() => setTyping(false)}
              onSubmitValue={startCustom}
            />
          </div>

          <div className="focus-actions">
            <Button
              variant="primary"
              size="small"
              onClick={() => startFocus(minutes)}
            >
              Start {minutes} min
            </Button>
            <span className="t-label focus-count">{doneLabel}</span>
          </div>
        </div>
      )}
    </div>
  );
}

/**
 * Segmented session lengths. §3 — the thumb is two independent springs
 * (position and width), and `useVarSpring` re-targets from the live value, so
 * clicking 90 while it is still sliding to 25 continues instead of jumping.
 * Real `<button>`s, so the picker is reachable by keyboard.
 */
function PresetPicker({
  value,
  onPick,
}: {
  value: number;
  onPick: (minutes: number) => void;
}) {
  const listRef = useRef<HTMLDivElement>(null);
  const [geometry, setGeometry] = useState({ x: 0, width: 0 });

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
    <div className="focus-segments" role="group" aria-label="Session length">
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
    </div>
  );
}
