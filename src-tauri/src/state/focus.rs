//! Deep work persistence: today's completed sessions and the last chosen
//! session length, so the presets come back where the user left them.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FocusPersist {
    /// Focus sessions finished today (breaks do not count).
    pub completed_today: u32,
    /// Local date the counter belongs to, as `YYYY-MM-DD`.
    pub day: String,
    /// The last chosen focus length, in minutes.
    pub minutes: u32,
}

impl Default for FocusPersist {
    fn default() -> Self {
        Self {
            completed_today: 0,
            day: String::new(),
            minutes: 25,
        }
    }
}
