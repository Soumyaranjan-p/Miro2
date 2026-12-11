use std::sync::mpsc;

use tauri::Manager;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

mod app;
mod audio;
mod bluetooth;
mod focus;
mod ipc;
mod lyrics;
mod media;
mod power;
mod state;
mod system;
pub mod tiling;
mod windows;
mod wifi;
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
            ipc::commands::notch_prefs_get,
            ipc::commands::notch_typing,
            ipc::commands::notch_card_height,
            ipc::commands::app_snapshot,
            ipc::commands::media_control,
            ipc::commands::volume_get,
            ipc::commands::volume_set,
            ipc::commands::volume_toggle_mute,
            ipc::commands::volume_set_mute,
            ipc::commands::focus_start,
            ipc::commands::focus_pause,
            ipc::commands::focus_resume,
            ipc::commands::focus_stop,
            ipc::commands::focus_set_minutes,
            ipc::commands::todo_add,
            ipc::commands::todo_toggle,
            ipc::commands::todo_delete,
            ipc::commands::todo_rename,
            ipc::commands::water_set_goal,
            ipc::commands::water_set_bottle,
            ipc::commands::water_add,
            ipc::commands::water_undo,
            ipc::commands::shelf_add,
            ipc::commands::shelf_refresh,
            ipc::commands::shelf_remove,
            ipc::commands::shelf_clear,
            ipc::commands::shelf_open,
            ipc::commands::usage_settings_get,
            ipc::commands::usage_settings_set,
            ipc::commands::layout_apply,
            ipc::commands::layout_apply_debug,
            ipc::commands::layout_restore,
            ipc::commands::windows_list,
            ipc::commands::window_focus,
            ipc::commands::window_raise,
        ])
        .setup(|app| {
            // Persisted state first: the focus thread presets its timer from
            // the saved session length. `load` applies the day rollover.
            let persisted = state::load(app.handle());
            let start_minutes = persisted.focus.minutes;
            app.manage(state::StateRuntime {
                inner: std::sync::Mutex::new(persisted),
            });

            let (focus_tx, focus_rx) = mpsc::channel::<focus::FocusCommand>();
            let start_minutes = start_minutes.clamp(focus::MIN_MINUTES, focus::MAX_MINUTES);
            app.manage(focus::FocusRuntime::new(focus_tx, start_minutes));
            focus::spawn(app.handle().clone(), focus_rx);

            let (volume_tx, volume_rx) = mpsc::channel::<audio::VolumeCommand>();
            app.manage(audio::VolumeRuntime::new(volume_tx));
            audio::spawn(app.handle().clone(), volume_rx);

            let (tx, rx) = mpsc::channel::<media::MediaCommand>();
            app.manage(media::MediaRuntime::new(tx));

            // Lyrics ride on top of the same media poll: the media thread
            // announces track changes, this worker fetches and publishes.
            let (lyrics_tx, lyrics_rx) = mpsc::channel::<Option<lyrics::TrackQuery>>();
            let lyrics_runtime = lyrics::LyricsRuntime::new(lyrics_tx);
            let lyrics_state = lyrics_runtime.shared();
            app.manage(lyrics_runtime);
            lyrics::spawn(app.handle().clone(), lyrics_rx, lyrics_state);

            app::notch::spawn(app.handle().clone());
            media::spawn(app.handle().clone(), rx);
            usage::spawn(app.handle().clone());
            system::spawn(app.handle().clone());
            power::spawn(app.handle().clone());
            bluetooth::spawn(app.handle().clone());
            wifi::spawn(app.handle().clone());

            // Ctrl+Alt+Shift+N — the escape hatch: fully hide or bring back the
            // notch, whatever state the machine is in. A stale copy of Miro, or
            // another app, can already hold the shortcut. The hotkey is only a
            // fallback control, so a failed registration must not stop the app
            // from starting.
            let shortcut = "ctrl+alt+shift+n".parse::<Shortcut>()?;
            if let Err(err) = app.global_shortcut().on_shortcut(
                shortcut,
                |app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        let runtime = app.state::<app::notch::NotchRuntime>();
                        let disabled = runtime.toggle_disabled();
                        eprintln!(
                            "[hotkey] notch {} (ctrl+alt+shift+n)",
                            if disabled { "off" } else { "on" }
                        );
                    }
                },
            ) {
                eprintln!("[hotkey] ctrl+alt+shift+n not registered: {err}");
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Miro");
}
