//! Cursor — detected from its local app data folder. Cursor does not keep
//! token counts in its local state database: usage lives in the account's
//! dashboard and needs a login and network call, so this adapter reports
//! NotAvailable. The Day Sheet shows "Not available" for Cursor instead of
//! zero or an estimate.

use std::path::{Path, PathBuf};

use super::{AdapterOutput, Provider, TokenContext, TokenData, home_dir};

const AGENT: &str = "Cursor";

pub struct Cursor;

impl Provider for Cursor {
    fn id(&self) -> &'static str {
        "cursor"
    }

    fn agent_name(&self) -> &'static str {
        AGENT
    }

    fn detect(&self) -> bool {
        home_dir().is_some_and(|home| cursor_roots(&home).iter().any(|path| path.is_dir()))
    }

    fn read(&self) -> AdapterOutput {
        AdapterOutput::default()
    }

    fn tokens_in(&self, _home: &Path, _ctx: &TokenContext) -> TokenData {
        TokenData::NotAvailable
    }
}

fn cursor_roots(home: &Path) -> Vec<PathBuf> {
    let mut roots = vec![home.join(".cursor")];
    if cfg!(windows) {
        let appdata = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData").join("Roaming"));
        roots.push(appdata.join("Cursor"));
    } else if cfg!(target_os = "macos") {
        roots.push(
            home.join("Library")
                .join("Application Support")
                .join("Cursor"),
        );
    } else {
        roots.push(home.join(".config").join("Cursor"));
    }
    roots
}
