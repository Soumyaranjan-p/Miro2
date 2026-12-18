import { useCallback, useEffect, useRef, useState } from "react";

import { useModel } from "../app/model";
import { notchFlash } from "../ipc/client";
import { Count } from "../stageshow-kit/motion/Count";
import { Meter } from "../stageshow-kit/parts/Meter";
import { HeadphonesIcon } from "../ui/icons";

interface TransientBase {
  id: number;
}

interface BluetoothTransient extends TransientBase {
  kind: "bt-disconnect";
  name: string;
  batteryPercent: number | null;
}

type Transient = BluetoothTransient;

type TransientInput = Omit<BluetoothTransient, "id">;

/** Long enough to read, short enough to never feel like an interruption. */
const BLUETOOTH_MS = 3_000;
const EXIT_MS = 200;
/** Keep the pill risen past the card, plus one poll of slack, matching the
 *  Wi-Fi card's window (its hold outlasts its 3s card the same way). */
const FLASH_SLACK_MS = 800;

/**
 * Transient states, not pages: Bluetooth audio devices leaving play a short
 * card inside the notch and dismiss themselves. The layer is
 * pointer-events: none, so it can never block whatever the user is doing;
 * events queue and play one at a time. Enter and exit take the same vertical
 * path (§7), exit is faster than enter, and reduced motion swaps the movement
 * for a cross-fade in CSS.
 */
export function TransientLayer() {
  const { bluetooth, phase, isPreview, setPreviewPhase } = useModel();
  const [current, setCurrent] = useState<Transient | null>(null);
  const [leaving, setLeaving] = useState(false);

  const queueRef = useRef<Transient[]>([]);
  const idRef = useRef(0);
  const currentRef = useRef<Transient | null>(null);
  const busyRef = useRef(false);
  const timerRef = useRef(0);
  const dismissRef = useRef<() => void>(() => undefined);
  const prevDevicesRef = useRef<Map<string, string> | null>(null);
  const previewPushedRef = useRef(false);
  /** Rehearsal only: `?hold=1` keeps the deep-linked card up for a still. */
  const holdRef = useRef(false);
  const phaseRef = useRef(phase);
  phaseRef.current = phase;

  /** Rise out of the resting sliver for the length of this card. */
  const riseFromSliver = useCallback(
    () => {
      if (holdRef.current) return;
      const holdMs = BLUETOOTH_MS + FLASH_SLACK_MS;
      if (isPreview) {
        // The preview machine has no flash: raise the pill and let the
        // normal leave timers sink it again after the card.
        if (phaseRef.current === "sliver") setPreviewPhase("collapsed");
        return;
      }
      void notchFlash(holdMs);
    },
    [isPreview, setPreviewPhase],
  );

  /** Put one card up and schedule its own dismissal. */
  const present = useCallback(
    (next: Transient | null) => {
      currentRef.current = next;
      setCurrent(next);
      if (next) riseFromSliver();
      if (next && !holdRef.current) {
        timerRef.current = window.setTimeout(() => dismissRef.current(), BLUETOOTH_MS);
      } else if (!next) {
        busyRef.current = false;
      }
    },
    [riseFromSliver],
  );

  /** Exit the current card along its entry path, then show the next one.
   *  With nothing on screen there is nothing to exit: the first card enters
   *  straight away, otherwise it would mount in the exit pose and the notch
   *  would sit empty for 200ms first, a blink.
   */
  const dequeueAndShow = useCallback(() => {
    if (!currentRef.current) {
      present(queueRef.current.shift() ?? null);
      return;
    }
    setLeaving(true);
    window.setTimeout(() => {
      setLeaving(false);
      present(queueRef.current.shift() ?? null);
    }, EXIT_MS);
  }, [present]);

  const dismiss = useCallback(() => {
    window.clearTimeout(timerRef.current);
    dequeueAndShow();
  }, [dequeueAndShow]);

  useEffect(() => {
    dismissRef.current = dismiss;
  }, [dismiss]);

  const enqueue = useCallback(
    (transient: TransientInput) => {
      queueRef.current.push({ ...transient, id: ++idRef.current } as Transient);
      if (busyRef.current) return;
      busyRef.current = true;
      dequeueAndShow();
    },
    [dequeueAndShow],
  );

  // Bluetooth audio devices leaving, on any state change.
  useEffect(() => {
    const devices = bluetooth?.devices ?? [];
    const prev = prevDevicesRef.current;
    prevDevicesRef.current = new Map(
      devices.map((device) => [device.id, device.name]),
    );
    if (!prev) return;

    for (const [id, name] of prev) {
      if (!prevDevicesRef.current.has(id)) {
        enqueue({ kind: "bt-disconnect", name, batteryPercent: null });
      }
    }
  }, [bluetooth, enqueue]);

  // Preview deep link: ?transient=bt-disconnect plays one event on load so
  // the motion can be reviewed in a browser tab.
  useEffect(() => {
    if (!import.meta.env.DEV || previewPushedRef.current) return;
    previewPushedRef.current = true;
    const params = new URLSearchParams(window.location.search);
    holdRef.current = params.get("hold") === "1";
    if (params.get("transient") === "bt-disconnect") {
      enqueue({ kind: "bt-disconnect", name: "Pixel Buds Pro", batteryPercent: null });
    }
  }, [enqueue]);

  useEffect(() => () => window.clearTimeout(timerRef.current), []);

  if (!current) return null;

  const level =
    current.batteryPercent == null
      ? null
      : Math.min(100, Math.max(0, current.batteryPercent));

  return (
    <div
      className="transient"
      data-phase={phase}
      data-leaving={leaving || undefined}
      role="status"
      aria-live="polite"
    >
      <div className="transient-card" key={current.id} data-muted>
        <span className="transient-well" aria-hidden="true">
          <HeadphonesIcon />
        </span>
        <span className="transient-copy">
          <span className="transient-title">{current.name}</span>
          <span className="t-label transient-sub">Disconnected</span>
        </span>
        {level != null && (
          <span className="transient-meter">
            <Meter value={level / 100} />
          </span>
        )}
        {level != null && (
          <span
            className="transient-reading"
            aria-label={`${level} percent battery`}
          >
            <Count
              value={level}
              className="t-title tnum"
              format={(n) => `${Math.round(n)}%`}
              duration={700}
            />
          </span>
        )}
      </div>
    </div>
  );
}
