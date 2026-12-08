//! Pointing each installed agent at Miro.
//!
//! A user should never edit a config file or run a script. On first launch the
//! app writes its own hook into every agent it can find, and Settings can turn
//! all of it off again. The hook command is this executable with `--hook
//! <agent>`, so nothing depends on Node, npm, or the repo being present.
//!
//! The agents with a native permission event and documented user-level config
//! are wired here (Claude Code, Codex, ZCode, opencode). Devin is project-level
//! only and Kimi Code's permission event is observation-only, so neither is
//! wired; both are still listed so Settings can say so.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

/// The adapter source opencode loads as a plugin. Baked into the binary so an
/// installed app carries it.
const OPENCODE_PLUGIN: &str =
    include_str!("../../../integrations/opencode/agent-requests.ts");

const CLAUDE_MATCHER: &str = "Bash|Edit|Write|NotebookEdit|MultiEdit|WebFetch|mcp__.*";
const CODEX_MATCHER: &str = "^Bash$|^Shell$|^Exec$|^exec$|^unified_exec$|^apply_patch$|^Edit$|^Write$|^MultiEdit$|^WebFetch$|^mcp__.*$";
const HOOK_TIMEOUT_SECS: u64 = 310;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStatus {
    pub id: String,
    pub name: String,
    pub installed: bool,
    pub wired: bool,
    /// `connected` | `installed` | `notInstalled` | `limited` | `unsupported`.
    pub state: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentsState {
    pub enabled: bool,
    pub agents: Vec<AgentStatus>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct AgentPrefs {
    enabled: bool,
}

impl Default for AgentPrefs {
    fn default() -> Self {
        // First launch: wired, because a notification that has to be switched
        // on is a notification nobody gets. Settings can turn it off.
        Self { enabled: true }
    }
}

const AGENTS: [(&str, &str); 6] = [
    ("claude", "Claude Code"),
    ("codex", "Codex"),
    ("zcode", "ZCode"),
    ("opencode", "opencode"),
    ("devin", "Devin"),
    ("kimi", "Kimi Code"),
];

fn home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

fn claude_settings() -> Option<PathBuf> {
    home().map(|dir| dir.join(".claude").join("settings.json"))
}

fn codex_hooks() -> Option<PathBuf> {
    home().map(|dir| dir.join(".codex").join("hooks.json"))
}

fn zcode_config() -> Option<PathBuf> {
    home().map(|dir| dir.join(".zcode").join("cli").join("config.json"))
}

/// Every `~/.config/opencode` this machine could be using. opencode reads the
/// dotfile path on Windows too, so the app must look at the same one instead
/// of inventing an `%APPDATA%` folder of its own. `USERPROFILE` leads because
/// that is the home the rest of this file uses; `HOME` is the same directory on
/// a normal Windows box but is what a shell-spawned agent resolves.
fn opencode_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for key in ["USERPROFILE", "HOME"] {
        if let Some(value) = std::env::var_os(key) {
            let dir = PathBuf::from(value).join(".config").join("opencode");
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }
    dirs
}

/// The config directory to write into: the one that already exists, otherwise
/// the conventional one (which `wire_opencode` creates on demand).
fn opencode_config_dir() -> Option<PathBuf> {
    let dirs = opencode_dirs();
    dirs.iter()
        .find(|dir| dir.is_dir())
        .cloned()
        .or_else(|| dirs.into_iter().next())
}

fn opencode_config() -> Option<PathBuf> {
    opencode_config_dir().map(|dir| dir.join("opencode.json"))
}

fn opencode_plugin() -> Option<PathBuf> {
    opencode_config_dir().map(|dir| dir.join("plugins").join("miro-agent-requests.ts"))
}

fn prefs_path(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_data_dir()
        .ok()
        .map(|dir| dir.join("agents.json"))
}

fn read_prefs(app: &AppHandle) -> AgentPrefs {
    prefs_path(app)
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn write_prefs(app: &AppHandle, prefs: &AgentPrefs) {
    let Some(path) = prefs_path(app) else { return };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(text) = serde_json::to_string_pretty(prefs) {
        let _ = fs::write(path, text);
    }
}

fn on_path(bin: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&path) {
        for ext in ["exe", "cmd", "bat", ""] {
            let name = if ext.is_empty() {
                bin.to_string()
            } else {
                format!("{bin}.{ext}")
            };
            if dir.join(name).is_file() {
                return true;
            }
        }
    }
    false
}

/// npm installs a `.cmd` shim into `%APPDATA%\npm` and only *sometimes* puts
/// that directory on PATH — an app launched from Explorer often inherits a
/// PATH without it, so the shim folder is checked directly as well.
fn npm_shim(bin: &str) -> bool {
    let Some(appdata) = std::env::var_os("APPDATA") else {
        return false;
    };
    let dir = PathBuf::from(appdata).join("npm");
    ["cmd", "exe", "bat", "ps1"]
        .iter()
        .any(|ext| dir.join(format!("{bin}.{ext}")).is_file())
}

/// opencode counts as installed when the binary is reachable (PATH or npm's
/// shim folder) **or** when its config directory is already there — a machine
/// that has run `opencode` once has the folder even if the shim moved.
fn opencode_installed() -> bool {
    on_path("opencode")
        || npm_shim("opencode")
        || opencode_dirs().iter().any(|dir| dir.is_dir())
}

fn installed(id: &str) -> bool {
    match id {
        "claude" => {
            claude_settings()
                .and_then(|path| path.parent().map(Path::to_path_buf))
                .map(|dir| dir.is_dir())
                .unwrap_or(false)
                || on_path("claude")
        }
        "codex" => {
            codex_hooks()
                .and_then(|path| path.parent().map(Path::to_path_buf))
                .map(|dir| dir.is_dir())
                .unwrap_or(false)
                || on_path("codex")
        }
        "opencode" => opencode_installed(),
        "zcode" => {
            zcode_config()
                .and_then(|path| path.parent().map(Path::to_path_buf))
                .map(|dir| dir.is_dir())
                .unwrap_or(false)
                || on_path("zcode")
        }
        _ => false,
    }
}

fn wired(id: &str) -> bool {
    let needle = format!("--hook {id}");
    match id {
        "claude" => claude_settings()
            .and_then(|path| fs::read_to_string(path).ok())
            .map(|text| text.contains(&needle))
            .unwrap_or(false),
        "codex" => codex_hooks()
            .and_then(|path| fs::read_to_string(path).ok())
            .map(|text| text.contains(&needle))
            .unwrap_or(false),
        "opencode" => opencode_plugin()
            .map(|path| path.is_file())
            .unwrap_or(false),
        "zcode" => zcode_config()
            .and_then(|path| fs::read_to_string(path).ok())
            .map(|text| text.contains(&needle))
            .unwrap_or(false),
        _ => false,
    }
}

/// `<exe> --hook <agent>` — quoted, because the install path has a space in it
/// on a normal Windows machine.
fn hook_command(agent: &str) -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\" --hook {agent}", exe.display()))
}

