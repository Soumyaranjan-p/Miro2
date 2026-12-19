// Manual check for the Sorter review window in a real Tauri dev run.
//
// Usage:
//   1. Seed the sample folder in sorter settings (folder = your sample dir).
//   2. Launch with WebView2 remote debugging on a free port:
//        $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9333'
//        npm run tauri dev
//   3. node scripts/sorter-review-cdp.mjs [port]
//
// It invokes sorter_open_review from the notch webview (the same call the
// Review button makes), then reads the review window over CDP and fails
// unless the scanned rows are visible in the DOM. This is the check that
// caught the blank-window bug: the review target used to sit at about:blank
// and the invoke never returned.

const PORT = Number(process.argv[2] ?? 9333);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function targets() {
  const res = await fetch(`http://127.0.0.1:${PORT}/json/list`);
  return res.json();
}

function connect(wsUrl) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(wsUrl);
    const pending = new Map();
    const events = [];
    let id = 0;
    ws.onopen = () =>
      resolve({
        events,
        send(method, params = {}) {
          return new Promise((res, rej) => {
            const mid = ++id;
            pending.set(mid, { res, rej });
            ws.send(JSON.stringify({ id: mid, method, params }));
          });
        },
        close: () => ws.close(),
      });
    ws.onerror = reject;
    ws.onmessage = (ev) => {
      const msg = JSON.parse(ev.data);
      if (msg.id && pending.has(msg.id)) {
        const { res, rej } = pending.get(msg.id);
        pending.delete(msg.id);
        if (msg.error) rej(new Error(JSON.stringify(msg.error)));
        else res(msg.result);
      } else if (msg.method) {
        events.push(msg);
      }
    };
  });
}

async function evaluate(client, expr, timeoutMs = 15_000) {
  const work = client.send("Runtime.evaluate", {
    expression: expr,
    returnByValue: true,
    awaitPromise: true,
  });
  const result = await Promise.race([
    work,
    sleep(timeoutMs).then(() => {
      throw new Error("evaluate timed out");
    }),
  ]);
  if (result.exceptionDetails) {
    throw new Error(result.exceptionDetails.exception?.description ?? "evaluate failed");
  }
  return result.result?.value;
}

function fail(message) {
  console.error(`FAIL: ${message}`);
  process.exit(1);
}

const list = await targets();
// The notch is the target at the site root; the review window carries the
// `?view=sorter-review` route (created hidden at startup from tauri.conf.json).
const notch = list.find((t) => {
  const url = new URL(t.url);
  return url.hostname === "localhost" && url.pathname === "/";
});
if (!notch) {
  fail(
    `no notch target on port ${PORT} (targets: ${list.map((t) => t.url).join(", ")})`,
  );
}

const notchClient = await connect(notch.webSocketDebuggerUrl);
await notchClient.send("Runtime.enable");
const started = Date.now();
const invoked = await evaluate(
  notchClient,
  `(async () => { await window.__TAURI_INTERNALS__.invoke('sorter_open_review', { tab: null }); return 'ok'; })()`,
).catch((e) => fail(`sorter_open_review did not return: ${e.message}`));
console.log(`sorter_open_review -> ${invoked} in ${Date.now() - started}ms`);
notchClient.close();

await sleep(2_000);
const after = await targets();
const review = after.find((t) => t.url.includes("view=sorter-review"));
if (!review) {
  fail(
    `no sorter-review target (targets: ${after.map((t) => t.url).join(", ")})`,
  );
}
if (review.url === "about:blank" || review.url.startsWith("about:")) {
  fail(`review target is blank: ${review.url}`);
}

const client = await connect(review.webSocketDebuggerUrl);
await client.send("Runtime.enable");
await sleep(1_500);
const info = await evaluate(
  client,
  `({
    href: location.href,
    title: document.title,
    rows: document.querySelectorAll('.sr-row').length,
    text: (document.body?.innerText || '').slice(0, 1600),
    bg: getComputedStyle(document.querySelector('.sr-root') || document.body).backgroundColor,
    htmlBg: getComputedStyle(document.documentElement).backgroundColor,
  })`,
);
const exceptions = client.events.filter((e) => e.method === "Runtime.exceptionThrown");
client.close();

console.log("review url:", info.href);
console.log("review rows:", info.rows);
console.log("review background:", info.bg, "/ html:", info.htmlBg);
if (exceptions.length > 0) {
  fail(`page exceptions: ${JSON.stringify(exceptions).slice(0, 800)}`);
}
if (!info.href.includes("view=sorter-review")) {
  fail(`review window loaded the wrong route: ${info.href}`);
}
if (info.rows === 0) {
  fail(`no scanned rows visible. Body text was:\n${info.text}`);
}
if (!info.text.includes("Review the sort")) {
  fail(`review header missing from the window:\n${info.text}`);
}
console.log("PASS: review window loads ?view=sorter-review and shows scanned rows");
console.log(
  info.text
    .split("\n")
    .filter(Boolean)
    .slice(0, 14)
    .join("\n"),
);
