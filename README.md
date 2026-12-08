# Miro

A living notch for Windows. Miro is a frameless, always-on-top strip at the
top-center of the primary display: a thin sliver when idle, a small pill on
approach, and a 420 × 190 island when opened. Everything you glance at or act
on lives in that one surface — no second window, no account, no tracking.

Tauri v2 · React 19 · TypeScript · Windows 10/11

## What it does

Miro rests as a 4 px sliver. A deliberate hover (120 ms) raises it; leaning
away collapses it after a short grace and returns it to the sliver. A click
opens it directly. While the notch is open it is the whole UI: a header with
the clock, battery ring and audio visualizer, a swipeable page strip, and an
icon tab row.

- **Fullscreen aware** — hides while a full-screen app is foreground, and
  steps out of the way of screenshot overlays.
- **Typing hold** — any notch input keeps the notch expanded and focused so it
  cannot walk down mid-sentence.
- **Escape hatch** — `Ctrl + Alt + N` hides or restores the notch.
- **Transient moments** — charger plugged in and Bluetooth audio devices
  connecting/disconnecting play a short self-dismissing animation instead of
  opening a page.
- **Agent requests override everything** — a coding agent waiting for
  permission brings the notch up over fullscreen apps and the off-switch, and
  hands the previous state back when the card closes.

### Pages

