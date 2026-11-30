import { useState, type CSSProperties } from "react";

import { focusRemaining, useModel } from "../../app/model";
import { formatDuration } from "../../app/format";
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

/**
 * Deep work. Idle: three preset lengths plus a custom field, Start begins
 * the session. Running or paused: the countdown derives from timestamps on
 * every beat (`endAtMs - now`), so throttling and sleep stay honest; pause
 * holds, stop resets. The Rust thread owns the round hand-over and the
 * notification; the chime arrives as `focus:completed`.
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

  const progress = running
    ? Math.min(1, Math.max(0, 1 - remaining / Math.max(1, focus.totalMs)))
    : paused
      ? Math.min(1, Math.max(0, 1 - remaining / Math.max(1, focus.totalMs)))
      : 0;

  const pick = (value: number) => {
    rememberFocusMinutes(value);
  };

  const startCustom = (value: string) => {
    const parsed = Number.parseInt(value, 10);
    if (Number.isNaN(parsed)) return;
    const minutes = Math.min(240, Math.max(1, parsed));
    rememberFocusMinutes(minutes);
    startFocus(minutes);
  };

  const caption = running
    ? `${KIND_LABEL[focus.kind] ?? "Deep work"} · Round ${focus.round} of ${focus.roundsTotal}`
    : paused
      ? "Paused — resume when ready"
      : `${KIND_LABEL[focus.kind] ?? "Deep work"} · ${formatDuration(minutes * 60_000)} ready`;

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
          <div className="focus-row">
            <div className="focus-info">
              <p className="t-label focus-caption">{caption}</p>
              <p className="t-body focus-title tnum">
                {focus.completedToday} session
                {focus.completedToday === 1 ? "" : "s"} done today
              </p>
            </div>

            <span className="focus-big-time t-display tnum">
              {formatDuration(remaining)}
            </span>

            {running ? (
              <IconButton tone="quiet" label="Pause" onClick={pauseFocus}>
                <PauseIcon />
              </IconButton>
            ) : (
              <IconButton tone="quiet" label="Resume" onClick={resumeFocus}>
                <PlayIcon />
              </IconButton>
            )}
            <IconButton tone="accent" label="Stop this session" onClick={stopFocus}>
              <CheckIcon />
            </IconButton>
          </div>

          <div
            className="focus-track"
            role="progressbar"
            aria-label="Session progress"
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={Math.round(progress * 100)}
          >
            <div
              className="focus-bar"
              style={{ "--focus-p": progress.toFixed(4) } as CSSProperties}
            />
          </div>

          {next ? <p className="t-label focus-next">{next}</p> : null}
        </div>
      ) : (
        <div className="focus-idle">
          <div className="focus-presets">
            {PRESETS.map((preset) => (
              <Button
                key={preset}
                size="small"
                variant={minutes === preset ? "secondary" : "ghost"}
                className="focus-preset"
                data-active={minutes === preset ? "true" : undefined}
                onClick={() => pick(preset)}
              >
                {preset}
              </Button>
            ))}
            <TextField
              className="focus-custom"
              width={74}
              aria-label="Custom session length in minutes"
              placeholder="min"
              inputMode="numeric"
              value={custom}
              onChange={(event) => setCustom(event.target.value.replace(/[^\d]/g, ""))}
              onFocus={() => setTyping(true)}
              onBlur={() => setTyping(false)}
              onSubmitValue={startCustom}
            />
            <Button
              variant="primary"
              size="small"
              className="focus-start"
              onClick={() => startFocus(minutes)}
            >
              Start {minutes} min
            </Button>
          </div>

          <p className="t-label focus-next">
            {focus.completedToday} session{focus.completedToday === 1 ? "" : "s"} done today
          </p>
        </div>
      )}
    </div>
  );
}
