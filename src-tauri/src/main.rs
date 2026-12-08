#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `miro --hook <agent>` is how every agent's own config calls us: the
    // process reads the agent's JSON on stdin, asks the card, prints the
    // agent's decision and exits — no window, no Node, no second app.
    let args: Vec<String> = std::env::args().collect();
    if let Some(index) = args.iter().position(|arg| arg == "--hook") {
        let agent = args.get(index + 1).map(String::as_str).unwrap_or_default();
        // Return normally instead of `std::process::exit`: the latter skips
        // flushing stdio, which is the whole point of a hook.
        let _ = miro_lib::agents::hook::run(agent);
        return;
    }

    // One Miro per user: a second launch hands over to the running one by
    // simply exiting. Hooks (`--hook`) skip this and run concurrently.
    if !miro_lib::agents::acquire_single_instance() {
        return;
    }

    miro_lib::run()
}
