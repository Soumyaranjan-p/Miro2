/**
 * opencode adapter — routes permission asks to the Miro card.
 *
 * opencode 1.19 loads a plugin from the plugins directory as an OBJECT with a
 * `server()` entrypoint (the V1 object form); a bare function export is
 * rejected outright — "Plugin ... must default export an object with server()"
 * — which is why the first version of this file never fired. Newer V2 builds
 * call `setup()` instead and ignore `server()`. Both entrypoints are exported
 * here and share one ask path, the shape opencode documents for supporting V1
 * and V2 from a single file.
 *
 *   setup()   V2: the `permission.evaluate` hook — set the event's effect.
 *   server()  V1: `permission.asked` / `permission.v2.asked` — reply with
 *             `client.postSessionIdPermissionsPermissionId`.
 *
 * Both pause opencode on the blocking bridge call and answer the same way:
 *
 *   allow → opencode runs the call ("always" is passed through on V1, where a
 *           scope exists to save it)
 *   deny  → opencode rejects it with "Denied in Miro"
 *   ask   → nothing changes and opencode shows its own prompt (a timeout or
 *           "Answer later" lands here — never auto-decide)
 *
 * Install (already done in this repo):
 *   node scripts/bridge.mjs                     # the bridge — nothing starts it
 *   .opencode/plugins/miro-agent-requests.ts    # loaded automatically here
 *   opencode.json: "permission": { "bash": "ask", "edit": "ask" }
 * The canonical source is integrations/opencode/agent-requests.ts — edit that
 * and copy it here, or drop this copy and point at the source instead.
 *
 * The bridge protocol (POST /requests held open, 300s → "ask") is the contract;
 * if opencode renames these hooks, the bridge and the card still stand.
 */

const BRIDGE = process.env.MIRO_BRIDGE ?? "http://127.0.0.1:7717";

type Decision = { action: "allow" | "deny" | "ask"; always: boolean };

/** Rough, and deliberately conservative: anything destructive reads as high. */
function riskOf(action: string, resources: readonly string[]) {
  const all = `${action} ${resources.join(" ")}`;
  if (/\b(rm|rmdir|del|drop|truncate|push --force|reset --hard)\b/.test(all)) {
    return { risk: "high", riskLabel: "Deletes data" };
  }
  if (action === "bash" || action === "shell" || action === "exec") {
    return { risk: "mid", riskLabel: "Runs code" };
  }
  if (action === "edit" || action === "write") {
    return { risk: "mid", riskLabel: "Writes files" };
  }
  return { risk: "low", riskLabel: "Reads files" };
}

/**
 * Hand the ask to the card and wait for it. Every failure — bridge down, the
 * agent gone, a malformed answer — resolves to "ask", which decides nothing.
 */
async function askCard(body: Record<string, unknown>): Promise<Decision> {
  try {
    const response = await fetch(`${BRIDGE}/requests`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
    });
    if (!response.ok) return { action: "ask", always: false };
    const decision = (await response.json()) as { action?: string; always?: boolean };
    if (decision.action !== "allow" && decision.action !== "deny") {
      return { action: "ask", always: false };
    }
    return { action: decision.action, always: Boolean(decision.always) };
  } catch {
    return { action: "ask", always: false };
  }
}

/**
 * One ask, at most once. A build that runs both entrypoints must not card the
 * same permission twice, and the evaluate hook has no request id of its own, so
 * both paths key on what the permission is about.
 */
const carded = new Map<string, number>();
const CARD_TTL_MS = 15_000;

function firstTime(key: string): boolean {
  const now = Date.now();
  for (const [entry, at] of carded) {
    if (now - at > CARD_TTL_MS) carded.delete(entry);
  }
  if (carded.has(key)) return false;
  carded.set(key, now);
  return true;
}

function projectOf(ctx: unknown, fallback?: unknown): string {
  const input = ctx as { directory?: unknown; location?: { directory?: unknown } };
  for (const candidate of [fallback, input?.directory, input?.location?.directory]) {
    if (typeof candidate === "string" && candidate) return candidate;
  }
  return process.cwd();
}

/** The perm request the card renders, from opencode's permission tuple. */
function describe(action: string, resources: string[], where: string) {
  const command = [action, ...resources].filter(Boolean).join(" ");
  return {
    kind: "perm",
    agent: "opencode",
    initials: "OC",
    project: where,
    ask: `Can I ${command}?`,
    prefix: "$",
    command,
    where,
    ...riskOf(action, resources),
    alwaysLabel: `Always allow ${action} in this project`,
  };
}

/**
 * Basic auth for the plugin's own loopback server, if it was given a password.
 * The TUI usually runs it unsecured; a `serve` with OPENCODE_SERVER_PASSWORD
 * needs this or every reply is refused.
 */
function authHeader(): Record<string, string> {
  const password = process.env.OPENCODE_SERVER_PASSWORD;
  if (!password) return {};
  return { authorization: `Basic ${btoa(`opencode:${password}`)}` };
}

