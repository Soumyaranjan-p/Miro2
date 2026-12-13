# 003 - Day Sheet card motion refinement

Status: DONE (applied in the same session, per the task instruction to
refine the Day Sheet directly; the audit below is the record).
Commit audited: `2f7f42b` plus the uncommitted Day Sheet work on top.
Scope: Day Sheet card only (`src/notch/DaySheetCard.tsx`,
`.daysheet-*` in `src/styles/notch.css`). Nothing else moves.

Recon: plain CSS transitions with `@starting-style`, existing tokens
`--ease-cocoa` (cubic-bezier(0.32, 0.72, 0, 1), the AUDIT drawer curve)
and `--ease-out-quint` (0.22, 1, 0.36, 1). The card shows once a day:
rare/occasional tier, so standard entrance motion is justified.
Enter/exit already mirror `.transient-card` (260ms/220ms enter,
180ms/160ms exit, same path). Cleared: purpose, easing direction
(ease-out family, no ease-in), `scale(0.96)` never `scale(0)`,
transform/opacity only, reduced-motion cross-fade already present.

| # | Severity | Category | Finding | Fix (applied) |
|---|---|---|---|---|
| 1 | MEDIUM | Missed opportunity / jarring change | Shell height teleports 190px to the card height on mount; island springs animate width but height snaps. | `transition: height 260ms var(--ease-cocoa)` on `.notch-root[data-daysheet="true"] .notch-shell` only, so the normal spring-driven height elsewhere is untouched. Unmount snap is masked by the 180ms leaving fade. |
| 2 | MEDIUM | Missed opportunity (number reveal) | Values appear statically; a once-a-day summary is the rare surface that earns a reveal. | Count-up: rAF, 550ms, ease-out cubic `1-(1-t)^3`, from current displayed value to target, formatted with the existing formatters each frame. Averages stay static. `prefers-reduced-motion` (matchMedia) renders the final value instantly. |
| 3 | LOW | Cohesion (stagger) | All rows enter together, against the app's staggered row language (`--i-stagger`). | Row transitions delayed `40ms * index` after mount, 220ms ease-out-quint opacity + 4px rise, via `@starting-style` on `.daysheet-row`. Non-blocking: delays sit under the leaving fade and never gate the dismiss button. |
| 4 | LOW | Physicality | Card scales from center; it is anchored to the top edge. Dismiss key has no press feedback. | `transform-origin: 50% 0` on `.daysheet-card`; `.daysheet-dismiss:active { transform: scale(0.94) }` with transform in its transition (160ms). |

Rejected: spring-ifying the card (the shell springs already own
expand/collapse; a CSS card on the transient pattern is the house
convention, and gesture dismissal is out of scope). Counting averages
up too (they are reference numbers, not the day's result; animating
both makes the row compete with itself).

Feel-check: preview at `?phase=expanded&daysheet=1`, reload to replay
the entrance; dismiss mid-count-up to confirm no jump; DevTools
`prefers-reduced-motion: reduce` emulation to confirm instant final
values with the opacity fade retained.
