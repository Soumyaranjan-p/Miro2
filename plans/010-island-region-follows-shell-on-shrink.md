# 010 — Make the native clip follow the shell on shrink

- **Status**: DONE
- **Commit**: c35e9c7
- **Severity**: HIGH
- **Category**: Interruptibility, Easing & duration
- **Estimated scope**: 2 files, ~80 lines

## Problem

The shell springs from 420x190 to 160x38 to 160x4. The frontend phase event
fires at the start of the shrink. Rust applies the new region at once. So a
190px-tall webview is clipped to a 38px rect while the CSS spring is still
tall. The lower part of the sprite is cut at the new rect edge in the first
frame. Then the spring animates inside the small rect. To the user this
reads as a cut or a snap. It is the main reason the collapse feels weird.

`src-tauri/src/app/notch.rs:503-512`:

```rust
fn apply_phase(
    window: &WebviewWindow,
    phase: NotchPhase,
    hud: bool,
) -> tauri::Result<()> {
    if phase == NotchPhase::Hidden {
        return Ok(());
    }
    place(window, phase, hud)
}
```

`src-tauri/src/app/notch.rs:560` derives the new rect from the target phase:

```rust
let (shell_width, shell_height) = dimensions(phase, hud);
```

`src-tauri/src/app/notch.rs:489` shows the three resting sizes:

```rust
NotchPhase::Sliver => (SLIVER_WIDTH, SLIVER_HEIGHT),       // 160x4
NotchPhase::Expanded => (EXPANDED_WIDTH, card_height()...), // 420x190+
NotchPhase::Collapsed => (COLLAPSED_WIDTH, COLLAPSED_HEIGHT), // 160x38
```

Grow is safe: the large rect is applied first, then the CSS grows inside it.
Shrink is not safe: the small rect is applied first, then the CSS shrinks
inside it. `LAST_REGION` at line 544 already prevents reapplying an unchanged
rect, so the final small rect can safely wait until the spring settles.

## Target

Keep the old region while the shell shrinks. Apply the phase region only
when the shell has settled near the target. The frontend already reports
settle: resting spring has value within 0.0015 of target and velocity below
0.03 in `src/motion/spring.ts:28-31`. Rust has no view of `--r` or `--e`, so
this plan adds a narrow settle signal that names the live shell size.

Use this region rule after each phase publish:

- Grow (target rect larger than current region in either axis): apply target
  rect at once. This is current behavior.
- Shrink: keep the current region. Only after settle, apply target rect.
- Equal size: keep current no-op path.

This creates a short window where the native hit area is larger than the
visible pill. That is safe here: the pill is at the top edge, the extra area
is transparent, and the next tick's `cursor_inside` still uses the phase rect
in Rust, not the region rect. Do not add new hover padding.

Settle signal contract:

- Add a Tauri command `notch_shell_settled(width, height)` in
  `src-tauri/src/ipc/commands.rs` next to `notch_flash`. It stores the size
  in `NotchRuntime` (atomic or mutex near `LAST_REGION` style state) and
  wakes the notch thread state read on the next tick. Exact numbers come from
  the shell computed size, rounded to whole CSS px, clamped to
  `0..=1950` wide and `0..=1200` tall. Width/height are logical px.
- Add one shared function in `src/notch/Notch.tsx` that reads the shell
  element `getBoundingClientRect()` after `--r` and `--e` settle to their
  targets. Call it from the existing spring `apply` callbacks only when the
  value equals the target rounded to the spring rest distance of 0.0015.
  Do not call it every frame. Do not add a polling timer.
- Rust: when a settle size arrives and the current region is larger than the
  phase target, apply the phase rect through the existing
  `apply_region_if_changed` path. When settle size is still larger than the
  target by more than 2px in either axis, keep waiting. This handles card
  height changes inside Expanded.

If the settle signal never arrives (webview reload, preview mode), the
region must not stay large forever. Add a 600ms fallback in the notch tick:
if a shrink pending deadline passes with no settle, apply the phase rect.
600ms is 2.4x the island spring response of 0.25s. Copy the exact constant
name pattern from the file: `REGION_SETTLE_FALLBACK_MS: u64 = 600`.

