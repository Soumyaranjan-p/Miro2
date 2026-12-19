# Miro

A living notch for Windows. Miro is a frameless, always-on-top strip at the top-center of the primary display: a 160 × 4 sliver when idle, a 160 × 38 pill on approach, and a 420 × 190 island when opened. Everything you glance at or act on lives in that one surface — no second window, no account, no tracking.

**Tech:** Tauri v2 · React 19 · TypeScript · Windows 10/11

## What it does

Miro rests as a thin sliver at the top edge. Hovering is staged: a deliberate 120 ms hover raises the sliver to the collapsed pill (battery ring · clock · audio visualizer, plus a focus countdown chip while a session runs), and another 120 ms of hover expands it fully. Leaving walks it back down — 300 ms expanded → collapsed, then an auto-hide grace (800 ms by default) → sliver. A click on the sliver or pill opens it directly, though it does not pin it open: move away and the normal walk-down resumes. Pages are a swipeable strip — drag with momentum, flick the horizontal mouse wheel, or tap the icon tabs — and a fresh opening always lands on the Focus page.

- **Fullscreen aware** — hides while an exclusive-fullscreen app, or a foreground window covering the whole primary monitor, is active (an ordinary maximized window does not count). While a screenshot or recording overlay is up (Snipping Tool, ShareX, OBS, Game Bar and friends), the notch instead freezes in place so it cannot collapse mid-capture.
- **Typing hold** — any notch input keeps the notch expanded and focused so it cannot walk down mid-sentence.
- **Escape hatch** — `Ctrl + Alt + Shift + N` hides or restores the notch.
- **Transient moments** — the charger being plugged in and Bluetooth audio devices connecting/disconnecting play a short self-dismissing card inside the notch (unplugging shows nothing). Cards queue one at a time and never steal focus.
- **Day Sheet** — once a day the notch raises an end-of-day card summarizing focus time and rounds, water, tasks done/total, AI tokens by agent and model plus the combined daily total, and tracks played, each against its 7-day average where there is enough history. It keeps a local daily log (see below), can be dismissed for the day, and can be turned off in Settings.
- **Quiet chrome** — no taskbar button, no tray icon, no autostart; it sits on the primary monitor only and runs until you end the process.

## Pages

