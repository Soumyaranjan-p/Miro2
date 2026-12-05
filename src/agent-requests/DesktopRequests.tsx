import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { useModel } from "../app/model";
import { notchExpand, notchTyping } from "../ipc/client";
import { RequestCard } from "./RequestCard";
import { Toast, type ToastTone } from "./Toast";
import type { AgentRequest, AgentResult } from "./types";
import { RequestQueueProvider, useRequestQueue } from "./useRequestQueue";

const BRIDGE = import.meta.env.VITE_BRIDGE_URL ?? "http://127.0.0.1:7717";

type ToastState = { id: number; text: string; tone: ToastTone };

/* The receipt lives above the queue so the answer handler can raise it and
   the notch can hold itself open long enough to show it. */
const ToastContext = createContext<ToastState | null>(null);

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

/**
 * Everything the desktop app adds around the queue: the bridge feed that
 * fills it, the notch behaviour an open card needs, and the surface the
 * card and its toast render into. The queue itself — FIFO order, the
 * 600ms guard, no decision ever taken on a timer — is the same one the
 * demo runs.
 */
export function DesktopRequests({ children }: { children: ReactNode }) {
  const [toast, setToast] = useState<ToastState | null>(null);
  const toastTimer = useRef(0);

  const handleAnswer = useCallback(
    (request: AgentRequest, result: AgentResult) => {
      void replyToBridge(request, result);
      const next = toastFor(request, result);
      if (!next) return;
      window.clearTimeout(toastTimer.current);
      setToast({ id: Date.now(), ...next });
      toastTimer.current = window.setTimeout(() => setToast(null), 1800);
    },
    [],
  );

  useEffect(() => () => window.clearTimeout(toastTimer.current), []);

  return (
    <RequestQueueProvider onAnswer={handleAnswer}>
      <ToastContext.Provider value={toast}>
        <BridgeFeed />
        <NotchHold />
        {children}
      </ToastContext.Provider>
    </RequestQueueProvider>
  );
}

/** The bridge's stream: a snapshot of what is already waiting on connect,
    then every request as it is raised and every resolution as it lands. */
function BridgeFeed() {
  const { push, drop } = useRequestQueue();

  useEffect(() => {
    const source = new EventSource(`${BRIDGE}/events`);
    source.addEventListener("snapshot", (event) => {
      for (const request of JSON.parse(
        (event as MessageEvent<string>).data,
      ) as AgentRequest[]) {
        push(request);
      }
    });
    source.addEventListener("request", (event) => {
      push(JSON.parse((event as MessageEvent<string>).data) as AgentRequest);
    });
    source.addEventListener("resolved", (event) => {
      drop(JSON.parse((event as MessageEvent<string>).data).id);
    });
    return () => source.close();
  }, [push, drop]);

  return null;
}

/**
 * An open card needs the island behind it: it raises the notch through the
 * Rust machine (so window and phase move together) and holds it expanded
 * with keyboard focus while either the card or its toast is up — the same
 * hold the shelf's rename field uses. Releasing it hands the island back to
 * the hover flow. The browser preview drives the phase itself, so it never
 * talks to the IPC.
 */
function NotchHold() {
  const { open } = useRequestQueue();
  const toast = useContext(ToastContext);
  const { isPreview } = useModel();
  const held = open || toast != null;
  const heldRef = useRef(false);

  useEffect(() => {
    if (isPreview) return;
    if (heldRef.current === held) return;
    heldRef.current = held;
    if (held) {
      void notchExpand();
      void notchTyping(true);
    } else {
      void notchTyping(false);
    }
  }, [held, isPreview]);

  return null;
}

/**
 * The card and its toast, rendered inside the notch shell so they sit on
 * the island itself. The veil is what the demo does with a filter on the
 * player behind: blur(3px) and brightness(.45) under the card, fading with
 * it, while the island behind stays clickable.
 */
export function RequestSurface() {
  const { requests, open, guard, answer, setOpen } = useRequestQueue();
  const toast = useContext(ToastContext);
  const current = requests[0] ?? null;

  return (
    <>
      <div className="ask-veil" data-open={open ? "" : undefined} />
      {open && current && (
        <RequestCard
          request={current}
          position={1}
          count={requests.length}
          guard={guard}
          onAnswer={(result) => answer(current.id, result)}
          onLater={() => setOpen(false)}
        />
      )}
      {toast && <Toast tone={toast.tone}>{toast.text}</Toast>}
    </>
  );
}
