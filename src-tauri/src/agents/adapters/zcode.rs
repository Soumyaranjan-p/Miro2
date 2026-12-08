//! ZCode adapter.
//!
//! Docs: <https://zcode.z.ai/en/docs/hooks> (event `PermissionRequest`).
//! Contract: <https://github.com/zai-org/ZCode/blob/main/docs/hooks-runtime-contract.md>
//! ZCode's stdin keeps both camelCase (`hookEventName`, `toolName`,
//! `toolInput`) and Claude-compatible snake_case fields.

use serde_json::{json, Value};

use crate::agents::adapters::{self, AgentAdapter};

const ZCODE_TOOLS: &[&str] = &[
    "Bash",
    "Shell",
    "Exec",
    "exec",
    "unified_exec",
    "apply_patch",
    "Edit",
    "Write",
    "MultiEdit",
    "WebFetch",
    "Agent",
];

pub struct ZcodeAdapter;

impl AgentAdapter for ZcodeAdapter {
    fn id(&self) -> &'static str {
        "zcode"
    }
    fn name(&self) -> &'static str {
        "ZCode"
    }
    fn initials(&self) -> &'static str {
        "ZC"
    }

    fn parse(&self, event: &Value) -> Option<Value> {
        let event_name = non_empty(adapters::text(event, "hook_event_name"))
            .or_else(|| non_empty(adapters::text(event, "hookEventName")))?;
        if event_name != "PermissionRequest" {
            return None;
        }
        let tool = non_empty(adapters::text(event, "tool_name"))
            .or_else(|| non_empty(adapters::text(event, "toolName")))
            .unwrap_or_default();
        if !ZCODE_TOOLS.iter().any(|known| known == &tool) && !tool.starts_with("mcp__") {
            return None;
        }
        let mode = non_empty(adapters::text(event, "permission_mode"))
            .or_else(|| non_empty(adapters::text(event, "mode")));
        if let Some(mode) = mode {
            if adapters::self_deciding(mode) && !adapters::is_write_tool(&tool) {
                return None;
            }
        }

        let project = adapters::project_of(event);
        let input = event
            .get("tool_input")
            .or_else(|| event.get("toolInput"))
            .cloned()
            .unwrap_or_else(|| json!({}));
        let request = adapters::describe(
            &tool,
            &adapters::command_of(&tool, &input),
            adapters::is_write_tool(&tool),
            &project,
        );
        Some(adapters::finish_request(
            request,
            self.name(),
            self.initials(),
            &project,
            &tool,
        ))
    }

    fn render(&self, decision: &Value) -> Option<String> {
        match decision.get("action").and_then(Value::as_str) {
            Some("allow") => Some(
                json!({
                    "hookSpecificOutput": {
                        "hookEventName": "PermissionRequest",
                        "decision": { "behavior": "allow" }
                    }
                })
                .to_string(),
            ),
            Some("deny") => Some(
                json!({
                    "hookSpecificOutput": {
                        "hookEventName": "PermissionRequest",
                        "decision": { "behavior": "deny", "message": "Denied in Miro" }
                    }
                })
                .to_string(),
            ),
            _ => None,
        }
    }
}

fn non_empty(value: &str) -> Option<&str> {
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}