| Page | What it shows |
|---|---|
| **Now Playing** | The system media session (SMTC): artwork, title/artist, transport (previous / play-pause / next), and a scrubber you can drag or drive with ←/→, Home and End. A stream with no duration gets a “Live” pill instead of a scrubber; titles that don't fit scroll one slow pass. The speaker button opens a master-volume slider (drag it, use ←/→, or wheel over the icon in ±5 steps; double-click or right-click mutes). The captions button swaps the body to synced lyrics (previous / current / next line from LRCLIB) while the transport and progress stay put underneath. |
| **Widgets** | A read-only glance page: focus timer state with round dots, today's water against your goal, your next open task, and a month calendar with today filled. |
| **AI Usage** | Local token usage for Claude Code, Codex, Cursor, Devin, Gemini CLI, GitHub Copilot, opencode and Zcode as fuel gauges — the emptiest allowance leads, flagged “Running low” under 20% left; hover any gauge for used / limit / reset detail. Windows notifications fire at 80% and 95% of a window, once per reset cycle. |
| **Focus** | A Pomodoro-style timer: 25/50/90-minute presets or any custom length from 1–240 minutes (the picker locks while a session is live). Timestamp-based, so sleep or a throttled PC cannot lose time. On completion it chimes, posts a Windows notification, and auto-starts the break — 5 minutes, or 15 after the fourth of four rounds. The next focus session never auto-starts; you press Start. |
| **Water** | Set a daily goal (0.5–10 L), then tap glasses in the ring to pour up to that glass (tap a full glass to drain back), or use +Glass / Undo. A day strip (08:00–22:00) marks each pour and estimates when the next glass is due — display only, no reminder fires. Resets at local midnight. |
| **Layouts** | Arranges your open windows. Up to four window chips sit on top — click one to focus it, drag to reorder — and eight layouts (2/3/4 columns, two stack-and-large splits, a 2×2 grid, and two 3-top + 1-bottom splits) tile them on the front-most window's monitor with 8 px gaps. Apps too big for their tile stay overlapping and are named in a status warning; **Restore** puts every window back where it was before the first layout of the session. Your last-used layout is remembered. |
| **To-do** | One-line tasks: add on Enter or +, complete/reopen with the check, delete, rename in place by double-clicking the title. Open tasks first, eight visible at a time, with an open/done count in the footer. |
| **Sorter** | Offline, rule-based file sorting. Choose a folder, **Scan** previews a rename for every file (sender, type, amount and date from the document text; nothing moves), then **Review** opens a window listing old name, new name and destination folder per row. Check the rows you want and press **Sort**: files land in category folders (Invoices, Bank Statements, Receipts, Travel, Resumes, Screenshots, Installers, Other) with clashes renamed `name (2)`, and exact duplicates go to a Duplicates folder. Low-confidence files keep their original name and are marked “Needs review”. **Undo last** (or per batch from history) puts every file back. Nothing is ever deleted, and project folders (`.git`, `package.json`, `Cargo.toml`, `.sln`, `.csproj`), executables and very recent files are skipped. With **Auto-sort** on in Settings and a folder on the watch list, new files that are finished downloading (size stable for 2 seconds, never a `.crdownload`/`.tmp`/`.part`) and classified with high confidence move on their own; a short “Sorted” card with **Undo** appears in the notch, suppressed while it is hidden (for example in fullscreen). Everything the watcher cannot classify confidently waits in the page's **Needs review** list. Images are read with the Windows OCR engine when available, and classified by name alone when it is not. The review window also has **Clean Up** (old installers, screenshots older than 30 days, files untouched for 6 months, and the largest files; checked items move to a “Review for deletion” folder, undoable, never deleted) and **Rules** (your own plain-language rules, checked before the built-in classifier: “files mentioning X go to folder Y, by year/month/sender”, with a live preview of what each rule would catch; invalid rules are rejected with the reason). The review window is created once at startup and reused: closing it hides it, and every **Review** / **Clean up** click rescans the chosen folder from disk. If loading or scanning fails, the window shows the error with a **Reload** button instead of a blank page. |
| **Settings** | Hide-in-fullscreen, auto-hide speed (Fast 300 ms · Normal 800 ms · Slow 1500 ms), which AI-usage providers appear, and the Day Sheet card (on/off, day-end hour, show time). The provider toggles and Day Sheet settings persist; the two notch prefs are session-only and reset on restart. |

## AI usage, without the cloud

The usage engine reads only what each tool already stores locally and keeps only token totals — no login, no upload, no transcript content. It samples once a minute (immediately at startup, then every 60 s) and publishes `usage:update`; a provider with no local data, or one you switched off, reports empty. For Claude Code, opencode and Zcode the percentage is token usage against a limit inferred from your highest past comparable window (a past day, week, or 5-hour block) — it is your own history, not a vendor quota. Codex and Devin report their own used-percent directly. A per-provider `limitOverride` exists in the persisted usage settings, but there is no Settings UI for it yet.

| Provider | Local source |
|---|---|
| Claude Code | `~/.claude/projects/**/*.jsonl` — assistant messages only, deduped on message/request id, files touched in the last 8 days |
| Codex | `~/.codex/sessions/**/*.jsonl` — `rate_limits` events for gauges, `turn_context` model plus token usage events for Day Sheet tokens |
| Cursor | Detected from its app data folder; Cursor keeps no local token counts, so the Day Sheet shows "Not available" |
| Devin | Devin Desktop's local quota snapshot (`%APPDATA%\Devin\User\globalStorage\state.vscdb`; legacy Windsurf path as fallback) |
| Gemini CLI | `~/.gemini/tmp/*/chats/session-*.jsonl` and older `.json` sessions (per-message tokens and model) |
| GitHub Copilot | Detected from its extension folders; Copilot keeps no local token counts, so the Day Sheet shows "Not available" |
| opencode | `~/.local/share/opencode/opencode.db` (`session_message` token totals, `session` aggregates as fallback) |
| Zcode | `~/.zcode/cli/db/db.sqlite` (`turn_usage`) |

