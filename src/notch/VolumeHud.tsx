import { useEffect, useRef, useState, type CSSProperties } from "react";

import { useModel } from "../app/model";
import {
  ChevronDownIcon,
  ChevronUpIcon,
  VolumeHighIcon,
  VolumeLowIcon,
  VolumeMutedIcon,
} from "../ui/icons";

/** Long enough to read the new level, short enough to never feel in the way. */
const HOLD_MS = 1_500;
const SEGMENTS = 12;

/**
 * The volume HUD: a short card inside the notch that answers one question —
 * "what did the level just become?". It is mounted for the life of the notch
 * and only fades in on a change, so a drag that passes 20 levels repaints the
 * same elements instead of mounting twenty cards. The segments, the number and
 * the direction caret all animate from their current value, never from zero,
 * and the card leaves along the top edge it came from (§7). Every change
 * restarts the hold, so the card never dismisses mid-gesture.
 */
export function VolumeHud() {
  const { snapshot, phase } = useModel();
  const muted = snapshot.volume.muted;
  const level = muted ? 0 : snapshot.volume.volume;

  const previous = useRef(level);
  const timer = useRef(0);
  const [visible, setVisible] = useState(false);
  const [direction, setDirection] = useState<"up" | "down">("up");

  useEffect(() => {
    const from = previous.current;
    if (from === level) return;
    previous.current = level;
    setDirection(level > from ? "up" : "down");
    setVisible(true);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setVisible(false), HOLD_MS);
  }, [level]);

  useEffect(() => () => window.clearTimeout(timer.current), []);

  const lit = level === 0 ? 0 : Math.max(1, Math.round((level / 100) * SEGMENTS));
  const Icon = muted ? VolumeMutedIcon : level <= 33 ? VolumeLowIcon : VolumeHighIcon;
  const Delta = direction === "up" ? ChevronUpIcon : ChevronDownIcon;

  return (
    <div
      className="volume-hud"
      data-phase={phase}
      data-visible={visible ? "true" : undefined}
      data-muted={muted ? "true" : undefined}
      role="status"
      aria-live="polite"
      aria-hidden={visible ? undefined : "true"}
    >
      <div className="volume-hud-card">
        <span className="volume-hud-icon" aria-hidden="true">
          <Icon />
        </span>
        <span className="volume-hud-meter" aria-hidden="true">
          {Array.from({ length: SEGMENTS }, (_, i) => (
            <i
              key={i}
              className="volume-hud-seg"
              data-on={i < lit ? "true" : undefined}
              style={{ "--h": 5 + (i / (SEGMENTS - 1)) * 6 } as CSSProperties}
            />
          ))}
        </span>
        <span className="volume-hud-reading">
          {!muted && (
            <span
              key={level}
              className="volume-hud-delta"
              data-direction={direction}
              aria-hidden="true"
            >
              <Delta />
            </span>
          )}
          <span className="volume-hud-value">
            <span
              key={muted ? "muted" : level}
              className="t-title tnum volume-hud-tick"
            >
              {muted ? "Muted" : `${level}%`}
            </span>
          </span>
        </span>
      </div>
    </div>
  );
}
