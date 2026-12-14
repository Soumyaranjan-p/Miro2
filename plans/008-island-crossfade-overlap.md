# 008 — Stop the collapsed and expanded layouts overlapping

- **Status**: DONE
- **Commit**: 0d789da
- **Severity**: LOW
- **Category**: Cohesion & tokens, Physicality
- **Estimated scope**: 1 file, ~20 lines

## Problem

The notch has two content layers mounted at the same time. Both fade with the
same 100ms duration and no delay, so while the shell grows the two layouts are
both half-visible: the collapsed layer shows the clock in the centre and the
battery ring on the left, and the expanded layer shows the same clock and the
same ring again in the header, next to a date. For those 100ms the user sees
two clocks in two places and a doubled ring. The reverse (expanded →
collapsed) has the same overlap.

`src/styles/notch.css:142-173` — current:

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
  transition: opacity var(--i-fade-fast) ease-out;
}

.notch-root[data-phase="collapsed"] .island-collapsed {
  opacity: 1;
}

.island-expanded {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  opacity: 0;
  pointer-events: none;
  transition: opacity var(--i-fade-fast) ease-out;
}

.notch-root[data-phase="expanded"] .island-expanded {
  opacity: 1;
  pointer-events: auto;
}
```

Two smaller problems sit in the same two rules: `ease-out` is the weak built-in
curve rather than a token, and the fades are symmetric — an entering layer
should be allowed to take a little longer than the layer leaving.

## Target

The leaving layer clears before the arriving one paints, and both use the
house fade curve:

```css
/* src/styles/notch.css — target */
.island-collapsed,
.island-expanded {
  /* Shared fade-out: a leaving layer is gone in one fade-fast, so the two
     layouts never sit on top of each other at half strength. */
  transition: opacity var(--i-fade-fast) var(--ease-fade);
}

.notch-root[data-phase="collapsed"] .island-collapsed,
.notch-root[data-phase="expanded"] .island-expanded {
  opacity: 1;
  /* The arriving layout waits out the other one, then takes 120ms. */
  transition: opacity 120ms var(--ease-fade) var(--i-fade-fast);
}
```

Keep every existing declaration in both rules (`position`, `inset`, the flex
settings, `pointer-events`, the base `opacity: 0`). Only the two `transition`
lines move, and the two active-state rules merge.

`pointer-events: auto` belongs to `.island-expanded` alone. Keep it in a
separate rule of its own:

```css
.notch-root[data-phase="expanded"] .island-expanded {
  pointer-events: auto;
}
```

Do not add it to the merged rule, or the collapsed layer would start taking
pointer events.

Timing: the leaving layer is gone at 100ms; the arriving layer starts at 100ms
and is complete at 220ms. The shell's own spring settles around 250ms, so the
content lands with the shape, not after it.

Do not add `filter: blur()` here. It would mask the overlap, but a filter on
these layers forces a new rendering context and grayscale antialiasing on the
text for the whole session, which costs more than the overlap does.

## Repo conventions to follow

- `--ease-fade: cubic-bezier(0.4, 0, 0.2, 1)` in `src/styles/tokens.css` is
  the token for opacity-only motion; `--ease-out-quint` on a fade spends 76%
  of the change in the first quarter and reads as a cut.
- `--i-fade-fast` is `100ms` (`src/styles/tokens.css`).
- Asymmetric enter/exit already exists in this file: the transient card and
  the Day Sheet card leave faster than they arrive
  (`transition-duration: 180ms, 160ms` against `260ms, 220ms`).

## Steps

1. `src/styles/notch.css` — replace the `transition` line in `.island-collapsed`
   with the shared `.island-collapsed, .island-expanded` rule above and delete
   the now-duplicate `transition` from `.island-expanded`. Keep all other
   declarations where they are.
2. Merge the two active-state rules into the single rule above, so the delay
   applies to both directions.
3. Run `npm run build`.

## Boundaries

- Do NOT touch `.island-row`. The rows keep their own 260ms staggered
  entrance; this plan only moves the layer fades.
- Do NOT change the shell springs in `src/notch/Notch.tsx`, the phase timings
  in `islandConfig`, or the hover delays.
- Do NOT add a filter, a mask, a new token, or a new keyframe.
- Do NOT change what either layer contains or its `pointer-events`.
- If the code at the cited lines does not match the excerpt (drift since
  commit `0d789da`), STOP and report.

## Verification

- **Mechanical**: `npm run build` passes (tsc + vite), exit 0.
- **Feel check**: run `npm run tauri dev`, hover the notch to expand it, and
  watch the header area:
  - Only one clock is visible at any moment. No doubled clock, no doubled
    battery ring, no doubled visualizer.
  - The expanded content does not feel late: it should land with the shell's
    growing edge, not after it.
  - With DevTools → Animations at 10% speed, confirm the collapsed layer is
    fully gone before the expanded layer starts.
  - Collapse it again and confirm the same, in reverse.
  - Turn on reduced motion (Rendering panel): both layers still cross-fade
    with no delay added beyond the same 100ms, and nothing jumps.
- **Done when**: no frame shows both layouts at readable strength, and the
  expand still feels one-piece with the shell.
