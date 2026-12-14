# 004 — Fix the volume HUD entrance and exit frames

- **Status**: DONE
- **Commit**: 0d789da
- **Severity**: HIGH (entrance cut), MEDIUM (exit fade, reopen snap), LOW (idle frames)
- **Category**: Easing & duration, Interruptibility, Performance
- **Estimated scope**: 3 files, ~40 lines

## Problem

Measured by replaying the component's own spring integrator and exit curve
at 60fps, not by watching the app (the preview tab was hidden, so its
animation timeline never advanced).

1. **Entrance is a cut, not an arrival.** The pill mounts at full opacity as
   a black 120x24 shape and grows to 210x44. `src/notch/VolumeHudFill.tsx`
   had no opacity of its own, so the black surface lands in one frame. Under
   `prefers-reduced-motion` the spring snaps and the same cut is the only
   motion the HUD has.
2. **The exit fade was invisible on the curve it used.** `opacity` ran on
   `--ease-out-quint` (cubic-bezier(0.22, 1, 0.36, 1)) for 160ms. That curve
   spends 76% of the change in the first 40ms, so the pill hit 0.24 opacity
   at 40ms and 0.10 at 60ms: three visible frames, which reads as a pop.
3. **A reopen mid-exit snapped.** The `transition` lived only on
   `.vhf[data-closing="true"]`. When `openTo()` cleared `closing`, the
   element went back to opacity 1 and no lift with no transition rule, so it
   jumped instead of reversing from its live opacity.
4. **Idle frames after close.** `closeHud()` unmounted the pill, then called
   `openSpring.setTarget(0)`, which ran the spring 1 -> 0 for ~467ms and
   re-rendered an invisible component at 60fps.

The opened shape, the hold, and the fade-plus-lift exit itself are settled
decisions from the earlier pass and were not changed.

## Target

Base state owns the motion, so it runs in both directions:

```css
.vhf {
  animation: vhf-in 160ms var(--ease-fade);
  transition:
    opacity 150ms var(--ease-fade),
    transform 180ms var(--ease-out-quint);
}

@keyframes vhf-in {
  from {
    opacity: 0;
  }
}
```

`--ease-fade: cubic-bezier(0.4, 0, 0.2, 1)`, added next to the other curves
in `src/styles/tokens.css`. At 150ms it holds 0.84 opacity at 20ms, 0.40 at
75ms and 0 at 150ms: a fade the eye can read, while the lift keeps the
strong quint curve.

Reduced motion keeps a fade only:

```css
@media (prefers-reduced-motion: reduce) {
  .vhf {
    animation: vhf-in 120ms linear;
    transition: opacity 120ms linear;
  }
  .vhf[data-closing="true"] {
    transform: translateX(-50%);
  }
}
```

The spring gains a `reset` that jumps and cancels its frame loop:

```ts
const reset = useCallback((value: number) => {
  targetRef.current = value;
  xRef.current = value;
  vRef.current = 0;
  velocityRef.current = 0;
  if (rafRef.current) {
    cancelAnimationFrame(rafRef.current);
    rafRef.current = 0;
  }
  setValue(value);
}, []);
```

`closeHud()` calls `openSpring.reset(0)` in place of `setTarget(0)`.

## Steps

1. `src/styles/tokens.css` — add `--ease-fade` under the motion curves.
2. `src/notch/VolumeHudFill.css` — add `vhf-in`, move the transition to the
   base rule, drop it from the closing rule, update the reduced-motion block.
3. `src/notch/VolumeHudFill.tsx` — add `reset` to `useSpring` and call it on
   close.

## Verification

- **Mechanical**: `npm run build` passes (tsc + vite), exit 0.
- **Feel check** (not done: the preview tab reports
  `document.visibilityState === "hidden"`, so its rAF loop and its
  animations never advance; width stayed at 132px and opacity jumped
  straight to its target):
  - Run `npm run tauri dev`, hold a volume key, and confirm the pill fades
    in as it grows instead of appearing as a black bar.
  - Release and let it close: the fade should be readable over roughly
    150ms, not two frames. Watch at 10% speed in the Animations panel.
  - Press a volume key during the exit: the pill should come back without a
    jump in opacity.
  - Turn on reduced motion (Rendering panel): the pill should fade with no
    lift and no growth animation.

## Not touched

- Spring constants (k=260, c=22, 4.7% overshoot, 467ms settle). The tail is
  0.4px and gives the notch its life.
- The text fade formula, the wave loop, and the exit size hold.
