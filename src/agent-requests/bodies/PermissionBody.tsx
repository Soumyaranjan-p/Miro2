import clsx from "clsx";

import { Kbd } from "../parts";
import { RISK_TONE, type PermissionRequest } from "../types";

const BUTTON =
  "inline-flex h-[34px] items-center gap-2 rounded-[10px] px-3 text-[13px] font-semibold transition-colors";
const SECONDARY = "border border-line bg-card-2 text-fg hover:bg-[#232329]";
const PRIMARY = "bg-fg text-black hover:bg-white";

/** The command in the middle of the sentence, set in mono. */
function AlwaysLabel({ label, command }: { label: string; command: string }) {
  const safeLabel = label ?? "";
  const at = safeLabel.indexOf(command);
  if (at < 0) return <>{safeLabel}</>;
  return (
    <>
      {safeLabel.slice(0, at)}
      <span className="font-mono text-[12px] text-fg">{command}</span>
      {safeLabel.slice(at + command.length)}
    </>
  );
}

/**
 * A permission is a command, a risk, and two buttons. This is the content
 * half: the command box scrolls sideways on a long line, the meta row wraps,
 * and the "Always allow" row is omitted for high risk — all of it scrolls
 * inside the card when the card is out of room.
 */
export function PermissionBody({
  request,
  always,
  onAlwaysChange,
}: {
  request: PermissionRequest;
  always: boolean;
  onAlwaysChange: (always: boolean) => void;
}) {
  const high = request.risk === "high";
  const showAlways = !high && Boolean(request.alwaysLabel);

  return (
    <>
      <div className="mt-2.5 flex items-baseline overflow-x-auto whitespace-nowrap rounded-[10px] border border-[#222228] bg-sunken px-3 py-2.5 font-mono text-[12.5px] leading-[1.35]">
        <span className="select-none pr-2 text-fg-dim/70" aria-hidden="true">
          {request.prefix === "$" ? "$" : "open"}
        </span>
        <span className="text-fg">{request.command}</span>
      </div>

      <div className="mt-2.5 flex flex-wrap items-center gap-x-2 gap-y-1 text-[11.5px] leading-[1.4] text-fg-dim">
        <span
          className={clsx(
            "inline-flex items-center gap-1.5 rounded-full border px-[7px] py-px text-[11px] font-semibold",
            RISK_TONE[request.risk],
          )}
        >
          <span className="size-[6px] rounded-full bg-current" aria-hidden="true" />
          {request.riskLabel}
        </span>
        <span>
          in <span className="font-mono text-fg/90">{request.where}</span>
        </span>
        {request.reason && <span>· {request.reason}</span>}
      </div>

      {showAlways && (
        <label className="mt-3 flex cursor-pointer items-start gap-2.5 text-[12.5px] leading-[1.45] text-fg-dim">
          <input
            type="checkbox"
            checked={always}
            onChange={(event) => onAlwaysChange(event.target.checked)}
            className="peer sr-only"
          />
          <span className="mt-0.5 grid size-[14px] shrink-0 place-items-center rounded-[4px] border border-line-strong text-black peer-checked:border-fg peer-checked:bg-fg peer-focus-visible:outline-2 peer-focus-visible:outline-offset-2 peer-focus-visible:outline-fg">
            {always && (
              <svg viewBox="0 0 12 12" className="size-[9px]" aria-hidden="true">
                <path
                  d="M2 6.3 4.6 9 10 3.2"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="2"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                />
              </svg>
            )}
          </span>
          <span>
            <AlwaysLabel label={request.alwaysLabel ?? ""} command={request.command} />
          </span>
        </label>
      )}
    </>
  );
}

/** The buttons: pinned under the content so Deny and Allow never scroll away. */
export function PermissionFooter({
  request,
  always,
  onAllow,
  onDeny,
  disabled = false,
}: {
  request: PermissionRequest;
  always: boolean;
  onAllow: (always: boolean) => void;
  onDeny: () => void;
  disabled?: boolean;
}) {
  const high = request.risk === "high";

  return (
    <div className="mt-3.5 flex flex-none justify-end gap-2">
      <button
        type="button"
        onClick={onDeny}
        disabled={disabled}
        className={clsx(BUTTON, high ? PRIMARY : SECONDARY, disabled && "opacity-50")}
      >
        Deny <Kbd primary={high}>Esc</Kbd>
      </button>
      <button
        type="button"
        onClick={() => onAllow(always)}
        disabled={disabled}
        className={clsx(BUTTON, high ? SECONDARY : PRIMARY, disabled && "opacity-50")}
      >
        Allow once
      </button>
    </div>
  );
}
