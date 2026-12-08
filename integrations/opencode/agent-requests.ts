/**
 * opencode adapter — routes permission asks to the Miro card.
 *
 * opencode 1.19.6 loads a plugin from the plugins directory as an OBJECT with a
 * `server()` entrypoint, and calls the `permission.ask` hook when it is about
 * to prompt. That is the hook this file registers: the 1.19.6 binary contains
 * `permission.ask` and no `permission.evaluate`, so the earlier version of this
 * file (which only registered an evaluate hook) never fired and opencode kept
 * its own prompt.
 *
 *   "permission.ask"  runs before the ask is published. Set `output.status` to
 *                     "allow" or "deny"; leaving "ask" lets opencode prompt.
 *   event             `permission.asked` / `permission.v2.asked`, kept for
 *                     builds that only emit the event; replies over the
 *                     opencode server. Both paths share one dedupe key, so a
 *                     double delivery cards once.
 *
 * Every path pauses opencode on a blocking bridge call and answers the same way:
 *
 *   allow → opencode runs the call
 *   deny  → opencode rejects it with "Denied in Miro"
 *   ask   → nothing changes and opencode shows its own prompt (a timeout or
 *           "Answer later" lands here — never auto-decide)
 *
 * The bridge is Miro's loopback server on http://127.0.0.1:7717 (the app serves
 * it; `MIRO_BRIDGE` overrides the URL). Miro rewrites this file at startup.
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
 * One ask, at most once. A build that delivers both the hook and the event must
 * not card the same permission twice, so both key on what the permission is
 * about.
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

function keyOf(sessionID: unknown, action: unknown, resources: readonly string[]): string {
  return `${typeof sessionID === "string" ? sessionID : ""}|${String(action ?? "")}|${resources.join(",")}`;
}

function projectOf(ctx: unknown, fallback?: unknown): string {
  const input = ctx as { directory?: unknown; location?: { directory?: unknown } };
  for (const candidate of [fallback, input?.directory, input?.location?.directory]) {
    if (typeof candidate === "string" && candidate) return candidate;
  }
  return process.cwd();
}

/** `pattern` is a string on some asks and an array on others. */
function patternsOf(permission: any): string[] {
  const pattern = permission?.pattern;
  if (typeof pattern === "string" && pattern) return [pattern];
  if (Array.isArray(pattern)) {
    return pattern.filter((entry: unknown): entry is string => typeof entry === "string" && !!entry);
  }
  return [];
}

/** The perm request the card renders, from opencode's permission fields. */
function describe(action: string, resources: string[], title: string, where: string) {
  const command = resources.join(" ") || title || action;
  return {
    kind: "perm",
    agent: "opencode",
    initials: "OC",
    project: where,
    ask: title || `Can I ${action} this?`,
    prefix: "$",
    command,
    where,
    ...riskOf(action, resources.length ? resources : [command]),
    alwaysLabel: `Always allow ${action} in this project`,
  };
}

/**
 * Basic auth for the plugin's own server, if it was given a password. The TUI
 * usually runs it unsecured; a `serve` with OPENCODE_SERVER_PASSWORD needs this
 * or every reply is refused.
 */
function authHeader(): Record<string, string> {
  const password = process.env.OPENCODE_SERVER_PASSWORD;
  if (!password) return {};
  return { authorization: `Basic ${btoa(`opencode:${password}`)}` };
}

/**
 * Answer the permission opencode is holding, for the event path only.
 *
 * `postSessionIdPermissionsPermissionId` posts to `permission.respond` and can
 * answer a NotFoundError object rather than throwing. The route that resolves a
 * V2 permission is `POST /api/session/{sid}/permission/{rid}/reply`, which the
 * SDK does not expose, so it is called over the plugin's server URL first.
 */
async function replyPermission(
  input: unknown,
  client: any,
  request: Asked,
  decision: Decision,
): Promise<boolean> {
  const reply = decision.action === "deny" ? "reject" : decision.always ? "always" : "once";
  // The host hands this over as a URL object, not a string, so stringify it.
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
            decision.action === "deny" ? { reply, message: "Denied in Miro" } : { reply },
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
   * The shape this opencode's loader calls, with the plugin input: client,
   * project, directory, serverUrl. Returns the hooks it registers.
   */
  async server(input: any) {
    const client = input?.client;
    const where = projectOf(input);
    /** Bridge requests still held open, so a native answer can drop the card. */
    const pending = new Map<string, AbortController>();
    /** Request ids already taken to the bridge — both paths share it. */
    const handled = new Set<string>();

    const ask = async (request: Asked) => {
      if (handled.has(request.id)) return;
      handled.add(request.id);

      if (!firstTime(keyOf(request.sessionID, request.permission, request.patterns))) {
        handled.delete(request.id);
        return;
      }

      const controller = new AbortController();
      pending.set(request.id, controller);
      try {
        const decision = await askCard(
          describe(request.permission, request.patterns, "", where),
        );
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
      /**
       * The ask opencode is about to publish. Answering here is the whole
       * result: opencode reads `output.status` and never shows its own prompt
       * when it becomes allow or deny.
       */
      "permission.ask": async (permission: any, output: any) => {
        try {
          if (!output || output.status !== "ask") return;
          const action =
            typeof permission?.type === "string" && permission.type ? permission.type : "unknown";
          const resources = patternsOf(permission);
          const key = keyOf(permission?.sessionID, action, resources);
          if (!firstTime(key)) return;

          const decision = await askCard(
            describe(action, resources, String(permission?.title ?? ""), where),
          );
          if (decision.action === "allow") {
            output.status = "allow";
          } else if (decision.action === "deny") {
            output.status = "deny";
          }
          // "ask": untouched, so opencode asks itself.
        } catch {
          // A hook error must never reach opencode.
        }
      },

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
