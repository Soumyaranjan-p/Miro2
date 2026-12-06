//! The local bridge every coding agent talks to.
//!
//! This is the product version of `scripts/bridge.mjs`: it ships inside Miro,
//! so a user installs the app and the card works — no Node, no terminal, no
//! second process. The contract is unchanged, because the adapters and the
//! card were built against it:
//!
//!   POST /requests   the agent asks; held open until the card answers
//!   GET  /events     Server-Sent Events the card window subscribes to
//!   POST /reply      the card's answer
//!   GET  /health     what is still waiting
//!
//! Nothing here decides anything. A request nobody answers resolves to
//! `ask` — the agent falls back to its own prompt. Never auto-approve.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

pub const HOST: &str = "127.0.0.1";
pub const PORT: u16 = 7717;

/// The port to bind and to call. Only tests move it — a running app always
/// uses 7717, because that is what the installed hooks dial.
fn port() -> u16 {
    std::env::var("MIRO_BRIDGE_PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(PORT)
}

/// The same number, for the hook adapters that dial it.
pub fn port_for_hooks() -> u16 {
    port()
}

/// Just above the adapters' own hook timeouts, so the card is always the one
/// that gives up first and the agent still gets to prompt for itself.
const NO_ANSWER: Duration = Duration::from_secs(300);

#[derive(Clone, Default)]
pub struct Bridge {
    inner: Arc<Inner>,
}

#[derive(Default)]
struct Inner {
    /// id -> the request still blocking an agent.
    waiting: Mutex<HashMap<String, Waiting>>,
    /// One sender per open `/events` stream (the card window, or a reload).
    windows: Mutex<Vec<mpsc::Sender<String>>>,
    counter: AtomicU64,
}

struct Waiting {
    request: Value,
    reply: mpsc::Sender<Value>,
}

impl Bridge {
    /// Push one SSE frame to every open card window.
    fn emit(&self, event: &str, data: &Value) {
        let frame = format!("event: {event}\ndata: {data}\n\n");
        let mut windows = self.inner.windows.lock().expect("bridge windows");
        windows.retain(|window| window.send(frame.clone()).is_ok());
    }

    fn next_id(&self) -> String {
        let count = self.inner.counter.fetch_add(1, Ordering::Relaxed);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis())
            .unwrap_or(0);
        format!("req-{stamp}-{count}")
    }

    /// Fill in the fields the card needs but an adapter may not know.
    fn normalize(&self, input: Value) -> Value {
        let text = |key: &str| -> Option<String> {
            input
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        };

        let agent = text("agent").unwrap_or_else(|| String::from("agent"));
        let project = text("project").unwrap_or_else(|| {
            std::env::current_dir()
                .map(|dir| dir.display().to_string())
                .unwrap_or_default()
        });
        let initials = text("initials").unwrap_or_else(|| initials_for(&agent));

        let mut base = json!({
            "id": text("id").unwrap_or_else(|| self.next_id()),
            "agent": agent,
            "initials": initials,
            "project": project,
            "ask": text("ask").unwrap_or_else(|| String::from("An agent needs a decision.")),
        });

        let map = base.as_object_mut().expect("base request object");
        match text("kind").as_deref() {
            Some("choice") => {
                map.insert("kind".into(), json!("choice"));
                let options = input
                    .get("options")
                    .and_then(Value::as_array)
                    .map(|list| list.iter().take(9).cloned().collect::<Vec<_>>())
                    .unwrap_or_default();
                map.insert("options".into(), Value::Array(options));
            }
            Some("text") => {
                map.insert("kind".into(), json!("text"));
                map.insert(
                    "placeholder".into(),
                    json!(text("placeholder").unwrap_or_default()),
                );
            }
            _ => {
                map.insert("kind".into(), json!("perm"));
                map.insert(
                    "prefix".into(),
                    json!(match text("prefix").as_deref() {
                        Some("open") => "open",
                        _ => "$",
                    }),
                );
                let command = text("command")
                    .unwrap_or_else(|| String::from("(command)"));
                map.insert("command".into(), json!(command));
                map.insert(
                    "where".into(),
                    json!(text("where").unwrap_or_else(|| project.clone())),
                );
                let risk = match text("risk").as_deref() {
                    Some("low") => "low",
                    Some("high") => "high",
                    _ => "mid",
                };
                map.insert("risk".into(), json!(risk));
                map.insert(
                    "riskLabel".into(),
                    json!(text("riskLabel").unwrap_or_else(|| String::from("Runs code"))),
                );
                if let Some(reason) = text("reason") {
                    map.insert("reason".into(), json!(reason));
                }
                if let Some(label) = text("alwaysLabel") {
                    map.insert("alwaysLabel".into(), json!(label));
                }
            }
        }

        base
    }

    /// Announce the request, then sit on it until the card answers or the
    /// 300s window closes. Returns the decision the agent's HTTP call gets.
    fn hold(&self, input: Value) -> Value {
        let request = self.normalize(input);
        let id = request["id"].as_str().unwrap_or_default().to_string();
        let (tx, rx) = mpsc::channel::<Value>();

        self.inner.waiting.lock().expect("bridge waiting").insert(
            id.clone(),
            Waiting {
                request: request.clone(),
                reply: tx,
            },
        );
        self.emit("request", &request);

        let decision = match rx.recv_timeout(NO_ANSWER) {
            Ok(decision) => decision,
            Err(_) => json!({ "action": "ask", "reason": "no answer in time" }),
        };

        self.inner.waiting.lock().expect("bridge waiting").remove(&id);
        self.emit(
            "resolved",
            &json!({ "id": id, "action": decision["action"] }),
        );
        decision
    }

    fn answer(&self, body: &Value) -> Answer {
        let id = body.get("id").and_then(Value::as_str).unwrap_or_default();
        let Some(waiting) = self.inner.waiting.lock().ok() else {
            return Answer::Missing;
        };
        let Some(entry) = waiting.get(id) else {
            return Answer::Missing;
        };
        // "Answer later" is not a decision: the agent keeps waiting.
        if body.get("type").and_then(Value::as_str) == Some("later") {
            return Answer::Later;
        }
        if entry.reply.send(to_decision(body)).is_err() {
            return Answer::Missing;
        }
        Answer::Ok
    }

    fn health(&self) -> Value {
        let waiting = self.inner.waiting.lock().expect("bridge waiting");
        json!({ "ok": true, "waiting": waiting.keys().cloned().collect::<Vec<_>>() })
    }
}

