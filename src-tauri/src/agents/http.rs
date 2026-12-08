//! Loopback HTTP bridge.
//!
//! The pipe is the transport for `miro --hook <agent>`, but opencode runs its
//! plugin inside its own process and cannot open a Windows named pipe. The
//! plugin posts to `127.0.0.1:7717` instead, the contract `scripts/bridge.mjs`
//! and `integrations/*` already use. This server makes that contract part of
//! the app, so a request reaches the same pending map and the same card as a
//! pipe request.
//!
//! Security: bound to loopback only, and a request that carries an `Origin`
//! header is refused, so a web page cannot raise cards. The card still decides
//! everything; this endpoint never answers on its own.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::time::Duration;

use serde_json::{json, Value};
use tauri::AppHandle;

use crate::agents::bridge::{announce, settled, PipeCore};

const DEFAULT_PORT: u16 = 7717;
const MAX_HEAD: usize = 64 * 1024;
const MAX_BODY: usize = 1024 * 1024;

/// Start the bridge in a background thread. A port already taken (the
/// development `scripts/bridge.mjs`, another Miro) is reported and skipped.
pub fn spawn_server(app: AppHandle) {
    std::thread::Builder::new()
        .name(String::from("miro-http-bridge"))
        .spawn(move || {
            let port = port();
            let listener = match TcpListener::bind((Ipv4Addr::LOCALHOST, port)) {
                Ok(listener) => listener,
                Err(error) => {
                    eprintln!("[agents] http bridge could not bind 127.0.0.1:{port}: {error}");
                    return;
                }
            };
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let app = app.clone();
                std::thread::spawn(move || handle(stream, app));
            }
        })
        .ok();
}

fn port() -> u16 {
    std::env::var("MIRO_BRIDGE_PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(DEFAULT_PORT)
}

fn handle(mut stream: TcpStream, app: AppHandle) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let Some(request) = read_request(&mut stream) else {
        return;
    };

    if request.headers.contains_key("origin") {
        respond(&mut stream, 403, &json!({ "error": "origin not allowed" }));
        return;
    }

    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/health") => {
            let waiting = PipeCore::new().waiting();
            respond(&mut stream, 200, &json!({ "ok": true, "waiting": waiting }));
        }
        ("POST", "/requests") => {
            let body = serde_json::from_slice::<Value>(&request.body).unwrap_or_else(|_| json!({}));
            let core = PipeCore::new();
            let decision = core.wait_decision(
                &body,
                &|| !peer_closed(&stream),
                &|req| announce(&app, req),
                &|id| settled(&app, id),
            );
            let decision = decision
                .unwrap_or_else(|| json!({ "action": "ask", "reason": "agent disconnected" }));
            respond(&mut stream, 200, &decision);
        }
        _ => respond(&mut stream, 404, &json!({ "error": "not found" })),
    }
}

/// True once the client has closed its end. A parked request must not outlive
/// the agent that asked: the card drops as soon as the fetch is gone.
fn peer_closed(stream: &TcpStream) -> bool {
    if stream.set_nonblocking(true).is_err() {
        return false;
    }
    let mut probe = [0u8; 1];
    let closed = matches!(stream.peek(&mut probe), Ok(0));
    let _ = stream.set_nonblocking(false);
    closed
}

struct HttpRequest {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

fn read_request(stream: &mut TcpStream) -> Option<HttpRequest> {
    let mut head = Vec::new();
    let mut buf = [0u8; 4096];
    let head_end = loop {
        let read = stream.read(&mut buf).ok()?;
        if read == 0 {
            return None;
        }
        head.extend_from_slice(&buf[..read]);
        if let Some(at) = find(&head, b"\r\n\r\n") {
            break at;
        }
        if head.len() > MAX_HEAD {
            return None;
        }
    };

    let head_text = String::from_utf8_lossy(&head[..head_end]);
    let mut lines = head_text.lines();
    let mut first = lines.next()?.split_whitespace();
    let method = first.next()?.to_string();
    let path = first.next()?.split('?').next()?.to_string();

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }

    let length = headers
        .get("content-length")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    if length > MAX_BODY {
        return None;
    }

    let mut body = head[head_end + 4..].to_vec();
    while body.len() < length {
        let read = stream.read(&mut buf).ok()?;
        if read == 0 {
            break;
        }
        body.extend_from_slice(&buf[..read]);
    }
    body.truncate(length);

    Some(HttpRequest {
        method,
        path,
        headers,
        body,
    })
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn respond(stream: &mut TcpStream, status: u16, body: &Value) {
    let payload = body.to_string();
    let reason = match status {
        200 => "OK",
        403 => "Forbidden",
        404 => "Not Found",
        _ => "Error",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        payload.len()
    );
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(payload.as_bytes());
    let _ = stream.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_post_request_with_headers_and_body() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("listener");
        let address = listener.local_addr().expect("address");
        let writer = std::thread::spawn(move || {
            let mut client = TcpStream::connect(address).expect("connect");
            client
                .write_all(
                    b"POST /requests HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: 13\r\n\r\n{\"agent\":\"a\"}",
                )
                .expect("write");
            client.flush().expect("flush");
            std::thread::sleep(Duration::from_millis(200));
        });

        let (mut stream, _) = listener.accept().expect("accept");
        let request = read_request(&mut stream).expect("request");
        assert_eq!(request.method, "POST");
        assert_eq!(request.path, "/requests");
        assert_eq!(
            request.headers.get("content-type").map(String::as_str),
            Some("application/json")
        );
        assert_eq!(request.body, b"{\"agent\":\"a\"}");
        writer.join().expect("writer");
    }

    #[test]
    fn reads_a_body_split_across_reads() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("listener");
        let address = listener.local_addr().expect("address");
        let writer = std::thread::spawn(move || {
            let mut client = TcpStream::connect(address).expect("connect");
            client
                .write_all(b"POST /requests HTTP/1.1\r\nContent-Length: 13\r\n\r\n")
                .expect("head");
            client.flush().expect("flush");
            std::thread::sleep(Duration::from_millis(50));
            client.write_all(b"{\"agent\":\"a\"}").expect("body");
            client.flush().expect("flush");
            std::thread::sleep(Duration::from_millis(200));
        });

        let (mut stream, _) = listener.accept().expect("accept");
        let request = read_request(&mut stream).expect("request");
        assert_eq!(request.body, b"{\"agent\":\"a\"}");
        writer.join().expect("writer");
    }
}
