#!/usr/bin/env node
/**
 * Claude Code adapter — routes PreToolUse hooks to the Miro card.
 *
 * Claude Code fires PreToolUse before every whitelisted tool call; the hook's
 * stdout decides the outcome. This adapter turns the ask into a bridge request
 * and holds the hook open until the card answers — the blocking HTTP call is
 * what pauses Claude Code.
 *
 *   {"hookSpecificOutput":{"hookEventName":"PreToolUse",
 *     "permissionDecision":"allow","permissionDecisionReason":...}}   allowed
 *   {"hookSpecificOutput":{"hookEventName":"PreToolUse",
 *     "permissionDecision":"deny","permissionDecisionReason":...}}    denied
 *   no output, exit 0                       nobody decided → fall through
 *                                           to Claude Code's own prompt (a
 *                                           timeout or "Answer later" lands
 *                                           here — never auto-decide)
 *
 * The hook skips interception whenever Claude Code would natively decide:
 * bypassPermissions/plan/auto modes, acceptEdits for write tools, and any
 * allow/deny rule in the project or user settings that matches the call
 * (skip-on-doubt: when the native outcome is unclear, stay out of the way).
 *
 * Wiring lives in .claude/settings.json at the project root:
 *   node .../integrations/claude/ask-miro.mjs   (timeout 310s, just above the
 *                                               bridge's 300s "no answer")
 *
 * Requires: node scripts/bridge.mjs  and  the demo at ?live=1.
 */

import { readFileSync } from "node:fs";
import { homedir } from "node:os";
import { isAbsolute, join, relative } from "node:path";

const BRIDGE = process.env.MIRO_BRIDGE ?? "http://127.0.0.1:7717";

/** Tools worth asking about; everything else keeps Claude Code's own flow. */
const INTERCEPT = /^(Bash|Edit|Write|NotebookEdit|MultiEdit|WebFetch|mcp__.*)$/;
const EDIT_TOOLS = /^(Edit|Write|NotebookEdit|MultiEdit)$/;

/** Rough, and deliberately conservative: anything destructive reads as high. */
function riskOf(text) {
  if (/\b(rm|rmdir|del|drop|truncate|push --force|reset --hard|format)\b/.test(text)) {
    return { risk: "high", riskLabel: "Deletes data" };
  }
  return { risk: "mid", riskLabel: "Runs code" };
}

/** Turn the tool payload into the perm request the card renders. */
function describe(tool, input) {
  if (tool === "Bash") {
    const command = input.command ?? "(command)";
    return {
      prefix: "$",
      command,
      ask: `Can I run ${command}?`,
      ...riskOf(command),
      alwaysLabel: "Always allow this command in this project",
    };
  }

  if (tool === "WebFetch") {
    const url = input.url ?? "(url)";
    return {
      prefix: "open",
      command: url,
      ask: `Can I fetch ${url}?`,
      risk: "mid",
      riskLabel: "Fetches a URL",
      alwaysLabel: "Always allow WebFetch in this project",
    };
  }

  if (tool.startsWith("mcp__")) {
    return {
      prefix: "$",
      command: tool,
      ask: `Can I run ${tool}?`,
      risk: "mid",
      riskLabel: "MCP tool call",
      alwaysLabel: `Always allow ${tool} in this project`,
    };
  }

  const target = input.file_path ?? input.path ?? input.notebook_path ?? "";
  const label = target ? `${tool} ${target}` : tool;
  return {
    prefix: "$",
    command: label,
    ask: `Can I ${label}?`,
    risk: "mid",
    riskLabel: EDIT_TOOLS.test(tool) ? "Writes files" : "Edits files",
    alwaysLabel: `Always allow ${tool} in this project`,
  };
}

/** Project settings first (they win), then the user's — missing files are fine. */
function readSettings(dir) {
  const files = [
    join(dir, ".claude", "settings.json"),
    join(dir, ".claude", "settings.local.json"),
    join(homedir(), ".claude", "settings.json"),
  ];
  const allow = [];
  const deny = [];
  let defaultMode;
  for (const file of files) {
    try {
      const parsed = JSON.parse(readFileSync(file, "utf8"));
      const permissions = parsed?.permissions ?? {};
      if (Array.isArray(permissions.allow)) allow.push(...permissions.allow);
      if (Array.isArray(permissions.deny)) deny.push(...permissions.deny);
      defaultMode ??= permissions.defaultMode ?? parsed?.defaultMode;
    } catch {
      // Unreadable or absent file contributes no rules.
    }
  }
  return { allow, deny, defaultMode };
}

