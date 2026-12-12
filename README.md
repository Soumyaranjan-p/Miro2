# Miro

A living notch for Windows. Miro is a frameless, always-on-top strip at the top-center of the primary display: a 160 × 4 sliver when idle, a 160 × 38 pill on approach, and a 420 × 190 island when opened. Everything you glance at or act on lives in that one surface — no second window, no account, no tracking.

**Tech:** Tauri v2 · React 19 · TypeScript · Windows 10/11

## What it does

Miro rests as a thin sliver at the top edge. Hovering is staged: a deliberate 120 ms hover raises the sliver to the collapsed pill (battery ring · clock · audio visualizer, plus a focus countdown chip while a session runs), and another 120 ms of hover expands it fully. Leaving walks it back down — 300 ms expanded → collapsed, then an auto-hide grace (800 ms by default) → sliver. A click on the sliver or pill opens it directly, though it does not pin it open: move away and the normal walk-down resumes. Pages are a swipeable strip — drag with momentum, flick the horizontal mouse wheel, or tap the icon tabs — and a fresh opening always lands on the Focus page.

- **Fullscreen aware** — hides while an exclusive-fullscreen app, or a foreground window covering the whole primary monitor, is active (an ordinary maximized window does not count). While a screenshot or recording overlay is up (Snipping Tool, ShareX, OBS, Game Bar and friends), the notch instead freezes in place so it cannot collapse mid-capture.
- **Typing hold** — any notch input keeps the notch expanded and focused so it cannot walk down mid-sentence.
- **Escape hatch** — `Ctrl + Alt + Shift + N` hides or restores the notch.
- **Transient moments** — the charger being plugged in and Bluetooth audio devices connecting/disconnecting play a short self-dismissing card inside the notch (unplugging shows nothing). Cards queue one at a time and never steal focus.
- **Quiet chrome** — no taskbar button, no tray icon, no autostart; it sits on the primary monitor only and runs until you end the process.

## Pages

| Page | What it shows |
|---|---|
| **Now Playing** | The system media session (SMTC): artwork, title/artist, transport (previous / play-pause / next), and a scrubber you can drag or drive with ←/→, Home and End. A stream with no duration gets a “Live” pill instead of a scrubber; titles that don't fit scroll one slow pass. The speaker button opens a master-volume slider (drag it, use ←/→, or wheel over the icon in ±5 steps; double-click or right-click mutes). The captions button swaps the body to synced lyrics (previous / current / next line from LRCLIB) while the transport and progress stay put underneath. |
| **Widgets** | A read-only glance page: focus timer state with round dots, today's water against your goal, your next open task, and a month calendar with today filled. |
| **AI Usage** | Local token usage for Claude Code, Codex, Devin, opencode and Zcode as fuel gauges — the emptiest allowance leads, flagged “Running low” under 20% left; hover any gauge for used / limit / reset detail. Windows notifications fire at 80% and 95% of a window, once per reset cycle. |
| **Focus** | A Pomodoro-style timer: 25/50/90-minute presets or any custom length from 1–240 minutes (the picker locks while a session is live). Timestamp-based, so sleep or a throttled PC cannot lose time. On completion it chimes, posts a Windows notification, and auto-starts the break — 5 minutes, or 15 after the fourth of four rounds. The next focus session never auto-starts; you press Start. |
| **Water** | Set a daily goal (0.5–10 L), then tap glasses in the ring to pour up to that glass (tap a full glass to drain back), or use +Glass / Undo. A day strip (08:00–22:00) marks each pour and estimates when the next glass is due — display only, no reminder fires. Resets at local midnight. |
| **Layouts** | Arranges your open windows. Up to four window chips sit on top — click one to focus it, drag to reorder — and eight layouts (2/3/4 columns, two stack-and-large splits, a 2×2 grid, and two 3-top + 1-bottom splits) tile them on the front-most window's monitor with 8 px gaps. Apps too big for their tile stay overlapping and are named in a status warning; **Restore** puts every window back where it was before the first layout of the session. Your last-used layout is remembered. |
| **To-do** | One-line tasks: add on Enter or +, complete/reopen with the check, delete, rename in place by double-clicking the title. Open tasks first, eight visible at a time, with an open/done count in the footer. |
| **Settings** | Hide-in-fullscreen, auto-hide speed (Fast 300 ms · Normal 800 ms · Slow 1500 ms), and which AI-usage providers appear. The provider toggles persist; the two notch prefs are session-only and reset on restart. |

## AI usage, without the cloud

