//! Tauri-facing wrapper around the Tauri-free pipe core.

use tauri::{AppHandle, Emitter, Manager};

pub use crate::agents::pipe::{to_decision, PipeCore};

/// Start the pipe server in a background thread.
pub fn spawn_server(app: AppHandle) {
    let core = PipeCore::new();
    std::thread::Builder::new()
        .name(String::from("miro-pipe"))
        .spawn(move || {
            let for_req = app.clone();
            let for_res = app.clone();
            core.serve(
                move |req| announce(&for_req, req),
                move |id| settled(&for_res, id),
            );
        })
        .ok();
}

/// Raise the card for a request. Both transports (pipe, loopback HTTP) land
/// here so the surface behaves the same whichever one the agent used.
pub fn announce(app: &AppHandle, req: &serde_json::Value) {
    let _ = app.emit("agent:request", req);
    if let Some(window) = app.get_webview_window("notch") {
        let _ = window.emit("agent:request", req);
    }
    if let Some(runtime) = app.try_state::<crate::app::notch::NotchRuntime>() {
        runtime.set_hold(true);
    }
}

/// Drop the card for a request that has been answered or abandoned.
pub fn settled(app: &AppHandle, id: &str) {
    let payload = serde_json::json!({ "id": id });
    let _ = app.emit("agent:resolved", &payload);
    if let Some(window) = app.get_webview_window("notch") {
        let _ = window.emit("agent:resolved", &payload);
    }
    if let Some(runtime) = app.try_state::<crate::app::notch::NotchRuntime>() {
        runtime.set_hold(false);
    }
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
