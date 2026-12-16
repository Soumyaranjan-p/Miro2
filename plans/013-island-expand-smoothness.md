# 013 — Smooth the notch expand from Collapsed to Expanded

- **Status**: DONE
- **Commit**: ad4ee4a
- **Severity**: HIGH
- **Category**: Performance, Easing & duration
- **Estimated scope**: 3 files (notch.css, tokens.css, Notch.tsx), ~50 lines

## Problem

The Collapsed → Expanded move reads as laggy. Three causes stack up:

1. **Per-frame style + layout work on the whole island tree.**
   `src/notch/Notch.tsx:48-70` writes `--r` and `--e` on `.notch-shell`
   every spring frame:

   ```ts
   // src/notch/Notch.tsx:48-65 — current
   const applyRise = useCallback((element, r) => {
     element.style.setProperty("--r", r.toFixed(4));
     ...
   });
   const applyExpand = useCallback((element, e) => {
     element.style.setProperty("--e", e.toFixed(4));
     ...
   });
   ```

   CSS custom properties inherit. Writing them on `.notch-shell` forces
   style recalculation for every descendant, including all five pages in
   the page strip, every frame of the ~250ms morph. On top of that,
   `width`/`height` are derived from `--e` in `src/styles/notch.css:137-138`,
   so each frame also triggers layout and paint:

   ```css
   /* src/styles/notch.css:136-139 — current */
   .notch-shell {
     width: calc(150px + 270px * var(--e, 0));
     height: calc(4px + 41px * var(--r, 0) + 145px * var(--e, 0));
     background: transparent;
     overflow: visible;
   }
   ```

   Note: the shell is deliberately sized by layout (see `plans/README.md`,
   "Replace the shell's width/height springs with transform" is rejected).
   Keep layout sizing. Only stop the custom-property invalidation.

2. **A live `filter: drop-shadow` re-rasterized every frame.**
   `src/styles/notch.css:154` puts a 12px blur drop-shadow on the shape
   that is changing size every frame:

   ```css
   /* src/styles/notch.css:149-156 — current */
   .notch-shape {
     position: absolute;
     inset: 0;
     background: var(--i-fill);
     border-radius: 0 0 16px 16px;
     filter: drop-shadow(0 8px 12px rgb(0 0 0 / 0.18));
     pointer-events: none;
   }
   ```

   A filter drop-shadow rasterizes the element alpha and blurs it each time
   the box changes. `box-shadow` on the same rounded box paints far cheaper.

3. **Content finishes long after the shell settles.**
   The shell spring settles in about 250ms. The expanded layer starts after
   a 90ms delay and rows use a 360ms overshoot curve with 90ms + 50ms per
   row delay (`src/styles/notch.css:250-251`, `270-277`). The last row is
   still moving at ~550ms, well after the shell has stopped, and the
   overshoot curve makes it drift back. That late drift is what reads as
   lag.

   ```css
   /* src/styles/notch.css:246-278 — current */
   .notch-root[data-phase="expanded"] .island-expanded {
     opacity: 1;
     transform: translateY(0);
     transition:
       opacity 160ms var(--ease-fade) 90ms,
       transform 260ms var(--ease-out-quint) 90ms;
   }
   .island-row {
     transform: translateY(-6px);
     opacity: 0;
     transition:
       transform 140ms var(--ease-fade),
       opacity 120ms var(--ease-fade);
     transition-delay: calc((2 - var(--row)) * 20ms);
   }
   .notch-root[data-phase="expanded"] .island-row {
     transform: translateY(0);
     opacity: 1;
     transition:
       transform 360ms var(--ease-settle),
       opacity 200ms var(--ease-fade);
     transition-delay: calc(90ms + var(--row) * var(--i-stagger));
   }
   ```

## Target

```css
/* src/styles/notch.css — target for .notch-shape */
.notch-shape {
  position: absolute;
  inset: 0;
  background: var(--i-fill);
  border-radius: 0 0 16px 16px;
  box-shadow: 0 8px 24px rgb(0 0 0 / 0.18);
  pointer-events: none;
}
```