fn read_json(path: &Path) -> Value {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .unwrap_or_else(|| json!({}))
}

fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let text = serde_json::to_string_pretty(value).map_err(|error| error.to_string())?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text).map_err(|error| error.to_string())?;
    fs::rename(&tmp, path).map_err(|error| error.to_string())
}

/// Append one hook entry to a file, keeping everything the user already had.
///
/// `path` is the chain of keys leading to the object that holds the event
/// array: Claude nests it under `hooks`, Codex puts it at the root.
fn add_hook_entry(
    file: &Path,
    path: &[&str],
    event: &str,
    matcher: &str,
    command: &str,
) -> Result<(), String> {
    let mut root = read_json(file);

    let mut cur = &mut root;
    for key in path {
        let object = cur
            .as_object_mut()
            .ok_or_else(|| String::from("config is not a JSON object"))?;
        cur = object
            .entry((*key).to_string())
            .or_insert_with(|| json!({}));
        if !cur.is_object() {
            return Err(String::from("config entry is not an object"));
        }
    }
    let object = cur
        .as_object_mut()
        .ok_or_else(|| String::from("config is not a JSON object"))?;
    let groups = object
        .entry(event.to_string())
        .or_insert_with(|| json!([]));
    let Some(groups) = groups.as_array_mut() else {
        return Err(String::from("event entry is not an array"));
    };

    let already = groups.iter().any(|group| {
        group
            .get("hooks")
            .and_then(Value::as_array)
            .map(|hooks| {
                hooks.iter().any(|hook| {
                    hook.get("command")
                        .and_then(Value::as_str)
                        .map(|text| text == command)
                        .unwrap_or(false)
                })
            })
            .unwrap_or(false)
    });
    if already {
        return Ok(());
    }

    groups.push(json!({
        "matcher": matcher,
        "hooks": [{
            "type": "command",
            "command": command,
            "timeout": HOOK_TIMEOUT_SECS,
        }],
    }));
    write_json(file, &root)
}

