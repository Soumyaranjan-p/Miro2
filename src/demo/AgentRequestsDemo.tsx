import { Pause, Play, SkipBack, SkipForward } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";

import { AgentPill } from "../agent-requests/AgentPill";
import { RequestCard } from "../agent-requests/RequestCard";
import { Toast, type ToastTone } from "../agent-requests/Toast";
import type { AgentRequest, AgentResult } from "../agent-requests/types";
import { RequestQueueProvider, useRequestQueue } from "../agent-requests/useRequestQueue";

const QUEUE: AgentRequest[] = [
  {
    id: "req-src",
    kind: "perm",
    agent: "Claude Code",
    project: "~/code/shopfront",
    ask: "Can I open the src folder to map the checkout flow?",
    prefix: "open",
    command: "src/",
    where: "~/code/shopfront",
    risk: "low",
    riskLabel: "Reads files",
    alwaysLabel: "Always allow reading src/",
  },
  {
    id: "req-build",
    kind: "perm",
    agent: "Claude Code",
    project: "~/code/shopfront",
    ask: "Can I run the build to see whether the refactor holds?",
    prefix: "$",
    command: "npm run build",
    where: "~/code/shopfront",
    risk: "mid",
    riskLabel: "Runs code",
    reason: "To check the build passes after the refactor.",
    alwaysLabel: "Always allow npm run build in this project",
  },
  {
    id: "req-destructive",
    kind: "perm",
    agent: "Claude Code",
    project: "~/code/shopfront",
    ask: "Can I clear the stale dependency tree before reinstalling?",
    prefix: "$",
    command: "rm -rf node_modules",
    where: "~/code/shopfront",
    risk: "high",
    riskLabel: "Deletes files",
    reason: "1,204 files would be removed.",
  },
  {
    id: "req-tests",
    kind: "choice",
    agent: "Cursor",
    project: "~/code/shopfront",
    ask: "Which test framework should I set up?",
    options: [
      { label: "Vitest", hint: "Fast, Vite-native, no extra config" },
      { label: "Jest", hint: "Mature, the most matchers and guides" },
      { label: "Playwright", hint: "End-to-end in a real browser" },
      { label: "Skip tests for now", hint: "Ship the refactor first" },
    ],
  },
  {
    id: "req-endpoint",
    kind: "text",
    agent: "Codex",
    project: "~/code/shopfront",
    ask: "What should the new API endpoint be called?",
    placeholder: "e.g. /v1/orders/summary",
  },
];

/** The local bridge. Override with VITE_BRIDGE_URL if the port is taken. */
const BRIDGE = import.meta.env.VITE_BRIDGE_URL ?? "http://127.0.0.1:7717";

/** `?live=1` drops the fixtures and listens to real agents instead. */
const LIVE = new URLSearchParams(window.location.search).get("live") === "1";

/**
 * `?state=…&w=&h=` renders exactly one state at an exact size, so a headless
 * browser can photograph the UI at the notch's real dimensions.
 */
const SHOT = new URLSearchParams(window.location.search);
const SHOT_STATE = SHOT.get("state");
const SHOT_W = Number(SHOT.get("w")) || 0;
const SHOT_H = Number(SHOT.get("h")) || 0;


type ToastState = { id: number; text: string; tone: ToastTone };

/** What the toast says once a decision is made — never for "later". */
function toastFor(
  request: AgentRequest,
  result: AgentResult,
): { text: string; tone: ToastTone } | null {
  switch (result.type) {
    case "allow":
      return { text: `Allowed · ${request.agent} is running it`, tone: "ok" };
    case "deny":
      return { text: `Denied · ${request.agent} was told no`, tone: "denied" };
    case "choice": {
      const label =
        request.kind === "choice" ? request.options[result.index]?.label ?? "" : "";
      return { text: `Sent “${label}” to ${request.agent}`, tone: "ok" };
    }
    case "text":
      return { text: `Sent your answer to ${request.agent}`, tone: "ok" };
    case "later":
      return null;
  }
}

/** The single state each capture shows. */
function shotFor(state: string): { requests: AgentRequest[]; open: boolean } {
  const fixture = (id: string) => QUEUE.filter((request) => request.id === id);
  switch (state) {
    case "pill1":
      return { requests: fixture("req-src"), open: false };
    case "pill2":
      return { requests: [...fixture("req-src"), ...fixture("req-tests")], open: false };
    case "perm-low":
      return { requests: fixture("req-src"), open: true };
    case "perm-mid":
      return { requests: fixture("req-build"), open: true };
    case "perm-high":
      return { requests: fixture("req-destructive"), open: true };
    case "choice":
      return { requests: fixture("req-tests"), open: true };
    case "text":
    case "toast":
      return { requests: fixture("req-endpoint"), open: state === "text" };
    default:
      return { requests: [], open: false };
  }
}

