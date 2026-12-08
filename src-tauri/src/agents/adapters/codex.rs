//! Codex CLI adapter.
//!
//! Docs: <https://developers.openai.com/codex/hooks> (event `PermissionRequest`,
//! output `hookSpecificOutput.decision.behavior`).
//! Schema: <https://github.com/openai/codex/blob/main/codex-rs/hooks/schema/generated/permission-request.command.output.schema.json>

use serde_json::{json, Value};

use crate::agents::adapters::{self, AgentAdapter};

const CODEX_TOOLS: &[&str] = &[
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
];

pub struct CodexAdapter;

impl AgentAdapter for CodexAdapter {
    fn id(&self) -> &'static str {
        "codex"
    }
    fn name(&self) -> &'static str {
        "Codex"
    }
    fn initials(&self) -> &'static str {
        "CX"
    }

    fn parse(&self, event: &Value) -> Option<Value> {
        if adapters::text(event, "hook_event_name") != "PermissionRequest" {
            return None;
        }
        let tool = adapters::text(event, "tool_name");
        if !CODEX_TOOLS.iter().any(|known| known == &tool) && !tool.starts_with("mcp__") {
            return None;
        }
        let mode = adapters::text(event, "permission_mode");
        if adapters::self_deciding(mode) && !adapters::is_write_tool(tool) {
            return None;
        }

        let project = adapters::project_of(event);
        let input = event.get("tool_input").cloned().unwrap_or_else(|| json!({}));
        let request = adapters::describe(
            tool,
            &adapters::command_of(tool, &input),
            adapters::is_write_tool(tool),
            &project,
        );
        Some(adapters::finish_request(
            request,
            self.name(),
            self.initials(),
            &project,
            tool,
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
