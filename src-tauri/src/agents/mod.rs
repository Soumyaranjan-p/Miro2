//! Agent requests, end to end and inside the app.
//!
//! Two halves:
//!  - `bridge`: the local HTTP/SSE server every agent's hook talks to. It ships
//!    with Miro, so there is no `node scripts/bridge.mjs` step for a user.
//!  - `install`: the wiring that points each installed coding agent at this
//!    executable (`miro --hook <agent>`), so a request arrives with no setup.
//!
//! `hook` is the other half of the wiring: it runs as that `--hook` process,
//! reads the agent's JSON on stdin and prints its decision.

pub mod hook;
mod bridge;
mod install;

use tauri::AppHandle;

pub use install::AgentsState;

/// Called once from the app's setup: serve the bridge, then make sure every
/// agent we can find is pointed at it.
pub fn start(app: &AppHandle) {
    bridge::spawn();
    install::autowire(app);
}

#[tauri::command]
pub fn agents_status(app: AppHandle) -> AgentsState {
    install::status(&app)
}

/// The Settings switch: on wires every detected agent, off removes our hooks
/// and leaves the rest of each config untouched.
#[tauri::command]
pub fn agents_set(app: AppHandle, enabled: bool) -> AgentsState {
    install::set_enabled(&app, enabled)
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::time::{Duration, Instant};

    use serde_json::{json, Value};

    use super::{bridge, hook};

    fn call(method: &str, path: &str, body: Option<Value>) -> Option<Value> {
        let mut stream = TcpStream::connect((bridge::HOST, bridge::port_for_hooks())).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        let payload = body.map(|value| value.to_string()).unwrap_or_default();
        let head = format!(
            "{method} {path} HTTP/1.1\r\nHost: test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            payload.len()
        );
        stream.write_all(head.as_bytes()).ok()?;
        stream.write_all(payload.as_bytes()).ok()?;
        let mut raw = String::new();
        stream.read_to_string(&mut raw).ok()?;
        serde_json::from_str(raw.split("\r\n\r\n").nth(1)?).ok()
    }

    fn wait_for<F: Fn() -> Option<String>>(probe: F) -> String {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Some(found) = probe() {
                return found;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("timed out");
    }

    fn start_bridge() {
        // A test-only port, so a developer's own bridge can keep running.
        unsafe { std::env::set_var("MIRO_BRIDGE_PORT", "7799") };
        std::thread::spawn(|| bridge::Bridge::default().serve());
        wait_for(|| call("GET", "/health", None).map(|_| String::from("up")));
    }

    #[test]
    fn an_answer_from_the_card_reaches_the_agent() {
        start_bridge();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let event = json!({
                "hook_event_name": "PreToolUse",
                "tool_name": "Bash",
                "tool_input": { "command": "npm test" },
                "cwd": "C:/work/project",
                "permission_mode": "default",
            });
            tx.send(hook::answer("claude", &event)).ok();
        });

        let id = wait_for(|| {
            call("GET", "/health", None).and_then(|health| {
                health
                    .get("waiting")
                    .and_then(Value::as_array)
                    .and_then(|list| list.first())
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
        });

        call("POST", "/reply", Some(json!({ "id": id, "type": "allow" })))
            .expect("the bridge accepts the answer");

        let output = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the hook returns")
            .expect("a decision");
        assert!(output.contains("\"permissionDecision\":\"allow\""), "{output}");
    }

    #[test]
    fn a_mode_that_decides_itself_never_reaches_the_card() {
        let event = json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "Bash",
            "tool_input": { "command": "ls" },
            "permission_mode": "bypassPermissions",
        });
        assert!(hook::answer("codex", &event).is_none());
    }

    #[test]
    fn a_tool_we_do_not_watch_is_left_alone() {
        let event = json!({ "tool_name": "Read", "tool_input": { "path": "README.md" } });
        assert!(hook::answer("devin", &event).is_none());
    }
}
