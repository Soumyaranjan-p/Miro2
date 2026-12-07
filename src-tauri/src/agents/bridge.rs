//! The local bridge every coding agent talks to — now a Windows named pipe
//! (current user only), no HTTP, no ports, no CORS.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::Duration;

use serde_json::{json, Value};
use tauri::{AppHandle, Manager};
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{CreateFileW, ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_MODE, OPEN_EXISTING};
use tauri::Emitter;
use windows::Win32::System::IO::OVERLAPPED;
use windows::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT};
const PIPE_ACCESS_DUPLEX: FILE_FLAGS_AND_ATTRIBUTES = FILE_FLAGS_AND_ATTRIBUTES(3);

pub const PIPE_NAME: &str = r"\\.\pipe\miro-agent-requests";

const NO_ANSWER: Duration = Duration::from_secs(300);

static PENDING: OnceLock<Mutex<HashMap<String, mpsc::Sender<Value>>>> = OnceLock::new();

fn pending() -> &'static Mutex<HashMap<String, mpsc::Sender<Value>>> {
    PENDING.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(Clone, Default)]
pub struct Bridge {
    inner: Arc<Inner>,
}

#[derive(Default)]
struct Inner {
    counter: AtomicU64,
}

impl Bridge {
    fn next_id(&self) -> String {
        let count = self.inner.counter.fetch_add(1, Ordering::Relaxed);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|e| e.as_millis())
            .unwrap_or(0);
        format!("req-{stamp}-{count}")
    }

    fn normalize(&self, input: Value) -> Value {
        let text = |key: &str| -> Option<String> {
            input
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_string)
        };
        let agent = text("agent").unwrap_or_else(|| String::from("agent"));
        let project = text("project").unwrap_or_else(|| {
            std::env::current_dir()
                .map(|d| d.display().to_string())
                .unwrap_or_default()
        });
        let initials = text("initials").unwrap_or_else(|| {
            let letters: String = agent
                .split_whitespace()
                .take(2)
                .filter_map(|w| w.chars().next())
                .collect::<String>()
                .to_uppercase();
            if letters.is_empty() {
                "AG".to_string()
            } else {
                letters
            }
        });

        let mut base = json!({
            "id": text("id").unwrap_or_else(|| self.next_id()),
            "agent": agent,
            "initials": initials,
            "project": project,
            "ask": text("ask").unwrap_or_else(|| String::from("An agent needs a decision.")),
        });
        let map = base.as_object_mut().expect("base request object");
        // copy all other fields from input
        if let Some(obj) = input.as_object() {
            for (k, v) in obj {
                if !map.contains_key(k) {
                    map.insert(k.clone(), v.clone());
                }
            }
        }
        base
    }

    fn hold(&self, input: Value, app: &AppHandle) -> Value {
        let request = self.normalize(input);
        let id = request["id"].as_str().unwrap_or_default().to_string();
        let (tx, rx) = mpsc::channel::<Value>();

        pending().lock().expect("pending").insert(id.clone(), tx);
        eprintln!("[pipe] emitting agent:request {}", id);
        match app.emit("agent:request", &request) {
            Ok(()) => eprintln!("[pipe] app.emit ok"),
            Err(e) => eprintln!("[pipe] app.emit err: {}", e),
        }
        eprintln!("[pipe] emitted agent:request");

        let decision = match rx.recv_timeout(NO_ANSWER) {
            Ok(d) => { eprintln!("[pipe] hold got decision"); d }
            Err(e) => { eprintln!("[pipe] hold timeout/err: {:?}", e); json!({"action": "ask", "reason": "no answer in time"}) }
        };

        pending().lock().expect("pending").remove(&id);
        let _ = app.emit("agent:resolved", &json!({"id": id}));
        decision
    }
}

/// Called from the pipe server thread.
pub fn serve(app: AppHandle) {
    eprintln!("[pipe] serve starting");
    loop {
        let pipe = unsafe {
            CreateNamedPipeW(
    &windows::core::HSTRING::from(PIPE_NAME),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                PIPE_UNLIMITED_INSTANCES,
                64 * 1024,
                64 * 1024,
                0,
                None,
            )
        };
        if pipe == INVALID_HANDLE_VALUE {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }
        // Wait for client connection
        let connected = unsafe { ConnectNamedPipe(pipe, None) };
        if connected.is_err() {
            // ERROR_PIPE_CONNECTED is success-ish; check
        }
        let app = app.clone();
        let bridge = Bridge::default();
        let pipe_raw = pipe.0 as usize;
        std::thread::spawn(move || {
            handle_conn(&bridge, &app, pipe_raw);
        });
    }
}

fn handle_conn(bridge: &Bridge, app: &AppHandle, pipe_raw: usize) {
    let pipe = HANDLE(pipe_raw as *mut _);
    eprintln!("[pipe-srv] handle_conn start");
    // read request frame
    let Some(input) = read_frame(pipe) else {
        eprintln!("[pipe-srv] read_frame None");
        unsafe { let _ = CloseHandle(pipe); }
        return;
    };
    eprintln!("[pipe-srv] got input");
    let input = serde_json::from_str::<Value>(&input).unwrap_or_else(|_| json!({}));
    let decision = bridge.hold(input, app);
    eprintln!("[pipe-srv] decision={}", decision);
    let _ = write_frame(pipe, &decision.to_string());
    eprintln!("[pipe-srv] wrote response");
    unsafe {
        let _ = DisconnectNamedPipe(pipe);
        let _ = CloseHandle(pipe);
    }
}

