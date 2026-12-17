import {
  useCallback,
  useEffect,
  useRef,
  useState,
  useId,
  type CSSProperties,
} from "react";

import "./VolumeHudFill.css";

export interface VolumeHudFillProps {
  level: number;
  muted: boolean;
  /** Bumps once per real volume event; state-only syncs leave it unchanged. */
  event: number;
  hideAfter?: number;
  onHidden?: () => void;
}

// Exit length. Faster than the enter spring (~350ms) so the HUD gets out of
// the way, and matched to the transient card exit language.
const EXIT_MS = 190;

function useReducedMotion(): boolean {
  const [reduced, setReduced] = useState(
    typeof window !== "undefined" &&
      window.matchMedia("(prefers-reduced-motion: reduce)").matches,
  );
  useEffect(() => {
    if (typeof window === "undefined") return;
    const mq = window.matchMedia("(prefers-reduced-motion: reduce)");
    const onChange = () => setReduced(mq.matches);
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, []);
  return reduced;
}

interface SpringHandle {
  value: number;
  setTarget: (target: number) => void;
  /** Jump to a value with no motion, and stop any running frame loop. */
  reset: (value: number) => void;
  velocityRef: { current: number };
}

function useSpring(
  initial: number,
  k: number,
  c: number,
  reduced: boolean,
): SpringHandle {
  const [value, setValue] = useState(initial);
  const targetRef = useRef(initial);
  const xRef = useRef(initial);
  const vRef = useRef(0);
  const rafRef = useRef(0);
  const lastRef = useRef(0);
  const velocityRef = useRef(0);

  const setTarget = useCallback(
    (target: number) => {
      targetRef.current = target;
      if (reduced) {
        xRef.current = target;
        vRef.current = 0;
        velocityRef.current = 0;
        setValue(target);
        return;
      }
      if (!rafRef.current) {
        lastRef.current = performance.now();
        const step = (now: number) => {
          const frameDt = Math.min(0.05, (now - lastRef.current) / 1000);
          lastRef.current = now;
          const subDt = frameDt / 4;
          let x = xRef.current;
          let v = vRef.current;
          const target = targetRef.current;
          for (let i = 0; i < 4; i++) {
            const acc = k * (target - x) - c * v;
            v += acc * subDt;
            x += v * subDt;
          }
          xRef.current = x;
          vRef.current = v;
          velocityRef.current = v;
          setValue(x);
          const settled =
            Math.abs(v) < 1e-4 && Math.abs(x - target) < 1e-4;
          if (settled) {
            xRef.current = target;
            vRef.current = 0;
            velocityRef.current = 0;
            setValue(target);
            rafRef.current = 0;
          } else {
            rafRef.current = requestAnimationFrame(step);
          }
        };
        rafRef.current = requestAnimationFrame(step);
      }
    },
    [reduced, k, c],
  );

  useEffect(() => {
    return () => {
      if (rafRef.current) cancelAnimationFrame(rafRef.current);
      rafRef.current = 0;
    };
  }, []);

  const reset = useCallback((value: number) => {
    targetRef.current = value;
    xRef.current = value;
    vRef.current = 0;
    velocityRef.current = 0;
    if (rafRef.current) {
      cancelAnimationFrame(rafRef.current);
      rafRef.current = 0;
    }
    setValue(value);
  }, []);

  return { value, setTarget, reset, velocityRef };
}

export function VolumeHudFill({
  level,
  muted,
  event,
  hideAfter = 1600,
  onHidden,
}: VolumeHudFillProps) {
  const reduced = useReducedMotion();
  const clipId = useId().replace(/:/g, "");
  const openSpring = useSpring(0, 260, 22, reduced);
  const levelSpring = useSpring(level / 100, 220, 20, reduced);

  // The HUD is event-driven: a real volume event (the `event` counter moves)
  // opens it when the level or mute flag also moved away from the value this
  // component last saw. Mounting must not raise it -- and dev builds
  // double-invoke mount effects, so a "first run" flag is not enough -- and
  // a state-only sync (default output switched) carries no event, so it
  // retargets the liquid without raising the pill.
  const lastRef = useRef({ level, muted, event });
  // The close is latched. The pill is removed the moment the exit ends, and
  // only a new level/mute change raises it again, so a dropping spring or a
  // repaint cannot blink a tiny pill back after the card has shut.
  const [visible, setVisible] = useState(false);
  // The exit is a transient-style fade plus lift, not a spring shrink. The
  // shrink clipped the pill down to 120x24 and looked like a cut, so the
  // pill holds its opened shape and leaves whole.
  const [closing, setClosing] = useState(false);
  const timerRef = useRef(0);
  const closeTimerRef = useRef(0);
  const openTargetRef = useRef(0);
  const hiddenFiredRef = useRef(false);

  const openTo = useCallback(() => {
    window.clearTimeout(closeTimerRef.current);
    closeTimerRef.current = 0;
    openTargetRef.current = 1;
    openSpring.setTarget(1);
    setClosing(false);
    setVisible(true);
    hiddenFiredRef.current = false;
  }, [openSpring]);

  const closeHud = useCallback(() => {
    openTargetRef.current = 0;
    setClosing(true);
    window.clearTimeout(closeTimerRef.current);
    closeTimerRef.current = window.setTimeout(() => {
      setVisible(false);
      setClosing(false);
      // Reset the open spring out of sight, so the next open starts fresh.
      // It jumps instead of animating: a spring run after the pill is gone
      // repaints this component at 60fps for ~470ms with nothing on screen.
      openSpring.reset(0);
      if (!hiddenFiredRef.current) {
        hiddenFiredRef.current = true;
        onHidden?.();
      }
    }, EXIT_MS);
  }, [openSpring, onHidden]);

  // Auto-collapse: open on every real level/muted event, restart the timer.
  useEffect(() => {
    levelSpring.setTarget(level / 100);
    const last = lastRef.current;
    lastRef.current = { level, muted, event };
    if (last.level === level && last.muted === muted) return;
    if (last.event === event) return;
    openTo();
    window.clearTimeout(timerRef.current);
    timerRef.current = window.setTimeout(closeHud, hideAfter);
    return () => window.clearTimeout(timerRef.current);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [level, muted, event, hideAfter]);

  useEffect(() => {
    return () => {
      window.clearTimeout(timerRef.current);
      window.clearTimeout(closeTimerRef.current);
    };
  }, []);

  // Time for wave. The loop runs only while the HUD is visible: this
  // component is always mounted, and an unconditional 60fps setState for a
  // hidden pill would re-render it forever.
  const [t, setT] = useState(0);
  const waveActive =
    visible && (openSpring.value > 0.001 || openTargetRef.current === 1);
  useEffect(() => {
    if (reduced || !waveActive) {
      if (reduced) setT(0);
      return;
    }
    let raf = 0;
    const loop = () => {
      setT(performance.now() / 1000);
      raf = requestAnimationFrame(loop);
    };
    raf = requestAnimationFrame(loop);
    return () => cancelAnimationFrame(raf);
  }, [reduced, waveActive]);

  // While closing the pill keeps its opened shape: the fade and lift do the
  // leaving, so there is no shrink frame that reads as a pop.
  const openUsed = closing
    ? 1
    : Math.min(1.15, Math.max(0, openSpring.value));
  const w = 120 + 90 * openUsed;
  const h = 24 + 20 * openUsed;
  const r = 8 + 8 * openUsed;

  const levelVal = Math.min(1.04, Math.max(0, levelSpring.value));
  const top = h - levelVal * (h - 4) * openUsed;

  const levelSpeed = Math.abs(levelSpring.velocityRef.current);
  const amp = reduced
    ? 1.2
    : 1.2 + Math.min(levelSpeed * 26, 7);

  const left = 6;
  const right = 6 + w;

  // notch path
  const notchD = `M ${left - 6} 0 Q ${left} 0 ${left} 6 L ${left} ${h - r} Q ${left} ${h} ${left + r} ${h} L ${right - r} ${h} Q ${right} ${h} ${right} ${h - r} L ${right} 6 Q ${right} 0 ${right + 6} 0 Z`;

  // liquid path
  const xs: number[] = [];
  for (let xi = 0; xi <= w; xi += 4) xs.push(xi);
  if (xs[xs.length - 1] !== w) xs.push(w);
  const topPts = xs.map((xi) => {
    const xsvg = left + xi;
    const y =
      top +
      amp * Math.sin(xsvg * 0.045 + t * 6) +
      amp * 0.5 * Math.sin(xsvg * 0.11 - t * 4.2);
    return { x: xsvg, y };
  });
  let liquidD = `M ${left} ${h}`;
  if (topPts.length) {
    liquidD += ` L ${topPts[0].x} ${topPts[0].y}`;
    for (let i = 1; i < topPts.length; i++) {
      liquidD += ` L ${topPts[i].x} ${topPts[i].y}`;
    }
  }
  liquidD += ` L ${right} ${h} Z`;

  const textOpacity = Math.max(0, Math.min(1, openUsed * 1.4 - 0.4));

  // Where the liquid surface cuts the number, sampled at the number's x
  // with the same wave the path uses. The number renders as two clipped
  // copies (light above the surface, dark below) instead of a difference
  // blend: blend plus fade opacity left near-white text invisible on the
  // white fill in the Tauri webview.
  const textTop = h / 2 - 6;
  const surfX = right - 19;
  const surfY =
    top +
    amp * Math.sin(surfX * 0.045 + t * 6) +
    amp * 0.5 * Math.sin(surfX * 0.11 - t * 4.2);
  const splitPct = Math.min(100, Math.max(0, ((surfY - textTop) / 12) * 100));

  // Hide completely when closed so no idle black notch overlaps the real notch.
  // The component stays mounted, so reopen on level/muted change still works.
  if (!visible) return null;

  return (
    <div className="vhf" data-closing={closing ? "true" : undefined}>
      <svg
        width={w + 12}
        height={h}
        viewBox={`0 0 ${w + 12} ${h}`}
        className="vhf-svg"
      >
        <defs>
          <clipPath id={clipId}>
            <path d={notchD} />
          </clipPath>
        </defs>
        <path d={notchD} fill="#000" />
        <g clipPath={`url(#${clipId})`}>
          <path
            d={liquidD}
            fill={muted ? "#3a3a3c" : "#f5f5f7"}
          />
        </g>
      </svg>
      <div
        className="vhf-text"
        style={{ opacity: textOpacity } as CSSProperties}
      >
        {muted ? (
          <span className="vhf-muted">Muted</span>
        ) : (
          <>
            <span
              className="vhf-text-above"
              style={
                {
                  clipPath: `inset(0 0 ${100 - splitPct}% 0)`,
                } as CSSProperties
              }
            >
              {Math.round(level)}
            </span>
            <span
              className="vhf-text-below"
              aria-hidden="true"
              style={
                { clipPath: `inset(${splitPct}% 0 0 0)` } as CSSProperties
              }
            >
              {Math.round(level)}
            </span>
          </>
        )}
      </div>
    </div>
  );
}

export default VolumeHudFill;