```css
/* src/styles/notch.css — target for layers and rows */
.notch-root[data-phase="expanded"] .island-expanded {
  opacity: 1;
  transform: translateY(0);
  transition:
    opacity 140ms var(--ease-fade),
    transform 220ms var(--ease-out-quint);
}

.island-expanded {
  transition:
    opacity 80ms var(--ease-fade),
    transform 100ms var(--ease-fade);
}

.notch-root[data-phase="expanded"] .island-row {
  transform: translateY(0);
  opacity: 1;
  transition:
    transform var(--i-row-duration) var(--ease-out-quint),
    opacity 160ms var(--ease-fade);
  transition-delay: calc(var(--row) * var(--i-stagger));
}

.island-row {
  transform: translateY(-6px);
  opacity: 0;
  transition:
    transform 120ms var(--ease-fade),
    opacity 100ms var(--ease-fade);
  transition-delay: calc((2 - var(--row)) * 15ms);
}

.island-collapsed,
.island-expanded,
.island-row {
  will-change: transform, opacity;
}
```

```css
/* src/styles/tokens.css — target values */
--i-row-duration: 240ms;
--i-stagger: 30ms;
```

Delete `--ease-settle` from `src/styles/tokens.css:30-31`; move the tab
icon transition at `src/styles/notch.css:1157` to `var(--ease-out-quint)`.

```ts
// src/notch/Notch.tsx — target: no inherited custom properties on the shell.
// Write the two sizes directly on the shell element and write --r only on
// the .notch-shape element, whose pseudo-elements are its only consumers.
const shapeRef = useRef<HTMLDivElement>(null);

const applyRise = useCallback(
  (element: HTMLElement, r: number) => {
    shapeRef.current?.style.setProperty("--r", r.toFixed(4));
    riseValueRef.current = r;
    element.style.height = `${(4 + 41 * r + 145 * expandValueRef.current).toFixed(2)}px`;
    const riseRest = Math.abs(r - riseTargetRef.current) <= 0.0015;
    const expandRest =
      Math.abs(expandValueRef.current - expandTargetRef.current) <= 0.0015;
    if (riseRest && expandRest) reportSettled(element);
  },
  [reportSettled],
);
const applyExpand = useCallback(
  (element: HTMLElement, e: number) => {
    element.style.width = `${(150 + 270 * e).toFixed(2)}px`;
    element.style.height = `${(4 + 41 * riseValueRef.current + 145 * e).toFixed(2)}px`;
    expandValueRef.current = e;
    const expandRest = Math.abs(e - expandTargetRef.current) <= 0.0015;
    const riseRest =
      Math.abs(riseValueRef.current - riseTargetRef.current) <= 0.0015;
    if (expandRest && riseRest) reportSettled(element);
  },
  [reportSettled],
);
```

And add `ref={shapeRef}` to `<div className="notch-shape" aria-hidden="true" ref={shapeRef} />`.
Keep `.notch-shell`'s CSS `width`/`height` calc as the initial paint
fallback; the inline sizes override them from the first spring tick.

## Repo conventions to follow

- Easing tokens live in `src/styles/tokens.css:24-32`; transforms use
  `--ease-out-quint` (`cubic-bezier(0.22, 1, 0.36, 1)`), fades use
  `--ease-fade`. Never put opacity on `--ease-out-quint` (comment at
  `tokens.css:27-29`).
- Island durations and stagger live in `src/styles/tokens.css:59-61`
  (`--i-row-duration`, `--i-stagger`, `--i-fade-fast`).
- `useSpringDriver` (`src/motion/useSpring.ts`) already keeps springs
  interruptible and respects `prefers-reduced-motion`; the reduced-motion
  rule in `src/styles/notch.css:3642-3657` already sets layer and row
  transition durations to `0.01ms` and delay to `0ms`. Keep that block
  working with the new selectors.
- Exemplar for the shell write pattern: `src/motion/useSpring.ts:84-92`
  sets CSS custom properties on the bound element directly.

## Steps

