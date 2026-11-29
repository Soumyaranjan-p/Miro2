use tauri::Manager;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

mod app;
mod bluetooth;
mod ipc;
mod media;
mod power;
mod system;
mod usage;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(app::notch::NotchRuntime::default())
        .manage(usage::UsageRuntime::default())
        .invoke_handler(tauri::generate_handler![
            ipc::commands::notch_state,
            ipc::commands::notch_expand,
            ipc::commands::notch_prefs_set,
            ipc::commands::app_snapshot,
            ipc::commands::media_control,
            ipc::commands::usage_settings_get,
            ipc::commands::usage_settings_set
        ])
        .setup(|app| {
            let (tx, rx) = std::sync::mpsc::channel::<media::MediaCommand>();
            app.manage(media::MediaRuntime::new(tx));
            app::notch::spawn(app.handle().clone());
            media::spawn(app.handle().clone(), rx);
            usage::spawn(app.handle().clone());
            system::spawn(app.handle().clone());
            power::spawn(app.handle().clone());
            bluetooth::spawn(app.handle().clone());

            // Ctrl+Alt+N — the escape hatch: fully hide or bring back the
            // notch, whatever state the machine is in.
            app.global_shortcut().on_shortcut(
                "ctrl+alt+n".parse::<Shortcut>()?,
                |app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        let runtime = app.state::<app::notch::NotchRuntime>();
                        let disabled = runtime.toggle_disabled();
                        eprintln!(
                            "[hotkey] notch {} (ctrl+alt+n)",
                            if disabled { "off" } else { "on" }
                        );
                    }
                },
            )?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Miro");
}