/// Drop every hook group that runs our command; other groups stay untouched.
fn drop_hook_entries(file: &Path, path: &[&str], agent: &str, events: &[&str]) {
    let needle = format!("--hook {agent}");
    let Ok(text) = fs::read_to_string(file) else {
        return;
    };
    let Ok(mut root) = serde_json::from_str::<Value>(&text) else {
        return;
    };

    // Walk into the nested object (Claude: hooks) when present.
    let mut cur = &mut root;
    for key in path {
        match cur.get_mut(*key) {
            Some(next) => cur = next,
            None => return,
        }
    }
    let Some(object) = cur.as_object_mut() else {
        return;
    };
    for &key in events {
        let Some(groups) = object.get_mut(key).and_then(Value::as_array_mut) else {
            continue;
        };
        groups.retain(|group| {
            !group
                .get("hooks")
                .and_then(Value::as_array)
                .map(|hooks| {
                    hooks.iter().any(|hook| {
                        hook.get("command")
                            .and_then(Value::as_str)
                            .map(|text| text.contains(&needle))
                            .unwrap_or(false)
                    })
                })
                .unwrap_or(false)
        });
        if groups.is_empty() {
            object.remove(key);
        }
    }
    // Remove the empty nested object we might have left behind.
    if path.len() == 1 {
        if let Some(root_obj) = root.as_object() {
            if root_obj
                .get(path[0])
                .and_then(Value::as_object)
                .map(|obj| obj.is_empty())
                .unwrap_or(false)
            {
                if let Some(root_obj) = root.as_object_mut() {
                    root_obj.remove(path[0]);
                }
            }
        }
    }
    let _ = write_json(file, &root);
}

fn backup_file(path: &Path) {
    let backup = path.with_extension("json.miro-backup");
    if !backup.exists() && path.exists() {
        let _ = fs::copy(path, &backup);
    }
}

fn wire_claude() -> Result<(), String> {
    let file = claude_settings().ok_or_else(|| String::from("no home directory"))?;
    backup_file(&file);
    let command = hook_command("claude").ok_or_else(|| String::from("no executable path"))?;
    // Migrate: drop any old Miro PreToolUse entry first.
    drop_hook_entries(&file, &["hooks"], "claude", &["PreToolUse"]);
    add_hook_entry(&file, &["hooks"], "PermissionRequest", CLAUDE_MATCHER, &command)
}

fn wire_codex() -> Result<(), String> {
    let file = codex_hooks().ok_or_else(|| String::from("no home directory"))?;
    backup_file(&file);
    let command = hook_command("codex").ok_or_else(|| String::from("no executable path"))?;
    // Migrate: Codex used to be wired to PreToolUse; PermissionRequest is the
    // event that only fires when Codex would actually ask.
    drop_hook_entries(&file, &[], "codex", &["PreToolUse"]);
    add_hook_entry(&file, &[], "PermissionRequest", CODEX_MATCHER, &command)
}

fn wire_zcode() -> Result<(), String> {
    let file = zcode_config().ok_or_else(|| String::from("no home directory"))?;
    backup_file(&file);
    let command = hook_command("zcode").ok_or_else(|| String::from("no executable path"))?;
    // ZCode only runs configuration hooks when hooks.enabled is true.
    set_zcode_enabled(&file)?;
    drop_hook_entries(&file, &["hooks", "events"], "zcode", &["PreToolUse"]);
    add_hook_entry(
        &file,
        &["hooks", "events"],
        "PermissionRequest",
        CODEX_MATCHER,
        &command,
    )
}

fn set_zcode_enabled(file: &Path) -> Result<(), String> {
    let mut root = read_json(file);
    let object = root
        .as_object_mut()
        .ok_or_else(|| String::from("bad zcode config"))?;
    let hooks = object
        .entry(String::from("hooks"))
        .or_insert_with(|| json!({}));
    let hooks = hooks
        .as_object_mut()
        .ok_or_else(|| String::from("bad zcode hooks"))?;
    hooks.insert(String::from("enabled"), json!(true));
    write_json(file, &root)
}

