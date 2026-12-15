use serde::Serialize;

/// Hover-intent guard: a quick mouse pass over the sliver (reaching a tab
/// underneath) never rises the notch; a deliberate pause does.
pub const HOVER_INTENT_MS: u64 = 120;
/// Expanded → collapsed grace after the mouse leaves.
pub const COLLAPSE_DELAY_MS: u64 = 300;
/// Collapsed → sliver rest after the mouse has been gone.
pub const HIDE_DELAY_MS: u64 = 800;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NotchPhase {
    /// The 4px resting sliver at the top edge.
    Sliver,
    /// Risen 160×38 pill with ring, clock and visualizer.
    Collapsed,
    /// The full 400×210 island.
    Expanded,
    /// Fully off the screen: fullscreen apps, or the Ctrl+Alt+N escape hatch.
    Hidden,
}

impl Default for NotchPhase {
    fn default() -> Self {
        Self::Sliver
    }
}

/// The phase machine. Every phase entry starts its own clock, so the leave
/// path reads exactly as specified: expanded holds 300 ms after the mouse
/// leaves, then the risen pill holds 800 ms before sinking to the sliver.
/// The mouse coming back at any point resets the clock it is inside.
pub struct HoverTracker {
    phase: NotchPhase,
    inside: bool,
    since_ms: u64,
    hide_delay_ms: u64,
}

impl HoverTracker {
    pub fn new() -> Self {
        Self {
            phase: NotchPhase::Sliver,
            inside: false,
            since_ms: 0,
            hide_delay_ms: HIDE_DELAY_MS,
        }
    }

    pub fn phase(&self) -> NotchPhase {
        self.phase
    }

    /// The collapsed → sliver rest, overridden by the Settings control.
    /// Clamped so a bad value can never pin the pill open.
    pub fn set_hide_delay(&mut self, ms: u64) {
        self.hide_delay_ms = ms.clamp(200, 5_000);
    }

    pub fn reset(&mut self) {
        self.phase = NotchPhase::Sliver;
        self.inside = false;
        self.since_ms = 0;
    }

    /// A click or an external request can force a phase; the machine keeps
    /// running from there.
    pub fn force(&mut self, phase: NotchPhase, now_ms: u64) {
        if phase != self.phase {
            self.phase = phase;
            self.since_ms = now_ms;
        }
    }

    pub fn step(&mut self, inside: bool, now_ms: u64) -> NotchPhase {
        if self.phase == NotchPhase::Hidden {
            return self.phase;
        }

        if inside != self.inside {
            self.inside = inside;
            self.since_ms = now_ms;
        }

        let elapsed = now_ms.saturating_sub(self.since_ms);
        let next = match self.phase {
            NotchPhase::Sliver => {
                if inside && elapsed >= HOVER_INTENT_MS {
                    NotchPhase::Collapsed
                } else {
                    self.phase
                }
            }
            NotchPhase::Collapsed => {
                if inside {
                    if elapsed >= HOVER_INTENT_MS {
                        NotchPhase::Expanded
                    } else {
                        self.phase
                    }
                } else if elapsed >= self.hide_delay_ms {
                    NotchPhase::Sliver
                } else {
                    self.phase
                }
            }
            NotchPhase::Expanded => {
                if inside {
                    self.phase
                } else if elapsed >= COLLAPSE_DELAY_MS {
                    NotchPhase::Collapsed
                } else {
                    self.phase
                }
            }
            NotchPhase::Hidden => self.phase,
        };

        if next != self.phase {
            self.phase = next;
            self.since_ms = now_ms;
        }
        self.phase
    }
}

#[cfg(test)]
mod tests {
    use super::{COLLAPSE_DELAY_MS, HIDE_DELAY_MS, HOVER_INTENT_MS, HoverTracker, NotchPhase};

    #[test]
    fn a_quick_pass_never_rises_the_sliver() {
        let mut tracker = HoverTracker::new();

        assert_eq!(tracker.step(true, 0), NotchPhase::Sliver);
        assert_eq!(tracker.step(false, 80), NotchPhase::Sliver);
        assert_eq!(tracker.step(true, 90), NotchPhase::Sliver);
        assert_eq!(tracker.step(false, 110), NotchPhase::Sliver);
    }