/**
 * Answer the permission opencode is holding.
 *
 * The SDK helper `postSessionIdPermissionsPermissionId` posts to
 * `permission.respond` (`/session/{id}/permissions/{pid}`), which does not
 * resolve a V2 permission — it answers with a NotFoundError object rather than
 * throwing, so a caller that ignores the result believes it worked. The route
 * that actually resolves one is `v2.session.permission.reply`
 * (`POST /api/session/{sid}/permission/{rid}/reply`), and this build exposes
 * no SDK method for it, so it is called over the plugin's own server URL.
 * Older builds keep the V1 route as a fallback.
 */
async function replyPermission(
  input: unknown,
  client: any,
  request: Asked,
  decision: Decision,
): Promise<boolean> {
  const reply = decision.action === "deny" ? "reject" : decision.always ? "always" : "once";
  // The host hands this over as a URL object, not a string, so stringify it
  // rather than type-test it — a truthy non-string here used to skip this
  // whole branch and leave every reply to the V1 route that cannot answer a
  // V2 permission.
  const rawServerUrl = (input as { serverUrl?: unknown })?.serverUrl;
  const serverUrl = rawServerUrl ? String(rawServerUrl) : "";

  if (serverUrl) {
    try {
      const response = await fetch(
        `${serverUrl.replace(/\/$/, "")}/api/session/${encodeURIComponent(request.sessionID)}` +
          `/permission/${encodeURIComponent(request.id)}/reply`,
        {
          method: "POST",
          headers: { "content-type": "application/json", ...authHeader() },
          body: JSON.stringify(
            decision.action === "deny"
              ? { reply, message: "Denied in Miro" }
              : { reply },
          ),
        },
      );
      if (response.ok) return true;
    } catch {
      // Fall through to the V1 route.
    }
  }

  try {
    const out = await client.postSessionIdPermissionsPermissionId({
      path: { id: request.sessionID, permissionID: request.id },
      body: { response: reply },
    });
    return !out?.error;
  } catch {
    return false;
  }
}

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
  if (!event || typeof event.type !== "string") return null;
  if (event.type !== "permission.replied" && event.type !== "permission.v2.replied") {
    return null;
  }
  const properties = event.properties ?? event.data ?? {};
  return properties.requestID ?? properties.permissionID ?? properties.id ?? null;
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

const plugin = {
  id: "miro-agent-requests",

  /**
   * V2: the evaluate hook runs after opencode's own rules and before a prompt
   * is published, so an event reaches the card only when opencode was about to
   * ask. The answer becomes the permission's effect.
   */
  async setup(ctx: any) {
    const permission = ctx?.permission;
    if (!permission || typeof permission.hook !== "function") return;

    const registration = await permission.hook("evaluate", async (event: any) => {
      try {
        if (!event || event.effect !== "ask") return;
        const action =
          typeof event.action === "string" && event.action ? event.action : "unknown";
        const resources: string[] = Array.isArray(event.resources)
          ? event.resources.filter((entry: unknown) => typeof entry === "string")
          : [];
        const where = projectOf(ctx);

        const key = `${event.sessionID ?? ""}|${action}|${resources.join(",")}`;
        if (!firstTime(key)) return;
        const decision = await askCard(describe(action, resources, where));

        if (decision.action === "allow") {
          event.effect = "allow";
          return;
        }
        if (decision.action === "deny") {
          event.effect = "deny";
          event.message = "Denied in Miro";
        }
        // "ask": untouched, so opencode asks itself.
      } catch {
        // A hook error must never reach opencode.
      }
    });

    return () => {
      try {
        void registration?.dispose?.();
      } catch {
        // Unloading after the server is gone is fine.
      }
    };
  },

  /**
   * V1: the shape this opencode's plugin loader actually calls, with the
   * plugin input — client, project, directory. Two delivery paths feed one
   * handler, deduped by request id: the `event` hook and the client stream.
   */
  async server(input: any) {
    const client = input?.client;
    /** Bridge requests still held open, so a native answer can drop the card. */
    const pending = new Map<string, AbortController>();
    /** Request ids already taken to the bridge — both paths share it. */
    const handled = new Set<string>();

    const ask = async (request: Asked) => {
      if (handled.has(request.id)) return;
      handled.add(request.id);

      const where = projectOf(input);
      const key = `${request.sessionID}|${request.permission}|${request.patterns.join(",")}`;
      if (!firstTime(key)) {
        handled.delete(request.id);
        return;
      }

      const controller = new AbortController();
      pending.set(request.id, controller);
      try {
        const decision = await askCard(describe(request.permission, request.patterns, where));
        if (decision.action === "ask") return; // opencode prompts itself
        await replyPermission(input, client, request, decision);
      } catch {
        // Bridge unreachable, aborted by a native answer, or the reply failed:
        // opencode prompts itself — never auto-decide.
      } finally {
        pending.delete(request.id);
        handled.delete(request.id);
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

    // The SDK stream covers builds where only it runs; the event hook covers
    // the rest. Both are deduped, so a double delivery cards once.
    const stream = new AbortController();
    void (async () => {
      try {
        const subscription = await client.event.subscribe({ signal: stream.signal });
        for await (const item of subscription?.stream ?? []) {
          const event = coerce(item);
          if (event) await handle(event);
        }
      } catch {
        // Stream closed or unsupported — the `event` hook still covers us.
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
  },
};

export default plugin;
