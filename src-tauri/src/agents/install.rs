//! Pointing each installed agent at Miro.
//!
//! A user should never edit a config file or run a script. On first launch the
//! app writes its own hook into every agent it can find, and Settings can turn
//! all of it off again. The hook command is this executable with `--hook
//! <agent>`, so nothing depends on Node, npm, or the repo being present.
//!
//! Only the three agents with documented user-level config are wired here
//! (Claude Code, Codex, opencode). Devin and Zcode keep their project-level
//! adapters in `integrations/`.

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

const AGENTS: [(&str, &str); 3] = [
    ("claude", "Claude Code"),
    ("codex", "Codex"),
    ("opencode", "opencode"),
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

fn opencode_config() -> Option<PathBuf> {
    home().map(|dir| dir.join(".config").join("opencode").join("opencode.json"))
}

fn opencode_plugin() -> Option<PathBuf> {
    home().map(|dir| {
        dir.join(".config")
            .join("opencode")
            .join("plugins")
            .join("miro-agent-requests.ts")
    })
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
        "opencode" => {
            opencode_config()
                .and_then(|path| path.parent().map(Path::to_path_buf))
                .map(|dir| dir.is_dir())
                .unwrap_or(false)
                || on_path("opencode")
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
    let command = hook_command("codex").ok_or_else(|| String::from("no executable path"))?;
    add_hook_entry(&file, &[], "PreToolUse", CODEX_MATCHER, &command)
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
            "opencode" => wire_opencode(),
            _ => Ok(()),
        };
        if let Err(error) = result {
            eprintln!("[agents] could not wire {name}: {error}");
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

    /// A throwaway home directory: these tests must never touch the real one.
    fn sandbox() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "miro-agents-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".claude")).unwrap();
        fs::create_dir_all(dir.join(".codex")).unwrap();
        fs::create_dir_all(dir.join(".config").join("opencode")).unwrap();
        unsafe { std::env::set_var("USERPROFILE", &dir) };
        dir
    }

    #[test]
    fn wiring_adds_one_hook_and_keeps_what_was_there() {
        let home = sandbox();

        // Something the user already had must survive.
        let claude = home.join(".claude").join("settings.json");
        fs::write(&claude, r#"{"permissions":{"allow":["Bash(ls:*)"]}}"#).unwrap();

        wire_claude().unwrap();
        wire_claude().unwrap(); // idempotent: a second launch adds nothing
        wire_codex().unwrap();
        wire_opencode().unwrap();

        let claude_text = fs::read_to_string(&claude).unwrap();
        assert!(claude_text.contains("--hook claude"), "{claude_text}");
        assert!(claude_text.contains("Bash(ls:*)"), "the user's rules survive");
        assert_eq!(claude_text.matches("--hook claude").count(), 1);

        let codex_text = fs::read_to_string(home.join(".codex").join("hooks.json")).unwrap();
        assert!(codex_text.contains("--hook codex"), "{codex_text}");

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
        assert!(!wired("claude") && !wired("codex") && !wired("opencode"));

        let _ = fs::remove_dir_all(home);
    }

    #[test]
    fn an_existing_permission_block_is_not_overwritten() {
        let home = sandbox();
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
}