enum Answer {
    Ok,
    Later,
    Missing,
}

fn to_decision(reply: &Value) -> Value {
    let boolean = |key: &str| reply.get(key).and_then(Value::as_bool).unwrap_or(false);
    match reply.get("type").and_then(Value::as_str) {
        Some("allow") => json!({ "action": "allow", "always": boolean("always") }),
        Some("deny") => json!({ "action": "deny" }),
        Some("choice") => json!({
            "action": "choice",
            "index": reply.get("index").cloned().unwrap_or(Value::Null),
        }),
        Some("text") => json!({
            "action": "text",
            "value": reply.get("value").cloned().unwrap_or(Value::Null),
        }),
        _ => json!({ "action": "ask", "reason": "unreadable answer" }),
    }
}

fn initials_for(agent: &str) -> String {
    let letters: String = agent
        .split_whitespace()
        .take(2)
        .filter_map(|word| word.chars().next())
        .collect::<String>()
        .to_uppercase();
    if letters.is_empty() {
        String::from("AG")
    } else {
        letters
    }
}

/* ── the HTTP side ── */

/// Start the bridge on a background thread. A port that is already taken is
/// not an error: whoever owns it (a developer's `scripts/bridge.mjs`) serves
/// the same contract, and the app keeps working against it.
pub fn spawn() {
    std::thread::Builder::new()
        .name(String::from("miro-bridge"))
        .spawn(|| Bridge::default().serve())
        .ok();
}

impl Bridge {
    /// Accept connections until the process ends. A port that is already taken
    /// is not an error: whoever owns it serves the same contract.
    pub fn serve(self) {
        let port = port();
        let listener = match TcpListener::bind((HOST, port)) {
            Ok(listener) => listener,
            Err(error) => {
                eprintln!(
                    "[bridge] {HOST}:{port} not bound ({error}); using the bridge already running"
                );
                return;
            }
        };
        eprintln!("[bridge] listening on {HOST}:{port}");
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let bridge = self.clone();
            std::thread::spawn(move || handle(&bridge, stream));
        }
    }
}

struct Request {
    method: String,
    path: String,
    body: String,
}

