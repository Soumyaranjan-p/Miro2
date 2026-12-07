/**
 * One coding agent, one request. The UI owns none of the agent's work: it
 * renders the thing being asked and hands back a decision, which the host
 * sends over whatever channel it has to that agent.
 */

export type AgentRisk = "low" | "mid" | "high";

type AgentRequestBase = {
  id: string;
  /** Shown exactly as the agent sends it — no logos, no abbreviations. */
  agent: string;
  /** Short initials for the agent, shown in the card header. */
  initials?: string;
  /** Repository or workspace path, shown under the agent's name. */
  project: string;
  ask: string;
};

export type PermissionRequest = AgentRequestBase & {
  kind: "perm";
  /** The verb before the command: a shell prompt or "open". */
  prefix: "$" | "open";
  command: string;
  where: string;
  risk: AgentRisk;
  /** Human wording for the risk, e.g. "Runs code". */
  riskLabel: string;
  reason?: string;
  /** Exact scope for the "Always allow" row. Omitted = no row. */
  alwaysLabel?: string;
};

export type ChoiceRequest = AgentRequestBase & {
  kind: "choice";
  /** Up to nine; the list is numbered 1-9 for the keyboard. */
  options: { label: string; hint?: string }[];
};

export type TextRequest = AgentRequestBase & {
  kind: "text";
  placeholder: string;
};

export type AgentRequest = PermissionRequest | ChoiceRequest | TextRequest;

export type AgentResult =
  | { type: "allow"; always: boolean }
  | { type: "deny" }
  | { type: "choice"; index: number }
  | { type: "text"; value: string }
  | { type: "later" };

/** Three risks, three colours: grey reads, sand runs, orange deletes. */
export const RISK_TONE: Record<AgentRisk, string> = {
  low: "border-[#92929b]/35 text-[#92929b]",
  mid: "border-[#e4d6b8]/35 text-sand",
  high: "border-[#ff9f0a]/45 text-ask",
};

/** Numbered options, so the most the keyboard can reach is nine. */
export const MAX_CHOICES = 9;
