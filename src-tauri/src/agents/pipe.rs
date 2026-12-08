//! Tauri-free core of the named-pipe bridge.
//!
//! All pipe server/client logic, the pending map, framing, timeout and decision
//! rendering live here so they can be unit-tested without pulling in Tauri
//! (and therefore without the WebView2 runtime that crashes test binaries).
//!
//! Security model:
//!  - the pipe name is derived from the current user's **SID** (not `USERNAME`),
//!    so the app and every hook always compute the same name;
//!  - the pipe gets an explicit DACL that grants access to the current user's
//!    SID only, and `PIPE_REJECT_REMOTE_CLIENTS` disables remote clients;
//!  - the hook verifies that the process that owns the pipe server is the Miro
//!    executable before it writes anything, and otherwise prints nothing;
//!  - a named mutex keeps a second Miro from starting.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, HANDLE, HLOCAL, LocalFree, ERROR_ALREADY_EXISTS,
    INVALID_HANDLE_VALUE,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
    TokenUser,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FlushFileBuffers, ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_MODE,
    OPEN_EXISTING,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeServerProcessId,
    PeekNamedPipe, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

const PIPE_ACCESS_DUPLEX: FILE_FLAGS_AND_ATTRIBUTES = FILE_FLAGS_AND_ATTRIBUTES(3);
const FILE_FLAG_FIRST_PIPE_INSTANCE: FILE_FLAGS_AND_ATTRIBUTES =
    FILE_FLAGS_AND_ATTRIBUTES(0x00080000);

/// Current user's SID as a string (e.g. `S-1-5-21-...`), cached.
pub fn current_user_sid() -> Option<String> {
    static SID: OnceLock<Option<String>> = OnceLock::new();
    SID.get_or_init(compute_user_sid).clone()
}

fn compute_user_sid() -> Option<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let mut len = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut len);
        if len == 0 {
            let _ = CloseHandle(token);
            return None;
        }
        let mut buf = vec![0u8; len as usize];
        let res = GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
            len,
            &mut len,
        );
        let _ = CloseHandle(token);
        res.ok()?;
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut sid_ptr = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut sid_ptr).ok()?;
        let text = sid_ptr.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(sid_ptr.0 as *mut core::ffi::c_void)));
        text
    }
}

/// Pipe name for the current user. Uses the SID so two sessions of the same
/// account meet, and different accounts never collide.
pub fn pipe_name() -> String {
    match current_user_sid() {
        Some(sid) => format!(r"\\.\pipe\miro-agent-requests-{sid}"),
        None => {
            // Fall back to the login name if the token can't be queried.
            let user = std::env::var("USERNAME")
                .or_else(|_| std::env::var("USER"))
                .unwrap_or_else(|_| String::from("user"));
            format!(r"\\.\pipe\miro-agent-requests-{user}")
        }
    }
}

/// Single source of truth for the request timeout.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(90);

pub fn request_timeout() -> Duration {
    std::env::var("MIRO_TEST_REQUEST_TIMEOUT_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .map(Duration::from_secs)
        .unwrap_or(REQUEST_TIMEOUT)
}

/// Keeps a security descriptor alive for as long as the pipe is being created.
struct PipeSecurity {
    sa: SECURITY_ATTRIBUTES,
    _descriptor: PSECURITY_DESCRIPTOR,
}

/// An SDDL descriptor that grants generic-all to the current user's SID only,
/// with a protected DACL (no inherited entries).
fn pipe_security() -> Option<PipeSecurity> {
    let sid = current_user_sid()?;
    let sddl = HSTRING::from(format!("D:P(A;;GA;;;{sid})"));
    let mut descriptor = PSECURITY_DESCRIPTOR(std::ptr::null_mut());
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(sddl.as_ptr()),
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )
        .ok()?;
    }
    let sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: BOOL(0),
    };
    Some(PipeSecurity {
        sa,
        _descriptor: descriptor,
    })
}

