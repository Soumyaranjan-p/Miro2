/**
 * opencode adapter — routes permission checks to the Miro card.
 *
 * opencode v2 only. The `permission.evaluate` hook runs after configured rules
 * are evaluated and before the native prompt is published, and it is awaited,
 * so holding it open is what blocks the agent. (The 1.x `permission.ask` hook
 * exists in the plugin types but never fires.)
 *
 * Install:
 *   node scripts/bridge.mjs &                      # the bridge, from the repo
 *   cp integrations/opencode/agent-requests.ts ~/.config/opencode/plugin/
 *   # make opencode ask instead of auto-allowing:
 *   #   "permission": { "edit": "ask", "bash": "ask" }
 *
 * Not verified against a real opencode build here — if the hook signature has
 * moved, the bridge protocol (POST /requests) still stands.
 */

const BRIDGE = process.env.MIRO_BRIDGE ?? "http://127.0.0.1:7717";

type PermissionEvaluation = {
  sessionID: string;
  agent?: string;
  action: string;
  resources: readonly string[];
  effect: "allow" | "ask" | "deny";
  message?: string;
};

/** Rough, and deliberately conservative: anything destructive reads as high. */
function riskOf(action: string, resources: readonly string[]) {
  const all = `${action} ${resources.join(" ")}`;
  if (/\b(rm|rmdir|del|drop|truncate|push --force|reset --hard)\b/.test(all)) {
    return { risk: "high" as const, riskLabel: "Deletes data" };
  }
  if (action === "bash" || action === "shell" || action === "edit" || action === "write") {
    return { risk: "mid" as const, riskLabel: action === "bash" || action === "shell" ? "Runs code" : "Writes files" };
  }
  return { risk: "low" as const, riskLabel: "Reads files" };
}

export default async function agentRequests(ctx: any) {
  await ctx.permission.hook("evaluate", async (event: PermissionEvaluation) => {
    // Only intercept things opencode was going to ask about anyway.
    if (event.effect !== "ask" || event.action === "read") return;

    const where = process.cwd();
    const command = [event.action, ...event.resources].join(" ");

    try {
      const response = await fetch(`${BRIDGE}/requests`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          kind: "perm",
          agent: "opencode",
          initials: "OC",
          project: where,
          ask: `Can I ${command}?`,
          prefix: "$",
          command,
          where,
          ...riskOf(event.action, event.resources),
          alwaysLabel: `Always allow ${event.action} in this project`,
        }),
      });
      const decision = (await response.json()) as { action: string };

      if (decision.action === "allow") event.effect = "allow";
      else if (decision.action === "deny") {
        event.effect = "deny";
        event.message = "Denied in Miro";
      }
      // "ask" (a timeout, or "answer later") leaves the decision untouched.
    } catch {
      // Bridge unreachable: opencode prompts itself, as if this plugin weren't here.
    }
  });
}
