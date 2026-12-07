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
import {
  agentAnswer,
  frontendLog,
  onAgentRequest,
  onAgentResolved,
  notchExpand,
  notchTyping,
} from "../ipc/client";
import { RequestCard } from "./RequestCard";
import { Toast, type ToastTone } from "./Toast";
import type { AgentRequest, AgentResult } from "./types";
import { RequestQueueProvider, useRequestQueue } from "./useRequestQueue";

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

/** The real channel: the pipe holds the agent's call open for this. */
async function replyToPipe(request: AgentRequest, result: AgentResult) {
  try {
    await agentAnswer(request.id, result);
  } catch (error) {
    console.warn("[agent-requests] pipe unreachable", error);
  }
}

export function DesktopRequests({ children }: { children: ReactNode }) {
  const [toast, setToast] = useState<ToastState | null>(null);
  const toastTimer = useRef(0);

  const handleAnswer = useCallback(
    (request: AgentRequest, result: AgentResult) => {
      void replyToPipe(request, result);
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
        <PipeFeed />
        <NotchHold />
        {children}
      </ToastContext.Provider>
    </RequestQueueProvider>
  );
}

/** The pipe's feed: incoming requests and resolutions. */
function PipeFeed() {
  const { push, drop } = useRequestQueue();

  useEffect(() => {
    let unlistenReq: (() => void) | undefined;
    let unlistenRes: (() => void) | undefined;
    void frontendLog("PipeFeed mounted").catch(() => {});
    void onAgentRequest((request) => {
      void frontendLog("received agent:request " + request.id).catch(() => {});
      void notchExpand();
      push(request);
    }).then((fn) => {
      unlistenReq = fn;
    });
    void onAgentResolved((id) => drop(id)).then((fn) => {
      unlistenRes = fn;
    });
    return () => {
      unlistenReq?.();
      unlistenRes?.();
    };
  }, [push, drop]);

  return null;
}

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