/// Create one pipe instance with the locked-down DACL. Returns
/// `INVALID_HANDLE_VALUE` on failure (the caller inspects `GetLastError`).
fn create_pipe_instance(name: &str, first: bool) -> HANDLE {
    let security = pipe_security();
    let sa = security.as_ref().map(|s| &s.sa as *const SECURITY_ATTRIBUTES);
    let flags = if first {
        PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE
    } else {
        PIPE_ACCESS_DUPLEX
    };
    unsafe {
        CreateNamedPipeW(
            &HSTRING::from(name),
            flags,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1, // single instance, sequential handling
            64 * 1024,
            64 * 1024,
            0,
            sa,
        )
    }
}

/// Acquire a per-user named mutex. Returns `false` when another Miro already
/// owns it; the caller should exit cleanly. A successful handle is intentionally
/// kept alive for the life of the process.
pub fn acquire_single_instance() -> bool {
    let name = match current_user_sid() {
        Some(sid) => format!(r"miro-single-instance-{sid}"),
        None => String::from("miro-single-instance"),
    };
    match unsafe { CreateMutexW(None, true, &HSTRING::from(name)) } {
        Ok(handle) => {
            let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
            // Hold the handle for the life of the process; closing it would
            // release the mutex.
            let _ = handle;
            !already
        }
        // If the mutex can't be created, don't block the app from starting.
        Err(_) => true,
    }
}

static PENDING: OnceLock<Mutex<HashMap<String, mpsc::Sender<Value>>>> = OnceLock::new();

fn pending() -> &'static Mutex<HashMap<String, mpsc::Sender<Value>>> {
    PENDING.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(Clone)]
pub struct PipeCore {
    inner: Arc<Inner>,
    pipe_name: String,
}

#[derive(Default)]
struct Inner {
    counter: AtomicU64,
}

impl PipeCore {
    pub fn new() -> Self {
        Self::with_name(pipe_name())
    }

    pub fn with_name(name: String) -> Self {
        Self {
            inner: Arc::new(Inner::default()),
            pipe_name: name,
        }
    }

    pub fn pipe_name(&self) -> &str {
        &self.pipe_name
    }

