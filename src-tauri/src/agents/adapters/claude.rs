use serde_json::{json, Value};

use crate::agents::adapters::{self, AgentAdapter};

const CLAUDE_TOOLS: &[&str] = &[
    "Bash", "Edit", "Write", "NotebookEdit", "MultiEdit", "WebFetch",
];

pub struct ClaudeAdapter;

impl AgentAdapter for ClaudeAdapter {
    fn id(&self) -> &'static str {
        "claude"
    }
    fn name(&self) -> &'static str {
        "Claude Code"
    }
    fn initials(&self) -> &'static str {
        "CC"
    }

    fn parse(&self, event: &Value) -> Option<Value> {
        if adapters::text(event, "hook_event_name") != "PermissionRequest" {
            return None;
        }
        let tool = adapters::text(event, "tool_name");
        if !CLAUDE_TOOLS.iter().any(|known| known == &tool) && !tool.starts_with("mcp__") {
            return None;
        }
        let mode = adapters::text(event, "permission_mode");
        if adapters::self_deciding(mode) && !adapters::is_write_tool(tool) {
            return None;
        }

        let project = adapters::project_of(event);
        let input = event.get("tool_input").cloned().unwrap_or_else(|| json!({}));
        let mut request = adapters::describe(tool, &adapters::command_of(tool, &input), adapters::is_write_tool(tool), &project);
        if let Some(map) = request.as_object_mut() {
            map.insert("kind".into(), json!("perm"));
            map.insert("agent".into(), json!(self.name()));
            map.insert("initials".into(), json!(self.initials()));
            map.insert("project".into(), json!(project));
            map.insert("tool".into(), json!(tool));
        }
        Some(request)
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