fn read_frame(pipe: HANDLE) -> Option<String> {
    // read 4-byte length
    let mut len_buf = [0u8; 4];
    if !read_exact(pipe, &mut len_buf) {
        return None;
    }
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > 1024 * 1024 {
        return None;
    }
    let mut buf = vec![0u8; len];
    if !read_exact(pipe, &mut buf) {
        return None;
    }
    String::from_utf8(buf).ok()
}

fn write_frame(pipe: HANDLE, data: &str) -> bool {
    let bytes = data.as_bytes();
    let len = bytes.len() as u32;
    let len_buf = len.to_be_bytes();
    if !write_all(pipe, &len_buf) {
        return false;
    }
    write_all(pipe, bytes)
}

fn read_exact(pipe: HANDLE, buf: &mut [u8]) -> bool {
    let mut off = 0;
    while off < buf.len() {
        let mut read = 0u32;
        let res = unsafe {
            ReadFile(
                pipe,
                Some(&mut buf[off..]),
                Some(&mut read),
                None,
            )
        };
        if res.is_err() || read == 0 {
            return false;
        }
        off += read as usize;
    }
    true
}

fn write_all(pipe: HANDLE, buf: &[u8]) -> bool {
    let mut off = 0;
    while off < buf.len() {
        let mut written = 0u32;
        let res = unsafe {
            WriteFile(
                pipe,
                Some(&buf[off..]),
                Some(&mut written),
                None,
            )
        };
        if res.is_err() || written == 0 {
            return false;
        }
        off += written as usize;
    }
    true
}

/// Hook-side client: send request, read decision. Fails fast.
pub fn ask(body: &Value) -> Option<Value> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    let name: Vec<u16> = OsStr::new(PIPE_NAME).encode_wide().chain(std::iter::once(0)).collect();
    let handle = unsafe {
        CreateFileW(
            windows::core::PCWSTR(name.as_ptr()),
            (windows::Win32::Storage::FileSystem::FILE_GENERIC_READ.0
                | windows::Win32::Storage::FileSystem::FILE_GENERIC_WRITE.0),
            FILE_SHARE_MODE::default(),
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES::default(),
            None,
        )
    };
    if handle.is_err() || handle.as_ref().unwrap() == &INVALID_HANDLE_VALUE {
        eprintln!("[pipe-client] connect failed: {:?}", handle.as_ref().err());
        return None;
    }
    let pipe = handle.unwrap();

    let payload = body.to_string();
    let len_buf = (payload.len() as u32).to_be_bytes();
    if !write_all(pipe, &len_buf) {
        unsafe { let _ = CloseHandle(pipe); }
        return None;
    }
    if !write_all(pipe, payload.as_bytes()) {
        unsafe { let _ = CloseHandle(pipe); }
        return None;
    }

    eprintln!("[pipe-client] sent request, reading response");
    // read response with timeout via a thread
    let (tx, rx) = mpsc::channel();
    let pipe_raw = pipe.0 as usize;
    std::thread::spawn(move || {
        let h = HANDLE(pipe_raw as _);
        let mut len_buf = [0u8; 4];
        if !read_exact(h, &mut len_buf) {
            eprintln!("[pipe-client] read_exact len failed");
            let _ = tx.send(None);
            return;
        }
        let len = u32::from_be_bytes(len_buf) as usize;
        if len == 0 || len > 1024 * 1024 {
            let _ = tx.send(None);
            return;
        }
        let mut buf = vec![0u8; len];
        if !read_exact(h, &mut buf) {
            let _ = tx.send(None);
            return;
        }
        let s = String::from_utf8(buf).ok();
        let v = s.and_then(|t| serde_json::from_str(&t).ok());
        let _ = tx.send(v);
    });

    let result = rx.recv_timeout(Duration::from_secs(310)).ok().flatten();
    unsafe { let _ = CloseHandle(pipe); }
    result
}

/// Resolve a pending request from the frontend.
pub fn resolve(id: &str, decision: Value) -> bool {
    let tx = {
        let mut map = pending().lock().expect("pending");
        map.remove(id)
    };
    if let Some(tx) = tx {
        tx.send(decision).is_ok()
    } else {
        false
    }
}

/// Convert a frontend AgentResult into a generic decision.
pub fn to_decision(reply: &Value) -> Value {
    match reply.get("type").and_then(Value::as_str) {
        Some("allow") => json!({"action": "allow", "always": reply.get("always").and_then(Value::as_bool).unwrap_or(false)}),
        Some("deny") => json!({"action": "deny"}),
        Some("choice") => json!({"action": "choice", "index": reply.get("index").cloned().unwrap_or(Value::Null)}),
        Some("text") => json!({"action": "text", "value": reply.get("value").cloned().unwrap_or(Value::Null)}),
        Some("later") => json!({"action": "ask", "reason": "later"}),
        _ => json!({"action": "ask", "reason": "unreadable answer"}),
    }
}

pub fn spawn_server(app: AppHandle) {
    std::thread::Builder::new()
        .name(String::from("miro-pipe"))
        .spawn(move || serve(app))
        .ok();
}