The usage engine reads only what each tool already stores locally and keeps only token totals — no login, no upload, no transcript content. It samples once a minute (immediately at startup, then every 60 s) and publishes `usage:update`; a provider with no local data, or one you switched off, reports empty. For Claude Code, opencode and Zcode the percentage is token usage against a limit inferred from your highest past comparable window (a past day, week, or 5-hour block) — it is your own history, not a vendor quota. Codex and Devin report their own used-percent directly. A per-provider `limitOverride` exists in the persisted usage settings, but there is no Settings UI for it yet.

| Provider | Local source |
|---|---|
| Claude Code | `~/.claude/projects/**/*.jsonl` — assistant messages only, deduped on message/request id, files touched in the last 8 days |
| Codex | `~/.codex/sessions/**/*.jsonl` — `rate_limits` events only (primary/secondary used-percent, no token fallback) |
| Devin | Devin Desktop's local quota snapshot (`%APPDATA%\Devin\User\globalStorage\state.vscdb`; legacy Windsurf path as fallback) |
| opencode | `~/.local/share/opencode/opencode.db` (`session_message` token totals, `session` aggregates as fallback) |
| Zcode | `~/.zcode/cli/db/db.sqlite` (`turn_usage`) |

Lyrics are the one network feature: fetched from [LRCLIB](https://lrclib.net) for the current track, through the system proxy, cached for the run only.

## Local data and privacy

Everything persists on this machine, in Tauri's app-data folder for `com.miro.app`:

- `state.json` — to-do list, water goal and pours, focus minutes and completions today, and dropped files (no page shows them; see Known edges).
- `usage-settings.json` — which AI-usage providers are enabled.

Corollaries worth knowing: there is no cloud sync and no account; the notch preferences (hide-in-fullscreen, auto-hide speed) live only in memory; lyrics and artwork caches last for the one run; and **Restore** only remembers pre-layout window positions until Miro exits.

## Architecture

Rust owns the OS-facing domain and persistence; React renders a typed snapshot and sends commands back. The Rust side runs named threads — notch placement/hover (60 ms tick), media (SMTC, poll rate follows the notch phase), lyrics, master volume, deep-work timer, CPU/RAM/disk stats, power, Bluetooth and usage — while React keeps view state (open phase, local page swipe, transient queue) in context.

```
src/
  App.tsx                 routes the notch vs. the standalone ?view=layout chooser
  app/                    app model: snapshot, commands, clock, formatting, chime
  notch/                  Island shell (collapsed face, header, page strip, media + volume), pages, transients
  layout/                 LayoutChooser and the eight layout definitions
  ipc/                    typed client, Tauri event subscriptions, mocks
  motion/                 spring presets and drivers
  styles/                 tokens and component CSS
src-tauri/src/
  main.rs  lib.rs         app start, plugins, the Ctrl+Alt+Shift+N hotkey
  app/                    notch placement, hover machine, fullscreen + capture-overlay detection
  media.rs  audio.rs      SMTC playback and Core Audio volume
  lyrics.rs               LRCLIB fetch and LRC parsing
  focus.rs                timestamp-based timer, auto-breaks, completion notifications
  tiling.rs  windows.rs   window-layout engine (apply/restore) and open-window enumeration
  system.rs power.rs      machine stats, charger and battery
  bluetooth.rs            connected Bluetooth audio endpoints
  usage/                  local usage adapters and 80/95% notifications
  state/                  persisted JSON (state.json; usage settings live beside it)
```

The webview also runs in a plain browser with mocks (`src/ipc/mock.ts`), which is how the UI can be developed without the native shell. Direct preview links (`?phase=expanded&page=widgets`, `?transient=charging`) work in dev builds only; `?view=layout` opens the standalone layout chooser.

### Known edges

- The shelf page no longer exists: the tab now opens Layouts. A file dropped on the notch is still saved to `state.json`, but nothing on screen lists or opens it, and its old CSS and page component are unused.
- A System page (CPU / RAM / disk meters) exists and the stats thread feeds it, but `system` is not in the default page order, so it is unreachable in normal use.
- The native window can grow taller than 190 px for card-style surfaces (up to 640 px via `notch_card_height`); no shipped page uses that yet.

## Development

**Requirements:** Windows 10/11 with WebView2, Node 20.19+ (or 22.12+), the Rust toolchain with the MSVC target, and the usual [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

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
npm run test:layouts       # the eight layout definitions: bounds + no overlaps
cargo test --manifest-path src-tauri/Cargo.toml
```

`npm run dev` alone serves the browser build at `http://localhost:1420`.

## Docs

- `PRODUCT.md` — product intent, users and operating context
- `DESIGN.md` — visual authority: tokens, type, spacing, motion
- `../SPEC.md` — feature spec
- `../ARCHITECTURE.md` — systems, IPC contract and decisions
- `docs/` — design trace and reference screenshots
