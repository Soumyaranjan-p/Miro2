# 005 — Pour the water glasses with transform, not height

- **Status**: DONE
- **Commit**: 0d789da
- **Severity**: MEDIUM
- **Category**: Performance
- **Estimated scope**: 2 files, ~6 lines

## Problem

The water glasses are filled by animating `height`. A tap on glass 8 fills
glasses 1 through 8 at the same time, so up to ten elements change their
height on every frame. Height is a layout property: the browser recalculates
layout for the glass, its grid row, the page and the notch shell on each
frame, then paints. The pour runs at 350ms and is the page's main motion, so
the cost lands exactly when the user is watching.

`src/notch/pages/WaterTab.tsx:181-186` — current:

```tsx
className="relative aspect-[3/4] w-full max-w-[42px] justify-self-center overflow-hidden rounded-t-[4px] rounded-b-[8px] border-[1.5px] border-water-glass transition-colors duration-150 hover:border-water-glass-hover"
>
  <span
    className="absolute inset-x-0 bottom-0 bg-water transition-[height] duration-[350ms]"
    style={{ height: isFull ? "78%" : "0%" }}
  />
```

`src/notch/pages/WaterPage.tsx:117-123` — current (the goal preview, ten
glasses, 300ms):

```tsx
<span
  key={i}
  className="relative h-[13px] w-[10px] overflow-hidden rounded-t-[3px] rounded-b-[5px] border border-water-glass"
>
  <span
    className="absolute inset-x-0 bottom-0 bg-water transition-[height] duration-300"
    style={{ height: i < previewFilled ? "78%" : "0%" }}
  />
</span>
```

Neither has a reduced-motion variant. The rest of the app handles reduced
motion thoroughly, so these two pours are the exceptions.

## Target

Keep the fill's box full size and scale it from its bottom edge. `transform`
is composited, so the pour costs no layout and no paint.

`src/notch/pages/WaterTab.tsx` — target (inside the same `<button>`):

```tsx
<span
  className="absolute inset-0 origin-bottom bg-water transition-transform duration-[350ms] ease-[var(--ease-out-quint)] motion-reduce:transition-none"
  style={{ transform: `scaleY(${isFull ? 0.78 : 0})` }}
/>
```

`src/notch/pages/WaterPage.tsx` — target (inside the same `<span>`):

```tsx
<span
  className="absolute inset-0 origin-bottom bg-water transition-transform duration-300 ease-[var(--ease-out-quint)] motion-reduce:transition-none"
  style={{ transform: `scaleY(${i < previewFilled ? 0.78 : 0})` }}
/>
```

Values that must stay exact:

- `0.78` — the old `height: 78%` kept as a scale factor, so the water level
  does not move.
- `350ms` in the tab, `300ms` in the preview — the pour keeps its length.
  It is now compositor-only, so the 300ms UI budget does not apply.
- `origin-bottom` — `transform-origin: 50% 100%`. A center origin would make
  the water rise from the middle of the glass.
- `var(--ease-out-quint)` — `cubic-bezier(0.22, 1, 0.36, 1)`, already defined
  in `src/styles/tokens.css`.
- `motion-reduce:transition-none` — a reduced-motion user gets the new level
  at once, with no pour.

`scaleY(0)` is the empty glass here, not an element appearing from nothing:
the glass's own border is the object and it never scales. Do not "fix" the 0.

## Repo conventions to follow

- Motion values come from `src/styles/tokens.css`. `--ease-out-quint` is the
  house curve for on-screen movement; the reduced-motion variant
  `motion-reduce:` is Tailwind's own, and the repo already uses Tailwind
  arbitrary utilities in these two files (`transition-[height]`,
  `duration-[350ms]`).
- The progress and volume rails in `src/styles/notch.css:648` already scale a
  full-width fill with `transform: scaleX(...)` and `transform-origin: 0 50%`.
  This plan makes the glasses the vertical form of that same idea.

## Steps

1. `src/notch/pages/WaterTab.tsx` — replace the fill `<span>` at ~line 182
   with the target above. Leave the `<button>`, its `aria-*` attributes, the
   click handler and the hover border class untouched.
2. `src/notch/pages/WaterPage.tsx` — replace the fill `<span>` at ~line 119
   with the target above. Leave the outer span, the `key`, and
   `aria-hidden="true"` on the preview row untouched.
3. Run `npm run build`.

## Boundaries

- Do NOT change what a tap does: `addGlasses`, `drainTo`, `onGlassTap`,
  `previewFilled` and the goal maths stay as they are.
- Do NOT change the glass border, radius, size, colours, or the hover border
  transition.
- Do NOT add a shared component, a CSS file, or a dependency.
- Do NOT touch any other page.
- If the code at the cited lines does not match the excerpt (drift since
  commit `0d789da`), STOP and report.

## Verification

- **Mechanical**: `npm run build` passes (tsc + vite), exit 0.
- **Feel check**: run `npm run tauri dev`, open the Water page, and confirm:
  - Tapping the eighth glass pours glasses 1 through 8 at once, and the water
    rises from the bottom of each glass, not from its middle.
  - With a full day, tapping glass 1 drains them back the same way.
  - The pour looks the same as before: same length, same easing, no snap.
  - On the goal card, typing `2` fills the ten preview glasses the same way.
  - DevTools → Performance: record while tapping glass 8. No `Layout` events
    appear during the pour; only `Composite` frames.
  - DevTools → Rendering → emulate `prefers-reduced-motion: reduce`: the
    glasses change level at once, with no pour.
- **Done when**: both pours animate with `transform`, the build passes, and
  no layout work appears during a pour.