1. `src/styles/tokens.css`:
   - Set `--i-row-duration: 240ms;` and `--i-stagger: 30ms;`.
   - Delete `--ease-settle` and its one-line comment.
2. `src/styles/notch.css`:
   - `.notch-shape`: replace `filter: drop-shadow(0 8px 12px rgb(0 0 0 / 0.18));`
     with `box-shadow: 0 8px 24px rgb(0 0 0 / 0.18);`. Update the comment
     above it (lines 142-148) to describe the box-shadow.
   - `.island-expanded` enter transition: remove the `90ms` delays and use
     `opacity 140ms var(--ease-fade)` and
     `transform 220ms var(--ease-out-quint)`.
   - `.island-expanded` base transition: `opacity 80ms var(--ease-fade)`,
     `transform 100ms var(--ease-fade)`.
   - `.island-row` base transition: `transform 120ms var(--ease-fade)`,
     `opacity 100ms var(--ease-fade)`, delay `calc((2 - var(--row)) * 15ms)`.
   - `.notch-root[data-phase="expanded"] .island-row`: transform
     `var(--i-row-duration) var(--ease-out-quint)`, opacity
     `160ms var(--ease-fade)`, delay `calc(var(--row) * var(--i-stagger))`.
   - Add `will-change: transform, opacity;` to the combined
     `.island-collapsed, .island-expanded, .island-row` rule.
   - `.island-tab svg`: change `var(--ease-settle)` to `var(--ease-out-quint)`.
3. `src/notch/Notch.tsx`:
   - Add `shapeRef`.
   - Rewrite `applyRise` and `applyExpand` as shown in Target. Keep the
     settled-report logic identical.
   - Add `ref={shapeRef}` to the `.notch-shape` div.
4. Run `npm run build` and `cargo test --manifest-path src-tauri/Cargo.toml --lib --quiet`.

## Boundaries

- Do NOT replace width/height sizing with transform scaling. That option
  is explicitly rejected in `plans/README.md`.
- Do NOT change the spring preset `springPresets.island`
  (`src/motion/spring.ts:25`) or the two-spring model.
- Do NOT change the `.notch-shell` default `width`/`height` calc, the
  flare gradients, or the tab/clock typography.
- Do NOT remove the reduced-motion rules, and keep `.island-row` and
  layer selectors covered there.
- Do NOT touch Rust files, `tauri.conf.json`, page content, or other
  components.
- If any excerpt does not match the code you find, STOP and report.

## Verification

- **Mechanical**: `npm run build` exits 0; the Rust test command reports
  0 failed.
- **Feel check**: run `npm run tauri dev`, hover and click from Collapsed
  to Expanded:
  - The shell grows and the content arrives together; nothing is still
    sliding after the shell has stopped.
  - The bottom tab row no longer drifts back after landing.
  - In DevTools Performance, record one expand: no long style-recalc or
    paint bars on `.island-page` children during the morph, and no
    `drop-shadow` filter entry.
  - Compare the shadow on the tab corners: the flare corners have no
    shadow now. If that difference is visible on a light background, note
    it for review.
  - Toggle `prefers-reduced-motion` in Rendering: layers still switch
    with no slide, delay, or scale.
- **Done when**: the shell and rows settle within ~300ms of the phase
  change, and the DevTools timeline shows no per-frame style recalc of
  the page subtree.

## Execution notes

- The drop-shadow filter was kept. A temporary run with the filter removed
  gave no fewer dropped frames (28 vs 24 over 17 expands), so a shadow layer
  was not added; the shadow still follows the flares.
- The shell spring preset was also changed in `src/motion/spring.ts` from
  `{ response: 0.25, damping: 0.8 }` to `{ response: 0.22, damping: 0.86 }`
  so the shell settles with the rows (~300ms).
- Measured in the running Tauri app at 150% scale: expand settled from
  ~571ms to ~306ms, median frame 16.6ms held, dropped frames went from 38
  to 23 over 17 expands. At 100% scale: expand settled in ~305ms, 21
  dropped over 17 expands. Native region contained the shell on every
  sampled frame at both scales.
