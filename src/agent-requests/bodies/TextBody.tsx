import type { RefObject } from "react";

import { Kbd } from "../parts";
import type { TextRequest } from "../types";

/**
 * A free answer. Sending an empty box is not an answer: it puts the caret back
 * instead of telling the agent nothing. The box keeps its 64px floor, grows
 * by dragging, and never past the card — the body scrolls around it.
 */
export function TextBody({
  request,
  value,
  onChange,
  inputRef,
}: {
  request: TextRequest;
  value: string;
  onChange: (value: string) => void;
  inputRef: RefObject<HTMLTextAreaElement | null>;
}) {
  return (
    <textarea
      ref={inputRef}
      value={value}
      onChange={(event) => onChange(event.target.value)}
      placeholder={request.placeholder}
      rows={2}
      spellCheck={false}
      className="mt-3 min-h-16 w-full resize-y rounded-[10px] border border-[#2a2a30] bg-sunken px-3 py-2.5 text-[13px] leading-[1.45] text-fg outline-none transition-colors placeholder:text-fg-dim/55 focus:border-line-strong"
    />
  );
}

/** Answer later and Send — pinned under the box so they never scroll away. */
export function TextFooter({
  onLater,
  onSend,
}: {
  onLater: () => void;
  onSend: () => void;
}) {
  return (
    <div className="mt-3 flex flex-none items-center justify-end gap-1">
      <button
        type="button"
        onClick={onLater}
        className="h-[34px] rounded-[10px] px-3 text-[13px] font-medium text-fg-dim transition-colors hover:text-fg"
      >
        Answer later
      </button>
      <button
        type="button"
        onClick={onSend}
        className="inline-flex h-[34px] items-center gap-2 rounded-[10px] bg-fg px-3 text-[13px] font-semibold text-black transition-colors hover:bg-white"
      >
        Send <Kbd primary>Ctrl ↵</Kbd>
      </button>
    </div>
  );
}
