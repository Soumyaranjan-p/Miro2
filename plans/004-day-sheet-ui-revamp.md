# 004 - Day Sheet UI revamp and motion sync

Status: DONE (applied in-session per task instruction, as with 003).
Scope: Day Sheet card only (`src/notch/DaySheetCard.tsx`, `.daysheet-*`
CSS, one additive payload field in `state/daysheet.rs`).

## Motion audit (improve-animations, quick scope)

Recon: plain CSS transitions + rAF count-up, tokens `--ease-cocoa`
(0.32, 0.72, 0, 1) and `--ease-out-quint` (0.22, 1, 0.36, 1); once a
day, occasional tier. Cleared: purpose, easing direction, origin
(top edge), reduced-motion handling, transform/opacity only.

| # | Severity | Finding | Fix (applied) |
|---|---|---|---|
| 1 | MEDIUM | Count-up runs 550ms, past the 500ms modal/drawer budget (AUDIT section 2), and all six numbers start together while rows stagger in at 40ms steps, so early rows finish counting before later rows appear. | Duration 480ms; each count-up delayed by its row's stagger (`index * 40 + 80`ms) so a number starts as its row lands. |
| 2 | LOW | Shell height transition exists only while the card is mounted, so dismissal height snaps (masked by the leaving fade, but visible on the island beneath). | Accepted, documented in 003: the island rows cross-fade under the leaving card, which reads as the shell settling. No transition that lags the spring-driven height elsewhere. |

## UI revamp decisions (antislop R-31 reasons)

- Icon wells per row (22px raised well, radius 6): reason is glance
  scanning - the eye finds Water or Claude by glyph before reading.
  Icons are the app's existing lucide set at content size (R-04:
  relevant, not decorative sparkle). Rounds gets `Repeat`.
- Hairlines under the header and above the consistency footer:
  reason is grouping - they separate the three jobs of the card
  (title, today's numbers, recent pattern) without new surfaces.
- Consistency dots (one per counted day, oldest to newest, current
  day in accent when active): reason is pattern at a glance next to
  the required sentence; the sentence stays, dots only supplement.
  Requires `consistencyDays: boolean[]` in the Rust payload.
- Header/dismiss vertically centered: reason is the dismiss target
  aligning with the title row instead of floating on the baseline.
- No new colors, type steps, or motion tokens: the revamp stays
  inside `DESIGN.md` tokens so the card still reads as one surface
  with the island.

Rejected: a big focal focus number (would demote the other five
metrics the card exists to show) and a Claude split breakdown line
(the agreed single total figure stays; the split remains in the log).
