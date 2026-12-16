import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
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
import { CloseIcon } from "../ui/icons";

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

interface Metric {
  label: string;
  /** The day's own number; null renders "no data" and never animates. */
  value: number | null;
  format: (value: number) => string;
  suffix: string;
  /** Recent average, same metric. Null keeps the cell honest. */
  average: number | null;
  averageFormat: (value: number) => string;
}

const fmtFocus = (value: number) => formatFocusMs(value);
const fmtWater = (value: number) => formatWaterMl(value);
const fmtTokens = (value: number) => formatTokenCount(value);
const fmtRounds = (value: number) => {
  const rounded = Math.round(value);
  return `${rounded} round${rounded === 1 ? "" : "s"}`;
};
const fmtCountInt = (value: number) => `${Math.round(value)}`;

function groupsFor(card: CardData): {
  focus: Metric;
  rounds: Metric;
  metrics: Metric[];
} {
  const focus: Metric = {
    label: "Focus",
    value: card.focusMs,
    format: fmtFocus,
    suffix: "",
    average: card.averages.focusMs,
    averageFormat: fmtFocus,
  };
  const rounds: Metric = {
    label: "Rounds",
    value: card.focusRounds,
    format: fmtRounds,
    suffix: "",
    average: card.averages.focusRounds,
    averageFormat: formatCount,
  };
  const metrics: Metric[] = [
    {
      label: "Water",
      value: card.waterMl,
      format: fmtWater,
      suffix: "",
      average: card.averages.waterMl,
      averageFormat: fmtWater,
    },
    {
      label: "Tasks",
      value: card.tasksDone,
      format: fmtCountInt,
      suffix:
        card.tasksDone === null
          ? ""
          : card.tasksTotal === null
            ? " done"
            : ` of ${card.tasksTotal}`,
      average: card.averages.tasksDone,
      averageFormat: formatCount,
    },
    {
      label: "Tokens",
      value: card.tokenTotal,
      format: fmtTokens,
      suffix: "",
      average: card.averages.tokenTotal,
      averageFormat: formatTokenCount,
    },
    {
      label: "Tracks",
      value: card.tracksPlayed,
      format: fmtCountInt,
      suffix: "",
      average: card.averages.tracksPlayed,
      averageFormat: formatCount,
    },
  ];
  return { focus, rounds, metrics };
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

  return <>{display === null ? "no data" : format(display)}</>;
}

/**
 * The end-of-day card: one sheet day against its own recent averages,
 * in the notch's own ink. Focus leads as the one result; the other four
 * metrics read as a ledger, metric names as column heads, the day on one
 * row and its average directly beneath. The Tokens column is the combined
 * daily total; the AI tokens list below it splits that total by agent and
 * model, and names each agent that reports no token data as "Not
 * available". Unknown metrics read "no data" instead of a fabricated zero.
 * One word per thing: the average is "Avg" in the lead and in the row
 * head, and every missing number reads "no data".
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

  const { focus, rounds, metrics } = groupsFor(card);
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

      <div className="daysheet-lead">
        <span className="t-label daysheet-lead-label">{focus.label}</span>
        {focus.average !== null && (
          <span className="t-label tnum daysheet-lead-avg">
            Avg {focus.averageFormat(focus.average)}
          </span>
        )}
        <span className="t-display tnum daysheet-hero">
          <AnimatedValue value={focus.value} format={focus.format} delayMs={60} />
        </span>
        <span className="t-label tnum daysheet-rounds">
          {rounds.value === null ? (
            "no data"
          ) : (
            <AnimatedValue
              value={rounds.value}
              format={rounds.format}
              delayMs={100}
            />
          )}
        </span>
      </div>

      <div className="daysheet-divider" aria-hidden="true" />

      <table className="daysheet-table">
        <thead>
          <tr>
            <th scope="col">
              <span className="daysheet-sr">Metric</span>
            </th>
            {metrics.map((metric) => (
              <th scope="col" key={metric.label} className="t-label daysheet-col-head">
                {metric.label}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          <tr>
            <th scope="row" className="t-label daysheet-row-head">
              Day
            </th>
            {metrics.map((metric, index) => (
              <td key={metric.label} className="t-title tnum daysheet-cell-value">
                <AnimatedValue
                  value={metric.value}
                  format={metric.format}
                  delayMs={index * 40 + 160}
                />
                {metric.value !== null && metric.suffix}
              </td>
            ))}
          </tr>
          <tr>
            <th scope="row" className="t-label daysheet-row-head">
              Avg
            </th>
            {metrics.map((metric) => (
              <td key={metric.label} className="t-label tnum daysheet-cell-avg">
                {metric.average === null
                  ? "no data"
                  : metric.averageFormat(metric.average)}
              </td>
            ))}
          </tr>
        </tbody>
      </table>

      {(card.tokens.length > 0 || card.tokensUnavailable.length > 0) && (
        <div className="daysheet-tokens">
          <span className="t-label daysheet-col-head">AI tokens</span>
          {card.tokens.map((line) => (
            <div
              className="daysheet-token-row"
              key={`${line.user}:${line.agent}:${line.model}`}
            >
              <span className="daysheet-token-name t-label">
                {line.agent}
                <span className="daysheet-token-model tnum">{line.model}</span>
              </span>
              <span className="daysheet-token-value t-title tnum">
                {formatTokenCount(line.total)}
              </span>
            </div>
          ))}
          {card.tokensUnavailable.map((agent) => (
            <div className="daysheet-token-row" key={`unavailable:${agent}`}>
              <span className="daysheet-token-name t-label">{agent}</span>
              <span className="t-label daysheet-token-missing">
                Not available
              </span>
            </div>
          ))}
        </div>
      )}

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
          {card.consistencyActive} of {card.consistencyTotal} {dayWord} active
        </span>
      </div>
    </div>
  );
}
