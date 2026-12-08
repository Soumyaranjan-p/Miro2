import { X } from "lucide-react";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

import { ChoiceBody, ChoiceFooter } from "./bodies/ChoiceBody";
import { PermissionBody, PermissionFooter } from "./bodies/PermissionBody";
import { TextBody, TextFooter } from "./bodies/TextBody";
import type { AgentRequest, AgentResult } from "./types";
import { chime } from "../app/chime";
import { notchCardHeight } from "../ipc/client";

/* How tall a card may grow before its own body scrolls. The notch window is
   asked for this plus its margins, and Rust caps it again at 640. */
const CARD_MAX_HEIGHT = 520;
/** 4px above the card (`top-1`) and 6px below it for the queue tab. */
const CARD_INSET = 10;

/** Map agent names to their default initials when the field is missing. */
const AGENT_INITIALS_MAP: Record<string, string> = {
  devin: "DV",
  claude: "CL",
  codex: "CX",
  opencode: "OC",
  zcode: "ZC",
  kimi: "KM",
};

/** Get initials for an agent, falling back to generating from the name. */
function agentInitials(agent: string | undefined, initials: string | undefined): string {
  if (initials) return initials;
  if (!agent) return "AG";
  const mapped = AGENT_INITIALS_MAP[agent.toLowerCase()];
  if (mapped) return mapped;
  // Generate from name: first two words' first letters
  const letters: string = agent
    .split(/\s+/)
    .slice(0, 2)
    .filter((w) => w.length > 0)
    .map((w) => w[0])
    .join("")
    .toUpperCase();
  return letters ?? "AG";
}

type RequestCardProps = {
  request: AgentRequest;
  /** 1-based place in the queue, for the "1 of 3" chip. */
  position: number;
  count: number;
  /** True only for the 600ms after the card raised itself. */
  guard: boolean;
  onAnswer: (result: AgentResult) => void;
  onLater: () => void;
};

/**
 * The card that stands over the player while an agent waits. It is a dialog,
 * not a modal: playback keeps running behind the blur and only the agent's
 * turn is held. Answering swaps the next request into the same card, whose
 * height glides from the old content to the new instead of snapping. A card
 * that opened by itself spends its first 600ms inert to keys — a stray Enter
 * decides nothing; mouse clicks work the whole time, and no request is ever
 * approved, denied or timed out on a timer.
 */
