import type { CSSProperties } from "react";

import { focusRemaining, useModel } from "../../app/model";
import { formatDuration, formatLiters } from "../../app/format";
import { Button } from "../../stageshow-kit/controls/Button";

const GB = 1_000_000_000;

const monthFmt = new Intl.DateTimeFormat("en-GB", { month: "long" });
const yearFmt = new Intl.DateTimeFormat("en-GB", { year: "numeric" });

/** Monday-first; Windows' own calendar and the en-GB date agree on it. */
const WEEK_LEADS = ["M", "T", "W", "T", "F", "S", "S"];

const pct = (ratio: number) => `${Math.round(Math.min(1, Math.max(0, ratio)) * 100)}%`;

/**
 * Widgets is the glance view: four cards in the shell's full 190px — the
 * calendar, the machine's three meters (CPU, memory, disk), the focus ring and
 * water. The header stands down on this page so the grid gets every pixel;
 * each card clips its own content, so nothing crosses the window's width or
 * height. Cards that have a page open it; the focus card also starts a round.
 */
export function WidgetsPage() {
  const {
    snapshot,
    system,
    now,
    clock,
    setPage,
    startFocus,
    pauseFocus,
    resumeFocus,
  } = useModel();
  const focus = snapshot.focus;
  const water = snapshot.water;
  void now; // the model's countdown beat re-renders this while a session runs

  const running = focus.running;
  const paused = !running && focus.pausedMs > 0;
  const active = running || paused;
  const remaining = focusRemaining(focus);

  const shown = active
    ? formatDuration(remaining)
    : formatDuration(focus.minutes * 60_000);
  const ring = active
    ? Math.min(1, Math.max(0, remaining / Math.max(1, focus.totalMs)))
    : 1;

  const status = running ? "Focusing" : paused ? "Paused" : "Ready";
  const sessions = active
    ? `${focus.round} of ${focus.roundsTotal} sessions`
    : `${focus.completedToday} session${focus.completedToday === 1 ? "" : "s"} today`;

  const primary = running
    ? { label: "Pause", act: pauseFocus }
    : paused
      ? { label: "Resume", act: resumeFocus }
      : { label: `Start ${focus.minutes} min`, act: () => startFocus(focus.minutes) };

  const ramRatio = system
    ? system.ramUsedBytes / Math.max(1, system.ramTotalBytes)
    : 0;
  const diskRatio = system
    ? system.diskUsedBytes / Math.max(1, system.diskTotalBytes)
    : 0;
  const hot = Boolean(
    system &&
      (system.cpuPercent / 100 > 0.9 || ramRatio > 0.9 || diskRatio > 0.9),
  );

  const waterRatio =
    water.goalMl !== null && water.goalMl > 0
      ? Math.min(1, water.todayMl / water.goalMl)
      : 0;

  return (
    <div className="page widgets-page">
      <section
        className="widget-card widget-calendar"
        aria-label={`Calendar, ${monthFmt.format(clock)} ${yearFmt.format(clock)}`}
      >
        <WidgetHead
          title={monthFmt.format(clock)}
          note={yearFmt.format(clock)}
        />
        <MonthGrid date={clock} />
      </section>

      <section className="widget-card widget-system" aria-label="System">
        <WidgetHead title="System" note={hot ? "High" : "All good"} />
        <div className="widget-meters">
          <Meter
            label="CPU"
            ratio={system ? system.cpuPercent / 100 : 0}
            value={system ? `${Math.round(system.cpuPercent)}%` : "—"}
            title={
              system
                ? `${system.cpuPercent.toFixed(0)}% processor in use`
                : "Reading the machine…"
            }
          />
          <Meter
            label="Memory"
            ratio={ramRatio}
            value={system ? pct(ramRatio) : "—"}
            danger={ramRatio > 0.9}
            title={
              system
                ? `${(system.ramUsedBytes / GB).toFixed(1)} GB of ${(system.ramTotalBytes / GB).toFixed(0)} GB memory in use`
                : "Reading the machine…"
            }
          />
          <Meter
            label="Disk"
            ratio={diskRatio}
            value={system ? pct(diskRatio) : "—"}
            danger={diskRatio > 0.9}
            title={
              system
                ? `${(system.diskUsedBytes / GB).toFixed(0)} GB of ${(system.diskTotalBytes / GB).toFixed(0)} GB used on the system drive`
                : "Reading the machine…"
            }
          />
        </div>
      </section>

      <section className="widget-card widget-focus" aria-label="Focus">
        <WidgetHead title="Focus" note={status} />
        <div className="widget-focus-body">
          <button
            type="button"
            className="widget-ring"
            style={{ "--ring-p": ring.toFixed(4) } as CSSProperties}
            onClick={() => setPage("focus")}
            aria-label="Open Focus"
          >
            <span className="widget-ring-time">{shown}</span>
          </button>
          <div className="widget-focus-side">
            <span className="widget-sessions">{sessions}</span>
            <Button
              variant="primary"
              size="small"
              className="widget-start"
              onClick={primary.act}
            >
              {primary.label}
            </Button>
          </div>
        </div>
      </section>

      <section className="widget-card widget-water" aria-label="Water">
        <WidgetHead
          title="Water"
          note={
            water.goalMl !== null ? `${formatLiters(water.goalMl)} L` : "No goal"
          }
        />
        <button
          type="button"
          className="widget-water-body"
          onClick={() => setPage("water")}
          aria-label="Open Water"
        >
          <span className="widget-water-value">
            {formatLiters(water.todayMl)}
            <span className="widget-water-unit"> L</span>
          </span>
          <span className="widget-water-rail" aria-hidden="true">
            <i
              className="widget-water-fill"
              style={{ "--p": waterRatio.toFixed(4) } as CSSProperties}
            />
          </span>
        </button>
      </section>
    </div>
  );
}

function WidgetHead({ title, note }: { title: string; note?: string }) {
  return (
    <p className="widget-head">
      <span className="widget-title">{title}</span>
      {note ? <span className="widget-note">{note}</span> : null}
    </p>
  );
}

function Meter({
  label,
  ratio,
  value,
  title,
  danger,
}: {
  label: string;
  ratio: number;
  value: string;
  title: string;
  danger?: boolean;
}) {
  return (
    <div className="widget-meter" data-critical={danger || undefined} title={title}>
      <span className="widget-meter-label">{label}</span>
      <span className="widget-meter-rail" aria-hidden="true">
        <i
          className="widget-meter-fill"
          style={
            { "--p": Math.min(1, Math.max(0, ratio)).toFixed(4) } as CSSProperties
          }
        />
      </span>
      <span className="widget-meter-value">{value}</span>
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