/**
 * Stand-in for the channel back to the agent. In the desktop app this is the
 * IPC reply; here it only proves the callback carries the decision.
 */
function sendToAgent(request: AgentRequest, result: AgentResult) {
  console.info("[agent-requests] answer", request.id, request.agent, result);
}

/** The real channel: the bridge is holding the agent's HTTP call open for this. */
async function replyToBridge(request: AgentRequest, result: AgentResult) {
  try {
    await fetch(`${BRIDGE}/reply`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ id: request.id, ...result }),
    });
  } catch (error) {
    console.warn("[agent-requests] bridge unreachable", error);
  }
}

export function AgentRequestsDemo() {
  const [toast, setToast] = useState<ToastState | null>(null);
  const toastTimer = useRef(0);

  const handleAnswer = useCallback((request: AgentRequest, result: AgentResult) => {
    if (LIVE) void replyToBridge(request, result);
    else sendToAgent(request, result);
    const next = toastFor(request, result);
    if (!next) return;
    window.clearTimeout(toastTimer.current);
    setToast({ id: Date.now(), ...next });
    toastTimer.current = window.setTimeout(() => setToast(null), 1800);
  }, []);

  useEffect(() => () => window.clearTimeout(toastTimer.current), []);

  return (
    <RequestQueueProvider onAnswer={handleAnswer}>
      <Player toast={toast} />
    </RequestQueueProvider>
  );
}

