# Animation improvement plans

Audit of the volume HUD motion in `src/notch/VolumeHudFill.tsx` against
`improve-animations` AUDIT.md (Emil Kowalski philosophy), written at commit
`092617a`. Scope was the volume HUD only, as requested.

| # | Title | Severity | Category | Status |
|---|---|---|---|---|
| 001 | Gate the volume wave loop to when the HUD is visible | HIGH | Performance | DONE |
| 002 | Keep a text fade under reduced motion | MEDIUM | Accessibility | DONE |
| 003 | Day Sheet card motion refinement | MEDIUM | Missed opportunity | DONE |

Recommended order: 001, then 002. No dependencies between them.
Plan 003 is a separate Day Sheet audit (see its own file); no
dependencies on 001/002.

## Vetted and rejected

- **Sync the number to the liquid spring.** Rejected: the number is a state
  readout of the actual system volume, so showing it instantly is correct
  even while the liquid catches up (AUDIT §1, purpose).
- **Consolidate the local `useSpring` onto `src/motion/spring.ts`.** Deferred:
  the shared `useSpringDriver` binds springs to DOM elements, while this HUD
  needs numeric state every frame to rebuild SVG geometry. Rewrite risk
  outweighs a LOW cohesion gain right now.
- Cleared without findings: origin (glued to top edge, correct for a notch),
  interruptibility (springs retarget from live value and velocity), duration
  (spring settles in ~0.36s, toast budget), easing (no CSS easings in the HUD,
  springs only, no `ease-in`, no `scale(0)`, no `transition: all`).

## Frequency map

Volume HUD fires on every system volume change: keyboard keys and slider
drags, easily tens of times a day, with rapid-fire retriggers while dragging.
That makes interruptibility and idle cost the load-bearing concerns.
