//! GitHub Copilot — detected from the Copilot extension folders and the
//! VS Code Copilot chat storage. Copilot does not write per-session token
//! counts to local disk: chat usage lives server-side (the account's usage
//! page), and local logs hold no token counters, so this adapter reports
//! NotAvailable. The Day Sheet shows "Not available" for it.

use std::path::{Path, PathBuf};

use super::{AdapterOutput, Provider, TokenContext, TokenData, home_dir};

const AGENT: &str = "GitHub Copilot";

pub struct GithubCopilot;

impl Provider for GithubCopilot {
    fn id(&self) -> &'static str {
        "github_copilot"
    }

    fn agent_name(&self) -> &'static str {
        AGENT
    }

    fn detect(&self) -> bool {
        home_dir().is_some_and(|home| copilot_present(&home))
    }

    fn read(&self) -> AdapterOutput {
        AdapterOutput::default()
    }

    fn tokens_in(&self, _home: &Path, _ctx: &TokenContext) -> TokenData {
        TokenData::NotAvailable
    }
}

fn copilot_present(home: &Path) -> bool {
    if home.join(".copilot").is_dir() {
        return true;
    }
    let mut extension_roots = vec![
        home.join(".vscode").join("extensions"),
        home.join(".vscode-insiders").join("extensions"),
    ];
    if cfg!(windows) {
        let appdata = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData").join("Roaming"));
        for product in ["Code", "Code - Insiders"] {
            extension_roots.push(
                appdata
                    .join(product)
                    .join("User")
                    .join("globalStorage")
                    .join("github.copilot-chat"),
            );
        }
    } else if cfg!(target_os = "macos") {
        for product in ["Code", "Code - Insiders"] {
            extension_roots.push(
                home.join("Library")
                    .join("Application Support")
                    .join(product)
                    .join("User")
                    .join("globalStorage")
                    .join("github.copilot-chat"),
            );
        }
    }
    extension_roots.iter().any(|path| {
        if path
            .file_name()
            .is_some_and(|name| name == "github.copilot-chat")
        {
            return path.is_dir();
        }
        std::fs::read_dir(path).is_ok_and(|entries| {
            entries.flatten().any(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("github.copilot")
            })
        })
    })
}