function Player({ toast }: { toast: ToastState | null }) {
  const { requests, open, guard, answer, push, setOpen } = useRequestQueue();
  const [playing, setPlaying] = useState(true);
  const current = requests[0] ?? null;

  /* Fixtures by default; live mode adopts whatever the bridge is holding.
     A newly pushed request raises the card by itself; one already open is
     left alone — the newcomer just joins the end of the queue. */
  useEffect(() => {
    if (SHOT_STATE) {
      const shot = shotFor(SHOT_STATE);
      for (const request of shot.requests) push(request);
      // A push raises the card by itself now, so a pill-only capture has to
      // put it straight back down — the queue stays, the card does not.
      setOpen(shot.open);
      if (SHOT_STATE !== "toast") return;
      // The toast only exists after a decision, so the capture takes one.
      const timer = window.setTimeout(
        () => answer("req-endpoint", { type: "text", value: "/v1/orders/summary" }),
        150,
      );
      return () => window.clearTimeout(timer);
    }
    if (!LIVE) {
      for (const request of QUEUE) push(request);
      return;
    }
    document.title = "Agent requests — live";
    const source = new EventSource(`${BRIDGE}/events`);
    source.addEventListener("snapshot", (event) => {
      for (const request of JSON.parse((event as MessageEvent<string>).data) as AgentRequest[]) {
        push(request);
      }
    });
    source.addEventListener("request", (event) => {
      push(JSON.parse((event as MessageEvent<string>).data) as AgentRequest);
    });
    return () => source.close();
  }, [answer, push, setOpen]);

  return (
    <div
      className={
        SHOT_STATE
          ? "agent-demo h-dvh w-full bg-[#08080a]"
          : "agent-demo flex h-dvh w-full items-center justify-center bg-[#08080a] p-6"
      }
    >
      <div
        className={
          "relative overflow-hidden bg-black " +
          (SHOT_STATE
            ? "h-full"
            : "w-[460px] max-w-full rounded-[22px] border border-line shadow-[0_40px_120px_rgba(0,0,0,.75)]")
        }
        style={
          SHOT_STATE
            ? { width: SHOT_W || 460, height: SHOT_H || undefined }
            : undefined
        }
      >
        <header className="@container flex h-[52px] items-center justify-between gap-3 px-4">
          <div className="flex min-w-0 items-center gap-2.5">
            <span className="grid size-7 shrink-0 place-items-center rounded-lg bg-fg font-mono text-[11px] font-bold text-black">
              M
            </span>
            <div className="shrink-0">
              <div className="whitespace-nowrap text-[13px] font-semibold leading-tight text-fg">
                Now playing
              </div>
              <div className="whitespace-nowrap text-[11px] leading-tight text-fg-dim">
                Miro player
              </div>
            </div>
          </div>
          {current && !open ? <AgentPill /> : <ClockPill />}
        </header>

        <div className="relative">
          <div
            className={
              "px-4 pb-5 transition-[filter] duration-300 motion-reduce:transition-none " +
              (open ? "blur-[3px] brightness-[.45]" : "")
            }
          >
            <div className="relative aspect-video overflow-hidden rounded-xl border border-white/[0.07]">
              <div className="absolute inset-0 bg-[radial-gradient(130%_130%_at_15%_0%,#4a3524_0%,#221b15_45%,#0a0a0b_100%)]" />
              <div className="absolute inset-0 bg-[linear-gradient(180deg,rgba(0,0,0,0)_45%,rgba(0,0,0,.65)_100%)]" />
              <span className="absolute right-3 top-3 inline-flex items-center gap-1.5 rounded-full bg-black/45 px-2 py-1 text-[10px] font-medium uppercase tracking-[0.08em] text-fg/85">
                <span
                  className={
                    "size-1.5 rounded-full " +
                    (playing ? "bg-[#30d158]" : "bg-fg-dim")
                  }
                />
                {playing ? "Playing" : "Paused"}
              </span>
              <div className="absolute inset-x-4 bottom-3">
                <div className="text-[16px] font-semibold leading-tight text-fg">
                  Weightless
                </div>
                <div className="mt-0.5 text-[11.5px] text-fg-dim">
                  Marconi Union · Ambient Transmissions
                </div>
              </div>
            </div>

            <div className="mt-4 h-[3px] w-full overflow-hidden rounded-full bg-white/10">
              <div className="h-full w-[41%] rounded-full bg-fg/80" />
            </div>
            <div className="mt-2 flex justify-between font-mono text-[10.5px] tabular-nums text-fg-dim">
              <span>2:14</span>
              <span>-3:18</span>
            </div>

            <div className="mt-3 flex items-center justify-center gap-6">
              <button
                type="button"
                aria-label="Previous track"
                className="grid size-9 place-items-center rounded-full text-fg-dim transition-colors hover:text-fg"
              >
                <SkipBack size={15} fill="currentColor" />
              </button>
              <button
                type="button"
                onClick={() => setPlaying((value) => !value)}
                aria-label={playing ? "Pause" : "Play"}
                className="grid size-11 place-items-center rounded-full bg-fg text-black transition-colors hover:bg-white"
              >
                {playing ? (
                  <Pause size={15} fill="currentColor" />
                ) : (
                  <Play size={15} fill="currentColor" />
                )}
              </button>
              <button
                type="button"
                aria-label="Next track"
                className="grid size-9 place-items-center rounded-full text-fg-dim transition-colors hover:text-fg"
              >
                <SkipForward size={15} fill="currentColor" />
              </button>
            </div>

            <div className="mt-4 border-t border-white/[0.06] pt-3">
              <div className="flex items-center justify-between text-[10px] font-semibold uppercase tracking-[0.1em] text-fg-dim/70">
                <span>Up next</span>
                <span>{playing ? "Playing" : "Paused"}</span>
              </div>
              <ul className="mt-2 space-y-1">
                {[
                  { title: "Structures from Silence", time: "5:41" },
                  { title: "Komorebi", time: "4:12" },
                ].map((item) => (
                  <li key={item.title} className="flex items-center gap-2.5 py-1">
                    <span className="size-6 shrink-0 rounded-md bg-white/[0.06]" />
                    <span className="min-w-0 flex-1 truncate text-[12px] text-fg/85">
                      {item.title}
                    </span>
                    <span className="font-mono text-[10.5px] tabular-nums text-fg-dim">
                      {item.time}
                    </span>
                  </li>
                ))}
              </ul>
            </div>
          </div>
        </div>

        {/* The card is mounted on the panel, not the content: it takes the
            whole panel (covering the top bar) so 420×190 still shows
            header, question, scrollable body and footer together. */}
        {open && current && (
          <RequestCard
            request={current}
            position={1}
            count={requests.length}
            guard={guard}
            onAnswer={(result) => answer(current.id, result)}
            onLater={() => answer(current.id, { type: "later" })}
          />
        )}

        {toast && (
          <Toast key={toast.id} tone={toast.tone}>
            {toast.text}
          </Toast>
        )}
      </div>
    </div>
  );
}

function ClockPill() {
  const [now, setNow] = useState(() => new Date());

  useEffect(() => {
    const id = window.setInterval(() => setNow(new Date()), 20_000);
    return () => window.clearInterval(id);
  }, []);

  return (
    <span className="shrink-0 rounded-full border border-white/10 bg-white/[0.04] px-3 py-1.5 font-mono text-[12px] tabular-nums text-fg">
      {now.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" })}
    </span>
  );
}