    #[test]
    fn a_deliberate_hover_rises_then_expands() {
        let mut tracker = HoverTracker::new();

        assert_eq!(tracker.step(true, 0), NotchPhase::Sliver);
        assert_eq!(tracker.step(true, HOVER_INTENT_MS), NotchPhase::Collapsed);
        assert_eq!(
            tracker.step(true, HOVER_INTENT_MS * 2),
            NotchPhase::Expanded
        );
    }

    #[test]
    fn leaving_expanded_collapses_then_sinks_to_the_sliver() {
        let mut tracker = HoverTracker::new();
        tracker.step(true, 0);
        tracker.step(true, HOVER_INTENT_MS);
        tracker.step(true, HOVER_INTENT_MS * 2);
        assert_eq!(tracker.phase(), NotchPhase::Expanded);

        let leave = HOVER_INTENT_MS * 2 + 10;
        assert_eq!(tracker.step(false, leave), NotchPhase::Expanded);
        assert_eq!(
            tracker.step(false, leave + COLLAPSE_DELAY_MS),
            NotchPhase::Collapsed
        );
        assert_eq!(
            tracker.step(false, leave + COLLAPSE_DELAY_MS + HIDE_DELAY_MS),
            NotchPhase::Sliver
        );
    }

    #[test]
    fn returning_cancels_the_sinks() {
        let mut tracker = HoverTracker::new();
        tracker.step(true, 0);
        tracker.step(true, HOVER_INTENT_MS);
        tracker.step(true, HOVER_INTENT_MS * 2);

        let leave = HOVER_INTENT_MS * 2 + 10;
        tracker.step(false, leave);
        tracker.step(false, leave + COLLAPSE_DELAY_MS);
        assert_eq!(tracker.phase(), NotchPhase::Collapsed);
        tracker.step(true, leave + COLLAPSE_DELAY_MS + 100);
        assert_eq!(
            tracker.step(true, leave + COLLAPSE_DELAY_MS + 100 + HOVER_INTENT_MS),
            NotchPhase::Expanded
        );
    }

    #[test]
    fn a_brief_hover_that_never_expands_still_sinks_after_the_hide_delay() {
        let mut tracker = HoverTracker::new();
        tracker.step(true, 0);
        assert_eq!(tracker.step(true, HOVER_INTENT_MS), NotchPhase::Collapsed);
        tracker.step(false, HOVER_INTENT_MS + 10);
        assert_eq!(
            tracker.step(false, HOVER_INTENT_MS + 10 + HIDE_DELAY_MS),
            NotchPhase::Sliver
        );
    }

    #[test]
    fn the_hide_delay_follows_the_preference() {
        let mut tracker = HoverTracker::new();
        tracker.set_hide_delay(300);
        tracker.step(true, 0);
        tracker.step(true, HOVER_INTENT_MS);
        tracker.step(false, HOVER_INTENT_MS + 10);
        assert_eq!(
            tracker.step(false, HOVER_INTENT_MS + 10 + 300),
            NotchPhase::Sliver
        );
    }

    #[test]
    fn force_expands_from_a_click_and_the_machine_resumes() {
        let mut tracker = HoverTracker::new();
        assert_eq!(tracker.step(true, 0), NotchPhase::Sliver);
        assert_eq!(tracker.step(true, 10), NotchPhase::Sliver);

        tracker.force(NotchPhase::Expanded, 20);
        assert_eq!(tracker.phase(), NotchPhase::Expanded);
        tracker.step(false, 40);
        assert_eq!(
            tracker.step(false, 40 + COLLAPSE_DELAY_MS),
            NotchPhase::Collapsed
        );
    }

    #[test]
    fn reset_returns_to_the_resting_sliver() {
        let mut tracker = HoverTracker::new();
        tracker.step(true, 0);
        tracker.step(true, HOVER_INTENT_MS * 2);
        tracker.reset();

        assert_eq!(tracker.phase(), NotchPhase::Sliver);
        assert_eq!(tracker.step(false, 1000), NotchPhase::Sliver);
        // Re-entering starts its own intent clock.
        assert_eq!(tracker.step(true, 1000), NotchPhase::Sliver);
        assert_eq!(
            tracker.step(true, 1000 + HOVER_INTENT_MS),
            NotchPhase::Collapsed
        );
    }
}
