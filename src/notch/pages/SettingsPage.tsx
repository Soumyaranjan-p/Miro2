import { useEffect, useState } from "react";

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
import { PROVIDER_NAMES } from "./UsagePage";

const USAGE_PROVIDERS = Object.entries(PROVIDER_NAMES).map(([id, name]) => ({
  id,
  name,
}));

const HIDE_SPEEDS = [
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

export function SettingsPage() {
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
      <div className="settings-grid">
        <section className="settings-group" aria-labelledby="settings-notch">
          <p className="settings-heading" id="settings-notch">
            Notch
          </p>
          <div className="settings-row">
            <span className="settings-label">Hide in fullscreen apps</span>
            <Switch
              label="Hide in fullscreen apps"
              checked={hideOnFullscreen}
              onChange={chooseHideOnFullscreen}
            />
          </div>
          <div className="settings-row">
            <span className="settings-label">Auto-hide</span>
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
        </section>

        <div className="settings-chips">
          <span className="settings-chips-label">Usage</span>
          {USAGE_PROVIDERS.map(({ id, name }) => {
            const enabled = (usage.providers[id] ?? { enabled: true }).enabled;
            return (
              <button
                key={id}
                type="button"
                className="settings-chip"
                aria-pressed={enabled}
                onClick={() => toggleProvider(id)}
              >
                {name}
              </button>
            );
          })}
        </div>
      </div>
    </div>
  );
}