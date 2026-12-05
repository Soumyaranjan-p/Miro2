import type { AgentRequest } from "./types";
import { useRequestQueue } from "./useRequestQueue";

/** What the agent is about to do, said in the fewest words that fit. */
export function verbFor(request: AgentRequest): string {
  if (request.kind === "choice") return "has a question";
  if (request.kind === "text") return "needs an answer";
  if (request.risk === "high") return "wants to delete files";
  return request.prefix === "open" ? "wants to open a folder" : "wants to run a command";
}

/**
 * The clock's stand-in while an agent is waiting: the same pill slot in the
 * top bar, one warm dot, and the queue count if more than one agent is stuck.
 * A push opens the card by itself; the pill is how a collapsed queue comes
 * back up.
 */
export function AgentPill() {
  const { requests, setOpen } = useRequestQueue();
  const request = requests[0];
  if (!request) return null;

  return (
    <button
      type="button"
      onClick={() => setOpen(true)}
      aria-haspopup="dialog"
      aria-label={`${request.agent} ${verbFor(request)}`}
      className="flex min-w-0 items-center gap-[9px] rounded-full border border-ask-pill-line bg-ask-pill py-[7px] pl-[14px] pr-[14px] text-[13px] text-fg transition-colors hover:bg-[#241a13]"
    >
      <span
        className="agent-ask-dot size-[7px] shrink-0 rounded-full bg-ask"
        aria-hidden="true"
      />
      <span className="shrink-0 font-semibold">{request.agent}</span>
      {/* A container query, not a media query: the pill answers the bar it
          sits in, so it keeps fitting when only the panel is narrow. */}
      <span
        className="agent-pill-verb truncate text-ask-ink @max-[480px]:hidden"
      >
        {verbFor(request)}
      </span>
      {requests.length > 1 && (
        <span className="shrink-0 rounded-full bg-ask px-[6px] font-mono text-[10.5px] font-semibold tabular-nums text-black">
          {requests.length}
        </span>
      )}
    </button>
  );
}
