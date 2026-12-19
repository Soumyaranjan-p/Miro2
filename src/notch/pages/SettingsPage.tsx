import { useEffect, useState, type KeyboardEvent } from "react";

import { open as openDialog } from "@tauri-apps/plugin-dialog";

import {
  getUsageSettings,
  isTauri,
  notchPrefsGet,
  notchPrefsSet,
  setUsageSettings,
  sorterSettingsGet,
  sorterSettingsSet,
  sorterWatcherSet,
} from "../../ipc/client";
import { mockSorterSettings, mockUsageSettings } from "../../ipc/mock";
import { useModel } from "../../app/model";
import type {
  DaySheetSettings,
  SorterSettings,
  UsageSettings,
} from "../../ipc/types";
import { CloseIcon, MinusIcon, PlusIcon } from "../../ui/icons";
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

const SECTIONS = [
  { id: "notch", label: "Notch" },
  { id: "daysheet", label: "Day Sheet" },
  { id: "sorter", label: "Sorter" },
  { id: "usage", label: "Usage" },
] as const;

type SectionId = (typeof SECTIONS)[number]["id"];
type LoadStatus = "loading" | "ready" | "error";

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

function LoadState({
  status,
  label,
  onRetry,
}: {
  status: LoadStatus;
  label: string;
  onRetry: () => void;
}) {
  if (status === "loading") {
    return (
      <p className="settings-note" role="status">
        Loading settings
      </p>
    );
  }
  if (status === "error") {
    return (
      <div className="settings-error" role="alert">
        <p className="settings-note">Could not load or save these settings.</p>
        <button
          type="button"
          className="settings-retry"
          aria-label={`Retry ${label} settings`}
          onClick={onRetry}
        >
          Retry
        </button>
      </div>
    );
  }
  return null;
}

