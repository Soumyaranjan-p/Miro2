/**
 * Island machine constants — the one place to tweak timing and geometry of
 * the states. The Rust side mirrors these in `src-tauri/src/app/hover.rs`
 * (HOVER_INTENT_MS / COLLAPSE_DELAY_MS / HIDE_DELAY_MS) and
 * `src-tauri/src/app/notch.rs` (SLIVER_HEIGHT, HOVER_PADDING); keep the
 * pairs in sync.
 */
export const ISLAND_CONFIG = {
  /** Resting sliver height in px — a thin black line at the top edge. */
  hiddenHeight: 4,
  /** Invisible hover zone past the sliver, in px on every side. */
  hoverZoneHeight: 8,
  /** A deliberate pause before the sliver rises; a quick pass never does. */
  hoverIntentDelay: 120,
  /** Expanded → collapsed grace after the mouse leaves. */
  collapseDelay: 300,
  /** Collapsed → sliver rest after the mouse has been gone. */
  hideDelay: 800,
  /** Rise morph duration, ms (spring; see springPresets.island). */
  riseDuration: 250,
} as const;

export type IslandConfig = typeof ISLAND_CONFIG;
