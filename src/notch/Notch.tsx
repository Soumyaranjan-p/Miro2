import { useCallback, useEffect, useMemo, useRef } from "react";

import { useModel } from "../app/model";
import { ISLAND_CONFIG } from "./islandConfig";
import { springPresets } from "../motion/spring";
import { useSpringDriver } from "../motion/useSpring";
import { notchExpand } from "../ipc/client";
import { DaySheetCard } from "./DaySheetCard";
import { Island } from "./Island";
import { TransientLayer } from "./TransientLayer";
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
  const applyRise = useCallback((element: HTMLElement, r: number) => {
    element.style.setProperty("--r", r.toFixed(4));
  }, []);
  const applyExpand = useCallback((element: HTMLElement, e: number) => {
    element.style.setProperty("--e", e.toFixed(4));
  }, []);

  const risen = phase === "collapsed" || phase === "expanded";
  const bindRise = useSpringDriver(
    risen ? 1 : 0,
    springPresets.island,
    applyRise,
    0,
  );
  const bindExpand = useSpringDriver(
    phase === "expanded" ? 1 : 0,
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
    void notchExpand();
  }, [cardDate, cardIsCurrent, phase, isPreview]);

  if (phase === "hidden") return null;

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
      if (phase === "collapsed" || phase === "sliver") void notchExpand();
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