## Repo conventions to follow

- Phase flow already goes frontend to Rust with `notch_flash` in
  `src-tauri/src/ipc/commands.rs` and `notchFlash` in `src/ipc/client.ts`.
  Copy that exact shape for the settle command. The browser preview is a
  no-op outside Tauri.
- Rust tick is 60ms (`TICK_MS`). Poll settle state on the tick, do not add a
  second thread.
- Region changes already dedupe with `LAST_REGION` (`notch.rs:544`). Reuse
  `apply_region_if_changed`. Do not call `apply_region` direct.
- Spring rest values are exact in `src/motion/spring.ts:28-30`:
  `REST_DISTANCE = 0.0015`, `REST_VELOCITY = 0.03`.

## Steps

1. Rust `src-tauri/src/app/notch.rs`:
   - Add `REGION_SETTLE_FALLBACK_MS: u64 = 600`.
   - Add settle state to `NotchRuntime`: last reported shell size plus the
     tick time it arrived. Follow the local mutex/atomic pattern already used
     for runtime state in this file. Expose `report_shell_settled(w, h)` and
     `shell_settled()` getters.
   - In `apply_phase`, compute current region from `LAST_REGION` and target
     from `dimensions(phase, hud)`. If target is smaller in either axis and
     larger than sliver fallback, record a pending shrink with deadline
     `now + 600ms` and return without applying. In all other cases call
     `place` as today.
   - In the main loop after the phase step, if a shrink is pending: if the
     reported settled size is within 2px of target in both axes, call
     `place` and clear pending. Else if `now_ms` passes the deadline, call
     `place` and clear pending. Else do nothing.
   - Hidden still returns early. No region work for Hidden.
2. Rust command: add `notch_shell_settled` in
   `src-tauri/src/ipc/commands.rs`, register it in `src-tauri/src/lib.rs`
   beside `notch_flash`. Clamp width 0..=1950, height 0..=1200.
3. Frontend client: add `notchShellSettled(widthPx, heightPx)` in
   `src/ipc/client.ts` beside `notchFlash`. No-op outside Tauri.
4. Frontend `src/notch/Notch.tsx`: in `applyRise` and `applyExpand`, after
   setting the CSS var, check whether this spring value is at its current
   target (within 0.0015) and the other spring is also at its target. If both
   are at target, read the shell rect once and call
   `notchShellSettled(round(width), round(height))`. Keep a ref of the last
   reported size to avoid duplicate calls for the same rest size. Do not add
   timers, rAF loops, or listeners.
5. Run `cargo check` in `src-tauri`, then `npm run build`.
6. The existing phase tests in `notch.rs` (dimensions at lines 762-801)
   must still pass. Add one test for the shrink decision helper if you
   extract one; keep it in the same `#[cfg(test)]` module.

## Boundaries

- Do NOT change `dimensions()`, phase sizes, hover delays, or spring presets.
- Do NOT touch layer fades (plan 009) or row easings (plan 011).
- Do NOT resize the native window. Fixed-size window stays.
- Do NOT make the shell use `transform: scale()` instead of width/height
  springs. Plans README rejects this on purpose.
- Do NOT apply the region every frame during the spring. Settle-only.
- If `LAST_REGION` does not match the cited code, STOP and report.

## Verification

- **Mechanical**: `cargo check` exit 0; `cargo test` in `src-tauri` passes;
  `npm run build` passes (tsc + vite), exit 0.
- **Feel check**: run `npm run tauri dev`:
  - Expand, then move away. The island shrinks to the pill in one smooth
    motion. No hard cut line at 38px in the first frame.
  - Leave the pill. It sinks to the 4px sliver with no clip snap.
  - Click straight from Sliver to Expanded. It still grows inside the wide
    clip with no empty frame.
  - Volume flash: pill rises, region widens, HUD is not clipped.
  - DevTools Animations at 10% speed: region changes only after `--r`/`--e`
    reach rest, about 250ms after the phase flip on shrink.
  - Block the settle command (rename it) and confirm the 600ms fallback
    still applies the small rect. Restore it after.
- **Done when**: grow and shrink both show the whole sprite for the full
  spring, and the resting rects are unchanged.
