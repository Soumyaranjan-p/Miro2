import {
  useCallback,
  useEffect,
  useRef,
  useState,
  useId,
  type CSSProperties,
} from "react";

import "./WifiHudPulse.css";

export interface WifiHudPulseProps {
  connected: boolean;
  networkName: string;
  hideAfter?: number;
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

const clamp01 = (value: number) => Math.min(1, Math.max(0, value));
const easeOut = (p: number) => 1 - (1 - p) ** 3;
const gauss = (p: number, m: number, s: number) =>
  Math.exp(-((p - m) ** 2) / (2 * s * s));
const ecg = (p: number) =>
  gauss(p, 0.5, 0.018) -
  0.35 * gauss(p, 0.45, 0.015) -
  0.3 * gauss(p, 0.56, 0.02) +
  0.18 * gauss(p, 0.78, 0.05);

const TRACE_W = 92;
const TRACE_MID = 14;

export function WifiHudPulse({
  connected,
  networkName,
  hideAfter = 2800,
}: WifiHudPulseProps) {
  const reduced = useReducedMotion();
  const clipId = useId().replace(/:/g, "");
  const openSpring = useSpring(0, 260, 22, reduced);

  const timerRef = useRef(0);
  const openTargetRef = useRef(0);
  const lastNameRef = useRef(networkName);
  const eventStartRef = useRef(0);

  const openTo = useCallback(
    (target: number) => {
      openTargetRef.current = target;
      openSpring.setTarget(target);
    },
    [openSpring],
  );

  // The card is event-driven: it opens when `connected` or the network name
  // moves away from the value this component last saw. Mounting must not
  // raise it -- the network already joined when Miro started is the machine's
  // state, not an event -- and dev builds double-invoke mount effects, so
  // the last-seen value is state: both mount passes read the same null and
  // skip. The last non-empty name is kept for the disconnected text.
  const [seen, setSeen] = useState<{
    connected: boolean;
    networkName: string;
  } | null>(null);

  useEffect(() => {
    if (networkName) lastNameRef.current = networkName;
    if (!seen) {
      setSeen({ connected, networkName });
      return;
    }
    if (seen.connected === connected && seen.networkName === networkName) return;
    setSeen({ connected, networkName });
    eventStartRef.current = performance.now() / 1000;
    openTo(1);
    window.clearTimeout(timerRef.current);
    timerRef.current = window.setTimeout(() => {
      openTo(0);
    }, hideAfter);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [connected, networkName, hideAfter]);

  useEffect(() => () => window.clearTimeout(timerRef.current), []);

  // Total seconds running, for the trace scroll. The loop runs only while
  // the pill is visible, so a closed HUD costs no frames.
  const [t, setT] = useState(0);
  const traceActive = openSpring.value > 0.001 || openTargetRef.current === 1;
  useEffect(() => {
    if (reduced || !traceActive) {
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
  }, [reduced, traceActive]);

  const openUsed = Math.min(1.15, Math.max(0, openSpring.value));
  const w = 150 + 170 * openUsed;
  const h = 30 + 24 * openUsed;
  const r = 10 + 10 * openUsed;

  const left = 6;
  const right = 6 + w;
  const notchD = `M ${left - 6} 0 Q ${left} 0 ${left} 6 L ${left} ${h - r} Q ${left} ${h} ${left + r} ${h} L ${right - r} ${h} Q ${right} ${h} ${right} ${h - r} L ${right} 6 Q ${right} 0 ${right + 6} 0 Z`;

  const contentAlpha = Math.min(1, Math.max(0, openUsed * 1.4 - 0.3));

  const age = reduced ? 10 : Math.max(0, t - eventStartRef.current);
  const amp = connected
    ? 11 * easeOut(clamp01((age - 0.2) / 0.5))
    : 11 * (1 - easeOut(clamp01(age / 0.7)));
  const traceColor = !connected && age >= 0.3 ? "#e5625a" : "#f5f5f7";
  const sweepLimit = connected ? Math.min(age * 300, TRACE_W) : TRACE_W;

  const traceY = (x: number) => {
    const p = (((x - t * 60) / 64) % 1 + 1) % 1;
    return TRACE_MID - amp * ecg(p);
  };
  const points: string[] = [];
  for (let x = 0; x < sweepLimit; x += 1.5) {
    points.push(`${x},${traceY(x).toFixed(2)}`);
  }
  if (sweepLimit > 0) {
    points.push(`${sweepLimit},${traceY(sweepLimit).toFixed(2)}`);
  }
  const sweeping = connected && sweepLimit < TRACE_W;

  if (openTargetRef.current === 0 && openSpring.value <= 0.001) return null;

  return (
    <div className="whp">
      <svg
        width={w + 12}
        height={h}
        viewBox={`0 0 ${w + 12} ${h}`}
        className="whp-svg"
      >
        <defs>
          <clipPath id={clipId}>
            <path d={notchD} />
          </clipPath>
        </defs>
        <path d={notchD} fill="#000" />
      </svg>
      <div
        className="whp-content"
        role="status"
        style={{ opacity: contentAlpha } as CSSProperties}
      >
        <svg
          className="whp-trace"
          width={TRACE_W}
          height={28}
          viewBox={`0 0 ${TRACE_W} 28`}
          aria-hidden="true"
        >
          <polyline
            points={points.join(" ")}
            fill="none"
            stroke={traceColor}
            strokeWidth={1.3}
            strokeLinejoin="round"
            strokeLinecap="round"
          />
          {sweeping && (
            <circle cx={sweepLimit} cy={traceY(sweepLimit)} r={1} fill={traceColor} />
          )}
        </svg>
        <span className="whp-divider" aria-hidden="true" />
        <div className="whp-text">
          <span
            className={
              connected ? "whp-title" : "whp-title whp-title-disconnected"
            }
          >
            {connected ? networkName : "Disconnected"}
          </span>
          <span className="whp-sub">
            {connected ? "Connected" : lastNameRef.current}
          </span>
        </div>
      </div>
    </div>
  );
}

export default WifiHudPulse;