fn wire_opencode() -> Result<(), String> {
    let plugin = opencode_plugin().ok_or_else(|| String::from("no home directory"))?;
    if let Some(parent) = plugin.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    fs::write(&plugin, OPENCODE_PLUGIN).map_err(|error| error.to_string())?;

    // opencode allows bash and edits by default, so it would never ask and the
    // card would never appear. Set it to ask — but never override a permission
    // block the user already wrote: their rules win.
    if let Some(config) = opencode_config() {
        let mut root = read_json(&config);
        let object = root.as_object_mut().ok_or_else(|| String::from("bad opencode config"))?;
        if !object.contains_key("permission") {
            object.insert("permission".into(), json!({ "bash": "ask", "edit": "ask" }));
            write_json(&config, &root)?;
        }
    }
    Ok(())
}

fn uninstall() {
    if let Some(file) = claude_settings() {
        drop_hook_entries(&file, &["hooks"], "claude", &["PreToolUse", "PermissionRequest"]);
    }
    if let Some(file) = codex_hooks() {
        drop_hook_entries(&file, &[], "codex", &["PreToolUse", "PermissionRequest"]);
    }
    if let Some(file) = zcode_config() {
        drop_hook_entries(
            &file,
            &["hooks", "events"],
            "zcode",
            &["PreToolUse", "PermissionRequest"],
        );
    }
    if let Some(plugin) = opencode_plugin() {
        let _ = fs::remove_file(plugin);
    }
}

fn ensure() {
    for (id, name) in AGENTS {
        if !installed(id) {
            continue;
        }
        let result = match id {
            "claude" => wire_claude(),
            "codex" => wire_codex(),
            "zcode" => wire_zcode(),
            "opencode" => wire_opencode(),
            _ => Ok(()),
        };
        if let Err(error) = result {
            eprintln!("[agents] could not wire {name}: {error}");
        }
    }
}

fn state_of(id: &str) -> String {
    use crate::agents::adapters::adapter_for;
    let capability = adapter_for(id)
        .map(|adapter| adapter.capability())
        .unwrap_or(crate::agents::adapters::Capability::Unsupported);
    match capability {
        crate::agents::adapters::Capability::Unsupported => String::from("unsupported"),
        crate::agents::adapters::Capability::Limited => String::from("limited"),
        crate::agents::adapters::Capability::Connected => {
            if !installed(id) {
                String::from("notInstalled")
            } else if wired(id) {
                String::from("connected")
            } else {
                String::from("installed")
            }
        }
    }
}

pub fn status(app: &AppHandle) -> AgentsState {
    let prefs = read_prefs(app);
    AgentsState {
        enabled: prefs.enabled,
        agents: AGENTS
            .iter()
            .map(|(id, name)| AgentStatus {
                id: String::from(*id),
                name: String::from(*name),
                installed: installed(id),
                wired: wired(id),
                state: state_of(id),
            })
            .collect(),
    }
}

fn migrate() {
    if let Some(file) = claude_settings() {
        backup_file(&file);
        drop_hook_entries(&file, &["hooks"], "claude", &["PreToolUse"]);
    }
    if let Some(file) = codex_hooks() {
        backup_file(&file);
        drop_hook_entries(&file, &[], "codex", &["PreToolUse"]);
    }
    if let Some(file) = zcode_config() {
        backup_file(&file);
        drop_hook_entries(&file, &["hooks", "events"], "zcode", &["PreToolUse"]);
    }
}

pub fn set_enabled(app: &AppHandle, enabled: bool) -> AgentsState {
    write_prefs(app, &AgentPrefs { enabled });
    if enabled {
        migrate();
        ensure();
    } else {
        uninstall();
    }
    status(app)
}