Lyrics are the one network feature: fetched from [LRCLIB](https://lrclib.net) for the current track, through the system proxy, cached for the run only.

## Day Sheet

The end-of-day card summarizes a **sheet day**: a day that ends at a configurable local hour (04:00 by default, so an evening that runs past midnight still belongs together). At the configured show time (22:00 by default) the card raises the notch once with that day so far, labelled "so far" because it is compared against full days; if the app was closed at show time, the last completed day's card appears on next launch instead. Dismissing (button or Escape) is recorded, so a day shows at most once; the whole card can be switched off in Settings. Before the show time, an earlier missed card is still due; a completed day with no log record at all shows nothing.

A versioned local log (`day-sheet.json`, see below) records one entry per sheet day, updated as events happen, so a crash or quit mid-day keeps the day. Missing data is stored as unknown (`null`), never as zero: a day the app never ran, or token usage before the first entry that day, reads as no data rather than a fabricated 0.

- **Focus** — completed focus sessions credit their planned minutes and one round to the sheet day they complete in. Pauses do not inflate the minutes, because the session end moves with them.
- **Water** — pours add (and Undo subtracts) from the sheet day of the pour's own timestamp. This is independent of the Water page's own midnight reset.
- **Tasks** — toggling a task done stamps the sheet day it completed on; reopening subtracts from that same day, never below zero. The card's total is the task list size when the card is computed (snapshotted into the record once a completed day's card is built; the current day always reads live).
- **AI tokens** — every usage adapter returns the same record shape: user, agent, model, date, input tokens, output tokens, cached tokens and total. Claude Code, Codex and Gemini CLI read their own local session logs; Cursor and GitHub Copilot expose no local token counts, so the card labels them "Not available" instead of zero. Adding an agent only needs a new adapter file; the Day Sheet itself has no agent-specific code. When several agents run in one day, the card lists each agent and model separately, with the combined daily total in the ledger above. Past days freeze per agent line after first write, and the current day keeps the highest value per counter when a log file vanishes or shrinks.
- **Tracks played** — a play counts only after 30 seconds of actual playback (half the track when it is shorter than 60 seconds), so skips never count. Playback credit is capped by wall time per poll, so seeks and sleep gaps earn nothing. The last track key and its counted flag persist, so restarting mid-song does not recount.

Comparisons are per metric: the average of the previous 7 days **that have that metric**, hidden when fewer than 3 such days exist. Consistency reads as a sentence plus one dot per counted day, active meaning at least one focus round or completed task: "Active 5 of the last 7 days", neutral either way, with no streaks to break. In the first week the denominator counts only days since install ("Active 2 of 3 days").

To preview the card with sample data in a browser, run `npm run dev` and open `http://localhost:1420/?phase=expanded&daysheet=1` (browser mock only; the real app always reads the actual log). In the app itself, set **Shows at** in Settings to the current hour to raise today's card on demand.

## Local data and privacy

Everything persists on this machine, in Tauri's app-data folder for `com.miro.app`:

- `state.json` — to-do list, water goal and pours, focus minutes and completions today, and dropped files (no page shows them; see Known edges).
- `usage-settings.json` — which AI-usage providers are enabled.
- `day-sheet.json` — the versioned Day Sheet log and settings (current format v4): per-sheet-day focus, water, tasks, token lines per agent and model, tracks played, the install date behind first-week consistency, and the last dismissed card day. Records older than 90 days are pruned.
- `sorter-settings.json` — the Sorter's chosen folder, recognised sender/company names, Auto-sort on/off and its watched folders, and your Sorter rules.
- `sorter-history.sqlite3` — the Sorter's move history (batch id, old and new path, timestamp) backing Undo, plus the current “needs review” list.

