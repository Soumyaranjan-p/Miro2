//! opencode adapter.
//!
//! opencode has no stdin/stdout hook: its plugin answers the `permission.ask`
//! hook (1.19.6) or the `permission.asked` event. The live plugin lives in
//! `integrations/opencode/agent-requests.ts`; this adapter models the same
//! evaluate event so the decision logic is covered by fixture tests offline.
//!
//! Docs: <https://opencode.ai/docs/plugins/> and
//! <https://opencode.ai/docs/permissions/>

use serde_json::{json, Value};

use crate::agents::adapters::{self, AgentAdapter};

pub struct OpencodeAdapter;

impl AgentAdapter for OpencodeAdapter {
    fn id(&self) -> &'static str {
        "opencode"
    }
    fn name(&self) -> &'static str {
        "opencode"
    }
    fn initials(&self) -> &'static str {
        "OC"
    }

    /// The evaluate event only reaches the card when opencode would ask
    /// (`effect == "ask"`).
    fn parse(&self, event: &Value) -> Option<Value> {
        if adapters::text(event, "effect") != "ask" {
            return None;
        }
        let action = adapters::text(event, "action");
        if action.is_empty() {
            return None;
        }
        let resources: Vec<String> = event
            .get("resources")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let where_ = adapters::text(event, "directory");
        let project = if where_.is_empty() {
            std::env::current_dir()
                .map(|dir| dir.display().to_string())
                .unwrap_or_default()
        } else {
            where_.to_string()
        };
        let command = std::iter::once(action.to_string())
            .chain(resources.iter().cloned())
            .collect::<Vec<_>>()
            .join(" ");
        let is_edit = matches!(action, "edit" | "write");
        let request = adapters::describe(action, &command, is_edit, &project);
        Some(adapters::finish_request(
            request,
            self.name(),
            self.initials(),
            &project,
            action,
        ))
    }

    fn render(&self, decision: &Value) -> Option<String> {
        match decision.get("action").and_then(Value::as_str) {
            Some("allow") => Some(json!({ "effect": "allow" }).to_string()),
            Some("deny") => Some(
                json!({ "effect": "deny", "message": "Denied in Miro" }).to_string(),
            ),
            _ => None,
        }
    }
}
