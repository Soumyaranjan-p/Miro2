#!/usr/bin/env node
/**
 * Devin adapter — routes PermissionRequest hooks to the Miro card.
 *
 * Devin CLI fires a PermissionRequest lifecycle hook whenever it needs a
 * permission decision; the payload arrives as JSON on stdin and the hook's
 * stdout decides the outcome. This adapter turns that ask into a bridge
 * request and holds the hook open until the card answers — the blocking
 * HTTP call is what pauses Devin.
 *
 *   {"decision": "approve"}                 the card allowed
 *   {"decision": "block", "reason": ...}    the card denied
 *   no output, exit 0                       nobody decided → fall through
 *                                           to Devin's own prompt (a timeout
 *                                           or "Answer later" lands here —
 *                                           never auto-decide)
 *
 * Hook wiring lives in .devin/hooks.v1.json at the project root:
 *   node integrations/devin/ask-miro.mjs    (timeout 310s, just above the
 *                                            bridge's 300s "no answer")
 *
 * Requires: node scripts/bridge.mjs  and  the demo at ?live=1.
 */

const BRIDGE = process.env.MIRO_BRIDGE ?? "http://127.0.0.1:7717";

/** Rough, and deliberately conservative: anything destructive reads as high. */
function riskOf(text) {
  if (/\b(rm|rmdir|del|drop|truncate|push --force|reset --hard|format)\b/.test(text)) {
    return { risk: "high", riskLabel: "Deletes data" };
  }
  return { risk: "mid", riskLabel: "Runs code" };
}

/** Turn Devin's tool payload into the perm request the card renders. */
function describe(event) {
  const tool = event.tool_name ?? "unknown tool";
  const input = event.tool_input ?? {};

  if (tool === "exec") {
    const command = input.command ?? "(command)";
    return {
      prefix: "$",
      command,
      ask: `Can I run ${command}?`,
      ...riskOf(command),
      alwaysLabel: "Always allow this command in this project",
    };
  }

  const target = input.file_path ?? input.path ?? input.notebook_path ?? "";
  const label = target ? `${tool} ${target}` : tool;
  const writes = /write|apply_patch|create/.test(tool);
  return {
    prefix: "$",
    command: label,
    ask: `Can I ${label}?`,
    risk: "mid",
    riskLabel: writes ? "Writes files" : "Edits files",
    alwaysLabel: `Always allow ${tool} in this project`,
  };
}

async function main() {
  let raw = "";
  for await (const chunk of process.stdin) raw += chunk;

  let event;
  try {
    event = JSON.parse(raw || "{}");
  } catch {
    return; // unreadable payload → Devin prompts itself
  }

  const where = process.env.DEVIN_PROJECT_DIR ?? process.cwd();

  let decision;
  try {
    const response = await fetch(`${BRIDGE}/requests`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        kind: "perm",
        agent: "Devin",
        project: where,
        ...describe(event),
        where,
      }),
    });
    decision = await response.json();
  } catch {
    return; // bridge unreachable → fall through, as if this hook weren't here
  }

  if (decision.action === "allow") {
    process.stdout.write(JSON.stringify({ decision: "approve" }));
  } else if (decision.action === "deny") {
    process.stdout.write(
      JSON.stringify({ decision: "block", reason: "Denied in Miro" }),
    );
  }
  // "ask" (timeout or Answer later): no output, exit 0 → Devin asks itself.
}

main().catch(() => {});