export function SettingsPage() {
  const { daySheet, saveDaySheetSettings } = useModel();
  const [section, setSection] = useState<SectionId>("notch");
  const [hideOnFullscreen, setHideOnFullscreen] = useState(true);
  const [autoHideDelayMs, setAutoHideDelayMs] = useState<number>(
    ISLAND_CONFIG.hideDelay,
  );
  const [prefsStatus, setPrefsStatus] = useState<LoadStatus>(
    isTauri ? "loading" : "ready",
  );
  const [prefsAttempt, setPrefsAttempt] = useState(0);
  const [usage, setUsage] = useState<UsageSettings>({ providers: {} });
  const [usageStatus, setUsageStatus] = useState<LoadStatus>("loading");
  const [usageAttempt, setUsageAttempt] = useState(0);
  const [sorter, setSorter] = useState<SorterSettings | null>(null);
  const [sorterStatus, setSorterStatus] = useState<LoadStatus>("loading");
  const [sorterAttempt, setSorterAttempt] = useState(0);

  useEffect(() => {
    if (!isTauri) {
      setPrefsStatus("ready");
      return;
    }
    let cancelled = false;
    setPrefsStatus("loading");
    void notchPrefsGet()
      .then((loaded) => {
        if (cancelled) return;
        if (loaded) {
          setHideOnFullscreen(loaded.hideOnFullscreen);
          setAutoHideDelayMs(loaded.autoHideDelayMs);
        }
        setPrefsStatus("ready");
      })
      .catch(() => {
        if (!cancelled) setPrefsStatus("error");
      });
    return () => {
      cancelled = true;
    };
  }, [prefsAttempt]);

  useEffect(() => {
    let cancelled = false;
    setSorterStatus("loading");
    void (isTauri ? sorterSettingsGet() : Promise.resolve(mockSorterSettings()))
      .then((loaded) => {
        if (cancelled) return;
        setSorter(loaded);
        setSorterStatus("ready");
      })
      .catch(() => {
        if (!cancelled) setSorterStatus("error");
      });
    return () => {
      cancelled = true;
    };
  }, [sorterAttempt]);

  useEffect(() => {
    let cancelled = false;
    setUsageStatus("loading");
    void (isTauri ? getUsageSettings() : Promise.resolve(mockUsageSettings()))
      .then((loaded) => {
        if (cancelled) return;
        setUsage(loaded);
        setUsageStatus("ready");
      })
      .catch(() => {
        if (!cancelled) setUsageStatus("error");
      });
    return () => {
      cancelled = true;
    };
  }, [usageAttempt]);

  const saveSorter = (next: SorterSettings) => {
    setSorter(next);
    void sorterSettingsSet(next).catch(() => setSorterStatus("error"));
    void sorterWatcherSet(next.autoSort, next.watchedFolders).catch(() =>
      setSorterStatus("error"),
    );
  };

  const addWatchedFolder = async () => {
    if (!sorter) return;
    let picked: string | null = null;
    if (isTauri) {
      try {
        const result = await openDialog({
          directory: true,
          multiple: false,
          title: "Choose a folder to auto-sort",
        });
        if (typeof result === "string") picked = result;
      } catch {
        return;
      }
    } else {
      picked = "C:\\Users\\Demo\\Downloads";
    }
    if (!picked || sorter.watchedFolders.includes(picked)) return;
    saveSorter({
      ...sorter,
      watchedFolders: [...sorter.watchedFolders, picked],
    });
  };

  const removeWatchedFolder = (folder: string) => {
    if (!sorter) return;
    saveSorter({
      ...sorter,
      watchedFolders: sorter.watchedFolders.filter((f) => f !== folder),
    });
  };

  const toggleProvider = (id: string) => {
    const current = usage.providers[id] ?? { enabled: true, limitOverride: null };
    const next: UsageSettings = {
      providers: {
        ...usage.providers,
        [id]: { ...current, enabled: !current.enabled },
      },
    };
    setUsage(next);
    void setUsageSettings(next).catch(() => setUsageStatus("error"));
  };

  const savePrefs = (hide: boolean, delay: number) => {
    void notchPrefsSet(hide, delay).catch(() => setPrefsStatus("error"));
  };

  const chooseHideSpeed = (ms: number) => {
    setAutoHideDelayMs(ms);
    savePrefs(hideOnFullscreen, ms);
  };

  const chooseHideOnFullscreen = () => {
    const next = !hideOnFullscreen;
    setHideOnFullscreen(next);
    savePrefs(next, autoHideDelayMs);
  };

  const onRailKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const index = SECTIONS.findIndex((item) => item.id === section);
    let next = index;
    if (event.key === "ArrowDown") next = (index + 1) % SECTIONS.length;
    else if (event.key === "ArrowUp") next = (index - 1 + SECTIONS.length) % SECTIONS.length;
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = SECTIONS.length - 1;
    else return;
    event.preventDefault();
    const id = SECTIONS[next].id;
    event.currentTarget
      .querySelector<HTMLElement>(`[data-section="${id}"]`)
      ?.focus();
    setSection(id);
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

  const watched = sorter?.watchedFolders ?? [];

  return (
    <div className="page settings-page">
      <div className="settings-layout">
        <div
          className="settings-rail"
          role="tablist"
          aria-label="Settings sections"
          aria-orientation="vertical"
          onKeyDown={onRailKeyDown}
        >
          {SECTIONS.map((item) => (
            <button
              key={item.id}
              type="button"
              role="tab"
              id={`settings-tab-${item.id}`}
              className="settings-rail-item"
              data-section={item.id}
              aria-selected={section === item.id}
              aria-controls={`settings-panel-${item.id}`}
              tabIndex={section === item.id ? 0 : -1}
              onClick={() => setSection(item.id)}
            >
              {item.label}
            </button>
          ))}
        </div>

        <div className="settings-panes">
          <div
            className="settings-pane"
            role="tabpanel"
            id="settings-panel-notch"
            aria-labelledby="settings-tab-notch"
            hidden={section !== "notch"}
          >
            {prefsStatus === "ready" ? (
              <div className="settings-rows">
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
              </div>
            ) : (
              <LoadState
                status={prefsStatus}
                label="Notch"
                onRetry={() => setPrefsAttempt((n) => n + 1)}
              />
            )}
          </div>

          <div
            className="settings-pane"
            role="tabpanel"
            id="settings-panel-daysheet"
            aria-labelledby="settings-tab-daysheet"
            hidden={section !== "daysheet"}
          >
            <div className="settings-rows">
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
              <div className="settings-row" data-disabled={sheetSettings.enabled ? undefined : "true"}>
                <span className="settings-label">Day ends</span>
                <Stepper
                  label="Day ends"
                  value={hourLabel(sheetSettings.cutoffHour)}
                  disabled={!sheetSettings.enabled}
                  onStep={stepCutoff}
                />
              </div>
              <div className="settings-row" data-disabled={sheetSettings.enabled ? undefined : "true"}>
                <span className="settings-label">Shows at</span>
                <Stepper
                  label="Shows at"
                  value={sheetSettings.showTime}
                  disabled={!sheetSettings.enabled}
                  onStep={stepShowTime}
                />
              </div>
            </div>
          </div>

          <div
            className="settings-pane settings-pane-sorter"
            role="tabpanel"
            id="settings-panel-sorter"
            aria-labelledby="settings-tab-sorter"
            hidden={section !== "sorter"}
          >
            {sorterStatus === "ready" && sorter ? (
              <>
                <div className="settings-row">
                  <span className="settings-label">Auto-sort new files</span>
                  <Switch
                    label="Auto-sort new files in watched folders"
                    checked={sorter.autoSort}
                    onChange={() =>
                      saveSorter({ ...sorter, autoSort: !sorter.autoSort })
                    }
                  />
                </div>
                <p className="settings-note" role="status">
                  {sorter.autoSort && watched.length === 0
                    ? "Auto-sort is on. Add a folder to start."
                    : "Only new files in watched folders move. Nothing is deleted."}
                </p>
                {watched.length > 0 ? (
                  <ul className="settings-watch-list" aria-label="Watched folders">
                    {watched.map((folder) => (
                      <li key={folder} className="settings-watch-item" title={folder}>
                        <span className="settings-watch-name">
                          {folder.split(/[/\\]/).filter(Boolean).pop() ?? folder}
                        </span>
                        <button
                          type="button"
                          className="settings-watch-remove"
                          aria-label={`Stop watching ${folder}`}
                          onClick={() => removeWatchedFolder(folder)}
                        >
                          <CloseIcon width={11} height={11} aria-hidden="true" />
                        </button>
                      </li>
                    ))}
                  </ul>
                ) : null}
                <div className="settings-watch-actions">
                  {watched.length === 0 ? (
                    <span className="settings-empty">No folders watched</span>
                  ) : null}
                  <button
                    type="button"
                    className="settings-add"
                    onClick={() => void addWatchedFolder()}
                  >
                    <PlusIcon width={11} height={11} aria-hidden="true" />
                    Add folder
                  </button>
                </div>
              </>
            ) : (
              <LoadState
                status={sorterStatus}
                label="Sorter"
                onRetry={() => setSorterAttempt((n) => n + 1)}
              />
            )}
          </div>

          <div
            className="settings-pane"
            role="tabpanel"
            id="settings-panel-usage"
            aria-labelledby="settings-tab-usage"
            hidden={section !== "usage"}
          >
            {usageStatus === "ready" ? (
              <>
                <p className="settings-note">
                  Agents shown on the Usage page. Press one to show or hide it.
                </p>
                <div className="settings-chips" role="group" aria-label="Agents shown on the Usage page">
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
              </>
            ) : (
              <LoadState
                status={usageStatus}
                label="Usage"
                onRetry={() => setUsageAttempt((n) => n + 1)}
              />
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