fn handle(bridge: &Bridge, mut stream: TcpStream) {
    let Some(request) = read_request(&mut stream) else {
        return;
    };

    match (request.method.as_str(), request.path.as_str()) {
        ("OPTIONS", _) => respond(&mut stream, 204, "No Content", ""),
        ("GET", "/health") => {
            let body = bridge.health().to_string();
            respond(&mut stream, 200, "OK", &body);
        }
        ("GET", "/events") => stream_events(bridge, stream),
        ("POST", "/requests") => {
            let input = serde_json::from_str(&request.body).unwrap_or_else(|_| json!({}));
            let decision = bridge.hold(input);
            respond(&mut stream, 200, "OK", &decision.to_string());
        }
        ("POST", "/reply") => {
            let body = serde_json::from_str(&request.body).unwrap_or_else(|_| json!({}));
            match bridge.answer(&body) {
                Answer::Ok => respond(&mut stream, 200, "OK", r#"{"ok":true}"#),
                Answer::Later => {
                    respond(&mut stream, 200, "OK", r#"{"ok":true,"waiting":true}"#)
                }
                Answer::Missing => {
                    let id = body.get("id").and_then(Value::as_str).unwrap_or_default();
                    let message = json!({ "error": format!("nothing waiting on {id}") });
                    respond(&mut stream, 404, "Not Found", &message.to_string());
                }
            }
        }
        _ => respond(&mut stream, 404, "Not Found", r#"{"error":"not found"}"#),
    }
}

/// The card's feed: a snapshot of everything still unanswered (so a reloaded
/// window catches up), then every request and resolution as it happens.
fn stream_events(bridge: &Bridge, mut stream: TcpStream) {
    let (tx, rx) = mpsc::channel::<String>();
    bridge
        .inner
        .windows
        .lock()
        .expect("bridge windows")
        .push(tx);

    let head = concat!(
        "HTTP/1.1 200 OK\r\n",
        "Content-Type: text/event-stream\r\n",
        "Cache-Control: no-cache\r\n",
        "Connection: keep-alive\r\n",
        "Access-Control-Allow-Origin: *\r\n",
        "\r\n",
        "retry: 2000\n\n"
    );
    if stream.write_all(head.as_bytes()).is_err() {
        return;
    }

    let snapshot: Vec<Value> = bridge
        .inner
        .waiting
        .lock()
        .expect("bridge waiting")
        .values()
        .map(|entry| entry.request.clone())
        .collect();
    let frame = format!(
        "event: snapshot\ndata: {}\n\n",
        Value::Array(snapshot)
    );
    if stream.write_all(frame.as_bytes()).is_err() {
        return;
    }
    let _ = stream.flush();

    // Block on this thread until the window goes away or the bridge drops.
    while let Ok(frame) = rx.recv() {
        if stream.write_all(frame.as_bytes()).is_err() {
            break;
        }
        let _ = stream.flush();
    }
}

fn read_request(stream: &mut TcpStream) -> Option<Request> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));

    let mut raw: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        let read = stream.read(&mut chunk).ok()?;
        if read == 0 {
            return None;
        }
        raw.extend_from_slice(&chunk[..read]);
        if let Some(at) = find(&raw, b"\r\n\r\n") {
            break at + 4;
        }
        if raw.len() > 64 * 1024 {
            return None;
        }
    };

    let head = String::from_utf8_lossy(&raw[..header_end]).to_string();
    let mut lines = head.lines();
    let mut request_line = lines.next()?.split_whitespace();
    let method = request_line.next()?.to_string();
    let path = request_line.next()?.split('?').next()?.to_string();

    let mut length = 0usize;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.eq_ignore_ascii_case("content-length") {
            length = value.trim().parse().unwrap_or(0);
        }
    }

    let mut body = raw[header_end..].to_vec();
    while body.len() < length {
        let read = stream.read(&mut chunk).ok()?;
        if read == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..read]);
    }

    Some(Request {
        method,
        path,
        body: String::from_utf8_lossy(&body).to_string(),
    })
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn respond(stream: &mut TcpStream, status: u16, reason: &str, body: &str) {
    let head = format!(
        concat!(
            "HTTP/1.1 {} {}\r\n",
            "Content-Type: application/json\r\n",
            "Access-Control-Allow-Origin: *\r\n",
            "Access-Control-Allow-Headers: content-type\r\n",
            "Access-Control-Allow-Methods: GET,POST,OPTIONS\r\n",
            "Content-Length: {}\r\n",
            "Connection: close\r\n",
            "\r\n"
        ),
        status,
        reason,
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body.as_bytes());
    let _ = stream.flush();
}
