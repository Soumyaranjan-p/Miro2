import clsx from "clsx";
import type { ReactNode } from "react";

export type ToastTone = "ok" | "denied";

/**
 * One line at the bottom of the player saying what the agent was told. It is
 * the receipt for a decision that no longer has a card to live in.
 */
export function Toast({
  tone,
  children,
}: {
  tone: ToastTone;
  children: ReactNode;
}) {
  return (
    <div className="pointer-events-none absolute inset-x-0 bottom-3 z-40 flex justify-center">
      <div
        role="status"
        aria-live="polite"
        className="agent-toast-in flex items-center gap-2 whitespace-nowrap rounded-full border border-line bg-[#1a1a1f] px-3.5 py-2 text-[12.5px] text-fg shadow-[0_12px_30px_rgba(0,0,0,.55)]"
      >
        <span
          className={clsx(
            "size-[7px] shrink-0 rounded-full",
            tone === "denied" ? "bg-ask" : "bg-[#30d158]",
          )}
          aria-hidden="true"
        />
        {children}
      </div>
    </div>
  );
}
