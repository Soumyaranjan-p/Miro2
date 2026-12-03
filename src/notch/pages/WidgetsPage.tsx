import { focusRemaining, useModel } from "../../app/model";
import { formatDuration, formatLiters } from "../../app/format";
import { TodoIcon, WaterIcon } from "../../ui/icons";

const KIND_LABEL: Record<string, string> = {
  focus: "Deep work",
  short: "Short break",
  long: "Long break",
};

// en-GB, matching the date in the notch header: "Wed", "2 Dec",
// "December 2026" — never "Dec 2" beside a header that says "Wed 2 Dec".
const weekdayFmt = new Intl.DateTimeFormat("en-GB", { weekday: "short" });
const dayMonthFmt = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short" });
const monthFmt = new Intl.DateTimeFormat("en-GB", { month: "long", year: "numeric" });

/** Monday-first; Windows' own calendar and the en-GB date agree on it. */
const WEEK_LEADS = ["M", "T", "W", "T", "F", "S", "S"];

/**
 * Widgets is the glance view. Left: the session clock as the hero, with water
 * and the next task as digest rows beneath it. Right: the date and the month,
 * today lit — the one thing on this page that is simply true, needing no
 * provider and no polling. Each zone is a button that opens its page; a
 * widget summarizes, the page does the work.
 */
export function WidgetsPage() {
  const { snapshot, setPage, now, clock } = useModel();
  const focus = snapshot.focus;
  const water = snapshot.water;
  const open = snapshot.todo.filter((item) => !item.done);
  const nextTask = open[0];

  const active = focus.running || focus.pausedMs > 0;
  const inSession = active || focus.round > 1;
  void now; // the model's countdown beat re-renders this while a session runs

  const monthLabel = monthFmt.format(clock);

  return (
    <div className="page widgets-page">
      <div className="widget-main">
        <button
          type="button"
          className="widget-hero"
          onClick={() => setPage("focus")}
          aria-label="Open Focus"
        >
          <span className="t-display widget-time tnum">
            {active
              ? formatDuration(focusRemaining(focus))
              : formatDuration(focus.totalMs > 0 ? focus.totalMs : focus.minutes * 60_000)}
          </span>
          <span className="t-body widget-hero-sub">
            {!inSession
              ? "Start a round"
              : focus.running
                ? KIND_LABEL[focus.kind] ?? "Deep work"
                : "Paused"}
          </span>
          {inSession && (
            <span className="widget-rounds" aria-hidden="true">
              {Array.from({ length: focus.roundsTotal }, (_, i) => (
                <i
                  key={i}
                  className="widget-round"
                  data-done={i < focus.round ? "true" : undefined}
                  data-current={
                    i === focus.round - 1 && focus.running ? "true" : undefined
                  }
                />
              ))}
            </span>
          )}
        </button>

        <div className="widget-rows">
          <button
            type="button"
            className="widget-row"
            onClick={() => setPage("water")}
            aria-label="Open Water"
          >
            <span className="widget-row-icon" aria-hidden="true">
              <WaterIcon />
            </span>
            <span className="t-title widget-row-value tnum">
              {formatLiters(water.todayMl)}
              {water.goalMl !== null ? (
                <span className="widget-row-unit">
                  {" "}
                  of {formatLiters(water.goalMl)} L
                </span>
              ) : (
                <span className="widget-row-unit"> L · set a goal</span>
              )}
            </span>
          </button>

          <button
            type="button"
            className="widget-row"
            onClick={() => setPage("todo")}
            aria-label="Open To-do"
            title={nextTask?.title}
          >
            <span className="widget-row-icon" aria-hidden="true">
              <TodoIcon />
            </span>
            <span className="widget-row-task">
              <span className="t-body widget-task-text">
                {nextTask ? nextTask.title : "All clear"}
              </span>
              {open.length > 0 && (
                <span className="t-label widget-row-meta tnum">
                  {open.length} open
                </span>
              )}
            </span>
          </button>
        </div>
      </div>

      <aside className="widget-cal" aria-label={`Calendar, ${monthLabel}`}>
        <p className="widget-cal-head">
          <span className="t-label widget-cal-weekday">
            {weekdayFmt.format(clock)}
          </span>
          <span className="t-title widget-cal-date tnum">
            {dayMonthFmt.format(clock)}
          </span>
        </p>
        <MonthGrid date={clock} />
      </aside>
    </div>
  );
}

/**
 * The month as a 6×7 grid, always six rows so the page never reflows when the
 * month changes. Today is the only cell with a fill — the same white-on-black
 * as an active tab — so the eye lands on "now" without spending the accent.
 */
function MonthGrid({ date }: { date: Date }) {
  const year = date.getFullYear();
  const month = date.getMonth();
  const lead = (new Date(year, month, 1).getDay() + 6) % 7;
  const days = new Date(year, month + 1, 0).getDate();

  const cells: Array<number | null> = [
    ...Array.from({ length: lead }, () => null),
    ...Array.from({ length: days }, (_, index) => index + 1),
  ];
  while (cells.length < 42) cells.push(null);

  return (
    <div className="widget-month">
      {WEEK_LEADS.map((letter, index) => (
        <span key={`lead-${index}`} className="widget-weekday" aria-hidden="true">
          {letter}
        </span>
      ))}
      {cells.map((day, index) =>
        day === null ? (
          <span
            key={`blank-${index}`}
            className="widget-day"
            data-empty="true"
            aria-hidden="true"
          />
        ) : (
          <span
            key={day}
            className="widget-day"
            aria-current={day === date.getDate() ? "date" : undefined}
          >
            {day}
          </span>
        ),
      )}
    </div>
  );
}
