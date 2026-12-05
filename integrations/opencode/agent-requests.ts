/**
 * opencode adapter — routes permission asks to the Miro card.
 *
 * opencode 1.x plugin. Every `permission.asked` event that survives the
 * configured rules is a native prompt about to appear; this plugin takes it to
 * the bridge instead and answers with `client.postSessionIdPermissionsPermissionId`
 * once the card decides. The event only fires when opencode itself would ask
 * (rules are evaluated first), so there is nothing to guard here beyond
 * skipping `read`.
 *
 * Two delivery paths feed one handler, deduped by request id:
 *   - the v1 `event` hook (documented plugin API), and
 *   - a direct `client.event.subscribe()` stream, for builds where only the
 *     SDK stream runs.
 * A native answer elsewhere publishes `permission.replied`, which aborts the
 * held bridge request — the card drops (the bridge resolves "ask" on client
 * disconnect, and "ask" never decides anything).
 *
 * Install:
 *   node scripts/bridge.mjs &                                  # the bridge
 *   cp integrations/opencode/agent-requests.ts ~/.config/opencode/plugins/
 *   # opencode.jsonc: "permission": { "edit": "ask", "bash": "ask" }
 *
 * The bridge protocol (POST /requests held open, 300s → "ask") is the contract;
 * if this hook signature moves, the bridge and the card still stand.
 */

import type { Plugin } from "@opencode-ai/plugin";

const BRIDGE = process.env.MIRO_BRIDGE ?? "http://127.0.0.1:7717";

type Asked = {
  id: string;
  sessionID: string;
  permission: string;
  patterns: string[];
  always: string[];
};

/** `permission.asked` (v1) and `permission.v2.asked` both land here. */
function normalizeAsked(event: any): Asked | null {
  if (!event || typeof event.type !== "string") return null;
  if (event.type === "permission.v2.asked") {
    const data = event.data ?? event.properties ?? {};
    if (!data.id) return null;
    return {
      id: data.id,
      sessionID: data.sessionID ?? "",
      permission: data.action ?? "",
      patterns: data.resources ?? [],
      always: data.save ?? [],
    };
  }
  if (event.type !== "permission.asked") return null;
  const properties = event.properties ?? {};
  if (!properties.id) return null;
  return {
    id: properties.id,
    sessionID: properties.sessionID ?? "",
    permission: properties.permission ?? "",
    patterns: properties.patterns ?? [],
    always: properties.always ?? [],
  };
}

function repliedId(event: any): string | null {
  if (!event || event.type !== "permission.replied") return null;
  const properties = event.properties ?? {};
  return properties.requestID ?? properties.permissionID ?? null;
}

/** SSE stream items have appeared as `{payload}`, `{data}` and bare events. */
function coerce(item: any): any | null {
  if (!item) return null;
  let event = item.payload ?? item.data ?? item;
  if (typeof event === "string") {
    try {
      event = JSON.parse(event);
    } catch {
      return null;
    }
  }
  if (!event || typeof event.type !== "string") return null;
  return event;
}

/** Rough, and deliberately conservative: anything destructive reads as high. */
function riskOf(permission: string, patterns: readonly string[]) {
  const all = `${permission} ${patterns.join(" ")}`;
  if (/\b(rm|rmdir|del|drop|truncate|push --force|reset --hard)\b/.test(all)) {
    return { risk: "high" as const, riskLabel: "Deletes data" };
  }
  if (permission === "bash" || permission === "shell") {
    return { risk: "mid" as const, riskLabel: "Runs code" };
  }
  if (permission === "edit" || permission === "write") {
    return { risk: "mid" as const, riskLabel: "Writes files" };
  }
  return { risk: "low" as const, riskLabel: "Reads files" };
}

const plugin: Plugin = async (ctx) => {
  /** Bridge requests still held open, so a native answer can drop the card. */
  const pending = new Map<string, AbortController>();
  /** Request ids already taken to the bridge — both delivery paths share it. */
  const handled = new Set<string>();

  const ask = async (request: Asked) => {
    if (handled.has(request.id)) return;
    if (request.permission === "read") return; // opencode handles these itself
    handled.add(request.id);

    const where = ctx.directory ?? process.cwd();
    const command = [request.permission, ...request.patterns].filter(Boolean).join(" ");

    const controller = new AbortController();
    pending.set(request.id, controller);
    try {
      const response = await fetch(`${BRIDGE}/requests`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        signal: controller.signal,
        body: JSON.stringify({
          kind: "perm",
          agent: "opencode",
          initials: "OC",
          project: where,
          ask: `Can I ${command}?`,
          prefix: "$",
          command,
          where,
          ...riskOf(request.permission, request.patterns),
          alwaysLabel: `Always allow ${request.permission} in this project`,
        }),
      });
      const decision = (await response.json()) as { action: string; always?: boolean };

      if (decision.action === "allow" || decision.action === "deny") {
        const reply =
          decision.action === "deny" ? "reject" : decision.always ? "always" : "once";
        await (ctx.client as any).postSessionIdPermissionsPermissionId({
          path: { id: request.sessionID, permissionID: request.id },
          body: { response: reply },
        });
      }
      // "ask" (timeout or Answer later): no reply → opencode prompts itself.
    } catch {
      // Bridge unreachable, aborted by a native answer, or the reply failed:
      // opencode prompts itself — never auto-decide.
    } finally {
      pending.delete(request.id);
    }
  };

  const drop = (id: string | null) => {
    if (!id) return;
    const controller = pending.get(id);
    if (!controller) return;
    pending.delete(id);
    controller.abort(); // bridge resolves "ask" → the card drops
  };

  const handle = async (event: any) => {
    try {
      const asked = normalizeAsked(event);
      if (asked) {
        void ask(asked).catch(() => {});
        return;
      }
      drop(repliedId(event));
    } catch {
      // A hook error must never reach opencode.
    }
  };

  const stream = new AbortController();
  void (async () => {
    try {
      const subscription = await (ctx.client as any).event.subscribe({
        signal: stream.signal,
      });
      for await (const item of subscription?.stream ?? []) {
        const event = coerce(item);
        if (event) await handle(event);
      }
    } catch {
      // Stream closed or unsupported — the v1 `event` hook still covers us.
    }
  })();

  return {
    event: async ({ event }: { event: any }) => {
      await handle(event);
    },
    dispose: async () => {
      stream.abort();
    },
  };
};

export default plugin;
export const AgentRequests = plugin;
