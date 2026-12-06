import { formatDuration, formatLiters } from "../../app/format";
import { focusRemaining, useModel } from "../../app/model";

const monthFmt = new Intl.DateTimeFormat("en-GB", { month: "long" });
const dateFmt = new Intl.DateTimeFormat("en-GB", {
  weekday: "short",
  day: "numeric",
  month: "short",
});

/** Monday-first; Windows' own calendar and the en-GB date agree on it. */
const WEEK_LEADS = ["M", "T", "W", "T", "F", "S", "S"];

/**
 * Widgets is the glance: your day, not the machine's. The left zone is the
 * session — time left, state, round dots — with water and the next task as
 * two digest rows beneath; the right zone is the month, always six rows, so
 * the page never reflows between months, with today the only filled cell.
 * The header stands down here, so the date is written out beside the month.
 *
 * CPU, RAM and disk are not repeated on this page: they are the System page,
 * and two of eight tabs saying the same numbers is one tab too many.
 */
export function WidgetsPage() {
  const { snapshot, clock } = useModel();
  const { focus, water, todo } = snapshot;

  const idle = !focus.running && focus.pausedMs === 0;
  const time = formatDuration(idle ? focus.totalMs : focusRemaining(focus));
  const state = focus.running ? "Focusing" : idle ? "Ready" : "Paused";
  const rounds = Math.max(1, focus.roundsTotal);

  const waterValue =
    water.goalMl === null
      ? water.todayMl > 0
        ? `${formatLiters(water.todayMl)} L`
        : "No goal set"
      : `${formatLiters(water.todayMl)} / ${formatLiters(water.goalMl)} L`;

  const nextTask = todo.find((item) => !item.done);

  return (
    <div className="page widgets-page">
      <section className="widget-zone" aria-label="Session">
        <p className="widget-time tnum">{time}</p>
        <p className="widget-state">
          <span className="widget-state-label">{state}</span>
          <span className="widget-rounds" aria-hidden="true">
            {Array.from({ length: rounds }, (_, index) => (
              <i
                key={`round-${index}`}
                className="widget-round"
                data-on={index < focus.round ? "true" : undefined}
              />
            ))}
          </span>
          <span className="sr-only">
            Round {focus.round} of {rounds}
          </span>
        </p>

        <div className="widget-digest">
          <div className="widget-digest-row">
            <span className="widget-digest-label">Water</span>
            <span className="widget-digest-value tnum">{waterValue}</span>
          </div>
          <div className="widget-digest-row">
            <span className="widget-digest-label">Next</span>
            <span className="widget-digest-value">
              {nextTask ? nextTask.title : "Nothing open"}
            </span>
          </div>
        </div>
      </section>

      <section
        className="widget-zone"
        data-zone="day"
        aria-label={`Calendar, ${monthFmt.format(clock)}`}
      >
        <p className="widget-head">
          <span className="widget-month-name">{monthFmt.format(clock)}</span>
          <span className="widget-date">{dateFmt.format(clock)}</span>
        </p>
        <MonthGrid date={clock} />
      </section>
    </div>
  );
}

/**
 * The month as a 6×7 grid, always six rows so the card never reflows when the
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
