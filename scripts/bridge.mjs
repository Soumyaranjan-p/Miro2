#!/usr/bin/env node
/**
 * Local bridge between coding agents and the Miro request card.
 *
 * The agent's HTTP call IS the prompt: `POST /requests` is held open until the
 * card answers, and the response body carries the decision. Nothing here has a
 * default answer — a request that is never answered times out to "ask", which
 * means the agent falls back to its own permission prompt. Never auto-approve.
 *
 *   POST /requests   agent asks; blocks until answered        -> { action, ... }
 *   GET  /events     SSE feed the card window subscribes to
 *   POST /reply      the card's answer: { id, type: "allow"|"deny"|"choice"|"text" }
 *   GET  /health     what is still waiting
 *
 *   node scripts/bridge.mjs
 */

import { createServer } from "node:http";

const HOST = "127.0.0.1";
const PORT = Number(process.env.BRIDGE_PORT ?? 7717);
const TIMEOUT_MS = Number(process.env.BRIDGE_TIMEOUT_MS ?? 300_000);

const CORS = {
  "access-control-allow-origin": "*",
  "access-control-allow-headers": "content-type",
  "access-control-allow-methods": "GET,POST,OPTIONS",
};

/** id -> request an agent is still blocked on */
const waiting = new Map();
/** open SSE responses: the card window(s) */
const windows = new Set();
let counter = 0;

const INITIALS = { "claude code": "CC", opencode: "OC", codex: "CX", cursor: "CU", devin: "DV" };

function initialsFor(agent) {
  const known = INITIALS[agent.toLowerCase()];
  if (known) return known;
  const letters = agent
    .split(/\s+/)
    .slice(0, 2)
    .map((word) => word[0] ?? "")
    .join("");
  return letters.toUpperCase().slice(0, 2) || "AG";
}

function readJson(req) {
  return new Promise((resolve, reject) => {
    let raw = "";
    req.on("data", (chunk) => {
      raw += chunk;
    });
    req.on("end", () => {
      try {
        resolve(raw ? JSON.parse(raw) : {});
      } catch (error) {
        reject(error);
      }
    });
    req.on("error", reject);
  });
}

function send(res, status, body) {
  if (res.writableEnded) return;
  res.writeHead(status, { "content-type": "application/json", ...CORS });
  res.end(JSON.stringify(body));
}

/** Push one event to every open card window. */
function emit(event, data) {
  const frame = `event: ${event}\ndata: ${JSON.stringify(data)}\n\n`;
  for (const window of windows) window.write(frame);
}

/** Fill in the fields the card needs but an adapter may not know. */
function normalize(input) {
  const agent = typeof input.agent === "string" && input.agent.trim() ? input.agent.trim() : "opencode";
  const project = typeof input.project === "string" && input.project ? input.project : process.cwd();
  const base = {
    id: typeof input.id === "string" && input.id ? input.id : `req-${Date.now()}-${++counter}`,
    agent,
    initials: typeof input.initials === "string" && input.initials ? input.initials : initialsFor(agent),
    project,
    ask: typeof input.ask === "string" && input.ask ? input.ask : "An agent needs a decision.",
  };

  if (input.kind === "choice") {
    const options = Array.isArray(input.options) ? input.options : [];
    return { ...base, kind: "choice", options: options.slice(0, 9) };
  }
  if (input.kind === "text") {
    return { ...base, kind: "text", placeholder: input.placeholder ?? "" };
  }
  return {
    ...base,
    kind: "perm",
    prefix: input.prefix === "open" ? "open" : "$",
    command: input.command ?? input.ask,
    where: input.where ?? project,
    risk: input.risk === "low" || input.risk === "high" ? input.risk : "mid",
    riskLabel: input.riskLabel ?? "Runs code",
    reason: input.reason,
    alwaysLabel: input.alwaysLabel,
  };
}

const toDecision = (reply) => {
  switch (reply.type) {
    case "allow":
      return { action: "allow", always: Boolean(reply.always) };
    case "deny":
      return { action: "deny" };
    case "choice":
      return { action: "choice", index: reply.index };
    case "text":
      return { action: "text", value: reply.value };
    default:
      return { action: "ask", reason: "unreadable answer" };
  }
};

/** Announce the request, then sit on it until the card answers or we time out. */
function waitFor(request) {
  return new Promise((resolve) => {
    let settled = false;
    const finish = (decision) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      waiting.delete(request.id);
      emit("resolved", { id: request.id, action: decision.action });
      resolve(decision);
    };
    const timer = setTimeout(() => finish({ action: "ask", reason: "no answer in time" }), TIMEOUT_MS);
    waiting.set(request.id, { request, finish });
    emit("request", request);
  });
}

const server = createServer(async (req, res) => {
  const url = new URL(req.url ?? "/", `http://${HOST}:${PORT}`);

  if (req.method === "OPTIONS") {
    res.writeHead(204, CORS);
    return res.end();
  }

  try {
    if (req.method === "GET" && url.pathname === "/health") {
      return send(res, 200, { ok: true, waiting: [...waiting.keys()] });
    }

    if (req.method === "GET" && url.pathname === "/events") {
      res.writeHead(200, {
        "content-type": "text/event-stream",
        "cache-control": "no-cache",
        connection: "keep-alive",
        ...CORS,
      });
      res.write("retry: 2000\n\n");
      windows.add(res);
      // A reloaded window replays whatever is still unanswered.
      const open = [...waiting.values()].map((entry) => entry.request);
      res.write(`event: snapshot\ndata: ${JSON.stringify(open)}\n\n`);
      req.on("close", () => windows.delete(res));
      return;
    }

    if (req.method === "POST" && url.pathname === "/requests") {
      const request = normalize(await readJson(req));
      console.log(`ask   ${request.id}  ${request.agent}  ${request.command ?? request.ask}`);
      // The agent hung up (Ctrl-C, closed session): drop it from the card.
      res.on("close", () => {
        if (!res.writableEnded) waiting.get(request.id)?.finish({ action: "ask", reason: "agent disconnected" });
      });
      const decision = await waitFor(request);
      console.log(`reply ${request.id}  ${decision.action}`);
      return send(res, 200, decision);
    }

    if (req.method === "POST" && url.pathname === "/reply") {
      const reply = await readJson(req);
      const entry = waiting.get(reply.id);
      if (!entry) return send(res, 404, { error: `nothing waiting on ${reply.id}` });
      // "Answer later" is not a decision: the agent keeps waiting.
      if (reply.type === "later") return send(res, 200, { ok: true, waiting: true });
      entry.finish(toDecision(reply));
      return send(res, 200, { ok: true });
    }

    return send(res, 404, { error: "not found" });
  } catch (error) {
    return send(res, 400, { error: String(error) });
  }
});

server.listen(PORT, HOST, () => {
  console.log(`agent-request bridge  http://${HOST}:${PORT}`);
  console.log("  POST /requests  hold an agent until the card answers");
  console.log("  GET  /events    SSE feed for the card window");
  console.log("  POST /reply     send a decision back");
  console.log(`  a request nobody answers times out to "ask" after ${Math.round(TIMEOUT_MS / 1000)}s`);
});
