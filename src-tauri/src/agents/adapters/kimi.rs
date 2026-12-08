//! Kimi Code adapter — unsupported at the permission level.
//!
//! Kimi Code's `PermissionRequest` is observation-only: a hook can watch it but
//! cannot answer it, so Miro must not use `PreToolUse` to fake a decision.
//! Settings shows "unsupported" and nothing is wired.

use serde_json::Value;

use crate::agents::adapters::{AgentAdapter, Capability};

pub struct KimiAdapter;

impl AgentAdapter for KimiAdapter {
    fn id(&self) -> &'static str {
        "kimi"
    }
    fn name(&self) -> &'static str {
        "Kimi Code"
    }
    fn initials(&self) -> &'static str {
        "KC"
    }

    fn parse(&self, _event: &Value) -> Option<Value> {
        // Never answer: PermissionRequest is observation-only.
        None
    }

    fn render(&self, _decision: &Value) -> Option<String> {
        None
    }

    fn capability(&self) -> Capability {
        Capability::Unsupported
    }
}
