# 006 — Make the volume rail track the pointer with no lag

- **Status**: DONE
- **Commit**: 0d789da
- **Severity**: MEDIUM
- **Category**: Physicality & origin
- **Estimated scope**: 1 file, 1 line

## Problem

The volume popover's fill runs on a 90ms linear transition. The rail is
dragged (`onPointerDown`, `onPointerMove` in `src/notch/Island.tsx:449-470`),
so the fill is chasing the finger by 90ms on every drag frame. A dragged
control must sit under the pointer: any transition on a value the pointer
owns reads as lag, and the lag grows when several pointer moves arrive in one
frame.

`src/styles/notch.css:841-849` — current:

```css
.vol-fill {
  position: absolute;
  inset: 0 auto 0 0;
  width: 100%;
  border-radius: inherit;
  background: var(--i-text);
  transform: scaleX(var(--p, 0));
  transform-origin: 0 50%;
  transition: transform 90ms linear;
}
```

`--p` is written on every change in `src/notch/Island.tsx`, from the drag, the
wheel and the arrow keys, and the value already arrives smoothed by the OS
volume step. A second smoothing layer on top of it is the lag.

## Target

Drop the transition. The fill is a readout of a value the user is holding.

```css
/* src/styles/notch.css — target */
.vol-fill {
  position: absolute;
  inset: 0 auto 0 0;
  width: 100%;
  border-radius: inherit;
  background: var(--i-text);
  transform: scaleX(var(--p, 0));
  transform-origin: 0 50%;
}
```

Do not replace the transition with a spring, an `ease`, or a shorter
duration. Any duration keeps the lag; the point is 1:1 tracking.

## Repo conventions to follow

`.island-progress-fill` in the same file (`src/styles/notch.css:648-656`) is
the house pattern for a value the user drives: `transform: scaleX(var(--p))`
with `transform-origin: 0 50%` and no transition. The seek bar tracks the
pointer exactly and steps instantly on the arrow keys. The volume rail should
behave the same way.

## Steps

1. `src/styles/notch.css` — in `.vol-fill`, delete the
   `transition: transform 90ms linear;` line. Change nothing else.
2. Run `npm run build`.

## Boundaries

- Do NOT change the markup, `--p`, the wheel step, the arrow-key step, the
  mute behaviour, or the popover's `vol-in` entrance (that one is a real
  entrance and keeps its animation).
- Do NOT add a reduced-motion rule for this: with no transition there is
  nothing to reduce.
- Do NOT touch `.vol-track`, `.vol-rail`, or `.vol-value`.
- If the code at the cited lines does not match the excerpt (drift since
  commit `0d789da`), STOP and report.

## Verification

- **Mechanical**: `npm run build` passes (tsc + vite), exit 0.
- **Feel check**: run `npm run tauri dev`, open the music page, click the
  speaker icon to open the rail, then:
  - Drag from 0 to 100 and back. The white fill must sit exactly under the
    pointer at every moment, with no trailing edge.
  - Drag fast and stop dead. The fill must stop with the pointer.
  - Press ArrowRight three times. The fill and the `%` number move together
    on the same frame, with no glide.
  - In DevTools → Animations, set playback to 10%: no easing remains on the
    fill.
- **Done when**: the fill has no transition and the drag has no visible lag.