export function RequestCard({
  request,
  position,
  count,
  guard,
  onAnswer,
  onLater,
}: RequestCardProps) {
  const cardRef = useRef<HTMLDivElement>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const [always, setAlways] = useState(false);
  const [value, setValue] = useState("");
  const [buttonsDisabled, setButtonsDisabled] = useState(true);
  /* Height of the card as it stands, so the swap to the next request can
     animate from here to there rather than jump. */
  const prevHeight = useRef<number | null>(null);

  // A new request starts from an untouched card, never the last one's state.
  useEffect(() => {
    setAlways(false);
    setValue("");
    if (textareaRef.current) textareaRef.current.style.height = "";
    setButtonsDisabled(true);
    const t = window.setTimeout(() => setButtonsDisabled(false), 500);
    try {
      chime(false);
    } catch {
      /* ignore */
    }
    return () => window.clearTimeout(t);
  }, [request.id]);

  /* Focus follows the open, exactly as it always did — but a guarded open
     parks focus on the card container itself, nowhere near a button or the
     textarea, until the guard lapses. When it does, focus only moves if it
     is still parked: a control the person clicked during the guard keeps
     what it was given. */
  useEffect(() => {
    if (guard) {
      // preventScroll: focusing the card must never scroll the notch under it.
      cardRef.current?.focus({ preventScroll: true });
      return;
    }
    if (document.activeElement !== cardRef.current) return;
    if (request.kind === "text") textareaRef.current?.focus({ preventScroll: true });
    else cardRef.current?.focus({ preventScroll: true });
  }, [guard, request.kind]);

  // Focus also follows the request itself, as it always has — but never
  // while the card is still guarding, where focus stays parked on the card
  // until the guard lapses (the effect above moves it then).
  const guardRef = useRef(guard);
  guardRef.current = guard;
  useEffect(() => {
    if (guardRef.current) return;
    // preventScroll: focusing the card must never scroll the notch under it.
    if (request.kind === "text") textareaRef.current?.focus({ preventScroll: true });
    else cardRef.current?.focus({ preventScroll: true });
  }, [request.id, request.kind]);

  /* The notch is only 190 px tall by default, and a permission for a long
     command wraps well past that: the footer used to fall off the bottom
     edge of the window. So the card measures itself and asks the notch to be
     exactly that tall, while the shell is pinned to the same height so the
     card never sits inside a clip. Trailing-edge only, so the queue's height
     glide does not send a resize on every frame of it. */
  useLayoutEffect(() => {
    const card = cardRef.current;
    const shell = card?.closest<HTMLElement>(".notch-shell");
    if (!card || !shell) return;
    let sent = -1;
    let timer = 0;
    const report = () => {
      const height = Math.ceil(card.getBoundingClientRect().height);
      if (height <= 0) return;
      shell.style.height = `${height + CARD_INSET}px`;
      if (height === sent) return;
      sent = height;
      void notchCardHeight(height + CARD_INSET);
    };
    report();
    const observer = new ResizeObserver(() => {
      window.clearTimeout(timer);
      timer = window.setTimeout(report, 60);
    });
    observer.observe(card);
    return () => {
      observer.disconnect();
      window.clearTimeout(timer);
      shell.style.removeProperty("height");
      void notchCardHeight(null);
    };
  }, []);

  /* Queue switch: measure the new height and glide from the old one. No
     animation on the first open — that is what `agent-card-in` is for. */
  useLayoutEffect(() => {
    const card = cardRef.current;
    if (!card) return;
    const from = prevHeight.current;
    const to = card.offsetHeight;
    prevHeight.current = to;
    if (from == null || from === to) return;
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const glide = card.animate(
      [{ height: `${from}px` }, { height: `${to}px` }],
      { duration: 250, easing: "cubic-bezier(0.22, 1, 0.36, 1)" },
    );
    return () => glide.cancel();
  }, [request.id]);

  const allow = useCallback(
    (withAlways: boolean) => onAnswer({ type: "allow", always: withAlways }),
    [onAnswer],
  );

  const send = useCallback(() => {
    const text = value.trim();
    if (!text) {
      textareaRef.current?.focus({ preventScroll: true });
      return;
    }
    onAnswer({ type: "text", value: text });
  }, [onAnswer, value]);

  /* Keys belong to the card only while it is open — the component unmounts
     when it closes, so this listener goes with it. The guard eats the keys
     that could decide something on reflex (Enter and its chords, digits 1-9,
     Esc); after it lapses every key does exactly what it did before. Mouse
     clicks are never gated. */
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (guard) {
        const decidable =
          event.key === "Enter" ||
          event.key === "Escape" ||
          (event.key.length === 1 && event.key >= "1" && event.key <= "9");
        if (decidable) event.preventDefault();
        return;
      }

      const target = event.target as HTMLElement | null;
      const inField =
        target instanceof HTMLTextAreaElement ||
        target instanceof HTMLInputElement ||
        target instanceof HTMLSelectElement;


      if (event.key === "Escape") {
        event.preventDefault();
        onLater();
        return;
      }

      if (request.kind === "text") {
        // Ctrl/Cmd+Enter sends; plain Enter stays a newline.
        if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
          event.preventDefault();
          send();
        }
        return;
      }

      if (request.kind === "choice") {
        if (inField) return;
        const index = Number.parseInt(event.key, 10) - 1;
        if (Number.isInteger(index) && index >= 0 && index < request.options.length) {
          event.preventDefault();
          onAnswer({ type: "choice", index });
        }
        return;
      }

      // Enter never approves — only mouse clicks do.
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [allow, always, guard, onAnswer, onLater, request, send]);

  return (
    <div className="absolute inset-x-3 top-1 z-30 flex flex-col">
      <div
        ref={cardRef}
        role="dialog"
        aria-label={`${request.agent} request`}
        tabIndex={-1}
        className="agent-card-in relative flex min-h-0 flex-col overflow-hidden rounded-2xl border border-line bg-card px-4 py-3.5 shadow-[0_18px_50px_rgba(0,0,0,.7)] outline-none"
        style={{ maxHeight: CARD_MAX_HEIGHT }}
      >
        {/* Name and project at the left edge, chip and close at the right;
            the name truncates rather than pushing the controls off. */}
        <div className="flex flex-none items-center gap-2.5">
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-2">
              <span className="grid size-6 shrink-0 place-items-center rounded-md bg-fg/10 font-mono text-[10px] font-bold text-fg">
                {agentInitials(request.agent, request.initials)}
              </span>
              <div className="truncate text-[15px] font-bold leading-tight text-fg">
                {request.agent ?? "Unknown agent"}
              </div>
            </div>
            <div className="truncate font-mono text-[11.5px] leading-tight text-fg-dim">
              {request.project ?? "—"}
            </div>
          </div>
          {count > 1 && (
            <span className="shrink-0 rounded-full border border-line px-2 py-0.5 font-mono text-[10.5px] font-semibold tabular-nums text-fg-dim">
              {position} of {count}
            </span>
          )}
          <button
            type="button"
            onClick={onLater}
            aria-label="Answer later"
            className="grid size-6 shrink-0 place-items-center rounded-md text-fg-dim transition-colors hover:text-fg"
          >
            <X size={14} strokeWidth={2} />
          </button>
        </div>

        {/* Six lines of question, then it scrolls: an agent that pastes a
            whole command into the question must never push the buttons out of
            the card. */}
        <p className="mt-3 max-h-[132px] flex-none overflow-y-auto overscroll-contain text-balance text-[15px] font-medium leading-[1.4] text-fg">
          {request.ask ?? "Can I run this command?"}
        </p>

        {/* The content half scrolls; header, question and footer stay put,
            so the card never outgrows the room it was given. */}
        <div className="agent-card-body -mx-1 min-h-0 flex-1 overflow-y-auto overscroll-contain px-1">
          {request.kind === "perm" && (
            <PermissionBody
              request={request}
              always={always}
              onAlwaysChange={setAlways}
            />
          )}
          {request.kind === "choice" && (
            <ChoiceBody
              request={request}
              onPick={(index) => onAnswer({ type: "choice", index })}
            />
          )}
          {request.kind === "text" && (
            <TextBody
              request={request}
              value={value}
              onChange={setValue}
              inputRef={textareaRef}
            />
          )}
        </div>

        {request.kind === "perm" && (
          <PermissionFooter
            request={request}
            always={always}
            onAllow={allow}
            onDeny={() => onAnswer({ type: "deny" })}
            disabled={buttonsDisabled}
          />
        )}
        {request.kind === "choice" && <ChoiceFooter onLater={onLater} />}
        {request.kind === "text" && <TextFooter onLater={onLater} onSend={send} />}
      </div>

      {count > 1 && (
        <span
          aria-hidden="true"
          className="absolute inset-x-[14px] top-full h-1.5 rounded-b-lg border border-t-0 border-stack-line bg-stack"
        />
      )}
    </div>
  );
}
