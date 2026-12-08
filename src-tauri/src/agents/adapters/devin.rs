//! Devin adapter — project-level only.
//!
//! Devin has no permission-level user hook we can answer, so Miro can only
//! offer a project-scoped integration. Nothing is wired automatically and the
//! Settings row reads "limited".

use serde_json::Value;

use crate::agents::adapters::{AgentAdapter, Capability};

pub struct DevinAdapter;

impl AgentAdapter for DevinAdapter {
    fn id(&self) -> &'static str {
        "devin"
    }
    fn name(&self) -> &'static str {
        "Devin"
    }
    fn initials(&self) -> &'static str {
        "DV"
    }

    fn parse(&self, _event: &Value) -> Option<Value> {
        // Project-level integration only: the user adds it per repository.
        None
    }

    fn render(&self, _decision: &Value) -> Option<String> {
        None
    }

    fn capability(&self) -> Capability {
        Capability::Limited
    }
}
