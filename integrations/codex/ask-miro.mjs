#!/usr/bin/env node
/**
 * Codex adapter — routes PreToolUse hooks to the Miro card.
 *
 * Codex fires PreToolUse before every tool call; the hook's stdout decides the
 * outcome. This adapter turns the ask into a bridge request and holds the hook
 * open until the card answers — the blocking HTTP call is what pauses Codex.
 *
 *   {"hookSpecificOutput":{"hookEventName":"PreToolUse",
 *     "permissionDecision":"allow","permissionDecisionReason":...}}   allowed
 *   {"hookSpecificOutput":{"hookEventName":"PreToolUse",
 *     "permissionDecision":"deny","permissionDecisionReason":...}}    denied
 *   no output, exit 0                       nobody decided → fall through to
 *                                           Codex's own approval prompt (a
 *                                           timeout or "Answer later" lands
 *                                           here — never auto-decide)
 *
 * Codex parses "ask" but does not support it, so this adapter never asks: it
 * either decides or stays out of the way.
 *
 * Modes that decide without prompting (bypassPermissions, dontAsk, plan, auto
 * — plus acceptEdits for writes) never reach the card.
 *
 * Wiring lives in .codex/hooks.json at the project root (project hooks load
 * only once Codex trusts the .codex/ layer — run /hooks in the CLI to review
 * and trust them):
 *   node .../integrations/codex/ask-miro.mjs    (timeout 310s, just above the
 *                                                bridge's 300s "no answer")
 *
 * Requires: node scripts/bridge.mjs  and  the app running.
 */

const BRIDGE = process.env.MIRO_BRIDGE ?? "http://127.0.0.1:7717";

/** Tools worth asking about; everything else keeps Codex's own flow. */
const INTERCEPT =
  /^(Bash|Shell|Exec|exec|unified_exec|apply_patch|Edit|Write|MultiEdit|WebFetch|mcp__.*)$/;
const EDIT_TOOLS = /^(apply_patch|Edit|Write|MultiEdit)$/;

/** Rough, and deliberately conservative: anything destructive reads as high. */
function riskOf(text) {
  if (
    /\b(rm|rmdir|del|drop|truncate|push --force|reset --hard|format)\b/.test(
      text,
    )
  ) {
    return { risk: "high", riskLabel: "Deletes data" };
  }
  return { risk: "mid", riskLabel: "Runs code" };
}

/** Turn the tool payload into the perm request the card renders. */
function describe(tool, input) {
  if (/^(Bash|Shell|Exec|exec|unified_exec)$/.test(tool)) {
    const command = input.command ?? input.cmd ?? "(command)";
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

  // apply_patch carries the patch itself in tool_input.command.
  const detail = tool === "apply_patch" ? String(input.command ?? "") : "";
  const target = input.file_path ?? input.path ?? "";
  const label = detail
    ? `apply_patch ${detail.split("\n")[0].slice(0, 120)}`
    : target
      ? `${tool} ${target}`
      : tool;
  return {
    prefix: "$",
    command: label,
    ask: `Can I ${label}?`,
    ...(detail ? riskOf(detail) : { risk: "mid", riskLabel: "Writes files" }),
    alwaysLabel: `Always allow ${tool} in this project`,
  };
}

/** Would Codex decide this call without prompting? Then stay out of it. */
function nativeWouldDecide(mode, tool) {
  if (mode === undefined || mode === "" || mode === "default") return false;
  if (
    mode === "bypassPermissions" ||
    mode === "plan" ||
    mode === "auto" ||
    mode === "dontAsk"
  ) {
    return true;
  }
  if (mode === "acceptEdits") return EDIT_TOOLS.test(tool);
  return true; // Unknown mode → doubt → skip.
}

async function main() {
  let raw = "";
  for await (const chunk of process.stdin) raw += chunk;

  let event;
  try {
    event = JSON.parse(raw || "{}");
  } catch {
    return; // unreadable payload → Codex prompts itself
  }
  if (event.hook_event_name !== "PreToolUse") return;

  const tool = String(event.tool_name ?? "");
  const input = event.tool_input ?? {};
  if (!INTERCEPT.test(tool)) return;
  if (nativeWouldDecide(event.permission_mode, tool)) return;

  const cwd = typeof event.cwd === "string" && event.cwd ? event.cwd : process.cwd();

  let decision;
  try {
    const response = await fetch(`${BRIDGE}/requests`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        kind: "perm",
        agent: "Codex",
        initials: "CX",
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
  // "ask" (timeout or Answer later): no output, exit 0 → Codex asks itself.
}

main().catch(() => {});
