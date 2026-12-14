import { useMemo, type ReactNode } from "react";

import { useModel } from "../../app/model";
import { PencilIcon } from "../../ui/icons";

interface WaterTabProps {
  /** Fallback glass count/size when no goal is set; the goal derives both. */
  glasses?: number;
  glassMl?: number;
  /** Minutes between reminders once a glass is due. */
  remindEvery?: number;
  /** Fallback strip range (hours) when the model has no active window. */
  dayStart?: number;
  dayEnd?: number;
  onEditGoal?: () => void;
}

const MAX_GLASSES = 12;

const clamp01 = (value: number) => Math.min(1, Math.max(0, value));

function minutesOfDay(ms: number): number {
  const date = new Date(ms);
  return date.getHours() * 60 + date.getMinutes() + date.getSeconds() / 60;
}

function parseHourMin(value: string | undefined): number | null {
  const match = /^(\d{1,2}):(\d{2})/.exec(value ?? "");
  if (!match) return null;
  return Number(match[1]) * 60 + Number(match[2]);
}

function formatHourLabel(minutes: number): string {
  const h = Math.floor(minutes / 60) % 24;
  const m = Math.round(minutes % 60);
  const hh = String(h).padStart(2, "0");
  return m === 0 ? hh : `${hh}:${String(m).padStart(2, "0")}`;
}

function formatWait(minutes: number): string {
  const total = Math.ceil(minutes);
  if (total < 60) return `${total} min`;
  const h = Math.floor(total / 60);
  const m = total % 60;
  return m === 0 ? `${h} hr` : `${h} hr ${m} min`;
}

/**
 * Water tab: glasses you pour into plus a strip of the day. The grid always
 * shows `glasses` columns; each glass is an even share of the saved goal,
 * and the drink log is the model's own entries, so the widgets digest and
 * this page always agree. Tapping an empty glass pours up to and including
 * it; tapping a full one drains back to it. The last full glass empties
 * itself, an earlier one stays as the new waterline.
 */
