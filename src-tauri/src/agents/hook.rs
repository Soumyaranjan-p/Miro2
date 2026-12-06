//! `miro --hook <agent>` — the adapter each agent's own config points at.
//!
//! Shipping the adapters inside the app is what makes this work for everyone:
//! a user never runs a Node script. The hook reads the agent's JSON on stdin,
//! turns it into a card request on the bridge, and prints the decision in that
//! agent's own schema. No answer (timeout, "Answer later", bridge down) prints
//! nothing and exits 0, which every supported agent treats as "ask me myself".

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use serde_json::{json, Value};

use super::bridge::{self, HOST};

/// Tools worth asking about, per agent family.
const CLAUDE_TOOLS: &[&str] = &[
    "Bash",
    "Edit",
    "Write",
    "NotebookEdit",
    "MultiEdit",
    "WebFetch",
];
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
const ZCODE_TOOLS: &[&str] = &["Bash", "Shell", "Exec", "Edit", "Write", "MultiEdit", "apply_patch"];
const DEVIN_TOOLS: &[&str] = &["exec", "Bash", "Shell", "apply_patch", "Edit", "Write"];

/// Read the agent's event, decide through the card, print the agent's shape.
/// The exit code is always 0: a hook must never be the thing that fails a run.
pub fn run(agent: &str) -> i32 {
    let mut raw = String::new();
    if std::io::stdin().read_to_string(&mut raw).is_err() {
        return 0;
    }
    let Ok(event) = serde_json::from_str::<Value>(&raw) else {
        return 0;
    };

    let output = answer(agent, &event);

    if let Some(output) = output {
        print!("{output}");
        let _ = std::io::stdout().flush();
    }
    0
}

/// The decision for one event, in the agent's own schema. Split from `run` so
/// the behaviour can be tested without a stdin pipe.
pub fn answer(agent: &str, event: &Value) -> Option<String> {
    match agent {
        "claude" => claude(event),
        "codex" => codex(event),
        "zcode" => zcode(event),
        "devin" => devin(event),
        _ => None,
    }
}

fn text<'a>(event: &'a Value, key: &str) -> &'a str {
    event.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn tool_of(event: &Value) -> &str {
    text(event, "tool_name")
}

/// A mode where the agent decides itself: stay out of the way entirely.
fn self_deciding(mode: &str) -> bool {
    matches!(
        mode,
        "bypassPermissions" | "plan" | "auto" | "dontAsk" | "acceptEdits"
    )
}

fn is_write_tool(tool: &str) -> bool {
    matches!(
        tool,
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" | "apply_patch"
    )
}

