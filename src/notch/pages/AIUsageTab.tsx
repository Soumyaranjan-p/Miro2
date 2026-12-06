/**
 * AI usage as a fuel tank. An agent's allowance is not a progress bar that
 * fills up — it is a tank that drains, so the page reads like a car's gauge:
 * E to F, sand for fuel and amber for nearly dry.
 *
 * The dial has no needle: the number sits in the belly of the arc, and a
 * needle sweeping 180° would strike through it at every mid value. The arc
 * and its E/F ends carry the level; the number says how much.
 *
 * The emptiest tank leads as one dial with its percentage inside the arc; the
 * rest are ranked rows (arc, name, number, reset), so one agent is a line on
 * the page rather than a lonely thumbnail beside an empty cell.
 */

export interface UsageAgent {
  name: string;
  /** Percent of the allowance still available, 0–100. */
  left: number;
  /** "when does it come back", e.g. "resets in 24m" — the lead's own line. */
  eta?: string;
  /** The same reset compressed for a row, e.g. "2d". */
  shortEta?: string;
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

const LOW_TANK = 20;

function clampLeft(value: number): number {
  return Math.min(100, Math.max(0, value));
}

export function FuelGauge({
  value,
  size,
}: {
  value: number;
  size: "lg" | "micro";
}) {
  const left = clampLeft(value);
  // The micro arc is this gauge with everything but the arc dropped: at 20px
  // wide a needle and the E/F ends are noise, but the fill still reads.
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

/** The lead's readout, seated in the belly of the arc: one object, not a dial
    with three labels stacked under it. */
function LeadRead({ agent }: { agent: UsageAgent }) {
  const left = Math.round(clampLeft(agent.left));

  return (
    <span className="usage-read">
      <span className="usage-figure tnum">
        {left}
        <span className="usage-pct">%</span>
      </span>
      <span className="usage-name">{agent.name}</span>
    </span>
  );
}

/** One line of the ranking: arc, name, number, and when it comes back. */
function UsageRow({ agent }: { agent: UsageAgent }) {
  const left = Math.round(clampLeft(agent.left));

  return (
    <div className="usage-row" title={agent.detail}>
      <FuelGauge value={agent.left} size="micro" />
      <span className="usage-row-name">{agent.name}</span>
      <span className="usage-row-value" data-low={left < LOW_TANK || undefined}>
        {left}
        <span className="usage-row-pct">%</span>
      </span>
      <span className="usage-row-reset">{agent.shortEta ?? ""}</span>
    </div>
  );
}

export function AIUsageTab({ agents }: { agents: UsageAgent[] }) {
  if (agents.length === 0) return null;

  // Urgent first: the lowest tank is the only thing worth reading at a glance.
  const ranked = [...agents].sort((a, b) => a.left - b.left);
  const lead = ranked[0];
  const rest = ranked.slice(1);
  const low = lead.left < LOW_TANK;

  return (
    <div
      className="page usage-page"
      data-solo={rest.length === 0 ? "true" : undefined}
    >
      <section
        className="usage-lead"
        data-low={low || undefined}
        title={lead.detail}
        aria-label={`${lead.name}, ${Math.round(clampLeft(lead.left))}% left${
          lead.eta ? `, ${lead.eta}` : ""
        }`}
      >
        <p className="usage-lead-flag">{low ? "Running low" : null}</p>
        <div className="usage-dial">
          <FuelGauge value={lead.left} size="lg" />
          <LeadRead agent={lead} />
        </div>
        {lead.eta ? (
          <p className="usage-reset" data-low={low || undefined}>
            {lead.eta}
          </p>
        ) : null}
      </section>

      {rest.length > 0 ? (
        <div className="usage-list">
          {rest.map((agent, i) => (
            <UsageRow key={`${agent.name}-${i}`} agent={agent} />
          ))}
        </div>
      ) : null}
    </div>
  );
}
