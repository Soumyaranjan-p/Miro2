# 001 — Gate the volume wave loop to when the HUD is visible

- **Status**: DONE
- **Commit**: 092617a
- **Severity**: HIGH
- **Category**: Performance (AUDIT §5)
- **Estimated scope**: 1 file, ~15 lines

## Problem

`src/notch/VolumeHudFill.tsx:172-186` runs a `requestAnimationFrame` loop for
the lifetime of the component, calling `setT` every frame:

```ts
// src/notch/VolumeHudFill.tsx:172-186 — current
// Time for wave.
const [t, setT] = useState(0);
useEffect(() => {
  if (reduced) {
    setT(0);
    return;
  }
  let raf = 0;
  const loop = () => {
    setT(performance.now() / 1000);
    raf = requestAnimationFrame(loop);
  };
  raf = requestAnimationFrame(loop);
  return () => cancelAnimationFrame(raf);
}, [reduced]);
```

The component is always mounted inside the notch shell, and when closed it
returns `null` at `VolumeHudFill.tsx:245`, but the loop keeps running: a
60fps React state update forever, in an always-on-top desktop webview, for a
wave nobody can see. It also re-renders the whole component (path rebuild,
clip computation) at 60fps while idle.

## Target

The wave loop runs only while the HUD is visible (opening, held open, or
closing), and stops once the open spring reaches 0:

```ts
const waveActive = openSpring.value > 0.001 || openTargetRef.current === 1;
useEffect(() => {
  if (reduced || !waveActive) {
    if (reduced) setT(0);
    return;
  }
  let raf = 0;
  const loop = () => {
    setT(performance.now() / 1000);
    raf = requestAnimationFrame(loop);
  };
  raf = requestAnimationFrame(loop);
  return () => cancelAnimationFrame(raf);
}, [reduced, waveActive]);
```

`waveActive` is derived during render from `openSpring.value` (React state,
changes every spring frame) and `openTargetRef` (set synchronously by
`openTo`). When the closing spring settles at 0, `waveActive` flips false,
the effect cleans up, and the loop stops. When the next volume change calls
`openTo(1)`, the spring's first frame makes `waveActive` true and the loop
resumes. Visual behaviour while visible is unchanged.

## Repo conventions to follow

- Hooks and springs live next to the component (`VolumeHudFill.tsx` local
  `useSpring`, lines 40-108); keep the gate in the existing wave effect, do
  not add a shared utility for this.
- Exemplar: the spring loops in the same file already stop when settled
  (`VolumeHudFill.tsx:82-89`); this plan gives the wave loop the same
  start/stop discipline.

## Steps

1. In `src/notch/VolumeHudFill.tsx`, compute `waveActive` in the render body
   just above the wave effect (after line 170, the timer cleanup effect):
   `const waveActive = openSpring.value > 0.001 || openTargetRef.current === 1;`
2. Change the wave effect guard to `if (reduced || !waveActive)` (keeping
   `if (reduced) setT(0);` inside), and add `waveActive` to the dependency
   array: `[reduced, waveActive]`.
3. Change nothing else: wave math, `t` usage in `topPts` and `surfY`, spring
   configs, and the `return null` closed gate all stay as they are.

## Boundaries

- Do NOT touch the spring engine (`useSpring`, lines 40-108), sizes, liquid
  colours, text rendering, or the Rust side.
- Do NOT add dependencies.
- If the code at the cited lines does not match (drift since 092617a), STOP
  and report instead of improvising.

## Verification

- **Mechanical**: `npm run build` passes (tsc + vite, no errors).
- **Feel check**: run the app preview (`npm run dev`), change the volume and
  confirm:
  - the wave still moves while the pill is open (two screenshots ~500ms
    apart show different wave phase),
  - the pill closes normally and stays gone (no flicker),
  - changing volume again after it closed reopens with the wave moving.
- **Done when**: build passes, wave visibly animates while open in two
  screenshots 500ms apart, and after the pill closes the component renders
  `null` with no further frame updates (code inspection: loop effect cleaned
  up because `waveActive` is false).
