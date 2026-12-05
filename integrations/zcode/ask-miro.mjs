#!/usr/bin/env node
/**
 * Zcode adapter — routes PermissionRequest hooks to the Miro card.
 *
 * Zcode fires a PermissionRequest hook whenever a tool needs a permission
 * decision; the payload arrives as JSON on stdin and the hook's stdout decides
 * the outcome. This adapter turns that ask into a bridge request and holds the
 * hook open until the card answers — the blocking HTTP call is what pauses
 * Zcode.
 *
 *   {"hookSpecificOutput":{"hookEventName":"PermissionRequest",
 *     "decision":{"behavior":"allow"}}}              the card allowed
 *   {"hookSpecificOutput":{"hookEventName":"PermissionRequest",
 *     "decision":{"behavior":"deny",
 *                 "message":"Denied in Miro"}}}      the card denied
 *   no output, exit 0                                nobody decided → fall
 *                                                    through to Zcode's own
 *                                                    prompt (a timeout or
 *                                                    "Answer later" lands here
 *                                                    — never auto-decide)
 *
 * The output schema is strict: emit exactly these keys or the run is discarded.
 * Read-only tools and modes that decide on their own (yolo, auto, plan — plus
 * edit-mode writes) never reach the card.
 *
 * Wiring lives in .zcode/config.json at the project root (hooks.enabled must
 * be true for configuration-file hooks):
 *   "C:\Program Files\nodejs\node.exe" ask-miro.mjs  (timeoutMs 310000, just
 *                                                     above the bridge's 300s
 *                                                     "no answer"; onError
 *                                                     "allow" = a broken hook
 *                                                     falls through)
 *
 * Requires: node scripts/bridge.mjs  and  the demo at ?live=1.
 */

const BRIDGE = process.env.MIRO_BRIDGE ?? "http://127.0.0.1:7717";

const EDIT_TOOLS = /^(Edit|Write|ApplyPatch|MultiEdit|NotebookEdit)$/;
const READ_ONLY = /^(Read|Glob|Grep|LS|List|Search|WebSearch|NotebookRead)$/i;
/** Modes that decide without prompting — the card must not interrupt them. */
const SKIP_MODES = /^(yolo|auto|plan)$/i;

/** Rough, and deliberately conservative: anything destructive reads as high. */
function riskOf(text) {
  if (/\b(rm|rmdir|del|drop|truncate|push --force|reset --hard|format)\b/.test(text)) {
    return { risk: "high", riskLabel: "Deletes data" };
  }
  return { risk: "mid", riskLabel: "Runs code" };
}

/** Turn the tool payload into the perm request the card renders. */
function describe(tool, input) {
  if (/^(Bash|Shell|Exec)$/i.test(tool)) {
    const command = input.command ?? input.cmd ?? "(command)";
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
  return {
    prefix: "$",
    command: label,
    ask: `Can I ${label}?`,
    risk: "mid",
    riskLabel: EDIT_TOOLS.test(tool) ? "Writes files" : "Runs code",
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
    return; // unreadable payload → Zcode prompts itself
  }
  if (event.hook_event_name !== "PermissionRequest") return;

  const tool = String(event.tool_name ?? "");
  const mode = String(event.permission_mode ?? "");
  if (!tool || READ_ONLY.test(tool)) return;
  if (SKIP_MODES.test(mode)) return;
  // "edit" mode writes files on its own; only other tools still ask.
  if (mode === "edit" && EDIT_TOOLS.test(tool)) return;

  const cwd = typeof event.cwd === "string" && event.cwd ? event.cwd : process.cwd();

  let decision;
  try {
    const response = await fetch(`${BRIDGE}/requests`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        kind: "perm",
        agent: "ZCode",
        initials: "ZC",
        project: cwd,
        ...describe(tool, event.tool_input ?? {}),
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
          hookEventName: "PermissionRequest",
          decision: { behavior: "allow" },
        },
      }),
    );
  } else if (decision.action === "deny") {
    process.stdout.write(
      JSON.stringify({
        hookSpecificOutput: {
          hookEventName: "PermissionRequest",
          decision: { behavior: "deny", message: "Denied in Miro" },
        },
      }),
    );
  }
  // "ask" (timeout or Answer later): no output, exit 0 → Zcode asks itself.
}

main().catch(() => {});
