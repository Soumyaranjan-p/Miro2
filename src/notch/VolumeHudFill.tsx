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
  hideAfter?: number;
  onHidden?: () => void;
}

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

  return { value, setTarget, velocityRef };
}

export function VolumeHudFill({
  level,
  muted,
  hideAfter = 1600,
  onHidden,
}: VolumeHudFillProps) {
  const reduced = useReducedMotion();
  const clipId = useId().replace(/:/g, "");
  const openSpring = useSpring(0, 260, 22, reduced);
  const levelSpring = useSpring(level / 100, 220, 20, reduced);

  const firstRef = useRef(true);
  const timerRef = useRef(0);
  const openTargetRef = useRef(0);
  const wasOpenRef = useRef(false);
  const hiddenFiredRef = useRef(false);

  const openTo = useCallback(
    (target: number) => {
      openTargetRef.current = target;
      openSpring.setTarget(target);
      if (target === 1) {
        wasOpenRef.current = true;
        hiddenFiredRef.current = false;
      }
    },
    [openSpring],
  );

  // Auto-collapse: open on every level/muted change, restart timer.
  useEffect(() => {
    if (firstRef.current) {
      firstRef.current = false;
      levelSpring.setTarget(level / 100);
      return;
    }
    levelSpring.setTarget(level / 100);
    openTo(1);
    window.clearTimeout(timerRef.current);
    timerRef.current = window.setTimeout(() => {
      openTo(0);
    }, hideAfter);
    return () => window.clearTimeout(timerRef.current);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [level, muted, hideAfter]);

  // onHidden when closing finishes.
  useEffect(() => {
    if (
      openTargetRef.current === 0 &&
      openSpring.value === 0 &&
      wasOpenRef.current &&
      !hiddenFiredRef.current
    ) {
      hiddenFiredRef.current = true;
      wasOpenRef.current = false;
      onHidden?.();
    }
  }, [openSpring.value, onHidden]);

  useEffect(() => () => window.clearTimeout(timerRef.current), []);

  // Time for wave. The loop runs only while the HUD is visible: this
  // component is always mounted, and an unconditional 60fps setState for a
  // hidden pill would re-render it forever.
  const [t, setT] = useState(0);
  const waveActive = openSpring.value > 0.001 || openTargetRef.current === 1;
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

  const openUsed = Math.min(1.15, Math.max(0, openSpring.value));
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
  if (openTargetRef.current === 0 && openSpring.value <= 0.001) return null;

  return (
    <div className="vhf">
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