Format changes migrate existing records and never reset them: the original file is backed up first (`day-sheet.json.v2.bak` beside it for a v2 original), then rewritten at the current version with every record preserved. Unreadable files are backed up as `.corrupt.bak` and left on disk untouched.

Corollaries worth knowing: there is no cloud sync and no account; the notch preferences (hide-in-fullscreen, auto-hide speed) live only in memory, while Day Sheet settings persist; lyrics and artwork caches last for the one run; and **Restore** only remembers pre-layout window positions until Miro exits.

## Architecture

Rust owns the OS-facing domain and persistence; React renders a typed snapshot and sends commands back. The Rust side runs named threads — notch placement/hover (60 ms tick), media (SMTC, poll rate follows the notch phase), lyrics, master volume, deep-work timer, CPU/RAM/disk stats, power, Bluetooth, usage and the Day Sheet due-check (30 s, emits `daysheet:update` on change) — while React keeps view state (open phase, local page swipe, transient queue) in context.

```
src/
  App.tsx                 routes the notch vs. the standalone ?view=layout chooser
  app/                    app model: snapshot, commands, clock, formatting, chime
  notch/                  Island shell (collapsed face, header, page strip, media + volume), pages, transients, Day Sheet card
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
  state/                  persisted JSON (state.json, the Day Sheet log in daysheet.rs; usage settings live beside them)
```

The webview also runs in a plain browser with mocks (`src/ipc/mock.ts`), which is how the UI can be developed without the native shell. Direct preview links (`?phase=expanded&page=widgets`, `?transient=bt-disconnect`, `?daysheet=1` for a sample Day Sheet card) work in dev builds only; `?view=layout` opens the standalone layout chooser.

### Known edges

- The shelf page no longer exists: the tab now opens Layouts. A file dropped on the notch is still saved to `state.json`, but nothing on screen lists or opens it, and its old CSS and page component are unused.
- A System page (CPU / RAM / disk meters) exists and the stats thread feeds it, but `system` is not in the default page order, so it is unreachable in normal use.
- The native window is one fixed 420 × 640 surface; a window region clips it to the drawn shell (160 × 4 sliver, 160 × 38 pill, 420 × 190 island), so clicks pass through outside the shell. Card-style surfaces such as the Day Sheet card grow the shell inside that fixed window (up to 640 px via `notch_card_height`) and hand the fixed expanded height back on dismiss — the window itself never resizes, which keeps phase changes free of blank WebView frames.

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
npm run test:daysheet      # Day Sheet card formatting helpers
cargo test --manifest-path src-tauri/Cargo.toml
```

`npm run dev` alone serves the browser build at `http://localhost:1420`.

To verify the native Sorter review window shows scanned rows (not the blank-window bug), seed a folder in Sorter settings, launch with WebView2 remote debugging, then run the check script from another terminal:

```powershell
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9333'
npm run tauri dev
# in a second terminal, after the app is up:
node scripts/sorter-review-cdp.mjs 9333
```

It invokes `sorter_open_review` from the notch webview, opens the review window over CDP, and fails unless the window is on `?view=sorter-review`, has a dark background, has no page exceptions, and displays the scanned rows.

### Releasing an auto-update

Installed copies check `releases/latest/download/latest.json` for a newer signed release. Cut one with:

```powershell
npm run release -- patch        # or minor / major
npm run release -- 0.1.2        # explicit version
npm run release -- 0.1.2 --dry-run
```

The command syncs the version in `package.json`, `package-lock.json`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` and `src-tauri/Cargo.lock`, runs the checks, commits `chore(release): v<version>`, tags `v<version>` and pushes both. Pushing the tag runs `.github/workflows/release.yml`, which builds and publishes the signed Windows installers and updater files. It requires the repository secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`; use `--no-push` to inspect locally and `--skip-checks` only when checks already ran.

## Docs

- `PRODUCT.md` — product intent, users and operating context
- `DESIGN.md` — visual authority: tokens, type, spacing, motion
- `../SPEC.md` — feature spec
- `../ARCHITECTURE.md` — systems, IPC contract and decisions
- `docs/` — design and verification notes
