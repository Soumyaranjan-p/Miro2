import { useEffect, useState } from "react";

import { useModel } from "../../app/model";
import {
  getUsageSettings,
  isTauri,
  notchPrefsGet,
  notchPrefsSet,
  setUsageSettings,
} from "../../ipc/client";
import { mockUsageSettings } from "../../ipc/mock";
import type { UsageSettings } from "../../ipc/types";
import { ISLAND_CONFIG } from "../islandConfig";

const USAGE_PROVIDERS: Array<{ id: string; name: string }> = [
  { id: "zcode", name: "Zcode" },
  { id: "opencode", name: "OpenCode" },
  { id: "claude", name: "Claude Code" },
  { id: "codex", name: "Codex" },
  { id: "devin", name: "Devin" },
];

/** Auto-hide speeds for the collapsed → sliver sink, in ms. */
const HIDE_SPEEDS: Array<{ label: string; ms: number }> = [
  { label: "Fast", ms: 300 },
  { label: "Normal", ms: ISLAND_CONFIG.hideDelay },
  { label: "Slow", ms: 1500 },
];

function Switch({
  label,
  checked,
  onChange,
}: {
  label: string;
  checked: boolean;
  onChange: () => void;
}) {
  return (
    <button
      type="button"
      className="switch"
      role="switch"
      aria-label={label}
      aria-checked={checked}
      onClick={onChange}
    />
  );
}

/**
 * Settings, in the notch. Miro is dark-only — there is no theme row. The
 * notch-machine preferences (fullscreen hiding, auto-hide speed) reach the
 * Rust side through `notch_prefs_set`; the Ctrl+Alt+N escape hatch is
 * registered in Rust and only hinted at here.
 */
export function SettingsPage() {
  const { snapshot } = useModel();
  const [minimal, setMinimal] = useState(snapshot.notch.minimal);
  const [showClockDate, setShowClockDate] = useState(
    snapshot.notch.showClockDate,
  );
  const [hideOnFullscreen, setHideOnFullscreen] = useState(true);
  const [autoHideDelayMs, setAutoHideDelayMs] = useState<number>(
    ISLAND_CONFIG.hideDelay,
  );
  const [usage, setUsage] = useState<UsageSettings>({ providers: {} });

  useEffect(() => {
    let cancelled = false;
    void (isTauri ? getUsageSettings() : Promise.resolve(mockUsageSettings())).then(
      (loaded) => {
        if (!cancelled) setUsage(loaded);
      },
    );
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    if (!isTauri) return;
    let cancelled = false;
    void notchPrefsGet().then((loaded) => {
      if (cancelled || !loaded) return;
      setHideOnFullscreen(loaded.hideOnFullscreen);
      setAutoHideDelayMs(loaded.autoHideDelayMs);
    });
    return () => {
      cancelled = true;
    };
  }, []);

  const toggleProvider = (id: string) => {
    const current = usage.providers[id] ?? { enabled: true, limitOverride: null };
    const next: UsageSettings = {
      providers: {
        ...usage.providers,
        [id]: { ...current, enabled: !current.enabled },
      },
    };
    setUsage(next);
    void setUsageSettings(next);
  };

  const chooseHideSpeed = (ms: number) => {
    setAutoHideDelayMs(ms);
    void notchPrefsSet(hideOnFullscreen, ms);
  };

  const chooseHideOnFullscreen = () => {
    const next = !hideOnFullscreen;
    setHideOnFullscreen(next);
    void notchPrefsSet(next, autoHideDelayMs);
  };

  return (
    <div className="page settings-page">
      <div className="settings-column">
        <p className="settings-heading t-label">Notch</p>
        <div className="settings-row">
          <span className="t-body">Hide in fullscreen apps</span>
          <Switch
            label="Hide in fullscreen apps"
            checked={hideOnFullscreen}
            onChange={chooseHideOnFullscreen}
          />
        </div>
        <div className="settings-row">
          <span className="t-body">Auto-hide delay</span>
          <div className="segmented" role="group" aria-label="Auto-hide delay">
            {HIDE_SPEEDS.map((speed) => (
              <button
                key={speed.label}
                type="button"
                aria-pressed={autoHideDelayMs === speed.ms}
                onClick={() => chooseHideSpeed(speed.ms)}
              >
                {speed.label}
              </button>
            ))}
          </div>
        </div>
        <div className="settings-row">
          <span className="t-body">Ctrl + Alt + N</span>
          <span className="t-label settings-hint">hide / show notch</span>
        </div>
        <div className="settings-row">
          <span className="t-body">Minimal notch</span>
          <Switch
            label="Minimal notch"
            checked={minimal}
            onChange={() => setMinimal((value) => !value)}
          />
        </div>
      </div>

      <div className="settings-column">
        <p className="settings-heading t-label">Behaviour</p>
        <div className="settings-row">
          <span className="t-body">Clock &amp; date</span>
          <Switch
            label="Clock and date"
            checked={showClockDate}
            onChange={() => setShowClockDate((value) => !value)}
          />
        </div>
        <div className="settings-row">
          <span className="t-body">AI usage</span>
          <div className="usage-toggles">
            {USAGE_PROVIDERS.map(({ id, name }) => {
              const enabled = (usage.providers[id] ?? { enabled: true }).enabled;
              return (
                <span key={id} className="usage-toggle" title={`${name} usage`}>
                  <Switch
                    label={`${name} usage`}
                    checked={enabled}
                    onChange={() => toggleProvider(id)}
                  />
                  <span className="t-meta usage-toggle-mark" aria-hidden="true">
                    {name.charAt(0)}
                  </span>
                </span>
              );
            })}
          </div>
        </div>
      </div>
    </div>
  );
}
