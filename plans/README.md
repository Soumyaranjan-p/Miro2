# Animation improvement plans

Audit of Miro's motion against `improve-animations` AUDIT.md (Emil Kowalski
philosophy), written at commit `0d789da`. Plans 001–004 cover the volume HUD
and the Day Sheet. Plans 005–008 come from a full-app survey: the notch
shell, the island layers, the pages, the volume popover and the water tab.

| # | Title | Severity | Category | Status |
|---|---|---|---|---|
| 001 | Gate the volume wave loop to when the HUD is visible | HIGH | Performance | DONE |
| 002 | Keep a text fade under reduced motion | MEDIUM | Accessibility | DONE |
| 003 | Day Sheet card motion refinement | MEDIUM | Missed opportunity | DONE |
| 004 | Fix the volume HUD entrance and exit frames | HIGH | Easing, interruptibility | DONE |
| 004 | Day Sheet UI revamp (separate audit) | — | — | DONE |
| 005 | Pour the water glasses with transform, not height | MEDIUM | Performance | DONE |
| 006 | Make the volume rail track the pointer with no lag | MEDIUM | Physicality | DONE |
| 007 | Stop the page strip sliding under reduced motion | MEDIUM | Accessibility | DONE |
| 008 | Stop the collapsed and expanded layouts overlapping | LOW | Cohesion | DONE |
| 009 | Make only one island layout show during a phase change | HIGH | Cohesion, Purpose | DONE |
| 010 | Make the native clip follow the shell on shrink | HIGH | Interruptibility | DONE |
| 011 | Use tokens for the island row entrances and exits | MEDIUM | Cohesion, Easing | DONE |
| 012 | Fade the notch out to Hidden and back in | LOW | Missed opportunity | DONE |
| 013 | Smooth the notch expand from Collapsed to Expanded | HIGH | Performance, Easing | DONE |

All four plans are executed and `npm run build` passes. Each is independent;
there are no dependencies and any one can ship alone. 008 changes the feel of
the app's main entrance, so it needs its own feel check in `npm run tauri dev`.
Plan 003 is a separate Day Sheet audit (see its own file).

Plans 009–012 are a focused re-audit of the four notch states
(Sliver → Collapsed → Expanded → Collapsed → Sliver, plus Hidden) at commit
`c35e9c7`. 009 fixes the double-layout overlap that returned after 008.
010 fixes the native window clip cutting the shell on shrink. 011 swaps
built-in row easings for tokens. 012 fades the Hidden pop. Execute in order
009 → 010 → 011 → 012.

Plan 013 is a follow-up to the Collapsed → Expanded restyle at commit
`ad4ee4a`. It removes the inherited custom-property writes from the shell,
keeps the drop-shadow that follows the flares, and tightens the row timing
and shell spring so content settles with the shell (~300ms).

## Vetted and rejected

- **Sync the number to the liquid spring.** Rejected: the number is a state
  readout of the actual system volume, so showing it instantly is correct
  even while the liquid catches up (AUDIT §1, purpose).
- **Consolidate the local `useSpring` onto `src/motion/spring.ts`.** Deferred:
  the shared `useSpringDriver` binds springs to DOM elements, while the HUDs
  need numeric state every frame to rebuild SVG geometry. Rewrite risk
  outweighs a LOW cohesion gain. `WifiHudPulse.tsx` carries a second copy of
  the same integrator; it is the same tradeoff, so it stays for now.
- **Replace the shell's `width`/`height` springs with `transform`.** Rejected:
  the notch is a window-sized shape and its content has to reflow with it.
  The two-spring model (`--r`, `--e`) is documented in `Notch.tsx` and
  `notch.css` as deliberate, and the island is small enough to lay out per
  frame.
- **Carry the drag's release velocity into the page strip's settle.** Deferred:
  the strip settles with a 300ms ease-out that already starts fast, and the
  landing page is chosen by projected momentum (`project`, `rubberband` in
  `Island.tsx`). A spring would be a rewrite of `--page` ownership for a
  change the eye is unlikely to see. Not worth the risk today.
- **Slow the battery ring's 600ms arc.** Rejected: the ring is a slow-rising
  gauge and the arc is meant to take its time; the built-in `ease-out` on it
  is invisible at that speed.
- Cleared without findings: origin (the island is glued to the top edge, and
  the popover, transient cards and Day Sheet all scale from it), press
  feedback (every pressable element has a subtle scale or opacity step),
  `transition: all` (none in the app), `scale(0)` (never — the play/pause
  glyph bottoms out at 0.5 and the water fill's 0 is a level, not an
  appearance), reduced motion (thorough: marquee, visualizer, rows, ring,
  progress, tabs, cards, volume HUD, and a `0.01ms` fallback), keyboard
  actions (page flips commit on pointer-down and the tab rail has no
  entrance animation).
- Dead motion CSS, left alone: `.volume-hud*`, `.notch-tabs`, `.tab` and
  `.tab-indicator` style the legacy `VolumeHud.tsx` and `PageTabs.tsx`, which
  nothing imports. Deleting them is a cleanup task, not a motion fix.

## Frequency map

- **Tens of times a day:** the notch expand/collapse (hover and click), page
  flips, the volume popover and the water glasses. This is where the motion
  budget is spent, so 006 and 008 matter most for feel.
- **Every system volume change:** the volume HUD (plans 001, 002, 004), with
  rapid retriggers while dragging.
- **Occasional:** the Day Sheet card, transient charging and Bluetooth cards,
  the focus segmented control.
- **Rare:** the water goal card, layout thumbnails.
