import { useEffect, useState } from "react";

import { formatTokens } from "../../app/format";
import { onUsageUpdate } from "../../ipc/client";
import { isTauri } from "../../ipc/client";
import { mockUsageState } from "../../ipc/mock";
import type { UsageState, UsageWindow } from "../../ipc/types";
import { AIUsageTab, type UsageAgent } from "./AIUsageTab";
import { EmptyState } from "./EmptyState";

const PROVIDER_NAMES: Record<string, string> = {
  zcode: "Zcode",
  opencode: "OpenCode",
  claude: "Claude Code",
  codex: "Codex",
  devin: "Devin",
};

/**
 * AI usage, in the notch. Each provider contributes only its most-constrained
 * window — the question the page asks is "what is nearly out?", so Claude
 * Code's "Current session" and "All models" collapse into one tank instead of
 * repeating the name. The gauge itself lives in AIUsageTab.
 */
export function UsagePage() {
  const [usage, setUsage] = useState<UsageState | null>(null);

  useEffect(() => {
    let cancelled = false;

    if (!isTauri) {
      setUsage(mockUsageState());
      return () => {
        cancelled = true;
      };
    }

    const watch = onUsageUpdate((state) => setUsage(state));
    watch.then((stop) => {
      if (cancelled) stop();
    });
    return () => {
      cancelled = true;
      void watch.then((stop) => stop());
    };
  }, []);

  const active =
    usage?.providers.filter(
      (provider) =>
        provider.present &&
        provider.enabled &&
        provider.windows.length > 0,
    ) ?? [];

  if (!usage) {
    return (
      <div className="page">
        <EmptyState title="Reading usage…" hint="One moment." />
      </div>
    );
  }

  if (active.length === 0) {
    return (
      <div className="page">
        <EmptyState
          title="No AI usage detected"
          hint="Claude, Codex, Devin, OpenCode or Zcode activity lands here. Providers can be toggled in Settings."
        />
      </div>
    );
  }

  const agents: UsageAgent[] = active.map((provider) => {
    const window = provider.windows.reduce((best, candidate) =>
      candidate.percent > best.percent ? candidate : best,
    );
    return {
      name: PROVIDER_NAMES[provider.id] ?? provider.id,
      left: 100 - Math.min(100, Math.max(0, window.percent)),
      eta: resetLabel(window.resetsAt),
      detail: detailTitle(window, resetLabel(window.resetsAt)),
    };
  });

  return <AIUsageTab agents={agents} />;
}

/**
 * Hover detail the glance surface leaves out: the real numbers. Providers
 * that publish a percentage themselves (Codex, Devin) have no token limit to
 * quote, so they show the reset window only rather than "0 of 0".
 */
function detailTitle(usage: UsageWindow, reset: string): string {
  const parts: string[] = [];
  if (usage.limit > 0) {
    parts.push(`${formatTokens(usage.used)} of ${formatTokens(usage.limit)} used`);
  }
  if (reset) parts.push(`resets ${reset}`);
  return parts.join(" · ");
}

/** "in 51 min" / "in 3h" / "Mon, 3:53 PM"; empty when it never resets. */
function resetLabel(iso: string): string {
  const target = Date.parse(iso);
  if (!Number.isFinite(target)) return "";
  const diffMinutes = (target - Date.now()) / 60_000;
  if (diffMinutes <= 0) return "Resetting…";
  if (diffMinutes < 60) return `in ${Math.max(1, Math.round(diffMinutes))} min`;
  if (diffMinutes < 10 * 60) {
    return `in ${Math.floor(diffMinutes / 60)}h`;
  }
  const formatted = new Intl.DateTimeFormat(undefined, {
    weekday: "short",
    hour: "numeric",
    minute: "2-digit",
  }).format(new Date(target));
  return formatted;
}
