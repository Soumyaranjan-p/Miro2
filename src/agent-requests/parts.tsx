import clsx from "clsx";
import type { ReactNode } from "react";

/** Monospace caps for the key that does the same thing as the click. */
export function Kbd({
  children,
  primary = false,
}: {
  children: ReactNode;
  primary?: boolean;
}) {
  return (
    <kbd
      className={clsx(
        "rounded-[5px] border px-[5px] py-px font-mono text-[10.5px] font-medium leading-[1.5]",
        primary ? "border-black/25 text-black/65" : "border-line-strong/70 text-fg-dim",
      )}
    >
      {children}
    </kbd>
  );
}
