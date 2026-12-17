//! The joined Wi-Fi network, polled every 2 s and published as `wifi:update`
//! whenever the answer changes. The frontend diffs the state to raise the
//! transient "Wi-Fi Connected" card, so this side only reports what Windows
//! says the machine is joined to right now.
//!
//! `NetworkInformation::GetInternetConnectionProfile` is the WinRT view of the
//! active connection: it names the network without spawning a process, and
//! without the location permission `netsh wlan` insists on. A wired profile
//! is ignored — the card is about Wi-Fi.
//!
//! A join also asks the notch to rise: the card is drawn inside the window,
//! and the resting notch is a 4 px sliver with no room for it.

use std::thread;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};
use windows::Networking::Connectivity::{NetworkConnectivityLevel, NetworkInformation};

use crate::app::notch::NotchRuntime;
use crate::ipc::types::WifiState;

const TICK_MS: u64 = 2_000;
/// The card holds 3 s in the UI, measured from the event. The window must
/// stay risen a little past that, and one poll may arrive late.
const CARD_FLASH_MS: u64 = 3_400;

pub fn spawn(app: AppHandle) {
    thread::Builder::new()
        .name(String::from("miro-wifi"))
        .spawn(move || run(app))
        .expect("failed to start the wifi thread");
}

fn run(app: AppHandle) {
    let mut last: Option<WifiState> = None;

    loop {
        let state = read_wifi();
        if last.as_ref() != Some(&state) {
            // A join, a leave and a move to another network are all events:
            // each plays a card, so each must give the card a window. The
            // network that was already up when Miro started is the machine's
            // state, not an event.
            let event = last.as_ref().is_some_and(|previous| is_event(previous, &state));
            if event {
                if let Some(notch) = app.try_state::<NotchRuntime>() {
                    notch.flash(Duration::from_millis(CARD_FLASH_MS));
                }
            }
            let _ = app.emit("wifi:update", state.clone());
            last = Some(state);
        }
        thread::sleep(Duration::from_millis(TICK_MS));
    }
}

/// Whether a state change is something the frontend plays a card for. The
/// card opens on any `connected` or `ssid` change while joined, so a switch
/// straight from one network to another is an event too — the connection
/// flag never moves, yet the card now shows a different name.
fn is_event(previous: &WifiState, next: &WifiState) -> bool {
    previous.connected != next.connected
        || (next.connected && previous.ssid != next.ssid)
}

fn read_wifi() -> WifiState {
    let profile = NetworkInformation::GetInternetConnectionProfile().ok();

    let Some(profile) = profile else {
        return WifiState {
            connected: false,
            ssid: None,
        };
    };

    let wlan = profile.IsWlanConnectionProfile().unwrap_or(false);
    // LocalAccess still means joined (a captive portal, or no internet yet);
    // only `None` means the machine is off the network.
    let online = !matches!(
        profile.GetNetworkConnectivityLevel(),
        Ok(NetworkConnectivityLevel::None)
    );

    if !wlan || !online {
        return WifiState {
            connected: false,
            ssid: None,
        };
    }

    let name = profile
        .ProfileName()
        .map(|name| name.to_string())
        .unwrap_or_default();
    let name = name.trim().to_string();

    WifiState {
        connected: true,
        ssid: if name.is_empty() { None } else { Some(name) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joined(ssid: &str) -> WifiState {
        WifiState {
            connected: true,
            ssid: Some(String::from(ssid)),
        }
    }

    fn offline() -> WifiState {
        WifiState {
            connected: false,
            ssid: None,
        }
    }

    #[test]
    fn a_join_and_a_leave_are_events() {
        assert!(is_event(&offline(), &joined("Home")));
        assert!(is_event(&joined("Home"), &offline()));
    }

    #[test]
    fn moving_to_another_network_is_an_event() {
        assert!(is_event(&joined("Home"), &joined("Cafe")));
        // A name Windows withholds mid-switch still changes the card.
        assert!(is_event(&joined("Home"), &joined("")));
    }

    #[test]
    fn an_unchanged_state_is_not_an_event() {
        assert!(!is_event(&joined("Home"), &joined("Home")));
        assert!(!is_event(&offline(), &offline()));
    }
}
