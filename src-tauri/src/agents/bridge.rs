//! Tauri-facing wrapper around the Tauri-free pipe core.

use tauri::{AppHandle, Emitter, Manager};

pub use crate::agents::pipe::{to_decision, PipeCore};

/// Start the pipe server in a background thread.
pub fn spawn_server(app: AppHandle) {
    let app_for_req = app.clone();
    let app_for_res = app.clone();
    let core = PipeCore::new();
    std::thread::Builder::new()
        .name(String::from("miro-pipe"))
        .spawn(move || {
            core.serve(
                move |req| {
                    let _ = app_for_req.emit("agent:request", req);
                    if let Some(w) = app_for_req.get_webview_window("notch") {
                        let _ = w.emit("agent:request", req);
                    }
                    if let Some(rt) = app_for_req.try_state::<crate::app::notch::NotchRuntime>() {
                        rt.set_hold(true);
                    }
                },
                move |id| {
                    let _ = app_for_res.emit("agent:resolved", serde_json::json!({"id": id}));
                    if let Some(w) = app_for_res.get_webview_window("notch") {
                        let _ = w.emit("agent:resolved", serde_json::json!({"id": id}));
                    }
                    if let Some(rt) = app_for_res.try_state::<crate::app::notch::NotchRuntime>() {
                        rt.set_hold(false);
                    }
                },
            );
        })
        .ok();
}

/// Hook-side client. Verifies the pipe is served by this Miro before sending
/// anything; if not, returns None (the hook prints nothing and exits 0).
pub fn ask(body: &serde_json::Value) -> Option<serde_json::Value> {
    PipeCore::new().ask_verified(body)
}

/// Resolve a pending request from the frontend.
pub fn resolve(id: &str, decision: serde_json::Value) -> bool {
    PipeCore::new().resolve(id, decision)
}
