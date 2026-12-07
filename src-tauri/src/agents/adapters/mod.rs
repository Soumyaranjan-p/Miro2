//! One adapter per coding agent. The core (pipe, hook runner, install) never
//! knows an agent's schema: it asks the adapter to parse input into a generic
//! request and to render a generic decision back into that agent's shape.

use serde_json::{json, Value};

pub mod claude;

pub trait AgentAdapter {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    fn initials(&self) -> &'static str;
    /// Parse the agent's hook payload. Return `None` to skip (the agent
    /// decides itself, or the tool isn't one we watch).
    fn parse(&self, event: &Value) -> Option<Value>;
    /// Render a decision into this agent's stdout schema. `None` means
    /// "no decision" -> print nothing, exit 0.
    fn render(&self, decision: &Value) -> Option<String>;
}

pub fn adapter_for(agent: &str) -> Option<Box<dyn AgentAdapter>> {
    match agent {
        "claude" => Some(Box::new(claude::ClaudeAdapter)),
        _ => None,
    }
}

/// Tools worth asking about, shared helpers.
pub fn is_write_tool(tool: &str) -> bool {
    matches!(
        tool,
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" | "apply_patch"
    )
}

pub fn self_deciding(mode: &str) -> bool {
    matches!(
        mode,
        "bypassPermissions" | "plan" | "auto" | "dontAsk" | "acceptEdits"
    )
}

pub fn command_of(tool: &str, input: &Value) -> String {
    for key in ["command", "cmd"] {
        if let Some(value) = input.get(key).and_then(Value::as_str) {
            return value.to_string();
        }
    }
    for key in ["file_path", "path", "notebook_path", "url"] {
        if let Some(value) = input.get(key).and_then(Value::as_str) {
            return format!("{tool} {value}");
        }
    }
    if let Some(url) = input.get("url").and_then(Value::as_str) {
        return url.to_string();
    }
    String::new()
}

pub fn risk_of(command: &str) -> (&'static str, &'static str) {
    const DESTRUCTIVE: &[&str] = &[
        "rm", "rmdir", "del", "drop", "truncate", "reset", "--force", "format",
    ];
    let words: Vec<&str> = command
        .split(|ch: char| !ch.is_alphanumeric() && ch != '-' && ch != '_')
        .filter(|word| !word.is_empty())
        .collect();
    if words
        .iter()
        .any(|word| DESTRUCTIVE.iter().any(|bad| bad.eq_ignore_ascii_case(word)))
    {
        ("high", "Deletes data")
    } else {
        ("mid", "Runs code")
    }
}

pub fn describe(tool: &str, command: &str, is_edit: bool, where_: &str) -> Value {
    if command.is_empty() {
        return json!({
            "prefix": "$",
            "command": tool,
            "ask": format!("Can I run {tool}?"),
            "risk": "mid",
            "riskLabel": if is_edit { "Writes files" } else { "Runs code" },
            "alwaysLabel": format!("Always allow {tool} in this project"),
            "where": where_,
        });
    }
    if command.starts_with("http://") || command.starts_with("https://") {
        return json!({
            "prefix": "open",
            "command": command,
            "ask": format!("Can I fetch {command}?"),
            "risk": "mid",
            "riskLabel": "Fetches a URL",
            "alwaysLabel": "Always allow WebFetch in this project",
            "where": where_,
        });
    }
    let (risk, label) = risk_of(command);
    json!({
        "prefix": "$",
        "command": command,
        "ask": format!("Can I run {command}?"),
        "risk": risk,
        "riskLabel": label,
        "alwaysLabel": "Always allow this command in this project",
        "where": where_,
    })
}

pub fn project_of(event: &Value) -> String {
    let cwd = event.get("cwd").and_then(Value::as_str).unwrap_or_default();
    if !cwd.is_empty() {
        return cwd.to_string();
    }
    std::env::current_dir()
        .map(|dir| dir.display().to_string())
        .unwrap_or_default()
}

pub fn text<'a>(event: &'a Value, key: &str) -> &'a str {
    event.get(key).and_then(Value::as_str).unwrap_or_default()
}