    fn next_id(&self) -> String {
        let count = self.inner.counter.fetch_add(1, Ordering::Relaxed);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|e| e.as_millis())
            .unwrap_or(0);
        format!("req-{stamp}-{count}")
    }

    pub fn normalize(&self, input: Value) -> Value {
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
        if let Some(obj) = input.as_object() {
            for (k, v) in obj {
                if !map.contains_key(k) {
                    map.insert(k.clone(), v.clone());
                }
            }
        }
        base
    }

    /// Handle one connection: read request, hold, write decision.
    ///
    /// While the request is pending the server polls `PeekNamedPipe`; if the
    /// hook's connection breaks (the hook was killed, its host exited) the
    /// pending entry is removed immediately, `on_resolved` fires so the card
    /// disappears, and the hold is released. No decision is written.
    pub fn handle_connection(
        &self,
        pipe: HANDLE,
        on_request: &(dyn Fn(&Value) + Send + Sync),
        on_resolved: &(dyn Fn(&str) + Send + Sync),
    ) {
        let Some(input) = read_frame(pipe) else {
            unsafe {
                let _ = CloseHandle(pipe);
            }
            return;
        };
        let input = serde_json::from_str::<Value>(&input).unwrap_or_else(|_| json!({}));
        let request = self.normalize(input);
        let decision =
            self.wait_decision(&request, &|| client_connected(pipe), on_request, on_resolved);
        let Some(decision) = decision else {
            // The hook is gone: nothing to answer, just clean up.
            unsafe {
                let _ = DisconnectNamedPipe(pipe);
                let _ = CloseHandle(pipe);
            }
            return;
        };
        let _ = write_frame(pipe, &decision.to_string());
        unsafe {
            let _ = FlushFileBuffers(pipe);
        }
        std::thread::sleep(Duration::from_millis(50));
        unsafe {
            let _ = DisconnectNamedPipe(pipe);
            let _ = CloseHandle(pipe);
        }
    }

    /// Announce a request, hold it until the card answers, then settle it.
    ///
    /// `alive` is polled while waiting; when it returns false the caller's
    /// connection is gone, so the card is dropped and `None` comes back. The
    /// pipe server and the loopback HTTP bridge share this flow.
    pub fn wait_decision(
        &self,
        request: &Value,
        alive: &dyn Fn() -> bool,
        on_request: &(dyn Fn(&Value) + Send + Sync),
        on_resolved: &(dyn Fn(&str) + Send + Sync),
    ) -> Option<Value> {
        let id = request["id"].as_str().unwrap_or_default().to_string();
        let (tx, rx) = mpsc::channel::<Value>();

        pending().lock().expect("pending").insert(id.clone(), tx);
        on_request(request);

        let deadline = Instant::now() + request_timeout();
        let mut outcome: Option<Value> = None;
        let mut disconnected = false;
        loop {
            match rx.try_recv() {
                Ok(value) => {
                    outcome = Some(value);
                    break;
                }
                Err(TryRecvError::Disconnected) => break,
                Err(TryRecvError::Empty) => {}
            }
            if !alive() {
                disconnected = true;
                break;
            }
            if Instant::now() >= deadline {
                outcome = Some(json!({"action": "ask", "reason": "no answer in time"}));
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }

        pending().lock().expect("pending").remove(&id);
        on_resolved(&id);

        if disconnected {
            None
        } else {
            Some(outcome.unwrap_or_else(|| json!({"action": "ask", "reason": "no answer in time"})))
        }
    }

    /// Ids still waiting for a card answer (both transports).
    pub fn waiting(&self) -> Vec<String> {
        pending()
            .lock()
            .expect("pending")
            .keys()
            .cloned()
            .collect()
    }

    /// Run the server loop. Returns `false` if another server already owns the
    /// name (a second Miro), otherwise never returns.
    pub fn serve<F, G>(&self, on_request: F, on_resolved: G) -> bool
    where
        F: Fn(&Value) + Send + Sync + 'static,
        G: Fn(&str) + Send + Sync + 'static,
    {
        let on_request = Arc::new(on_request);
        let on_resolved = Arc::new(on_resolved);
        let name = self.pipe_name.clone();
        let mut first_instance = true;
        loop {
            let is_first = first_instance;
            first_instance = false;
            let pipe = create_pipe_instance(&name, is_first);
            if pipe == INVALID_HANDLE_VALUE {
                if is_first {
                    // The very first instance could not be created: the name is
                    // already owned by another Miro (or unusable). Fail safe.
                    return false;
                }
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            let _ = unsafe { ConnectNamedPipe(pipe, None) };
            let on_req = on_request.clone();
            let on_res = on_resolved.clone();
            self.handle_connection(pipe, &*on_req, &*on_res);
        }
    }

    /// Hook-side client (no server-image check; used by tests and internal callers).
    pub fn ask(&self, body: &Value) -> Option<Value> {
        ask_pipe(&self.pipe_name, body, false)
    }

    /// Hook-side client that first verifies the pipe is served by this Miro.
    pub fn ask_verified(&self, body: &Value) -> Option<Value> {
        ask_pipe(&self.pipe_name, body, true)
    }

    /// Resolve a pending request.
    pub fn resolve(&self, id: &str, decision: Value) -> bool {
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
}

/// True while the client end of the pipe is still connected.
fn client_connected(pipe: HANDLE) -> bool {
    let mut available = 0u32;
    unsafe {
        PeekNamedPipe(pipe, None, 0, None, Some(&mut available), None).is_ok()
    }
}

/// The image path of the process that owns the server end of `pipe`.
fn server_image(pipe: HANDLE) -> Option<PathBuf> {
    unsafe {
        let mut pid = 0u32;
        GetNamedPipeServerProcessId(pipe, &mut pid).ok()?;
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = vec![0u16; 32 * 1024];
        let mut size = buffer.len() as u32;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(process);
        result.ok()?;
        Some(PathBuf::from(String::from_utf16_lossy(
            &buffer[..size as usize],
        )))
    }
}

/// Compare a server image path with the expected executable. Same full path or
/// same file name (case-insensitive) counts as a match.
pub fn same_image(server: &Path, expected: &Path) -> bool {
    if server.as_os_str().eq_ignore_ascii_case(expected.as_os_str()) {
        return true;
    }
    match (server.file_name(), expected.file_name()) {
        (Some(a), Some(b)) => a
            .to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy()),
        _ => false,
    }
}

/// Verify that the process serving this pipe is the Miro executable. Any
/// failure (no PID, can't open the process, different image) is a rejection.
pub fn server_is_miro(pipe: HANDLE) -> bool {
    let Ok(expected) = std::env::current_exe() else {
        return false;
    };
    match server_image(pipe) {
        Some(image) => same_image(&image, &expected),
        None => false,
    }
}

/// Standalone ask. With `verify` set, refuse to send anything unless the pipe
/// server is this same Miro executable.
pub fn ask_pipe(pipe_name: &str, body: &Value, verify: bool) -> Option<Value> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    let name: Vec<u16> = OsStr::new(pipe_name)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut handle = Err(windows::core::Error::from_hresult(windows::core::HRESULT(0)));
    for _ in 0..10 {
        handle = unsafe {
            CreateFileW(
                PCWSTR(name.as_ptr()),
                windows::Win32::Storage::FileSystem::FILE_GENERIC_READ.0
                    | windows::Win32::Storage::FileSystem::FILE_GENERIC_WRITE.0,
                FILE_SHARE_MODE::default(),
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES::default(),
                None,
            )
        };
        if handle.is_ok() && handle.as_ref().unwrap() != &INVALID_HANDLE_VALUE {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    if handle.is_err() || handle.as_ref().unwrap() == &INVALID_HANDLE_VALUE {
        return None;
    }
    let pipe = handle.unwrap();

    if verify && !server_is_miro(pipe) {
        unsafe {
            let _ = CloseHandle(pipe);
        }
        return None;
    }

    let payload = body.to_string();
    let len_buf = (payload.len() as u32).to_be_bytes();
    if !write_all(pipe, &len_buf) {
        unsafe {
            let _ = CloseHandle(pipe);
        }
        return None;
    }
    if !write_all(pipe, payload.as_bytes()) {
        unsafe {
            let _ = CloseHandle(pipe);
        }
        return None;
    }

    let (tx, rx) = mpsc::channel();
    let pipe_raw = pipe.0 as usize;
    std::thread::spawn(move || {
        let h = HANDLE(pipe_raw as _);
        let mut len_buf = [0u8; 4];
        if !read_exact(h, &mut len_buf) {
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
    unsafe {
        let _ = CloseHandle(pipe);
    }
    result
}

pub fn to_decision(reply: &Value) -> Value {
    match reply.get("type").and_then(Value::as_str) {
        Some("allow") => json!({
            "action": "allow",
            "always": reply.get("always").and_then(Value::as_bool).unwrap_or(false)
        }),
        Some("deny") => json!({"action": "deny"}),
        Some("choice") => json!({"action": "choice", "index": reply.get("index").cloned().unwrap_or(Value::Null)}),
        Some("text") => json!({"action": "text", "value": reply.get("value").cloned().unwrap_or(Value::Null)}),
        Some("later") => json!({"action": "ask", "reason": "later"}),
        _ => json!({"action": "ask", "reason": "unreadable answer"}),
    }
}

// --- framing helpers ---

fn read_frame(pipe: HANDLE) -> Option<String> {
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
        let res = unsafe { ReadFile(pipe, Some(&mut buf[off..]), Some(&mut read), None) };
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
        let res = unsafe { WriteFile(pipe, Some(&buf[off..]), Some(&mut written), None) };
        if res.is_err() || written == 0 {
            return false;
        }
        off += written as usize;
    }
    true
}

// Expose framing for tests (the mock client uses them).
#[cfg(test)]
pub fn write_all_pub(pipe: HANDLE, buf: &[u8]) -> bool {
    write_all(pipe, buf)
}

/// SIDs listed in a kernel object's DACL (used by the DACL test).
#[cfg(test)]
fn dacl_sids(handle: HANDLE) -> Vec<String> {
    use windows::Win32::Security::Authorization::{GetSecurityInfo, SE_KERNEL_OBJECT};
    use windows::Win32::Security::{
        AclSizeInformation, GetAce, GetAclInformation, ACCESS_ALLOWED_ACE, ACL_SIZE_INFORMATION,
        DACL_SECURITY_INFORMATION, ACL, PSID,
    };
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut descriptor = PSECURITY_DESCRIPTOR(std::ptr::null_mut());
    let error = unsafe {
        GetSecurityInfo(
            handle,
            SE_KERNEL_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(&mut dacl),
            None,
            Some(&mut descriptor),
        )
    };
    if error.0 != 0 || dacl.is_null() {
        return Vec::new();
    }
    let mut info = ACL_SIZE_INFORMATION::default();
    let ok = unsafe {
        GetAclInformation(
            dacl,
            &mut info as *mut _ as *mut core::ffi::c_void,
            std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
            AclSizeInformation,
        )
    };
    let mut sids = Vec::new();
    if ok.is_ok() {
        for index in 0..info.AceCount {
            let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
            if unsafe { GetAce(dacl, index, &mut ace) }.is_ok() && !ace.is_null() {
                let ace = unsafe { &*(ace as *const ACCESS_ALLOWED_ACE) };
                let sid = PSID(&ace.SidStart as *const _ as *mut core::ffi::c_void);
                let mut text = PWSTR::null();
                if unsafe { ConvertSidToStringSidW(sid, &mut text) }.is_ok() {
                    if let Ok(s) = unsafe { text.to_string() } {
                        sids.push(s);
                    }
                    let _ = unsafe {
                        LocalFree(Some(HLOCAL(text.0 as *mut core::ffi::c_void)))
                    };
                }
            }
        }
    }
    let _ = unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
    sids
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::thread;

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn unique_name() -> String {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        format!(r"\\.\pipe\miro-test-{}-{}", std::process::id(), n)
    }

    fn start_server(core: &PipeCore) {
        let name = core.pipe_name().to_string();
        let core = core.clone();
        thread::spawn(move || {
            core.serve(|_| {}, |_| {});
        });
        for _ in 0..50 {
            if probe_pipe(&name) {
                thread::sleep(Duration::from_millis(100));
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn probe_pipe(name: &str) -> bool {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        let name_w: Vec<u16> = OsStr::new(name)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let h = unsafe {
            CreateFileW(
                PCWSTR(name_w.as_ptr()),
                windows::Win32::Storage::FileSystem::FILE_GENERIC_READ.0
                    | windows::Win32::Storage::FileSystem::FILE_GENERIC_WRITE.0,
                FILE_SHARE_MODE::default(),
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES::default(),
                None,
            )
        };
        if h.is_err() || h.as_ref().unwrap() == &INVALID_HANDLE_VALUE {
            return false;
        }
        unsafe {
            let _ = CloseHandle(h.unwrap());
        }
        true
    }

    fn connect(name: &str) -> Option<HANDLE> {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        let name_w: Vec<u16> = OsStr::new(name)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let h = unsafe {
            CreateFileW(
                PCWSTR(name_w.as_ptr()),
                windows::Win32::Storage::FileSystem::FILE_GENERIC_READ.0
                    | windows::Win32::Storage::FileSystem::FILE_GENERIC_WRITE.0,
                FILE_SHARE_MODE::default(),
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES::default(),
                None,
            )
        };
        match h {
            Ok(pipe) if pipe != INVALID_HANDLE_VALUE => Some(pipe),
            _ => None,
        }
    }

    #[test]
    fn round_trip_allow() {
        let core = PipeCore::with_name(unique_name());
        start_server(&core);
        let body = json!({"id": "t-allow", "agent": "Claude Code"});
        let core2 = core.clone();
        let handle = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            core2.resolve("t-allow", to_decision(&json!({"type": "allow", "always": false})))
        });
        let res = core.ask(&body);
        let _ = handle.join();
        assert!(res.is_some(), "expected a decision");
        assert_eq!(res.unwrap()["action"], "allow");
    }

    #[test]
    fn round_trip_deny() {
        let core = PipeCore::with_name(unique_name());
        start_server(&core);
        let body = json!({"id": "t-deny", "agent": "Claude Code"});
        let core2 = core.clone();
        let handle = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            core2.resolve("t-deny", to_decision(&json!({"type": "deny"})))
        });
        let res = core.ask(&body);
        let _ = handle.join();
        assert!(res.is_some(), "expected a decision");
        assert_eq!(res.unwrap()["action"], "deny");
    }

    #[test]
    fn double_resolve_second_returns_false() {
        let core = PipeCore::with_name(unique_name());
        start_server(&core);
        let body = json!({"id": "t-double", "agent": "Claude Code"});
        let c1 = core.clone();
        let c2 = core.clone();
        let h1 = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            c1.resolve("t-double", to_decision(&json!({"type": "allow"})))
        });
        let h2 = thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            c2.resolve("t-double", to_decision(&json!({"type": "deny"})))
        });
        let _ = core.ask(&body);
        let r1 = h1.join().unwrap();
        let r2 = h2.join().unwrap();
        assert!(r1, "first resolve should succeed");
        assert!(!r2, "second resolve should fail");
    }

    #[test]
    fn resolve_unknown_id_returns_false() {
        let core = PipeCore::with_name(unique_name());
        assert!(!core.resolve("nonexistent", to_decision(&json!({"type": "allow"}))));
    }

    #[test]
    fn timeout_returns_ask() {
        unsafe { std::env::set_var("MIRO_TEST_REQUEST_TIMEOUT_SECS", "1") };
        let core = PipeCore::with_name(unique_name());
        start_server(&core);
        let body = json!({"id": "t-timeout", "agent": "Claude Code"});
        let res = core.ask(&body);
        unsafe { std::env::remove_var("MIRO_TEST_REQUEST_TIMEOUT_SECS") };
        assert!(res.is_some(), "timeout should produce an ask decision");
        assert_eq!(res.unwrap()["action"], "ask");
    }

    #[test]
    fn ask_returns_none_when_no_server() {
        let core = PipeCore::with_name(unique_name());
        let body = json!({"id": "t-none"});
        let res = core.ask(&body);
        assert!(res.is_none(), "no server should yield None");
    }

    #[test]
    fn queue_order() {
        let core = PipeCore::with_name(unique_name());
        start_server(&core);
        let body1 = json!({"id": "q1", "agent": "Claude Code"});
        let body2 = json!({"id": "q2", "agent": "Claude Code"});
        let c = core.clone();
        let h1 = thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            c.resolve("q1", to_decision(&json!({"type": "allow"})))
        });
        let r1 = core.ask(&body1);
        let _ = h1.join();
        assert_eq!(r1.unwrap()["action"], "allow");
        thread::sleep(Duration::from_millis(200));

        let c2 = core.clone();
        let h2 = thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            c2.resolve("q2", to_decision(&json!({"type": "deny"})))
        });
        let r2 = core.ask(&body2);
        let _ = h2.join();
        assert_eq!(r2.unwrap()["action"], "deny");
    }

    #[test]
    fn garbage_client_does_not_crash_server() {
        let core = PipeCore::with_name(unique_name());
        start_server(&core);
        let name = core.pipe_name().to_string();
        if let Some(pipe) = connect(&name) {
            let garbage = [0xFF, 0xFF, 0xFF, 0xFF];
            let _ = write_all_pub(pipe, &garbage);
            unsafe {
                let _ = CloseHandle(pipe);
            }
        }
        thread::sleep(Duration::from_millis(150));
        let body = json!({"id": "after-garbage", "agent": "Claude Code"});
        let core2 = core.clone();
        let h = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            core2.resolve("after-garbage", to_decision(&json!({"type": "allow"})))
        });
        let res = core.ask(&body);
        let _ = h.join();
        assert!(res.is_some());
    }

    /// A hook that connects, sends a request and then disappears (killed) must
    /// drop the card + release the hold within a second, without a decision.
    #[test]
    fn hook_disconnect_removes_pending_request() {
        let core = PipeCore::with_name(unique_name());
        let name = core.pipe_name().to_string();
        let (tx, rx) = mpsc::channel::<String>();
        let server = core.clone();
        let request_tx = tx.clone();
        let resolved_tx = tx.clone();
        thread::spawn(move || {
            server.serve(
                move |req| {
                    let _ = request_tx
                        .send(format!("request:{}", req["id"].as_str().unwrap_or("")));
                },
                move |id| {
                    let _ = resolved_tx.send(format!("resolved:{id}"));
                },
            );
        });
        for _ in 0..50 {
            if probe_pipe(&name) {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        thread::sleep(Duration::from_millis(80));

        // Connect, send a frame, then drop the connection without reading.
        let pipe = connect(&name).expect("client connects");
        let payload = json!({"id": "drop-me", "agent": "Claude Code"}).to_string();
        let mut frame = (payload.len() as u32).to_be_bytes().to_vec();
        frame.extend_from_slice(payload.as_bytes());
        assert!(write_all_pub(pipe, &frame));
        unsafe {
            let _ = CloseHandle(pipe);
        }

        let start = Instant::now();
        let mut resolved = false;
        while start.elapsed() < Duration::from_secs(2) {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(message) if message == "resolved:drop-me" => {
                    resolved = true;
                    break;
                }
                Ok(_) => {}
                Err(_) => {}
            }
        }
        assert!(
            resolved,
            "the server should resolve 'drop-me' after the client disconnects"
        );
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "resolve should happen within 1s, took {:?}",
            start.elapsed()
        );
    }

    #[test]
    fn second_server_instance_is_refused() {
        let name = unique_name();
        let first = PipeCore::with_name(name.clone());
        thread::spawn(move || {
            first.serve(|_| {}, |_| {});
        });
        for _ in 0..50 {
            if probe_pipe(&name) {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        thread::sleep(Duration::from_millis(80));

        let second = PipeCore::with_name(name.clone());
        assert!(
            !second.serve(|_| {}, |_| {}),
            "a second server on the same pipe name must be refused"
        );
    }

    #[test]
    fn dacl_grants_only_the_current_user() {
        let name = unique_name();
        let handle = create_pipe_instance(&name, true);
        assert_ne!(handle, INVALID_HANDLE_VALUE, "pipe created");
        let sids = dacl_sids(handle);
        unsafe {
            let _ = CloseHandle(handle);
        }
        let expected = current_user_sid().expect("current user SID");
        assert_eq!(
            sids,
            vec![expected],
            "DACL should contain exactly the current user's SID"
        );
    }

    #[test]
    fn wrong_server_image_is_rejected() {
        let miro = PathBuf::from(r"C:\Program Files\Miro\miro.exe");
        assert!(same_image(&miro, &PathBuf::from(r"C:\Program Files\Miro\miro.exe")));
        assert!(same_image(&miro, &PathBuf::from(r"C:\elsewhere\MIRO.EXE")));
        assert!(!same_image(
            &PathBuf::from(r"C:\Temp\evil.exe"),
            &miro
        ));
        // In-process the server and the hook share one test image, so a
        // foreign-server check cannot be simulated; an unusable handle must
        // still be rejected.
        assert!(!server_is_miro(INVALID_HANDLE_VALUE));
    }
}
