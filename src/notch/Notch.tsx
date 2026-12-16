import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { useModel } from "../app/model";
import { ISLAND_CONFIG } from "./islandConfig";
import { prefersReducedMotion, springPresets } from "../motion/spring";
import { useSpringDriver } from "../motion/useSpring";
import { notchExpand, notchShellSettled } from "../ipc/client";
import { DaySheetCard } from "./DaySheetCard";
import { Island } from "./Island";
import { TransientLayer } from "./TransientLayer";
import { UpdatePrompt } from "./UpdatePrompt";
import { VolumeHudFill } from "./VolumeHudFill";
import { WifiHudPulse } from "./WifiHudPulse";

export default function Notch() {
  const { phase, isPreview, setPreviewPhase, snapshot, wifi, daySheet } = useModel();
  const hoverTimer = useRef(0);
  const leaveTimer = useRef(0);

  // §3/§4 — two spring values own the shell: --r rises the notch out of the
  // sliver, --e expands it to the full island. Width, height and the bottom
  // radius derive from both, so every transition is one continuous animation
  // and interruption is automatic: the springs keep their live values when
  // the phase flips mid-flight. The momentum preset gives the slight
  // overshoot the spec calls for.
  const risen = phase === "collapsed" || phase === "expanded";
  const riseTarget = risen ? 1 : 0;
  const expandTarget = phase === "expanded" ? 1 : 0;
  const riseTargetRef = useRef(riseTarget);
  const expandTargetRef = useRef(expandTarget);
  riseTargetRef.current = riseTarget;
  expandTargetRef.current = expandTarget;
  const lastSettledRef = useRef("");
  const riseValueRef = useRef(0);
  const expandValueRef = useRef(0);
  const [hiddenGone, setHiddenGone] = useState(false);

  const reportSettled = useCallback((element: HTMLElement) => {
    const rect = element.getBoundingClientRect();
    const width = Math.round(rect.width);
    const height = Math.round(rect.height);
    const key = `${width}x${height}`;
    if (lastSettledRef.current === key) return;
    lastSettledRef.current = key;
    void notchShellSettled(width, height);
  }, []);

  const applyRise = useCallback(
    (element: HTMLElement, r: number) => {
      element.style.setProperty("--r", r.toFixed(4));
      riseValueRef.current = r;
      const riseRest = Math.abs(r - riseTargetRef.current) <= 0.0015;
      const expandRest =
        Math.abs(expandValueRef.current - expandTargetRef.current) <= 0.0015;
      if (riseRest && expandRest) reportSettled(element);
    },
    [reportSettled],
  );
  const applyExpand = useCallback(
    (element: HTMLElement, e: number) => {
      element.style.setProperty("--e", e.toFixed(4));
      expandValueRef.current = e;
      const expandRest = Math.abs(e - expandTargetRef.current) <= 0.0015;
      const riseRest = Math.abs(riseValueRef.current - riseTargetRef.current) <= 0.0015;
      if (expandRest && riseRest) reportSettled(element);
    },
    [reportSettled],
  );
  const bindRise = useSpringDriver(
    riseTarget,
    springPresets.island,
    applyRise,
    0,
  );
  const bindExpand = useSpringDriver(
    expandTarget,
    springPresets.island,
    applyExpand,
    0,
  );
  // One stable ref drives both springs; an inline arrow would re-bind — and
  // restart the springs from zero — on every render.
  const bindShell = useMemo(
    () => (node: HTMLElement | null) => {
      bindRise(node);
      bindExpand(node);
    },
    [bindRise, bindExpand],
  );

  useEffect(
    () => () => {
      window.clearTimeout(hoverTimer.current);
      window.clearTimeout(leaveTimer.current);
    },
    [],
  );

  // Losing window focus while a field is focused (alt-tab, clicking another
  // app) does not always fire blur on the field. Blur it here so the typing
  // hold is released and the notch can collapse again.
  useEffect(() => {
    const onBlur = () => {
      const active = document.activeElement;
      if (active instanceof HTMLElement && active.closest(".notch-shell")) {
        active.blur();
      }
    };
    window.addEventListener("blur", onBlur);
    return () => window.removeEventListener("blur", onBlur);
  }, []);

  // A due Day Sheet card rises the notch once per day. Collapsing it by
  // hand does not re-raise it: the same card date is never auto-shown
  // twice. A hidden notch (fullscreen, hotkey) is never forced open;
  // the card waits for the next natural expansion or launch.
  const autoShownRef = useRef<string | null>(null);
  const cardDate = daySheet.card?.date ?? null;
  const cardIsCurrent = daySheet.card?.isCurrentDay ?? false;
  useEffect(() => {
    if (!cardDate || isPreview) return;
    if (cardDate === autoShownRef.current) return;
    if (phase !== "sliver" && phase !== "collapsed") return;
    autoShownRef.current = cardDate;
    void notchExpand("daysheet-auto");
  }, [cardDate, cardIsCurrent, phase, isPreview]);

  useEffect(() => {
    if (phase !== "hidden") {
      setHiddenGone(false);
      return;
    }
    if (hiddenGone) return;
    const delay = prefersReducedMotion() ? 1 : 120;
    const timer = window.setTimeout(() => setHiddenGone(true), delay);
    return () => window.clearTimeout(timer);
  }, [phase, hiddenGone]);

  if (phase === "hidden" && hiddenGone) return null;

  // The browser preview has no native hover, so mirror the Rust machine
  // here: hover intent rises the sliver, a sustained hover expands, and
  // leaving walks expanded → collapsed → sliver on the same delays.
  const clearTimers = () => {
    window.clearTimeout(hoverTimer.current);
    window.clearTimeout(leaveTimer.current);
  };

  const rise = () => setPreviewPhase("collapsed");

  const onEnter = () => {
    if (!isPreview) return;
    clearTimers();
    hoverTimer.current = window.setTimeout(() => {
      rise();
      hoverTimer.current = window.setTimeout(() => {
        setPreviewPhase("expanded");
      }, ISLAND_CONFIG.hoverIntentDelay);
    }, ISLAND_CONFIG.hoverIntentDelay);
  };

  const onLeave = () => {
    if (!isPreview) return;
    clearTimers();
    leaveTimer.current = window.setTimeout(() => {
      rise();
      leaveTimer.current = window.setTimeout(
        () => setPreviewPhase("sliver"),
        ISLAND_CONFIG.hideDelay,
      );
    }, ISLAND_CONFIG.collapseDelay);
  };

  const onPointerDown = () => {
    if (!isPreview) {
      // Click-to-expand goes through the Rust machine so the window and the
      // phase move together. The sliver counts too: a click there is the
      // deliberate gesture the README promises ("a click opens it directly"),
      // and waiting for the hover to reach the collapsed pill first meant a
      // click-and-move-down did nothing at all.
      if (phase === "collapsed" || phase === "sliver") void notchExpand("notch-click");
      return;
    }
    clearTimers();
    if (phase === "collapsed" || phase === "sliver") setPreviewPhase("expanded");
  };

  return (
    <div
      className="notch-root"
      data-phase={phase}
      data-daysheet={daySheet.card && phase === "expanded" ? "true" : undefined}
    >
      <div
        className="notch-shell"
        ref={bindShell}
        onPointerEnter={onEnter}
        onPointerLeave={onLeave}
        onPointerDown={onPointerDown}
      >
        <Island />
        {daySheet.card && phase === "expanded" && <DaySheetCard />}
        <TransientLayer />
        <UpdatePrompt />
        <VolumeHudFill
          level={snapshot?.volume.volume ?? 0}
          muted={snapshot?.volume.muted ?? false}
        />
        {wifi && (
          <WifiHudPulse
            connected={wifi.connected}
            networkName={wifi.ssid ?? ""}
          />
        )}
      </div>
    </div>
  );
}