/// Rough and deliberately conservative: anything destructive reads as high.
fn risk_of(command: &str) -> (&'static str, &'static str) {
    const DESTRUCTIVE: &[&str] = &[
        "rm",
        "rmdir",
        "del",
        "drop",
        "truncate",
        "reset",
        "--force",
        "format",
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

/// The perm request the card renders, from a tool name and its input.
fn describe(tool: &str, command: &str, is_edit: bool, where_: &str) -> Value {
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

/// Command text for a tool call, whatever the agent decided to call it.
fn command_of(tool: &str, input: &Value) -> String {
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

/// Hand the ask to the bridge and wait for the answer. Any failure is "ask".
fn ask(body: Value) -> Option<Value> {
    let payload = body.to_string();
    let mut stream = TcpStream::connect((HOST, bridge::port_for_hooks())).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(320)));

    let head = format!(
        concat!(
            "POST /requests HTTP/1.1\r\n",
            "Host: {}:{}\r\n",
            "Content-Type: application/json\r\n",
            "Content-Length: {}\r\n",
            "Connection: close\r\n",
            "\r\n"
        ),
        HOST,
        bridge::port_for_hooks(),
        payload.len()
    );
    stream.write_all(head.as_bytes()).ok()?;
    stream.write_all(payload.as_bytes()).ok()?;

    let mut raw = String::new();
    stream.read_to_string(&mut raw).ok()?;
    let body = raw.split("\r\n\r\n").nth(1).unwrap_or("");
    let body = if raw
        .to_lowercase()
        .contains("transfer-encoding: chunked")
    {
        decode_chunked(body)
    } else {
        body.to_string()
    };
    serde_json::from_str(body.trim()).ok()
}

/// Minimal chunked transfer-coding decoder. Some bridges (the developer one)
/// reply chunked; the product bridge sends Content-Length. Handling both keeps
/// the hook working whichever one is serving.
fn decode_chunked(body: &str) -> String {
    let mut out = String::new();
    let mut rest = body;
    loop {
        let Some(line_end) = rest.find("\r\n") else {
            break;
        };
        let size_hex = rest[..line_end].trim();
        let size = usize::from_str_radix(size_hex, 16).unwrap_or(0);
        rest = &rest[line_end + 2..];
        if size == 0 {
            break;
        }
        if rest.len() < size {
            break;
        }
        out.push_str(&rest[..size]);
        rest = &rest[size..];
        if rest.starts_with("\r\n") {
            rest = &rest[2..];
        }
    }
    out
}

fn project_of(event: &Value) -> String {
    let cwd = text(event, "cwd");
    if !cwd.is_empty() {
        return cwd.to_string();
    }
    std::env::current_dir()
        .map(|dir| dir.display().to_string())
        .unwrap_or_default()
}

fn claude(event: &Value) -> Option<String> {
    if text(event, "hook_event_name") != "PreToolUse" {
        return None;
    }
    let tool = tool_of(event);
    if !CLAUDE_TOOLS.iter().any(|known| known == &tool) && !tool.starts_with("mcp__") {
        return None;
    }
    if self_deciding(text(event, "permission_mode")) && !is_write_tool(tool) {
        return None;
    }

    let project = project_of(event);
    let input = event.get("tool_input").cloned().unwrap_or_else(|| json!({}));
    let mut request = describe(tool, &command_of(tool, &input), is_write_tool(tool), &project);
    if let Some(map) = request.as_object_mut() {
        map.insert("kind".into(), json!("perm"));
        map.insert("agent".into(), json!("Claude Code"));
        map.insert("initials".into(), json!("CC"));
        map.insert("project".into(), json!(project));
    }

    match ask(request)?.get("action").and_then(Value::as_str) {
        Some("allow") => Some(
            json!({
                "hookSpecificOutput": {
                    "hookEventName": "PreToolUse",
                    "permissionDecision": "allow",
                    "permissionDecisionReason": "Approved in Miro",
                }
            })
            .to_string(),
        ),
        Some("deny") => Some(
            json!({
                "hookSpecificOutput": {
                    "hookEventName": "PreToolUse",
                    "permissionDecision": "deny",
                    "permissionDecisionReason": "Denied in Miro",
                }
            })
            .to_string(),
        ),
        _ => None,
    }
}

fn codex(event: &Value) -> Option<String> {
    if text(event, "hook_event_name") != "PreToolUse" {
        return None;
    }
    let tool = tool_of(event);
    if !CODEX_TOOLS.iter().any(|known| known == &tool) && !tool.starts_with("mcp__") {
        return None;
    }
    if self_deciding(text(event, "permission_mode")) && !is_write_tool(tool) {
        return None;
    }

    let project = project_of(event);
    let input = event.get("tool_input").cloned().unwrap_or_else(|| json!({}));
    let command = command_of(tool, &input);
    let mut request = describe(tool, &command, is_write_tool(tool), &project);
    if let Some(map) = request.as_object_mut() {
        map.insert("kind".into(), json!("perm"));
        map.insert("agent".into(), json!("Codex"));
        map.insert("initials".into(), json!("CX"));
        map.insert("project".into(), json!(project));
    }

    match ask(request)?.get("action").and_then(Value::as_str) {
        Some("allow") => Some(
            json!({
                "hookSpecificOutput": {
                    "hookEventName": "PreToolUse",
                    "permissionDecision": "allow",
                    "permissionDecisionReason": "Approved in Miro",
                }
            })
            .to_string(),
        ),
        Some("deny") => Some(
            json!({
                "hookSpecificOutput": {
                    "hookEventName": "PreToolUse",
                    "permissionDecision": "deny",
                    "permissionDecisionReason": "Denied in Miro",
                }
            })
            .to_string(),
        ),
        _ => None,
    }
}

fn zcode(event: &Value) -> Option<String> {
    if text(event, "hook_event_name") != "PermissionRequest" {
        return None;
    }
    let tool = tool_of(event);
    if tool.is_empty() || !ZCODE_TOOLS.iter().any(|known| known == &tool) {
        return None;
    }
    let mode = text(event, "permission_mode");
    if matches!(mode, "yolo" | "auto" | "plan" | "edit") && !is_write_tool(tool) {
        return None;
    }

    let project = project_of(event);
    let input = event.get("tool_input").cloned().unwrap_or_else(|| json!({}));
    let mut request = describe(tool, &command_of(tool, &input), is_write_tool(tool), &project);
    if let Some(map) = request.as_object_mut() {
        map.insert("kind".into(), json!("perm"));
        map.insert("agent".into(), json!("ZCode"));
        map.insert("initials".into(), json!("ZC"));
        map.insert("project".into(), json!(project));
    }

    match ask(request)?.get("action").and_then(Value::as_str) {
        Some("allow") => Some(
            json!({
                "hookSpecificOutput": {
                    "hookEventName": "PermissionRequest",
                    "decision": { "behavior": "allow" },
                }
            })
            .to_string(),
        ),
        Some("deny") => Some(
            json!({
                "hookSpecificOutput": {
                    "hookEventName": "PermissionRequest",
                    "decision": { "behavior": "deny", "message": "Denied in Miro" },
                }
            })
            .to_string(),
        ),
        _ => None,
    }
}

fn devin(event: &Value) -> Option<String> {
    let tool = tool_of(event);
    if !DEVIN_TOOLS.iter().any(|known| known == &tool) {
        return None;
    }

    let project = project_of(event);
    let input = event.get("tool_input").cloned().unwrap_or_else(|| json!({}));
    let mut request = describe(tool, &command_of(tool, &input), is_write_tool(tool), &project);
    if let Some(map) = request.as_object_mut() {
        map.insert("kind".into(), json!("perm"));
        map.insert("agent".into(), json!("Devin"));
        map.insert("project".into(), json!(project));
    }

    match ask(request)?.get("action").and_then(Value::as_str) {
        Some("allow") => Some(json!({ "decision": "approve" }).to_string()),
        Some("deny") => Some(
            json!({ "decision": "block", "reason": "Denied in Miro" }).to_string(),
        ),
        _ => None,
    }
}
