//! One adapter per coding agent. The core (pipe, hook runner, install) never
//! knows an agent's schema: it asks the adapter to parse input into a generic
//! request and to render a generic decision back into that agent's shape.

use serde_json::{json, Value};

pub mod claude;
pub mod codex;
pub mod devin;
pub mod kimi;
pub mod opencode;
pub mod zcode;

/// How much Miro can do with an agent at the permission level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capability {
    /// A native permission hook we can wire and answer.
    Connected,
    /// Only a project-level integration; the user must opt in per repo.
    Limited,
    /// The agent has no permission-level event to answer.
    Unsupported,
}

impl Capability {
    pub fn status(self) -> &'static str {
        match self {
            Self::Connected => "connected",
            Self::Limited => "limited",
            Self::Unsupported => "unsupported",
        }
    }
}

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
    fn capability(&self) -> Capability {
        Capability::Connected
    }
}

pub fn adapter_for(agent: &str) -> Option<Box<dyn AgentAdapter>> {
    match agent {
        "claude" => Some(Box::new(claude::ClaudeAdapter)),
        "codex" => Some(Box::new(codex::CodexAdapter)),
        "zcode" => Some(Box::new(zcode::ZcodeAdapter)),
        "opencode" => Some(Box::new(opencode::OpencodeAdapter)),
        "devin" => Some(Box::new(devin::DevinAdapter)),
        "kimi" => Some(Box::new(kimi::KimiAdapter)),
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

/// Attach the card's fixed fields (kind/agent/initials/project/tool) to a
/// `describe()` payload.
pub fn finish_request(mut request: Value, name: &str, initials: &str, project: &str, tool: &str) -> Value {
    if let Some(map) = request.as_object_mut() {
        map.insert("kind".into(), json!("perm"));
        map.insert("agent".into(), json!(name));
        map.insert("initials".into(), json!(initials));
        map.insert("project".into(), json!(project));
        map.insert("tool".into(), json!(tool));
    }
    request
}

#[cfg(test)]
mod fixtures {
    use super::*;

    /// Every adapter is exercised the way the hook uses it: an event JSON in,
    /// an agent-specific stdout JSON out. The cases live in
    /// `tests/fixtures/agents/<id>.json` and need no real agent.
    fn check(agent: &str) {
        let raw = match agent {
            "claude" => include_str!("../../../tests/fixtures/agents/claude.json"),
            "codex" => include_str!("../../../tests/fixtures/agents/codex.json"),
            "zcode" => include_str!("../../../tests/fixtures/agents/zcode.json"),
            "opencode" => include_str!("../../../tests/fixtures/agents/opencode.json"),
            "devin" => include_str!("../../../tests/fixtures/agents/devin.json"),
            "kimi" => include_str!("../../../tests/fixtures/agents/kimi.json"),
            _ => panic!("unknown agent"),
        };
        let fixture: Value = serde_json::from_str(raw).expect("fixture json");
        let adapter = adapter_for(agent).expect("adapter");
        assert_eq!(
            adapter.id(),
            agent,
            "adapter id must match its install id"
        );
        let cases = fixture["cases"].as_array().expect("cases");
        for case in cases {
            let name = case["name"].as_str().unwrap_or("?");
            let input = &case["input"];
            let parsed = adapter.parse(input);
            match case.get("parse").and_then(Value::as_str) {
                Some("none") => {
                    assert!(parsed.is_none(), "{agent}/{name}: expected skip, got {parsed:?}");
                    continue;
                }
                _ => {}
            }
            let parsed = parsed.unwrap_or_else(|| panic!("{agent}/{name}: expected a parsed request"));
            for key in ["agent", "ask", "command", "risk"] {
                assert!(
                    parsed.get(key).is_some(),
                    "{agent}/{name}: parsed request missing {key}: {parsed}"
                );
            }
            let decision = &case["decision"];
            let expected = &case["output"];
            match adapter.render(decision) {
                Some(text) => {
                    let actual: Value = serde_json::from_str(&text).expect("rendered json");
                    assert_eq!(&actual, expected, "{agent}/{name}: rendered output mismatch");
                }
                None => assert!(
                    expected.is_null(),
                    "{agent}/{name}: expected output {expected}, got nothing"
                ),
            }
        }
    }

    #[test]
    fn claude_fixtures() {
        check("claude");
    }
    #[test]
    fn codex_fixtures() {
        check("codex");
    }
    #[test]
    fn zcode_fixtures() {
        check("zcode");
    }
    #[test]
    fn opencode_fixtures() {
        check("opencode");
    }
    #[test]
    fn devin_fixtures() {
        check("devin");
    }
    #[test]
    fn kimi_fixtures() {
        check("kimi");
    }

    #[test]
    fn capabilities_are_reported() {
        assert_eq!(adapter_for("codex").unwrap().capability(), Capability::Connected);
        assert_eq!(adapter_for("zcode").unwrap().capability(), Capability::Connected);
        assert_eq!(adapter_for("devin").unwrap().capability(), Capability::Limited);
        assert_eq!(adapter_for("kimi").unwrap().capability(), Capability::Unsupported);
    }
}
