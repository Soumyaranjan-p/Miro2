import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { useModel } from "../app/model";
import {
  formatCount,
  formatFocusMs,
  formatTokenCount,
  formatWaterMl,
} from "../app/format";
import { notchCardHeight } from "../ipc/client";
import type { DaySheetCard as CardData } from "../ipc/types";
import {
  CloseIcon,
  FocusIcon,
  MusicIcon,
  RepeatIcon,
  TodoIcon,
  UsageIcon,
  WaterIcon,
} from "../ui/icons";

const dateFmt = new Intl.DateTimeFormat("en-GB", {
  weekday: "short",
  day: "numeric",
  month: "short",
});

function formatCardDate(date: string): string {
  const [year, month, day] = date.split("-").map(Number);
  if (!year || !month || !day) return date;
  return dateFmt.format(new Date(year, month - 1, day));
}

interface Row {
  label: string;
  /** Row glyph in its well: scanning aid, the app's own icon set. */
  icon: ReactNode;
  /** Raw metric; null renders "No data" and never animates. */
  value: number | null;
  format: (value: number) => string;
  suffix: string;
  average: string | null;
}

const fmtFocus = (value: number) => formatFocusMs(value);
const fmtWater = (value: number) => formatWaterMl(value);
const fmtTokens = (value: number) => formatTokenCount(value);
const fmtSessions = (value: number) => {
  const rounded = Math.round(value);
  return `${rounded} session${rounded === 1 ? "" : "s"}`;
};
const fmtCountInt = (value: number) => `${Math.round(value)}`;

function rowsFor(card: CardData): Row[] {
  return [
    {
      label: "Focus",
      icon: <FocusIcon size={13} aria-hidden="true" />,
      value: card.focusMs,
      format: fmtFocus,
      suffix: "",
      average:
        card.focusMs !== null && card.averages.focusMs !== null
          ? `avg ${formatFocusMs(card.averages.focusMs)}`
          : null,
    },
    {
      label: "Rounds",
      icon: <RepeatIcon size={13} aria-hidden="true" />,
      value: card.focusRounds,
      format: fmtSessions,
      suffix: "",
      average:
        card.focusRounds !== null && card.averages.focusRounds !== null
          ? `avg ${formatCount(card.averages.focusRounds)}`
          : null,
    },
    {
      label: "Water",
      icon: <WaterIcon size={13} aria-hidden="true" />,
      value: card.waterMl,
      format: fmtWater,
      suffix: "",
      average:
        card.waterMl !== null && card.averages.waterMl !== null
          ? `avg ${formatWaterMl(card.averages.waterMl)}`
          : null,
    },
    {
      label: "Tasks",
      icon: <TodoIcon size={13} aria-hidden="true" />,
      value: card.tasksDone,
      format: fmtCountInt,
      suffix:
        card.tasksDone === null
          ? ""
          : card.tasksTotal === null
            ? " done"
            : ` of ${card.tasksTotal}`,
      average:
        card.tasksDone !== null && card.averages.tasksDone !== null
          ? `avg ${formatCount(card.averages.tasksDone)} done`
          : null,
    },
    {
      label: "Claude",
      icon: <UsageIcon size={13} aria-hidden="true" />,
      value: card.claudeTotal,
      format: fmtTokens,
      suffix: card.claudeTotal === null ? "" : " tokens",
      average:
        card.claudeTotal !== null && card.averages.claudeTokens !== null
          ? `avg ${formatTokenCount(card.averages.claudeTokens)}`
          : null,
    },
    {
      label: "Tracks",
      icon: <MusicIcon size={13} aria-hidden="true" />,
      value: card.tracksPlayed,
      format: fmtCountInt,
      suffix: "",
      average:
        card.tracksPlayed !== null && card.averages.tracksPlayed !== null
          ? `avg ${formatCount(card.averages.tracksPlayed)}`
          : null,
    },
  ];
}

/**
 * The day's own number, counted up once on arrival (480ms ease-out,
 * started with its row's stagger). Averages stay static: they are
 * reference, not the result. Live updates animate from the displayed
 * value, never restart from zero. Reduced motion renders the final
 * value immediately.
 */