/** Would Claude Code decide this call without prompting? Then stay out of it. */
function nativeWouldDecide(mode, tool) {
  if (mode === undefined || mode === "default") return false;
  if (mode === "bypassPermissions" || mode === "plan" || mode === "auto") return true;
  if (mode === "acceptEdits") return EDIT_TOOLS.test(tool);
  return true; // Unknown mode → doubt → skip.
}

function globToRegExp(glob) {
  let out = "";
  for (let i = 0; i < glob.length; i += 1) {
    const ch = glob[i];
    if (ch === "*") {
      if (glob[i + 1] === "*") {
        out += ".*";
        i += 1;
      } else {
        out += "[^/]*";
      }
    } else if (ch === "?") {
      out += "[^/]";
    } else if (/[.+^${}()|[\]\\]/.test(ch)) {
      out += `\\${ch}`;
    } else {
      out += ch;
    }
  }
  return new RegExp(`^${out}$`);
}

/** Approximate Claude Code's rule grammar: Tool or Tool(specifier). */
function ruleMatches(rule, tool, input, cwd) {
  const match = /^\s*([A-Za-z0-9_]+)(?:\((.*)\))?\s*$/.exec(String(rule));
  if (!match || match[1] !== tool) return false;
  const spec = match[2];
  if (spec === undefined) return true; // Bare "Bash" covers every Bash call.

  if (tool === "Bash") {
    const command = String(input.command ?? "");
    if (spec.endsWith(":*")) {
      const prefix = spec.slice(0, -2);
      return command === prefix || command.startsWith(prefix);
    }
    return command === spec || command.startsWith(`${spec} `);
  }

  if (tool === "WebFetch" && spec.startsWith("domain:")) {
    try {
      const host = new URL(String(input.url ?? "")).hostname;
      const domain = spec.slice("domain:".length);
      return host === domain || host.endsWith(`.${domain}`);
    } catch {
      return false;
    }
  }

  const target = String(input.file_path ?? input.path ?? input.notebook_path ?? input.url ?? "");
  if (!target) return false;
  const candidates = [target];
  if (isAbsolute(target)) candidates.push(relative(cwd, target).split("\\").join("/"));
  try {
    const pattern = globToRegExp(spec);
    return candidates.some((candidate) => pattern.test(candidate));
  } catch {
    return false;
  }
}

async function main() {
  let raw = "";
  for await (const chunk of process.stdin) raw += chunk;

  let event;
  try {
    event = JSON.parse(raw || "{}");
  } catch {
    return; // unreadable payload → Claude Code prompts itself
  }
  if (event.hook_event_name !== "PreToolUse") return;

  const tool = String(event.tool_name ?? "");
  const input = event.tool_input ?? {};
  if (!INTERCEPT.test(tool)) return;

  const cwd = typeof event.cwd === "string" && event.cwd ? event.cwd : process.cwd();
  const settings = readSettings(cwd);
  const mode = event.permission_mode ?? settings.defaultMode;
  if (nativeWouldDecide(mode, tool)) return;
  if (settings.deny.some((rule) => ruleMatches(rule, tool, input, cwd))) return;
  if (settings.allow.some((rule) => ruleMatches(rule, tool, input, cwd))) return;

  let decision;
  try {
    const response = await fetch(`${BRIDGE}/requests`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        kind: "perm",
        agent: "Claude Code",
        initials: "CC",
        project: cwd,
        ...describe(tool, input),
        where: cwd,
      }),
    });
    decision = await response.json();
  } catch {
    return; // bridge unreachable → fall through, as if this hook weren't here
  }

  if (decision.action === "allow") {
    process.stdout.write(
      JSON.stringify({
        hookSpecificOutput: {
          hookEventName: "PreToolUse",
          permissionDecision: "allow",
          permissionDecisionReason: "Approved in Miro",
        },
      }),
    );
  } else if (decision.action === "deny") {
    process.stdout.write(
      JSON.stringify({
        hookSpecificOutput: {
          hookEventName: "PreToolUse",
          permissionDecision: "deny",
          permissionDecisionReason: "Denied in Miro",
        },
      }),
    );
  }
  // "ask" (timeout or Answer later): no output, exit 0 → Claude Code asks itself.
}

main().catch(() => {});
