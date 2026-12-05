import { Kbd } from "../parts";
import { MAX_CHOICES, type ChoiceRequest } from "../types";

/**
 * A question with a short list: every option carries its number, so the
 * keyboard can answer without the card becoming a form. This is the content
 * half — two to nine options, long labels wrapping, hints under the label —
 * and it scrolls inside the card when the list is taller than the room.
 */
export function ChoiceBody({
  request,
  onPick,
}: {
  request: ChoiceRequest;
  onPick: (index: number) => void;
}) {
  return (
    <div className="mt-3 flex flex-col gap-1.5">
      {request.options.slice(0, MAX_CHOICES).map((option, index) => (
        <button
          key={option.label}
          type="button"
          onClick={() => onPick(index)}
          className="flex items-start gap-2.5 rounded-[10px] border border-line bg-card-2 px-3 py-[9px] text-left text-[13px] text-fg transition-colors hover:border-line-strong hover:bg-sheet"
        >
          <span className="mt-px shrink-0">
            <Kbd>{index + 1}</Kbd>
          </span>
          <span className="min-w-0 flex-1">
            <span className="block leading-[1.35]">{option.label}</span>
            {option.hint && (
              <span className="mt-0.5 block text-[11.5px] leading-[1.35] text-fg-dim">
                {option.hint}
              </span>
            )}
          </span>
        </button>
      ))}
    </div>
  );
}

/** Waiting, not counting down — pinned under the option list. */
export function ChoiceFooter({ onLater }: { onLater: () => void }) {
  return (
    <div className="mt-3 flex flex-none items-center gap-3">
      <span className="shrink-0 text-[11px] text-fg-dim/80">Agent is waiting</span>
      {/* Waiting, not counting down: the bar sweeps and never times out. */}
      <span
        className="relative h-0.5 flex-1 overflow-hidden rounded-full bg-line"
        aria-hidden="true"
      >
        <span className="agent-wait-bar absolute inset-y-0 left-0 w-[38%] rounded-full bg-sand/70" />
      </span>
      <button
        type="button"
        onClick={onLater}
        className="shrink-0 text-[12.5px] text-fg-dim underline-offset-2 transition-colors hover:text-fg hover:underline"
      >
        Answer later
      </button>
    </div>
  );
}
