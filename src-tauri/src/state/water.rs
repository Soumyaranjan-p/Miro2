//! Water intake persistence and the mapping to the frontend's `WaterState`.
//! The goal is user-defined — nothing here applies a default silently; an
//! absent goal stays absent until the user sets one.

use serde::{Deserialize, Serialize};

use crate::ipc::types::{WaterEntry, WaterState};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WaterPersist {
    /// `None` = the user has not picked a goal yet. The UI answers with the
    /// goal prompt, never with a silent default.
    pub goal_ml: Option<u32>,
    /// The bottle the quick-add and the big button pour.
    pub bottle_ml: u32,
    pub today_ml: u32,
    /// Local date the `today_*` numbers belong to, as `YYYY-MM-DD`.
    pub day: String,
    pub entries: Vec<WaterEntry>,
}

impl Default for WaterPersist {
    fn default() -> Self {
        Self {
            goal_ml: None,
            bottle_ml: 250,
            today_ml: 0,
            day: String::new(),
            entries: Vec::new(),
        }
    }
}

/// The wire shape the frontend renders. `goal_ml` stays `None` until the user
/// sets it.
pub fn water_state(persist: &WaterPersist) -> WaterState {
    WaterState {
        goal_ml: persist.goal_ml,
        bottle_ml: persist.bottle_ml,
        today_ml: persist.today_ml,
        entries: persist.entries.clone(),
        active_from: String::from("08:00"),
        active_to: String::from("22:00"),
    }
}
