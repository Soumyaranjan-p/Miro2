import { useEffect, useState } from "react";

import {
  getAgentsState,
  getUsageSettings,
  isTauri,
  notchPrefsGet,
  notchPrefsSet,
  setAgentsEnabled,
  setUsageSettings,
} from "../../ipc/client";
import { mockUsageSettings } from "../../ipc/mock";
import type { AgentStatus, UsageSettings } from "../../ipc/types";
import { ISLAND_CONFIG } from "../islandConfig";
import { PROVIDER_NAMES } from "./UsagePage";

/** Same names, same order as the Usage page: a chip is that page's agent. */
const USAGE_PROVIDERS: Array<{ id: string; name: string }> = Object.entries(
  PROVIDER_NAMES,
).map(([id, name]) => ({ id, name }));

/** Per-agent state string → the short label the list shows. */
const AGENT_STATE_LABEL: Record<string, string> = {
  connected: "Connected",
  installed: "Installed",
  notInstalled: "Not installed",
  limited: "Limited",
  unsupported: "Unsupported",
};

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

/** Settings, in the notch, and only what changes something. Miro is dark-only —
 * there is no theme row, and no row here is a placeholder: the notch's session
 * prefs reach the Rust side through `notch_prefs_set`, and the AI usage chips
 * write through `setUsageSettings`. The Ctrl+Alt+N escape hatch is registered
 * in Rust, so it is a footnote under the columns rather than a row that looks
 * like a setting.
 *
 * Two groups, one 24px row height. Auto-hide is the same white-slot segmented
 * track the timer uses for lengths; usage is a row of name chips — one press
 * target per agent, filled when it shows on the Usage page, hairline when it
 * does not, instead of a switch per agent with a stray initial beside it.
 */
export function SettingsPage() {
  const [hideOnFullscreen, setHideOnFullscreen] = useState(true);
  const [autoHideDelayMs, setAutoHideDelayMs] = useState<number>(
    ISLAND_CONFIG.hideDelay,
  );
  const [usage, setUsage] = useState<UsageSettings>({ providers: {} });
  const [agentsOn, setAgentsOn] = useState(true);
  const [agents, setAgents] = useState<AgentStatus[]>([]);

  useEffect(() => {
    let cancelled = false;
    void getAgentsState().then((loaded) => {
      if (!cancelled) {
        setAgentsOn(loaded.enabled);
        setAgents(loaded.agents);
      }
    });
    return () => {
      cancelled = true;
    };
  }, []);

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

  /* Off removes Miro's hook from every agent's config; on puts it back. The
     app does the file work, so this switch is the whole setup. */
  const chooseAgents = () => {
    const next = !agentsOn;
    setAgentsOn(next);
    void setAgentsEnabled(next).then((state) => {
      setAgentsOn(state.enabled);
      setAgents(state.agents);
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

        <section className="settings-group" aria-labelledby="settings-usage">
          <p className="settings-heading" id="settings-usage">
            AI usage
          </p>
          <div className="settings-row">
            <span className="settings-label">Agent requests</span>
            <Switch
              label="Ask me in Miro when an agent needs permission"
              checked={agentsOn}
              onChange={chooseAgents}
            />
          </div>
        </section>

        {/* Every agent Miro knows about is listed, installed or not, as six 14px
            rows three across the full width: a state dot, the name, and what Miro
            can do with it (`Connected`, `Installed`, `Not installed`, `Limited`,
            `Unsupported`). The list spans both columns because a name and a state
            do not both fit in half of a 420px notch; as 22px pills in that half
            column the last three rows fell under the notch's bottom edge and looked
            missing. The whole page is sized to the 126px page area, with a scroll
            as a safety net for larger font metrics rather than as the normal case. */}
        {agents.length > 0 && (
          <ul className="settings-agents" aria-label="Agents and their state">
            {agents.map((agent) => (
              <li
                key={agent.id}
                className="settings-agent"
                data-state={agent.state}
              >
                <span className="settings-agent-name">{agent.name}</span>
                <span className="settings-agent-state">
                  {AGENT_STATE_LABEL[agent.state] ?? agent.state}
                </span>
              </li>
            ))}
          </ul>
        )}

        <div className="settings-chips">
          <span className="settings-chips-label">Usage</span>
          {USAGE_PROVIDERS.map(({ id, name }) => {
            const enabled = (usage.providers[id] ?? { enabled: true })
              .enabled;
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