export function WaterTab({
  glasses = 10,
  glassMl = 250,
  remindEvery = 90,
  dayStart = 6,
  dayEnd = 22,
  onEditGoal,
}: WaterTabProps) {
  const { snapshot, clock, drink, undoDrink } = useModel();
  const water = snapshot.water;

  // The grid count is the `glasses` setting; each glass then represents an
  // even share of the saved goal. `glassMl` only sizes the fallback goal
  // used when none is set yet.
  const count = Math.min(MAX_GLASSES, Math.max(1, Math.round(glasses)));
  const goalMl = water.goalMl ?? count * glassMl;
  const glassSizeMl = goalMl / count;
  const full = Math.min(
    count,
    Math.floor(water.todayMl / glassSizeMl + 1e-6),
  );
  const reached = water.todayMl >= goalMl;
  const percent = Math.min(100, Math.round((water.todayMl / goalMl) * 100));

  const startMin =
    parseHourMin(water.activeFrom) ?? dayStart * 60;
  const endMin = parseHourMin(water.activeTo) ?? dayEnd * 60;
  const spanMin = Math.max(1, endMin - startMin);
  const positionOf = (minutes: number) =>
    clamp01((minutes - startMin) / spanMin) * 100;

  const marks = useMemo(
    () => water.entries.map((entry) => minutesOfDay(entry.atMs)),
    [water.entries],
  );

  const nowMinutes =
    clock.getHours() * 60 + clock.getMinutes() + clock.getSeconds() / 60;
  const nowPosition = positionOf(nowMinutes);

  const hourLabels = useMemo(
    () =>
      Array.from({ length: 5 }, (_, i) => startMin + (spanMin * i) / 4),
    [startMin, spanMin],
  );

  const addGlasses = (target: number) => {
    const missing = target - full;
    if (missing <= 0) return;
    const ml = Math.max(1, Math.round(glassSizeMl));
    for (let i = 0; i < missing; i++) drink(ml);
  };

  const drainTo = (target: number) => {
    // Undo trailing entries until today's total fits inside `target` glasses.
    const limit = (target + 1) * glassSizeMl;
    let removedMl = 0;
    let remove = 0;
    const entries = water.entries;
    for (let i = entries.length - 1; i >= 0; i--) {
      removedMl += entries[i].ml;
      remove += 1;
      if (water.todayMl - removedMl < limit - 1e-6) break;
    }
    for (let i = 0; i < remove; i++) undoDrink();
  };

  const onGlassTap = (index: number) => {
    if (index < full) drainTo(index);
    else addGlasses(index + 1);
  };

  const lastEntry = water.entries[water.entries.length - 1];
  let reminder: ReactNode = "now";
  if (reached) {
    reminder = "none needed";
  } else if (lastEntry) {
    const wait =
      (lastEntry.atMs + remindEvery * 60_000 - clock.getTime()) / 60_000;
    if (wait > 0) reminder = formatWait(wait);
  }

  return (
    <div className="page flex h-full min-h-0 flex-col overflow-y-auto overscroll-contain px-4 pt-1 pb-1.5 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden">
      <div className="flex items-end justify-between gap-2">
        <p className="flex items-baseline gap-1.5">
          <span className="t-display tnum text-[var(--i-text)]">
            {full}
          </span>
          <span className="text-[11px] text-[var(--text-secondary)]">
            of {count} glasses
          </span>
        </p>
        <div className="flex items-center gap-2">
          {onEditGoal ? (
            <button
              type="button"
              aria-label="Edit goal"
              onClick={onEditGoal}
              className="text-[var(--text-tertiary)] transition-colors hover:text-[var(--i-text)]"
            >
              <PencilIcon size={11} />
            </button>
          ) : null}
          <span className="tnum font-mono text-[11px] text-water">
            {percent}%
          </span>
        </div>
      </div>

      <div
        className="mt-1.5 grid gap-1"
        style={{
          gridTemplateColumns: `repeat(${count}, minmax(0, 1fr))`,
        }}
      >
        {Array.from({ length: count }, (_, i) => {
          const isFull = i < full;
          return (
            <button
              key={i}
              type="button"
              aria-label={`Glass ${i + 1}`}
              aria-pressed={isFull}
              onClick={() => onGlassTap(i)}
              className="relative aspect-[3/4] w-full max-w-[42px] justify-self-center overflow-hidden rounded-t-[4px] rounded-b-[8px] border-[1.5px] border-water-glass transition-colors duration-150 hover:border-water-glass-hover"
            >
              <span
                className="absolute inset-0 origin-bottom bg-water transition-transform duration-[350ms] ease-[var(--ease-out-quint)] motion-reduce:transition-none"
                style={{ transform: `scaleY(${isFull ? 0.78 : 0})` }}
              />
            </button>
          );
        })}
      </div>

      <div
        className="relative mt-1.5 h-[26px]"
        role="img"
        aria-label="When you drank today"
      >
        <div className="absolute inset-x-0 top-[10px] h-px bg-[var(--hairline-strong)]" />
        {marks.map((minutes, i) => (
          <span
            key={i}
            className="absolute top-[4px] h-[13px] w-[2px] rounded-full bg-water"
            style={{ left: `${positionOf(minutes)}%` }}
          />
        ))}
        <div
          className="absolute top-0 h-[calc(100%-8px)] w-px -translate-x-1/2 bg-now"
          style={{ left: `${nowPosition}%` }}
        >
          <span className="absolute -top-[2px] left-1/2 h-[5px] w-[5px] -translate-x-1/2 rounded-full bg-now" />
        </div>
        <div className="absolute inset-x-0 bottom-0 flex justify-between font-mono text-[9px] leading-none text-[var(--text-tertiary)] tnum">
          {hourLabels.map((minutes, i) => (
            <span key={i}>{formatHourLabel(minutes)}</span>
          ))}
        </div>
      </div>

      <div className="mt-auto flex items-center justify-between gap-2 pt-1.5">
        <p className="text-[11px] text-[var(--text-secondary)]">
          Next glass in{" "}
          <span className="font-medium text-[var(--i-text)]">{reminder}</span>
        </p>
        <div className="flex items-center gap-3">
          <button
            type="button"
            disabled={water.entries.length === 0}
            onClick={undoDrink}
            className="text-[11px] text-[var(--text-secondary)] underline underline-offset-[3px] transition-opacity disabled:opacity-40"
          >
            Undo
          </button>
          <button
            type="button"
            disabled={reached}
            onClick={() => {
              if (!reached) drink(Math.max(1, Math.round(glassSizeMl)));
            }}
            className="flex h-6 items-center rounded-full bg-water px-3 text-[11px] font-semibold text-[#0b1117] transition-opacity disabled:opacity-40"
          >
            + Glass
          </button>
        </div>
      </div>
    </div>
  );
}