/// First launch and every launch after it: keep the wiring true. If the app
/// moved, the hook command in the config is stale, so this rewrites it.
pub fn autowire(app: &AppHandle) {
    if read_prefs(app).enabled {
        migrate();
        ensure();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static SANDBOX_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// A throwaway home directory: these tests must never touch the real one.
    /// Serialized via SANDBOX_LOCK because the functions under test read
    /// USERPROFILE from the process environment (global state).
    fn sandbox() -> (PathBuf, std::sync::MutexGuard<'static, ()>) {
        let guard = SANDBOX_LOCK.lock().unwrap();
        let dir = std::env::temp_dir().join(format!(
            "miro-agents-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".claude")).unwrap();
        fs::create_dir_all(dir.join(".codex")).unwrap();
        fs::create_dir_all(dir.join(".zcode").join("cli")).unwrap();
        fs::create_dir_all(dir.join(".config").join("opencode")).unwrap();
        // Both, because opencode's config dir is resolved from either one: a
        // test that left HOME pointing at the real profile would write into the
        // developer's own ~/.config/opencode.
        unsafe {
            std::env::set_var("USERPROFILE", &dir);
            std::env::set_var("HOME", &dir);
        }
        (dir, guard)
    }

    #[test]
    fn wiring_adds_one_hook_and_keeps_what_was_there() {
        let (home, _guard) = sandbox();

        // Something the user already had must survive.
        let claude = home.join(".claude").join("settings.json");
        fs::write(&claude, r#"{"permissions":{"allow":["Bash(ls:*)"]}}"#).unwrap();

        wire_claude().unwrap();
        wire_claude().unwrap(); // idempotent: a second launch adds nothing
        wire_codex().unwrap();
        wire_zcode().unwrap();
        wire_opencode().unwrap();

        let claude_text = fs::read_to_string(&claude).unwrap();
        assert!(claude_text.contains("--hook claude"), "{claude_text}");
        assert!(claude_text.contains("Bash(ls:*)"), "the user's rules survive");
        assert_eq!(claude_text.matches("--hook claude").count(), 1);

        let codex_text = fs::read_to_string(home.join(".codex").join("hooks.json")).unwrap();
        assert!(codex_text.contains("--hook codex"), "{codex_text}");
        assert!(codex_text.contains("PermissionRequest"), "{codex_text}");

        let zcode_text = fs::read_to_string(
            home.join(".zcode").join("cli").join("config.json"),
        )
        .unwrap();
        assert!(zcode_text.contains("--hook zcode"), "{zcode_text}");
        assert!(zcode_text.contains("\"enabled\": true"), "{zcode_text}");

        let plugin = home
            .join(".config")
            .join("opencode")
            .join("plugins")
            .join("miro-agent-requests.ts");
        assert!(plugin.is_file());
        let config = fs::read_to_string(
            home.join(".config").join("opencode").join("opencode.json"),
        )
        .unwrap();
        assert!(config.contains("\"bash\": \"ask\""), "{config}");

        assert!(wired("claude") && wired("codex") && wired("opencode"));

        // Off removes our entries and leaves the rest alone.
        uninstall();
        let after = fs::read_to_string(&claude).unwrap();
        assert!(!after.contains("--hook claude"), "{after}");
        assert!(after.contains("Bash(ls:*)"));
        assert!(!wired("claude") && !wired("codex") && !wired("opencode") && !wired("zcode"));

        let _ = fs::remove_dir_all(home);
    }

    #[test]
    fn an_existing_permission_block_is_not_overwritten() {
        let (home, _guard) = sandbox();
        let config = home
            .join(".config")
            .join("opencode")
            .join("opencode.json");
        fs::write(&config, r#"{"permission":{"bash":"allow"}}"#).unwrap();

        wire_opencode().unwrap();

        let text = fs::read_to_string(&config).unwrap();
        assert!(text.contains("\"allow\""), "{text}");
        let _ = fs::remove_dir_all(home);
    }

    /// Puts the environment back however it was, even if an assertion panics:
    /// the next test in this module reads the same variables.
    struct EnvRestore(Vec<(&'static str, Option<std::ffi::OsString>)>);

    impl EnvRestore {
        fn capture(keys: &[&'static str]) -> Self {
            Self(
                keys.iter()
                    .map(|key| (*key, std::env::var_os(key)))
                    .collect(),
            )
        }
    }

    impl Drop for EnvRestore {
        fn drop(&mut self) {
            for (key, value) in &self.0 {
                unsafe {
                    match value {
                        Some(value) => std::env::set_var(key, value),
                        None => std::env::remove_var(key),
                    }
                }
            }
        }
    }

    #[test]
    fn opencode_is_detected_from_path_or_its_config_dir() {
        let _guard = SANDBOX_LOCK.lock().unwrap();
        let _env = EnvRestore::capture(&["USERPROFILE", "HOME", "PATH", "APPDATA"]);

        let dir = std::env::temp_dir().join(format!("miro-opencode-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let home = dir.join("home");
        let bare = dir.join("bare");
        let npm = dir.join("roaming").join("npm");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&bare).unwrap();
        unsafe {
            std::env::set_var("USERPROFILE", &home);
            std::env::set_var("HOME", &home);
            std::env::set_var("PATH", &bare);
            std::env::set_var("APPDATA", dir.join("roaming"));
        }

        // Nothing on PATH, no shim, no config dir: not installed.
        assert!(!installed("opencode"));

        // Config dir only.
        fs::create_dir_all(home.join(".config").join("opencode")).unwrap();
        assert!(installed("opencode"), "~/.config/opencode counts on its own");

        // A shim on PATH only.
        let _ = fs::remove_dir_all(home.join(".config"));
        assert!(!installed("opencode"));
        fs::write(bare.join("opencode.cmd"), "@echo off\r\n").unwrap();
        assert!(installed("opencode"), "opencode.cmd on PATH counts");
        fs::remove_file(bare.join("opencode.cmd")).unwrap();

        // npm's shim folder, with a PATH that does not mention it — how a
        // double-clicked app sees the machine.
        fs::create_dir_all(&npm).unwrap();
        fs::write(npm.join("opencode.cmd"), "@echo off\r\n").unwrap();
        assert!(installed("opencode"), "%APPDATA%\\npm\\opencode.cmd counts");

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn wiring_creates_the_opencode_config_dir() {
        let (home, _guard) = sandbox();
        // A machine where opencode was found but has no config folder yet.
        let _ = fs::remove_dir_all(home.join(".config"));

        wire_opencode().unwrap();

        let plugin = home
            .join(".config")
            .join("opencode")
            .join("plugins")
            .join("miro-agent-requests.ts");
        assert!(plugin.is_file(), "wiring creates ~/.config/opencode/plugins");
        let config = home.join(".config").join("opencode").join("opencode.json");
        let text = fs::read_to_string(config).unwrap();
        assert!(text.contains("\"bash\": \"ask\""), "{text}");

        let _ = fs::remove_dir_all(home);
    }

    #[test]
    fn every_agent_is_listed_with_a_state() {
        let (_home, _guard) = sandbox();

        // The list is fixed and complete: Settings shows all six, whatever is
        // installed, so a missing agent can never be mistaken for "not found".
        let ids: Vec<&str> = AGENTS.iter().map(|(id, _)| *id).collect();
        assert_eq!(
            ids,
            ["claude", "codex", "zcode", "opencode", "devin", "kimi"]
        );

        // Capability wins over installation for the two that cannot be wired.
        assert_eq!(state_of("devin"), "limited");
        assert_eq!(state_of("kimi"), "unsupported");

        for id in ["claude", "codex", "zcode", "opencode"] {
            let state = state_of(id);
            assert!(
                matches!(state.as_str(), "connected" | "installed" | "notInstalled"),
                "{id}: {state}"
            );
        }
    }

    #[test]
    fn migration_removes_old_pretooluse_and_backs_up() {
        let (home, _guard) = sandbox();
        let claude = home.join(".claude").join("settings.json");
        // Old Miro PreToolUse entry + an unrelated user hook.
        let old = r#"{"hooks":{"PreToolUse":[{"matcher":"","hooks":[{"type":"command","command":"miro --hook claude","timeout":310}]},{"matcher":"","hooks":[{"type":"command","command":"echo user-hook","timeout":10}]}]}}"#;
        fs::write(&claude, old).unwrap();

        migrate();

        // Backup created.
        let backup = home.join(".claude").join("settings.json.miro-backup");
        assert!(backup.exists(), "backup should be created");

        let text = fs::read_to_string(&claude).unwrap();
        // Miro's old PreToolUse entry removed.
        assert!(!text.contains("miro --hook claude"), "old PreToolUse removed: {text}");
        // Unrelated user hook survives.
        assert!(text.contains("echo user-hook"), "user hook survives: {text}");

        // Running again changes nothing (idempotent).
        let before = text.clone();
        migrate();
        let after = fs::read_to_string(&claude).unwrap();
        assert_eq!(before, after, "migrate is idempotent");

        let _ = fs::remove_dir_all(home);
    }
}
