//! Agent requests, end to end and inside the app.
//!
//! Two halves:
//!  - `bridge` + `pipe`: the per-user named pipe every agent's hook talks to. It
//!    ships with Miro, so there is no `node scripts/bridge.mjs` step for a user.
//!  - `install`: the wiring that points each installed coding agent at this
//!    executable (`miro --hook <agent>`), so a request arrives with no setup.
//!
//! `hook` is the other half of the wiring: it runs as that `--hook` process,
//! reads the agent's JSON on stdin and prints its decision.

pub mod hook;
pub mod adapters;
mod bridge;
mod http;
mod install;
mod pipe;

use serde_json::Value;
use tauri::AppHandle;

pub use install::AgentsState;
pub use pipe::acquire_single_instance;

/// Called once from the app's setup: serve the pipe, then make sure every
/// agent we can find is pointed at it.
pub fn start(app: &AppHandle) {
    bridge::spawn_server(app.clone());
    // opencode's plugin runs in its own process and talks HTTP, so the app
    // serves the same card flow on loopback as well as on the pipe.
    http::spawn_server(app.clone());
    install::autowire(app);
}

#[tauri::command]
pub fn agents_status(app: AppHandle) -> AgentsState {
    install::status(&app)
}

#[tauri::command]
pub fn agent_answer(id: String, result: Value) -> bool {
    bridge::resolve(&id, bridge::to_decision(&result))
}

/// The Settings switch: on wires every detected agent, off removes our hooks
/// and leaves the rest of each config untouched.
#[tauri::command]
pub fn agents_set(app: AppHandle, enabled: bool) -> AgentsState {
    install::set_enabled(&app, enabled)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn claude_permission_request_renders_allow() {
        // No pipe running -> ask returns None -> answer None. Test render via adapter instead.
        let event = json!({
            "hook_event_name": "PermissionRequest",
            "tool_name": "Bash",
            "tool_input": { "command": "npm test" },
            "cwd": "C:/work/project",
            "permission_mode": "default",
        });
        // parse succeeds
        let adapter = crate::agents::adapters::adapter_for("claude").unwrap();
        let req = adapter.parse(&event).expect("parsed");
        assert_eq!(req["agent"], "Claude Code");
        // render allow
        let out = adapter.render(&json!({"action":"allow"})).unwrap();
        assert!(out.contains("\"behavior\":\"allow\""), "{out}");
    }

    #[test]
    fn self_deciding_mode_skips() {
        let event = json!({
            "hook_event_name": "PermissionRequest",
            "tool_name": "Bash",
            "tool_input": { "command": "ls" },
            "permission_mode": "bypassPermissions",
        });
        let adapter = crate::agents::adapters::adapter_for("claude").unwrap();
        assert!(adapter.parse(&event).is_none());
    }

    #[test]
    fn unknown_tool_skips() {
        let event = json!({ "tool_name": "Read", "tool_input": { "path": "README.md" } });
        let adapter = crate::agents::adapters::adapter_for("claude").unwrap();
        assert!(adapter.parse(&event).is_none());
    }

}
