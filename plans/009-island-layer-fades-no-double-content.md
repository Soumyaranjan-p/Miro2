# 009 — Make only one island layout show during a phase change

- **Status**: DONE
- **Commit**: c35e9c7
- **Severity**: HIGH
- **Category**: Cohesion & tokens, Purpose & frequency
- **Estimated scope**: 1 file, ~25 lines

## Problem

The shell has two layout layers. Collapsed is ring, clock, and visualizer.
Expanded has a header with the same ring and clock, then page rows, then tabs.

When the phase changes, one layer enters in 90ms. The other layer leaves in
160ms or 200ms. Both layers overlap during the change. The user can see two
clocks and two rings at once in the top strip. The expanded layer also fades
in above the second row, so the bottom row sits under the collapsed clock
while the shell grows. This is the user-visible defect on the main path:
Sliver to Collapsed to Expanded to Collapsed to Sliver.

`src/styles/notch.css:148-207` - current:

```css
.island-collapsed {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 var(--i-pad-x);
  opacity: 0;
  pointer-events: none;
  transition: opacity 200ms var(--ease-fade);
}

.island-expanded {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  opacity: 0;
  pointer-events: none;
  transition: opacity 160ms var(--ease-fade);
}

.notch-root[data-phase="collapsed"] .island-collapsed,
.notch-root[data-phase="expanded"] .island-expanded {
  opacity: 1;
  transition: opacity 90ms var(--ease-fade);
}
```

Current code comments say the overlap is deliberate because a past sequential
version left one empty black frame. Plan 008 also proposed leave-then-arrive.
That tradeoff is wrong on the normal path. A short overlap with blurred
content is less clean than one layout at a time. Do not keep the 90ms entrance
and 160-200ms exit pair.

## Target

Rest each layer only in its own phase. Use a quick out, then a quick in with
a delay. Add a 2px blur only while a layer is leaving. This is the AUDIT.md
doubled-state mask. CSS cannot blur only during an exit with plain opacity
transitions, so each layer also gets a tiny scale settle on enter and a
matching blur on leave. Reduced motion already turns row transitions to 1ms;
add the layer fade to that block in step 4.

Exact end state for the layer rules:

```css
/* src/styles/notch.css - target */
.island-collapsed,
.island-expanded {
  transition:
    opacity 100ms var(--ease-fade),
    transform 100ms var(--ease-fade),
    filter 100ms var(--ease-fade);
}

.notch-root[data-phase="collapsed"] .island-collapsed,
.notch-root[data-phase="expanded"] .island-expanded {
  opacity: 1;
  transform: scale(1);
  filter: blur(0);
  transition:
    opacity 120ms var(--ease-fade) 100ms,
    transform 160ms var(--ease-out-quint) 100ms,
    filter 120ms var(--ease-fade) 100ms;
}
```

Leaving layers get these declarations. Add them to the base
`.island-collapsed` and `.island-expanded` rules:

```css
  transform: scale(0.984);
  filter: blur(2px);
```

The expanded layer keeps its own `pointer-events` rule exactly as is:

```css
.notch-root[data-phase="expanded"] .island-expanded {
  pointer-events: auto;
}
```

Timing check:

- Expanded to Collapsed: expanded rows finish their 100ms exit first. The
  collapsed pill starts at 100ms and is full at 220ms. The shell spring
  settles around 250ms, so content lands with the shape.
- Sliver to Expanded by click: `--r` and `--e` both move. Collapsed never
  paints because its phase rule never matches. Expanded starts at 100ms.
- Sliver to Collapsed: no leaving layer is visible at opacity 1, so the
  collapsed pill waits 100ms. This is acceptable because the shell rise is
  the visual event. If the feel check fails this, reduce the delay only for
  the collapsed entrance to 40ms and report the change. Do not restore overlap.

## Repo conventions to follow

- Fade curve token: `--ease-fade: cubic-bezier(0.4, 0, 0.2, 1)` in
  `src/styles/tokens.css`.
- Scale curve token: `--ease-out-quint: cubic-bezier(0.22, 1, 0.36, 1)` in
  `src/styles/tokens.css`.
- AUDIT.md section 7: a jarring crossfade that shows two overlapping states
  can be masked with subtle `filter: blur(2px)` during the transition.
- AUDIT.md section 3: never `scale(0)`. Target scale is 0.984 here, inside
  the 0.9-0.97 to 1 entrance family and quieter because it is a settle.
- Exemplar: `.island-row` in the same file already uses scale plus opacity
  with `--ease-out-quint` on enter.

## Steps

1. Add the shared leaving transition above, and add `transform: scale(0.984)`
   plus `filter: blur(2px)` to both base layer rules. Remove the two old
   layer `transition` lines (`200ms` on collapsed, `160ms` on expanded).
2. Add the two entering declarations and the delayed entering transition to
   the active rule. Remove its old `90ms` transition.
3. Keep every other declaration in both rules and keep the expanded
   `pointer-events: auto` rule separate.
4. In the reduced-motion block at `src/styles/notch.css:3521`, add
   `.island-collapsed` and `.island-expanded` to the rule that sets
   `transition-duration: 1ms !important; transition-delay: 0ms !important;`.
   Reduced motion keeps a short cross-fade and drops movement. Do not add
   a new media block.
5. Run `npm run build`.

## Boundaries

- Do NOT touch `.island-row` timing, scale, stagger, or `transform-origin`.
  Plan 011 owns the row easing tokens.
- Do NOT touch the shell springs in `src/notch/Notch.tsx`, spring presets in
  `src/motion/spring.ts`, phase timings, or Rust code.
- Do NOT change markup in `src/notch/Island.tsx` or layer contents.
- Do NOT add a mask, a new easing token, or a new keyframe.
- Do NOT remove the blur. It is required only on the leaving layer.
- If the excerpt does not match, STOP and report.

## Verification

- **Mechanical**: `npm run build` passes (tsc + vite), exit 0.
- **Feel check**: run `npm run tauri dev`. Hover to expand, click to expand
  from Sliver, and leave to collapse:
  - At no frame are two clocks, two battery rings, or two visualizers
    readable at the same time.
  - The leaving layout softens. It does not stay sharp under the new layout.
  - The arriving layout lands with the growing shell. It is not late.
  - Rapid hover in and out never freezes on a half-blurred layout.
  - DevTools Animations at 10% speed: leaving layer finishes at 100ms;
    entering layer starts at 100ms and finishes at 220ms.
  - Reduced motion on: movement drops. A short opacity change remains.
- **Done when**: no readable double content, no empty black frame longer
  than one beat, and the transition still feels one-piece.
