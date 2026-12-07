//! `miro --hook <agent>` — the adapter each agent's own config points at.

use std::io::{Read, Write};
use std::time::Duration;

use serde_json::Value;

use super::adapters;
use super::bridge;

/// Read the agent's event, decide through the card, print the decision.
/// The exit code is always 0: a hook must never be the thing that fails a run.
pub fn run(agent: &str) -> i32 {
    let mut raw = String::new();
    if std::io::stdin().read_to_string(&mut raw).is_err() {
        eprintln!("[hook] stdin read err");
        return 0;
    }
    eprintln!("[hook] raw={}", raw);
    let Ok(event) = serde_json::from_str::<Value>(&raw) else {
        eprintln!("[hook] parse err");
        return 0;
    };

    let output = answer(agent, &event);

    if let Some(output) = output {
        print!("{output}");
        let _ = std::io::stdout().flush();
    }
    0
}

/// The decision for one event, in the agent's own schema.
pub fn answer(agent: &str, event: &Value) -> Option<String> {
    let adapter = adapters::adapter_for(agent)?;
    let request = adapter.parse(event)?;
    let decision = ask(&request)?;
    adapter.render(&decision)
}

/// Hand the ask to the pipe and wait for the answer. Any failure is "no
/// decision" -> caller prints nothing.
fn ask(body: &Value) -> Option<Value> {
    bridge::ask(body)
}