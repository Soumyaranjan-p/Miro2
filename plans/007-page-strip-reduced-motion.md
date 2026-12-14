# 007 — Stop the page strip sliding under reduced motion

- **Status**: DONE
- **Commit**: 0d789da
- **Severity**: MEDIUM
- **Category**: Accessibility
- **Estimated scope**: 1 file, ~4 lines

## Problem

Flipping a page slides a 420px-wide strip for 300ms with the house curve:

```css
/* src/styles/notch.css:361-372 — current */
.island-strip {
  flex: none;
  height: 100%;
  display: flex;
  width: calc(var(--i-pages) * 100%);
  transform: translateX(calc(var(--page, 0) * (-100% / var(--i-pages))));
  transition: transform var(--i-page-duration) var(--ease-out-quint);
  /* §2 — claim horizontal gestures for the strip, leave vertical scrolling
     inside scrollable pages alone. */
  touch-action: pan-y;
}
```

The app's reduced-motion block (`src/styles/notch.css:3410-3500`) covers the
marquee, the visualizer, the rows, the battery ring, the progress fill, the
tabs, the transient cards, the Day Sheet card and the volume HUD. It does not
cover `.island-strip`, so a reduced-motion user still gets a full-width slide
on every page change — by swipe, by wheel, by tab click and by arrow key.
That is a position change, which is the thing the setting asks us to drop.
`--i-page-duration` is `300ms` in `src/styles/tokens.css`.

## Target

In the existing `@media (prefers-reduced-motion: reduce)` block, next to the
`.island-row, .island-ring-fill, ...` rule at the end, add:

```css
/* §14 — a page change is not a slide for a reduced-motion user: the strip
   arrives at its page with no travel. The drag itself is still 1:1 under
   the pointer (`.island-strip[data-dragging="true"]` already has no
   transition). */
.island-strip {
  transition-duration: 0.01ms;
}
```

Keep the value as `0.01ms`, the same way the block already handles the fuel
meters. Use a direct rule, not `transition: none`: the strip's transform must
still be re-applied when `--page` changes.

## Repo conventions to follow

The same block already does this for other moving values, e.g.
`src/styles/notch.css:3410-3413`:

```css
@media (prefers-reduced-motion: reduce) {
  .fuel-value,
  .stat-meter-fill {
    transition-duration: 0.01ms;
  }
```

and `src/styles/notch.css:3496-3500`, which uses `transition-duration: 1ms
!important` on `.island-row, .island-ring-fill, .island-progress-fill,
.island-tab`. Follow the `0.01ms` style; no `!important` is needed here
because nothing else sets a duration on `.island-strip`.

## Steps

1. `src/styles/notch.css` — inside the `@media (prefers-reduced-motion:
   reduce)` block, after the `.island-row, .island-ring-fill,
   .island-progress-fill, .island-tab` rule, add the `.island-strip` rule
   above with its comment.
2. Run `npm run build`.

## Boundaries

- Do NOT change the strip's normal transition, its duration token, the drag
  handler, the rubber band, or the momentum projection in
  `src/notch/Island.tsx`.
- Do NOT disable `touch-action` or `onPointerMove` under reduced motion: the
  swipe must still work, it just must not ease.
- Do NOT add a media query or a new token; put the rule in the block that
  already exists.
- If the code at the cited lines does not match the excerpt (drift since
  commit `0d789da`), STOP and report.

## Verification

- **Mechanical**: `npm run build` passes (tsc + vite), exit 0.
- **Feel check**: run `npm run tauri dev`, then DevTools → Rendering →
  emulate `prefers-reduced-motion: reduce`:
  - Swipe the strip. The next page appears at its position with no travel;
    the swipe still responds while the finger is down.
  - Click a tab icon and press ArrowRight on the tab list. The page swaps
    with no slide.
  - Turn the emulation off. The slide is back, exactly as before, at 300ms.
- **Done when**: reduced motion shows no page travel, and normal motion is
  unchanged.
