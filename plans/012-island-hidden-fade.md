# 012 — Fade the notch out to Hidden and back in

- **Status**: DONE
- **Commit**: c35e9c7
- **Severity**: LOW
- **Category**: Missed opportunity, Interruptibility
- **Estimated scope**: 2 files, ~40 lines

## Problem

Hidden is an instant pop. `src/notch/Notch.tsx:75` returns null when the
phase is Hidden. Rust hides the window at the same tick and publishes
Hidden. On return, Rust shows the window and publishes Sliver in the same
tick. The 4px sliver just appears. No fade explains the change.

This is rare (fullscreen enter/leave, Ctrl+Alt+N). It is not the main path.
But a pop reads as a glitch, not a deliberate disappear. AUDIT.md section 8:
state changes that teleport where a brief transition would prevent a
jarring change are a finding.

Cited code:

```tsx
// src/notch/Notch.tsx:75 - current
if (phase === "hidden") return null;
```

```rust
// src-tauri/src/app/notch.rs:317-324 - current (hotkey path)
visibility = Visibility::HiddenByHotkey;
tracker.reset();
let _ = window.hide();
publish(&window, &runtime, NotchPhase::Hidden);
```

```rust
// src-tauri/src/app/notch.rs:352-356 - current (fullscreen leave)
tracker.reset();
let _ = place(&window, NotchPhase::Sliver, false);
let _ = window.show();
publish(&window, &runtime, NotchPhase::Sliver);
```

## Target

Keep Hidden as a true off state. The fade only covers the shell edge.

- On hide: fade `--r` and `--e` targets to 0 and keep the shell mounted for
  120ms at Sliver size, opacity animating via the springs. Then hide the
  window and publish Hidden. Total perceived time: about 120ms.
- On show: show the window at Sliver, publish Sliver, and let the springs
  rise from 0. The sliver fades in with the spring. No extra timer.
- Reduced motion: springs already snap (`useSpringDriver` applies target
  at once). The 120ms hold collapses to one tick. No special case needed.

Do not animate the webview window itself. A window-level fade would need a
new fade API and would fade the transparent surface too. Shell-only fade
is one value change in an existing system.

Exact contract:

- Frontend: when `phase === "hidden"`, render the shell with springs at 0
  and `data-phase="hidden"` for one frame, then unmount. Implement with a
  local `leaving` state: on phase becoming hidden, set leaving=true and a
 true values to 0. `r` and `e` targets are already computed from phase in
  `src/notch/Notch.tsx:33-41`:

```tsx
const risen = phase === "collapsed" || phase === "expanded";
const bindRise = useSpringDriver(risen ? 1 : 0, springPresets.island, applyRise, 0);
const bindExpand = useSpringDriver(phase === "expanded" ? 1 : 0, springPresets.island, applyExpand, 0);
```

With phase hidden, risen is false and expand target is 0. The springs
already animate to the sliver values. The only missing piece is mount
lifetime. Keep the shell mounted until springs rest, then return null.

- Rust: delay `window.hide()` by one tick sequence. Simplest safe form:
  publish Hidden to the frontend immediately (front springs go to 0 now),
  set `visibility = HiddenBy...`, but defer the OS `window.hide()` call to
  the next tick where `now_ms >= hide_at_ms` where
  `hide_at_ms = now_ms + 120`. The region stays at the Sliver rect during
  the delay. Cursor-over checks use phase rects, so a 120ms stale hit area
  at the top edge is safe.

- On show: current code already places Sliver, shows, then publishes.
  Keep that order. The springs start from 0 because the component was
  unmounted or at rest. No change needed on show except confirming the
  frontend mounts fresh at spring value 0. `useSpringDriver` initial is 0
  in Notch.tsx, so this already holds. State this in verification, do not
  add code for show.

## Repo conventions to follow

- Spring targets derive from phase in `src/notch/Notch.tsx:33-41`. Do not
  add a second opacity variable or a CSS keyframe. Reuse `--r`/`--e`.
- Rust tick loop already has `now_ms` and `Instant` patterns (flash
  deadlines in `NotchRuntime::flash`, `notch.rs:189`). Copy that pattern
  for the deferred hide. Do not add a new thread or a sleep.
- AUDIT.md section 6: reduced motion means fewer and gentler animations,
  not zero. Snapping is correct here because springs already snap.

## Steps

1. Frontend `src/notch/Notch.tsx`:
   - Remove `if (phase === "hidden") return null;`
   - Add a `hiddenGone` state, initially false. Effect: when phase is
     hidden and not already gone, set a 120ms timeout that sets
     hiddenGone=true. When phase is not hidden, set hiddenGone=false and
     clear the timeout.
   - Render `null` only when `phase === "hidden" && hiddenGone`. Otherwise
     render the shell. The `data-phase` attribute already takes the phase
     value, so hidden renders at sliver size with springs at 0.
   - Reduced motion: the timeout still fires at 120ms. To keep it instant,
     read `prefersReducedMotion()` from `src/motion/spring.ts` and use 1ms
     when true. Import it.
2. Rust `src-tauri/src/app/notch.rs`:
   - Add `HIDE_FADE_MS: u64 = 120` beside `TICK_MS` (line 49).
   - Add `hide_at_ms: Option<u64>` to the run loop state, near
     `last_flash`.
   - Where the code sets a hidden visibility and calls `window.hide()`
     (hotkey off around line 317, fullscreen enter around line 365):
     replace `let _ = window.hide();` with setting
     `hide_at_ms = Some(now_ms + HIDE_FADE_MS)` and clear it there. Keep
     `publish(..., Hidden)` at once so the frontend springs start now.
     Keep `tracker.reset()` as is.
   - At the top of the loop after `now_ms` is computed: if
     `hide_at_ms` is Some and `now_ms >= hide_at_ms.unwrap()`, call
     `window.hide()`, clear `hide_at_ms`, and `continue` is NOT needed:
     just guard the rest of the tick with the existing visibility checks,
     which already skip hover work while hidden. If visibility returns to
     Shown before the deadline (hotkey toggled fast), clear `hide_at_ms`
     without hiding. Add that clear in the two show paths (hotkey back on
     around line 322, fullscreen leave around line 354).
3. Run `cargo check` in `src-tauri`, then `npm run build`.

## Boundaries

- Do NOT change what Hidden means. No peek, no dot, no edge glow.
- Do NOT touch layer fades (009), region shrink (010), or row curves (011).
- Do NOT add a window opacity API, a CSS keyframe, or a new token.
- Do NOT change the fullscreen or hotkey detection logic. Only the OS hide
  call moves by 120ms.
- If the cited hide lines have moved, STOP and report the new line numbers.

## Verification

- **Mechanical**: `cargo check` exit 0; `npm run build` passes, exit 0.
- **Feel check**: run `npm run tauri dev`:
  - Press Ctrl+Alt+N. The pill sinks to the sliver line and fades. It does
    not pop off in one frame.
  - Press it again. The sliver rises in. No flash of full content.
  - Open a fullscreen video and exit it. Hide and show both ease. The
    notch never covers the video controls during the 120ms.
  - Spam Ctrl+Alt+N fast. No stuck hidden window, no stuck visible sliver.
  - Reduced motion on: hide and show are instant.
- **Done when**: hide has a visible short settle and show has no pop, with
  zero change to resting states.
