import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

import { useModel } from "../app/model";
import { formatTokenCount } from "../app/format";
import { notchCardHeight } from "../ipc/client";
import { CloseIcon } from "../ui/icons";
import { useDaySheetData } from "./hooks/use-day-sheet-data";

/* ──────────────────────────────────────────────────────────────
   Component — Day Sheet end-of-day card
   ────────────────────────────────────────────────────────────── */

export function DaySheetCard() {
  const { daySheet, dismissDaySheetCard } = useModel();
  const card = daySheet.card;
  const { focus, water, tasks, tokens, tokensUnavailable, tokensAverage, tracks, consistency, skeleton } =
    useDaySheetData();
  const cardRef = useRef<HTMLDivElement>(null);
  const [leaving, setLeaving] = useState(false);

  /* ── dismiss ──────────────────────────────────────────────── */
  const dismiss = useCallback(() => {
    if (leaving) return;
    setLeaving(true);
    const timeout = window.setTimeout(() => dismissDaySheetCard(), 180);
    return () => window.clearTimeout(timeout);
  }, [dismissDaySheetCard]);

  useEffect(() => {
    if (!card) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") dismiss();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [card, dismiss]);

  /* ── shell sizing ─────────────────────────────────────────── */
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

  const dayWord = card.consistencyTotal === 1 ? "day" : "days";

  /* ── animated value helper (spring-driven, respects RM) ────── */
  const animatedValue = ({
    value,
    format,
    delayMs = 60,
  }: {
    value: number | null;
    format: (value: number) => string;
    delayMs?: number;
  }) => {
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
      const rm = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
      const from = shownRef.current ?? 0;
      if (rm || from === value) {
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

    return display === null ? "no data" : format(display);
  };

  /* ── 1. Focus lead (glance-first hero) ────────────────────── */
  const focusDisplay = animatedValue({
    value: focus.value,
    format: focus.format,
    delayMs: 60,
  });

  /* ── 2. Water goal ────────────────────────────────────────── */
  const waterDisplay = animatedValue({
    value: water.value,
    format: water.format,
    delayMs: 100,
  });

  /* ── 3. Tasks count ───────────────────────────────────────── */
  const tasksDisplay = animatedValue({
    value: tasks.value,
    format: tasks.format,
    delayMs: 140,
  });

  /* ── 5. Consistency dots ──────────────────────────────────── */
  const consistencyDisplay = (
    <span
      className="daysheet-dots"
      aria-hidden="true"
    >
      {consistency.days.map((active, index) => (
        <span
          key={index}
          className="daysheet-dot"
          data-active={active || undefined}
          data-current={
            index === consistency.days.length - 1 || undefined
          }
        />
      ))}
    </span>
  );

  const consistencyLabel = (
    <span className="daysheet-consistency">
      {consistency.active} of {consistency.total} {dayWord} active
    </span>
  );

  const tokensDisplay = tokens.length > 0;
  const avgCells = [
    { value: water.average, format: water.format },
    { value: tasks.average, format: tasks.format },
    { value: tokensAverage, format: formatTokenCount },
    { value: tracks.average, format: tracks.format },
  ];

  /* ── 6. Render ────────────────────────────────────────────── */
  return (
    <div
      ref={cardRef}
      className="daysheet-card"
      role="dialog"
      aria-label="Day Sheet summary"
      aria-busy={skeleton}
    >
      <div className="daysheet-head">
        <span className="t-title daysheet-title">Day Sheet</span>
        <span className="t-label daysheet-date">
          {card.date}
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

      <div className="daysheet-content" aria-labelledby="day-sheet-title">
        {/* ── lead row: focus + water + tasks ────────────────────── */}
        <div className="daysheet-lead-row">
          {/* Focus — primary hero */}
          <div className="daysheet-hero">
            <span className="daysheet-hero-label">{focus.label}</span>
            <span className="daysheet-hero-value">{focusDisplay}</span>
          </div>

          {/* Water goal */}
          <div className="daysheet-water">
            <span className="daysheet-water-label">{water.label}</span>
            <span className="daysheet-water-value">{waterDisplay}{" "}{water.suffix}</span>
          </div>

          {/* Tasks count */}
          <div className="tasks-count">
            <span className="tasks-count-done">{tasks.done}</span>
            <span className="tasks-count-total">{tasks.total}</span>
          </div>
        </div>

        {/* ── divider ────────────────────────────────────────────── */}
        <div className="daysheet-divider" aria-hidden="true" />

        {/* ── table: metrics ledger ──────────────────────────────── */}
        <table className="daysheet-table">
          <thead>
            <tr>
              <th scope="col">
                <span className="daysheet-sr">Metric</span>
              </th>
              {["Water", "Tasks", "Tokens", "Tracks"].map((label) => (
                <th scope="col" key={label} className="daysheet-col-head">
                  {label}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            <tr>
              <th scope="row" className="daysheet-row-head">Day</th>
              {["Water", "Tasks", "Tokens", "Tracks"].map((label, index) => {
                if (label === "Tokens") {
                  return tokensDisplay ? (
                    <td key={label}>
                      <span className="daysheet-col-head">AI tokens</span>
                      {tokens.map((line) => (
                        <span
                          key={`${line.user}:${line.agent}:${line.model}`}
                          className="daysheet-token-row"
                        >
                          <span className="daysheet-token-name t-label">
                            {line.agent}
                            <span className="daysheet-token-model tnum">{line.model}</span>
                          </span>
                          <span className="daysheet-token-value t-title tnum">
                            {formatTokenCount(line.total)}
                          </span>
                        </span>
                      ))}
                    </td>
                  ) : null;
                }
                if (label === "Tracks") {
                  return (
                    <td key={label}>
                      {tracks.value !== null ? tracks.format(tracks.value) : "no data"}
                    </td>
                  );
                }
                return (
                  <td key={label}>
                    {["Water", "Tasks"][index] === "Water" ? waterDisplay : tasksDisplay}{" "}
                    {["Water", "Tasks"][index] === "Water" ? water.suffix : tasks.suffix}
                  </td>
                );
                })}
            </tr>
            <tr>
              <th scope="row" className="daysheet-row-head">Avg</th>
              {avgCells.map(({ value, format }, i) => (
                <td key={i} className="daysheet-avg-cell">
                  {value !== null ? format(value) : "no data"}
                </td>
              ))}
            </tr>
          </tbody>
        </table>

        {/* ── AI tokens section ──────────────────────────────────── */}
        {(tokens.length > 0 || tokensUnavailable.length > 0) && (
          <div className="daysheet-tokens">
            <span className="daysheet-col-head">AI tokens</span>
            {tokens.map((line) => (
              <div
                key={`${line.user}:${line.agent}:${line.model}`}
                className="daysheet-token-row"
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
            {tokensUnavailable.map((agent) => (
              <div
                key={`unavailable:${agent}`}
                className="daysheet-token-row"
              >
                <span className="daysheet-token-name t-label">{agent}</span>
                <span className="daysheet-token-missing">
                  Not available
                </span>
              </div>
            ))}
          </div>
        )}

        {/* ── consistency footer ─────────────────────────────────── */}
        <div className="daysheet-footer">
          {consistencyDisplay}
          {consistencyLabel}
        </div>
      </div>
    </div>
  );
}

