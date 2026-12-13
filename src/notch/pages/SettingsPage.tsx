import { useEffect, useState } from "react";

import {
  getUsageSettings,
  isTauri,
  notchPrefsGet,
  notchPrefsSet,
  setUsageSettings,
} from "../../ipc/client";
import { mockUsageSettings } from "../../ipc/mock";
import { useModel } from "../../app/model";
import type { DaySheetSettings, UsageSettings } from "../../ipc/types";
import { MinusIcon, PlusIcon } from "../../ui/icons";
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

function hourLabel(hour: number): string {
  return `${String(hour).padStart(2, "0")}:00`;
}

function Stepper({
  label,
  value,
  disabled,
  onStep,
}: {
  label: string;
  value: string;
  disabled?: boolean;
  onStep: (delta: number) => void;
}) {
  return (
    <div className="stepper" role="group" aria-label={label}>
      <button
        type="button"
        className="stepper-key"
        aria-label={`${label} decrease`}
        disabled={disabled}
        onClick={() => onStep(-1)}
      >
        <MinusIcon width={11} height={11} aria-hidden="true" />
      </button>
      <span className="stepper-value tnum">{value}</span>
      <button
        type="button"
        className="stepper-key"
        aria-label={`${label} increase`}
        disabled={disabled}
        onClick={() => onStep(1)}
      >
        <PlusIcon width={11} height={11} aria-hidden="true" />
      </button>
    </div>
  );
}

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
  const { daySheet, saveDaySheetSettings } = useModel();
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

  const sheetSettings: DaySheetSettings = daySheet.settings;
  const saveSheet = (next: DaySheetSettings) => saveDaySheetSettings(next);
  const stepCutoff = (delta: number) =>
    saveSheet({
      ...sheetSettings,
      cutoffHour: (sheetSettings.cutoffHour + delta + 24) % 24,
    });
  const stepShowTime = (delta: number) => {
    const current = Number(sheetSettings.showTime.slice(0, 2)) || 22;
    const minute = sheetSettings.showTime.slice(3, 5) || "00";
    const hour = (current + delta + 24) % 24;
    saveSheet({
      ...sheetSettings,
      showTime: `${String(hour).padStart(2, "0")}:${minute}`,
    });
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

        <section
          className="settings-group settings-daysheet"
          aria-labelledby="settings-day-sheet"
        >
          <p className="settings-heading" id="settings-day-sheet">
            Day Sheet
          </p>
          <div className="settings-row">
            <span className="settings-label">End-of-day card</span>
            <Switch
              label="End-of-day card"
              checked={sheetSettings.enabled}
              onChange={() =>
                saveSheet({ ...sheetSettings, enabled: !sheetSettings.enabled })
              }
            />
          </div>
          <div className="settings-row">
            <span className="settings-label">Day ends</span>
            <Stepper
              label="Day ends"
              value={hourLabel(sheetSettings.cutoffHour)}
              disabled={!sheetSettings.enabled}
              onStep={stepCutoff}
            />
          </div>
          <div className="settings-row">
            <span className="settings-label">Shows at</span>
            <Stepper
              label="Shows at"
              value={sheetSettings.showTime}
              disabled={!sheetSettings.enabled}
              onStep={stepShowTime}
            />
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