function AnimatedValue({
  value,
  format,
  delayMs,
}: {
  value: number | null;
  format: (value: number) => string;
  delayMs: number;
}) {
  const [display, setDisplay] = useState<number | null>(() =>
    value === null ? null : 0,
  );
  const shownRef = useRef<number | null>(value === null ? null : 0);

  useEffect(() => {
    if (value === null) {
      shownRef.current = null;
      setDisplay(null);
      return;
    }
    const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const from = shownRef.current ?? 0;
    if (reduced || from === value) {
      shownRef.current = value;
      setDisplay(value);
      return;
    }
    let raf = 0;
    let timer = 0;
    const begin = () => {
      const start = performance.now();
      const tick = (now: number) => {
        const t = Math.min(1, (now - start) / 480);
        const eased = 1 - Math.pow(1 - t, 3);
        const current = from + (value - from) * eased;
        shownRef.current = current;
        setDisplay(current);
        if (t < 1) raf = requestAnimationFrame(tick);
      };
      raf = requestAnimationFrame(tick);
    };
    timer = window.setTimeout(begin, delayMs);
    return () => {
      window.clearTimeout(timer);
      cancelAnimationFrame(raf);
    };
  }, [value, delayMs]);

  return <>{display === null ? "No data" : format(display)}</>;
}

/**
 * The end-of-day card: one sheet day against its own recent averages,
 * in the notch's own ink. Values are neutral on purpose: an average is
 * context, not a grade, and unknown metrics read "No data" instead of
 * a fabricated zero. The card covers the expanded island while it is
 * up; dismissing (button or Escape) is recorded in the log.
 */
export function DaySheetCard() {
  const { daySheet, dismissDaySheetCard } = useModel();
  const card = daySheet.card;
  const cardRef = useRef<HTMLDivElement>(null);
  const [leaving, setLeaving] = useState(false);

  const dismiss = useCallback(() => {
    if (leaving) return;
    setLeaving(true);
    window.setTimeout(() => dismissDaySheetCard(), 180);
  }, [dismissDaySheetCard, leaving]);

  useEffect(() => {
    if (!card) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") dismiss();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [card, dismiss]);

  // The card sizes the window: it reports its height to Rust (real app)
  // and to the shell's CSS variable (browser preview), then hands both
  // back on unmount so the fixed expanded height returns.
  useLayoutEffect(() => {
    const element = cardRef.current;
    if (!element) return;
    const shell = element.closest(".notch-shell") as HTMLElement | null;
    const apply = () => {
      const height = element.offsetHeight;
      shell?.style.setProperty("--daysheet-h", `${height}px`);
      void notchCardHeight(height);
    };
    apply();
    const observer = new ResizeObserver(apply);
    observer.observe(element);
    return () => {
      observer.disconnect();
      shell?.style.removeProperty("--daysheet-h");
      void notchCardHeight(null);
    };
  }, [card?.date]);

  if (!card) return null;

  const rows = rowsFor(card);
  const dayWord = card.consistencyTotal === 1 ? "day" : "days";

  return (
    <div
      ref={cardRef}
      className="daysheet-card"
      data-leaving={leaving || undefined}
      role="dialog"
      aria-label="Day Sheet summary"
    >
      <div className="daysheet-head">
        <span className="t-title daysheet-title">Day Sheet</span>
        <span className="t-label daysheet-date">
          {formatCardDate(card.date)}
          {card.isCurrentDay ? " · so far" : ""}
        </span>
        <button
          type="button"
          className="daysheet-dismiss"
          aria-label="Dismiss Day Sheet"
          onClick={dismiss}
        >
          <CloseIcon width={11} height={11} aria-hidden="true" />
        </button>
      </div>

      <div className="daysheet-divider" aria-hidden="true" />

      <div className="daysheet-rows">
        {rows.map((row, index) => (
          <div
            className="daysheet-row"
            key={row.label}
            style={{ transitionDelay: `${index * 40}ms` }}
          >
            <span className="daysheet-iconwell" aria-hidden="true">
              {row.icon}
            </span>
            <span className="t-body daysheet-label">{row.label}</span>
            <span className="daysheet-values">
              <span className="t-body tnum daysheet-value">
                <AnimatedValue
                  value={row.value}
                  format={row.format}
                  delayMs={index * 40 + 80}
                />
                {row.value !== null && row.suffix}
              </span>
              {row.average && (
                <span className="t-label tnum daysheet-average">{row.average}</span>
              )}
            </span>
          </div>
        ))}
      </div>

      <div className="daysheet-footer">
        <span className="daysheet-dots" aria-hidden="true">
          {card.consistencyDays.map((active, index) => (
            <span
              key={index}
              className="daysheet-dot"
              data-active={active || undefined}
              data-current={
                index === card.consistencyDays.length - 1 || undefined
              }
            />
          ))}
        </span>
        <span className="t-label daysheet-consistency">
          Active {card.consistencyActive} of the last {card.consistencyTotal}{" "}
          {dayWord}
        </span>
      </div>
    </div>
  );
}