| Page | What it shows |
|---|---|
| **Now Playing** | The system media session through SMTC: artwork, title/artist, scrubber, previous/play-pause/next, master volume. A captions button swaps the artwork row for synced lyrics from [LRCLIB](https://lrclib.net) — previous / current / next — while the transport and scrubber stay put. |
| **Widgets** | A glance at your day: focus timer state and round dots, water intake, the next open task, and a stable six-row month calendar with today filled. |
| **AI Usage** | Local token usage for Claude Code, Codex, Devin, opencode and Zcode. Each provider contributes only its most constrained window; notifications fire at 80% and 95% of a window, once per reset cycle. |
| **Focus** | A Pomodoro-style timer with 25/50/90-minute presets and a custom length, multi-round sessions, pause/resume/stop, a completion chime, and today’s completed count. Time is derived from timestamps, so sleep or throttling never makes it drift. |
| **Water** | A user-set daily goal, one-tap glasses, a day strip of when each pour landed, and undo. Intake resets at local midnight; the goal persists. No goal is assumed until you set one. |
| **Shelf** | A temporary holding area for dropped files, folders, links and text. Click to open, right-click to reveal in Explorer, remove one or clear all. A file that moved away stays as “Missing” rather than disappearing silently. |
| **To-do** | One-line tasks: add on Enter or +, complete with the round check, delete, and rename in place on double-click. |
| **Settings** | Hide-in-fullscreen, auto-hide speed, agent-request wiring (with per-agent status), and which AI-usage providers appear. |

The codebase also contains a **System** page with CPU, RAM and disk meters.
It is implemented but not part of the default eight-tab order.

## Agent permission requests

The card is the point of Miro: when a coding agent would stop and ask “may I
run this?”, the ask appears in the notch instead of a terminal prompt. The
agent stays blocked on its own hook until you decide.

**Miro wires itself in.** On first launch it finds installed agents and writes
its own hook into each one’s user-level config. The hook command is the Miro
executable with `--hook <agent>`, so nothing depends on Node, npm or this
repository being present. Settings can turn the whole thing off and back on;
turning it off removes only Miro’s entries and leaves the agent’s config
otherwise untouched (a `.json.miro-backup` is kept on first edit).

| Agent | State | How it connects |
|---|---|---|
| Claude Code | Connected | `PermissionRequest` hook in `~/.claude/settings.json` |
| Codex | Connected | `PermissionRequest` hook in `~/.codex/hooks.json` |
| ZCode | Connected | `PermissionRequest` hook in `~/.zcode/cli/config.json` (enables `hooks.enabled`) |
| opencode | Connected | Plugin at `~/.config/opencode/plugins/miro-agent-requests.ts`; the `permission.ask` hook, with `permission.asked` as a fallback. Miro answers it over its loopback bridge and rewrites the plugin on every launch. If the user has no `permission` block, `bash` and `edit` are set to `ask`. |
| Devin | Limited | Project-level integration only (`integrations/devin`); not auto-wired |
| Kimi Code | Unsupported | Its permission event is observation-only, so Miro does not fake a decision |

### The card

One request at a time, FIFO. The card shows the agent exactly as it names
itself, the project, what it wants to do, where, and a plain-language risk
(“Runs code”, “Writes files”, “Deletes data”). Choose **Allow**, **Always
allow** (only when the agent offers a scope), **Deny**, or **Answer later**.

- The notch raises itself and focuses for the card, with a 600 ms guard so a
  reflex keypress cannot answer it by accident.
- **Answer later** closes the card but leaves the request waiting; the agent
  pill takes the clock’s slot until you come back.
- A decision is confirmed with a toast. “Later” never gets one.
- Miro **never auto-approves, auto-denies or auto-times-out a request**. If
  the card is never answered, the transport eventually returns “ask” and the
  agent shows its own native prompt.

### Transport

In the app, `--hook` agents travel over a per-user **named pipe**. The pipe
name is derived from the current user’s SID, its DACL grants that SID only, and
remote clients are rejected. A hook verifies that the process serving the pipe
is the Miro executable before writing anything; a named mutex keeps a second
Miro from starting. Hook output is always the agent’s own schema, and the hook
always exits 0 — a hook must never be the thing that fails a run.

opencode’s plugin runs inside opencode’s own process and cannot open a Windows
named pipe, so Miro also serves the HTTP contract on `127.0.0.1:7717`. The
listener is loopback only, and any request that carries an `Origin` header is
refused, so a web page cannot raise cards. Both transports feed the same
pending map and the same card.

The pieces live in `src-tauri/src/agents`:

- `pipe.rs` — Tauri-free pipe server/client, pending map, framing, timeout and
  decision rendering (unit-testable without a webview).
- `http.rs` — the loopback bridge opencode posts to, sharing the same pending
  map and card flow.
- `adapters/` — one module per agent: parse its event into a generic request,
  render a generic decision back into its schema.
- `install.rs` — discovery, wiring, backups and the Settings on/off switch.
- `hook.rs` — the `miro --hook <agent>` process that reads stdin and prints
  the decision.

### HTTP bridge

Miro serves `POST /requests` and `GET /health` itself. `scripts/bridge.mjs` is
the same contract outside the app, with the rest of the surface (`/events`,
`/reply`), used by `integrations/*` and the demo page:

```text
POST /requests   hold an agent until the card answers  → decision JSON
GET  /events     SSE feed: snapshot, request, resolved
POST /reply      the card's answer
GET  /health     { ok, waiting: [ids] }
```

A request body is `{ kind, agent, initials, project, ask, ... }` where `kind`
is `perm`, `choice` or `text`. Permission asks add `command`, `prefix`
(`$`/`open`), `where`, `risk`, `riskLabel` and an optional `alwaysLabel`. The
held response is `{ action: "allow" | "deny" | "choice" | "text" | "ask" }`,
with `always`, `index`, `value` or `reason` as applicable. `BRIDGE_PORT`
(default `7717`) and `BRIDGE_TIMEOUT_MS` (default `300000`) are configurable.
Aborting the held request is the agent’s clean cancel path; the bridge then
resolves it as `ask`.

```powershell
node scripts/bridge.mjs
# then open http://localhost:1420/demo.html in `npm run dev`
```

## AI usage, without the cloud

The usage engine reads only what each tool already stores locally and keeps
only token totals — no login, no upload, no transcript content. It samples
once a minute and publishes `usage:update`.

| Provider | Local source |
|---|---|
| Claude Code | `~/.claude/projects/**/*.jsonl` (deduped on message/request id) |
| Codex | `~/.codex/sessions/**/*.jsonl` (rate-limit events when present) |
| Devin | Devin Desktop’s local quota snapshot (`state.vscdb`) |
| opencode | `~/.local/share/opencode/opencode.db` |
| Zcode | `~/.zcode/cli/db/db.sqlite` (`turn_usage`) |

Limits can be overridden per provider in Settings. Lyrics are the one network
feature: they are fetched from LRCLIB for the current track.

## Architecture

Rust owns the OS-facing domain and persistence; React renders a typed snapshot
and sends commands back. The Rust side runs named threads that emit events —
notch placement, media (SMTC), lyrics, master volume (Core Audio), deep-work
timer, CPU/RAM/disk, power, Bluetooth and usage — while React keeps view state
(open phase, local page swipe, card queue) in context.

```text
src/
  App.tsx                 routes the notch vs. preview shell
  app/                    app model: snapshot, commands, clock, formatting
  notch/                  Island shell, hover/spring morph, pages, transients
  agent-requests/         request card, queue, pill, toast, demo fixtures
  ipc/                    typed client, Tauri event subscriptions, mocks
  motion/                 spring presets and drivers
  styles/                 tokens and component CSS
src-tauri/src/
  main.rs                 `--hook` entry, single-instance guard, app start
  agents/                 named-pipe bridge, adapters, hook runner, installer
  app/                    notch placement, hover machine, fullscreen detection
  media.rs  audio.rs      SMTC playback and Core Audio volume
  lyrics.rs               LRCLIB fetch and LRC parsing
  focus.rs                timestamp-based timer and round hand-over
  system.rs power.rs      machine stats, charger and battery
  bluetooth.rs            connected audio endpoints
  usage/                  local usage adapters and 80/95% notifications
  state/                  one persisted JSON state (to-do, water, shelf, focus)
```

The webview also runs in a plain browser with mocks (`src/ipc/mock.ts`), which
is how the UI can be developed without the native shell. Direct preview links
(`?phase=expanded&page=widgets`) work in dev builds only.

## Development

Requirements: Windows 10/11 with WebView2, Node 20.19+ (or 22.12+), the Rust
toolchain with the MSVC target, and the usual
[Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

```powershell
npm install
npm run tauri dev          # native app with hot reload
```

```powershell
npm run build              # type-check + web build
npm run tauri build        # installer / bundle
```

Useful checks:

```powershell
npx tsc --noEmit
cargo test --manifest-path src-tauri/Cargo.toml
```

`npm run dev` alone serves the browser build at
`http://localhost:1420`; `demo.html` shows the agent-request surfaces with
fixtures or live bridge requests.

## Docs

- `PRODUCT.md` — product intent, users and operating context
- `DESIGN.md` — visual authority: tokens, type, spacing, motion
- `../SPEC.md` — feature spec
- `../ARCHITECTURE.md` — systems, IPC contract and decisions
- `docs/` — design trace and reference screenshots
