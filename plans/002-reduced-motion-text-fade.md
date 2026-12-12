# 002 — Keep a text fade under reduced motion

- **Status**: DONE
- **Commit**: 092617a
- **Severity**: MEDIUM
- **Category**: Accessibility (AUDIT §6)
- **Estimated scope**: 1 file, ~6 lines of CSS

## Problem

Under `prefers-reduced-motion`, `useSpring.setTarget`
(`src/notch/VolumeHudFill.tsx:57-63`) snaps instantly to the target, and the
wave freezes at `t = 0` (lines 175-178). Movement is correctly dropped, but
so is all feedback: the pill and its number teleport in and out with no fade.
AUDIT §6: reduced motion means fewer and gentler animations, not zero —
keep opacity changes that aid comprehension, remove position changes.

```css
/* src/notch/VolumeHudFill.css:16-27 — current */
.vhf-text {
  position: absolute;
  right: 18px;
  top: 50%;
  margin-top: -0.5em;
  line-height: 1;
  font-weight: 700;
  font-size: 12px;
  color: #f5f5f7;
  ...
}
```

## Target

Only under reduced motion, the inline opacity changes (which snap in one
render thanks to the spring snap) are eased by a CSS transition:

```css
@media (prefers-reduced-motion: reduce) {
  .vhf-text {
    transition: opacity 160ms var(--ease-out-quint);
  }
}
```

160ms is within the AUDIT button/small-UI feedback budget (100-160ms).
`--ease-out-quint` is the repo's strong ease-out token
(`src/styles/tokens.css:25`, `cubic-bezier(0.22, 1, 0.36, 1)`), close to the
AUDIT canonical `cubic-bezier(0.23, 1, 0.32, 1)`; use the token, matching
repo convention. Outside the media query nothing changes: no transition in
normal motion, so the spring-driven per-frame opacity is never filtered.

## Repo conventions to follow

- Easing tokens live in `src/styles/tokens.css` (lines 25-27:
  `--ease-out-quint`, `--ease-cocoa`, `--ease-linear`); reference the token,
  do not hand-type a new curve in the component CSS.
- Reduced-motion CSS already exists in `src/styles/notch.css` (e.g. line
  3261ff); this plan adds the media query at the end of
  `src/notch/VolumeHudFill.css` instead, next to the class it overrides,
  because the HUD stylesheet is self-contained like its sibling.

## Steps

1. Append the media query above to the end of
   `src/notch/VolumeHudFill.css` (after `.vhf-muted`).
2. Change nothing else. No markup, no JS, no new tokens.

## Boundaries

- Do NOT add a transition outside the `prefers-reduced-motion` media query.
- Do NOT touch `VolumeHudFill.tsx`, the spring snap behaviour, or the frozen
  wave under reduced motion.
- Do NOT add new dependencies or tokens.

## Verification

- **Mechanical**: `npm run build` passes.
- **Feel check**: run the app preview, enable reduced motion (browser
  Rendering panel: emulate `prefers-reduced-motion: reduce`, or Windows
  accessibility animation setting), then change the volume:
  - the pill size snaps (no spring movement, wave flat), but
  - the number fades in/out over ~160ms instead of teleporting.
  Repeat with reduced motion off: pill springs and fades exactly as before.
- **Done when**: build passes and the reduced-motion check shows a fade with
  no size/wave movement, while normal motion is unchanged.
