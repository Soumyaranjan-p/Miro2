import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";

import type { AgentRequest, AgentResult } from "./types";

export type AgentAnswerHandler = (
  request: AgentRequest,
  result: AgentResult,
) => void;

/** Long enough to outlast a reflex keypress, short enough to never feel stuck. */
const GUARD_MS = 600;

export type RequestQueue = {
  requests: AgentRequest[];
  /** Head of the FIFO — the request the card shows. */
  current: AgentRequest | null;
  open: boolean;
  /** True only for the 600ms after the card raised itself. */
  guard: boolean;
  setOpen: (open: boolean) => void;
  push: (request: AgentRequest) => void;
  answer: (id: string, result: AgentResult) => void;
  /** A request the bridge resolved elsewhere — answered in another window,
      or given up on. It leaves the queue without a decision of ours. */
  drop: (id: string) => void;
};

const RequestQueueContext = createContext<RequestQueue | null>(null);

/**
 * Requests wait their turn in the order the agents raised them: answering one
 * reveals the next in the same card, and an empty queue is the only thing that
 * closes it. A newly pushed request opens the card by itself; one already
 * open is never disturbed — the newcomer joins the end of the queue and the
 * chip counts up. A card the person deferred (Answer later, or the X) stays
 * down until the next push, and only that next push raises it again.
 * Nothing here approves on a timer — the agent waits as long as the person
 * does.
 */
export function RequestQueueProvider({
  onAnswer,
  children,
}: {
  onAnswer?: AgentAnswerHandler;
  children: ReactNode;
}) {
  const [requests, setRequests] = useState<AgentRequest[]>([]);
  const [open, setOpenState] = useState(false);
  const [guard, setGuard] = useState(false);
  /* The queue is also held in a ref so `answer` can act on the live order
     without being rebuilt on every push, and fires its callback exactly once. */
  const queue = useRef<AgentRequest[]>([]);
  /* Live open flag, so a burst of pushes opens exactly once without
     waiting for a re-render. */
  const openRef = useRef(false);
  const onAnswerRef = useRef(onAnswer);
  onAnswerRef.current = onAnswer;

  /* The guard lasts exactly GUARD_MS from the moment it turns on. Tying the
     timer to the state itself — not to the push that raised it — means an
     effect replay, an early setOpen or an answer mid-window can never leave
     the guard stuck on. */
  useEffect(() => {
    if (!guard) return;
    const timer = window.setTimeout(() => setGuard(false), GUARD_MS);
    return () => window.clearTimeout(timer);
  }, [guard]);

  const commit = useCallback((next: AgentRequest[]) => {
    queue.current = next;
    setRequests(next);
  }, []);

  /* Every open a person asks for — the pill — is manual: no guard, and a
     deferred card stays deferred until a push raises it. */
  const setOpen = useCallback((next: boolean) => {
    openRef.current = next;
    setGuard(false);
    setOpenState(next);
  }, []);

  const push = useCallback(
    (request: AgentRequest) => {
      if (queue.current.some((queued) => queued.id === request.id)) return;
      commit([...queue.current, request]);
      /* A newly pushed request opens the card by itself, guarded against
         whatever keypress might be in flight. Already open? The head of the
         queue does not change — the new request joins the end. */
      if (!openRef.current) {
        openRef.current = true;
        setOpenState(true);
        setGuard(true);
      }
    },
    [commit],
  );

  const answer = useCallback(
    (id: string, result: AgentResult) => {
      const request = queue.current.find((queued) => queued.id === id);
      if (!request) return;
      setGuard(false);
      if (result.type === "later") {
        // Waiting is not answering: the request keeps its place at the head.
        setOpen(false);
        return;
      }
      commit(queue.current.filter((queued) => queued.id !== id));
      onAnswerRef.current?.(request, result);
      if (queue.current.length === 0) setOpen(false);
    },
    [commit, setOpen],
  );

  /* The bridge resolved this one without a decision from this window —
     another window answered it, or the agent gave up. It simply leaves;
     an empty queue closes the card, a queue with work left keeps showing
     the next request in the same card. */
  const drop = useCallback(
    (id: string) => {
      const next = queue.current.filter((queued) => queued.id !== id);
      if (next.length === queue.current.length) return;
      commit(next);
      if (next.length === 0) setOpen(false);
    },
    [commit, setOpen],
  );

  const value = useMemo<RequestQueue>(
    () => ({
      requests,
      current: requests[0] ?? null,
      open,
      guard,
      setOpen,
      push,
      answer,
      drop,
    }),
    [answer, drop, guard, open, push, requests, setOpen],
  );

  return (
    <RequestQueueContext.Provider value={value}>
      {children}
    </RequestQueueContext.Provider>
  );
}

export function useRequestQueue(): RequestQueue {
  const value = useContext(RequestQueueContext);
  if (!value) {
    throw new Error("useRequestQueue must be used inside <RequestQueueProvider>");
  }
  return value;
}
