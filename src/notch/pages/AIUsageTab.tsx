/**
 * AI usage as a fuel tank. An agent's allowance is not a progress bar that
 * fills up — it is a tank that drains, so the tab reads like a car's gauge:
 * E to F, ticks, a needle, sand for fuel and amber for nearly dry. The
 * emptiest tank leads at full size; the rest sit in a quiet grid beside it.
 */

export interface UsageAgent {
  name: string;
  /** Percent of the allowance still available, 0–100. */
  left: number;
  /** Short "when does it come back" note, e.g. "refills in 24m". */
  eta?: string;
  /** Hover detail the glance surface leaves out. */
  detail?: string;
}

/**
 * The half-circumference of the r=48 arc, exactly: PI * 48 = 150.796. The
 * dash array and offset are both derived from this one number, so a full arc
 * is fully drawn (offset 1 - 100/100 = 0) and an empty one disappears.
 */
const ARC_LENGTH = Number((Math.PI * 48).toFixed(3));
const TRACK_PATH = "M12 60 A48 48 0 0 1 108 60";
const TICKS = [0, 45, 90, 135, 180];

function clampLeft(value: number): number {
  return Math.min(100, Math.max(0, value));
}

/** A point on the dial at `degrees` from the E end, radius out from (60, 60). */
function polar(degrees: number, radius: number) {
  const rad = (degrees * Math.PI) / 180;
  return { x: 60 - radius * Math.cos(rad), y: 60 - radius * Math.sin(rad) };
}

const TICK_LINES = TICKS.map((degrees) => ({
  degrees,
  from: polar(degrees, 56),
  to: polar(degrees, 60),
}));

const LOW_TANK = 20;

export function FuelGauge({
  value,
  size,
}: {
  value: number;
  size: "lg" | "sm" | "micro";
}) {
  const left = clampLeft(value);
  // The micro arc is this gauge with everything but the arc dropped: at 20px
  // wide a needle, ticks and E/F labels are noise, but the fill still reads.
  const bare = size === "micro";

  return (
    <svg
      className="fuel"
      data-size={size}
      data-low={left < LOW_TANK || undefined}
      viewBox="0 0 120 72"
      aria-hidden="true"
    >
      <path className="fuel-track" d={TRACK_PATH} />
      <path
        className="fuel-value"
        d={TRACK_PATH}
        strokeDasharray={ARC_LENGTH}
        strokeDashoffset={Number((ARC_LENGTH * (1 - left / 100)).toFixed(3))}
      />
      {bare ? null : (
        <>
          {TICK_LINES.map(({ degrees, from, to }) => (
            <line
              key={degrees}
              className="fuel-tick"
              x1={from.x}
              y1={from.y}
              x2={to.x}
              y2={to.y}
            />
          ))}
          <g
            className="fuel-turn"
            style={{ transform: `rotate(${(-90 + left * 1.8).toFixed(2)}deg)` }}
          >
            <line className="fuel-needle" x1="60" y1="60" x2="60" y2="24" />
          </g>
          <circle className="fuel-hub" cx="60" cy="60" r="3" />
          <text className="fuel-corner" x="9" y="71">
            E
          </text>
          <text className="fuel-corner" x="111" y="71" textAnchor="end">
            F
          </text>
        </>
      )}
    </svg>
  );
}

function GaugeRead({ agent, size }: { agent: UsageAgent; size: "lg" | "sm" }) {
  const left = Math.round(clampLeft(agent.left));
  const low = left < LOW_TANK;

  return (
    <p className="fuel-read" data-size={size}>
      <span className="fuel-figure tnum">
        {left}
        <span className="fuel-pct">%</span>
      </span>
      <span className="fuel-name">{agent.name}</span>
      {size === "lg" && agent.eta ? (
        <span className="fuel-eta" data-low={low || undefined}>
          {agent.eta}
        </span>
      ) : null}
    </p>
  );
}

/** One line of the dense list: arc, name, number. The order carries urgency. */
function UsageRow({ agent }: { agent: UsageAgent }) {
  const left = Math.round(clampLeft(agent.left));
  const low = left < LOW_TANK;

  return (
    <div className="usage-row" title={agent.detail}>
      <FuelGauge value={agent.left} size="micro" />
      <span className="usage-row-name">{agent.name}</span>
      <span className="usage-row-value" data-low={low || undefined}>
        {left}
        <span className="usage-row-pct">%</span>
      </span>
    </div>
  );
}

export function AIUsageTab({ agents }: { agents: UsageAgent[] }) {
  if (agents.length === 0) return null;

  // Urgent first: the lowest tank is the only thing worth reading at a glance.
  const ranked = [...agents].sort((a, b) => a.left - b.left);
  const lead = ranked[0];
  const rest = ranked.slice(1);
  // Three small dials is the most this column can hold and stay legible; past
  // that the same ranking is better served by rows than by thumbnails.
  const dense = rest.length > 3;

  return (
    <div className="page usage-page">
      <section
        className="usage-lead"
        data-low={lead.left < LOW_TANK || undefined}
        title={lead.detail}
      >
        <span className="usage-lead-flag">Running low</span>
        <div className="usage-dial">
          <FuelGauge value={lead.left} size="lg" />
        </div>
        <GaugeRead agent={lead} size="lg" />
      </section>

      {dense ? (
        <div className="usage-list">
          {rest.map((agent, i) => (
            <UsageRow key={`${agent.name}-${i}`} agent={agent} />
          ))}
        </div>
      ) : (
        <div className="usage-grid">
          {rest.map((agent, i) => (
            <div
              key={`${agent.name}-${i}`}
              className="usage-cell"
              title={agent.detail}
            >
              <FuelGauge value={agent.left} size="sm" />
              <GaugeRead agent={agent} size="sm" />
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
