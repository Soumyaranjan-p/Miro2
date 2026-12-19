use std::sync::mpsc;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::app::hover::NotchPhase;

mod app;
mod audio;
mod bluetooth;
mod focus;
mod ipc;
mod lyrics;
mod media;
mod power;
mod sorter;
mod state;
mod system;
pub mod tiling;
mod usage;
mod wifi;
mod windows;

/// Tray left-click (and the menu's show/hide): a click peeks the island
/// open or sinks it back to the pill; while the notch is switched off by
/// the hotkey, the same action brings it back and opens it.
fn toggle_notch_from_tray(app: &AppHandle) {
    let runtime = app.state::<app::notch::NotchRuntime>();
    app::notch::trace("tray left click: notch toggle");
    if runtime.prefs().disabled {
        runtime.toggle_disabled();
        runtime.request(NotchPhase::Expanded);
        return;
    }
    runtime.request(if runtime.phase() == NotchPhase::Expanded {
        NotchPhase::Collapsed
    } else {
        NotchPhase::Expanded
    });
}

/// The tray icon is Miro's pfp (the generated app icon set in
/// `src-tauri/icons`, from `pfp.png`): it is how a collapsed, taskbar-less
/// notch stays discoverable, and it works even while the notch itself is
/// hidden by fullscreen or the hotkey. A tray failure must never stop the
/// app from starting, so it only logs.
fn setup_tray(app: &AppHandle) {
    let Some(icon) = app.default_window_icon().cloned() else {
        eprintln!("[tray] no default window icon; skipping tray");
        return;
    };

    let toggle = match MenuItem::with_id(app, "toggle", "Show / hide Miro", true, None::<&str>) {
        Ok(item) => item,
        Err(err) => {
            eprintln!("[tray] menu item failed: {err}");
            return;
        }
    };
    let quit = match MenuItem::with_id(app, "quit", "Quit Miro", true, None::<&str>) {
        Ok(item) => item,
        Err(err) => {
            eprintln!("[tray] menu item failed: {err}");
            return;
        }
    };
    let separator = match PredefinedMenuItem::separator(app) {
        Ok(item) => item,
        Err(err) => {
            eprintln!("[tray] menu separator failed: {err}");
            return;
        }
    };
    let menu = match Menu::with_items(app, &[&toggle, &separator, &quit]) {
        Ok(menu) => menu,
        Err(err) => {
            eprintln!("[tray] menu failed: {err}");
            return;
        }
    };

    let tray = TrayIconBuilder::with_id("miro-tray")
        .icon(icon)
        .tooltip("Miro")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "toggle" => {
                let runtime = app.state::<app::notch::NotchRuntime>();
                runtime.toggle_disabled();
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_notch_from_tray(tray.app_handle());
            }
        })
        .build(app);

    if let Err(err) = tray {
        eprintln!("[tray] failed to create tray icon: {err}");
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .manage(app::notch::NotchRuntime::default())
        .manage(usage::UsageRuntime::default())
        // The sorter review window is created once (tauri.conf.json) and
        // reused: its close button hides it instead of destroying it, so
        // Review always has a window to show.
        .on_window_event(|window, event| {
            if window.label() == "sorter-review"
                && let tauri::WindowEvent::CloseRequested { api, .. } = event
            {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            ipc::commands::notch_state,
            ipc::commands::notch_expand,
            ipc::commands::notch_collapse,
            ipc::commands::notch_flash,
            ipc::commands::notch_shell_settled,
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
            ipc::commands::day_sheet_get,
            ipc::commands::day_sheet_dismiss,
            ipc::commands::day_sheet_settings_set,
            ipc::commands::layout_apply,
            ipc::commands::layout_apply_debug,
            ipc::commands::layout_restore,
            ipc::commands::windows_list,
            ipc::commands::window_focus,
            ipc::commands::window_raise,
            sorter::sorter_scan,
            sorter::sorter_apply,
            sorter::sorter_undo,
            sorter::sorter_history,
            sorter::sorter_state,
            sorter::sorter_settings_get,
            sorter::sorter_settings_set,
            sorter::sorter_open_review,
            sorter::sorter_close_review,
            sorter::watcher::sorter_watcher_set,
            sorter::sorter_cleanup_scan,
            sorter::sorter_rules_get,
            sorter::sorter_rules_set,
        ])
        .setup(|app| {
            // Persisted state first: the focus thread presets its timer from
            // the saved session length. `load` applies the day rollover.
            let persisted = state::load(app.handle());
            let start_minutes = persisted.focus.minutes;
            app.manage(state::StateRuntime {
                inner: std::sync::Mutex::new(persisted),
            });

            // Day Sheet log next, so every thread spawned below can record
            // into it from its first event. Loading applies no rollover:
            // sheet days are created by event timestamps themselves.
            let day_sheet = state::daysheet::load(app.handle());
            app.manage(state::daysheet::DaySheetRuntime::new(day_sheet));
            app.state::<state::daysheet::DaySheetRuntime>()
                .ensure_today(app.handle());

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

            setup_tray(app.handle());

            app::notch::spawn(app.handle().clone());
            media::spawn(app.handle().clone(), rx);
            usage::spawn(app.handle().clone());
            state::daysheet::spawn(app.handle().clone());
            sorter::watcher::spawn(app.handle().clone());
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
            if let Err(err) =
                app.global_shortcut()
                    .on_shortcut(shortcut, |app, _shortcut, event| {
                        if event.state() == ShortcutState::Pressed {
                            let runtime = app.state::<app::notch::NotchRuntime>();
                            app::notch::trace("hotkey ctrl+alt+shift+n pressed");
                            let disabled = runtime.toggle_disabled();
                            eprintln!(
                                "[hotkey] notch {} (ctrl+alt+shift+n)",
                                if disabled { "off" } else { "on" }
                            );
                        }
                    })
            {
                eprintln!("[hotkey] ctrl+alt+shift+n not registered: {err}");
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Miro");
}
