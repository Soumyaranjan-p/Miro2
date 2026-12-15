//! Master output volume.
//!
//! The notch's music page drives the machine's master endpoint — the same
//! one the Windows volume flyout and the keyboard keys move — through Core
//! Audio (`IAudioEndpointVolume`). One thread owns the COM endpoint: it
//! applies commands, re-reads the level every 500 ms and publishes
//! `volume:update` on change, so an outside change (keyboard keys, the
//! flyout) is reflected in the notch within a beat.
//!
//! The last read level is cached on the runtime so `app_snapshot` can answer
//! without touching COM from the command thread. The cache is seeded once at
//! startup, before the window loads, so the first snapshot already carries the
//! launch level and the first poll has nothing to publish.

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender};
use std::thread;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia, eRender};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};

use crate::app::notch::NotchRuntime;
use crate::ipc::types::VolumeState;

/// 250 ms keeps a keyboard volume key visible in the notch within a beat;
/// one COM scalar read at this rate costs nothing.
const POLL_MS: u64 = 250;
/// The volume card holds 1.6 s in the UI, then plays its close spring.
/// The window must stay at the flash rect past both (a shrink back to
/// 160px mid-close would clip the pill's right edge), and one poll may
/// arrive late.
const HUD_FLASH_MS: u64 = 2_600;

/// Commands from the frontend, applied on the audio thread (COM objects are
/// apartment-bound; the poll loop already lives there).
#[derive(Clone, Debug)]
pub enum VolumeCommand {
    /// 0.0–1.0 master level.
    Set(f64),
    ToggleMute,
    /// Explicit mute target (restore-on-unmute lives in the frontend).
    SetMute(bool),
}

pub struct VolumeRuntime {
    tx: Mutex<Sender<VolumeCommand>>,
    /// Last observed level, so snapshot reads stay off COM.
    pub last: Mutex<VolumeState>,
}

impl VolumeRuntime {
    pub fn new(tx: Sender<VolumeCommand>) -> Self {
        Self {
            tx: Mutex::new(tx),
            last: Mutex::new(seed_level()),
        }
    }

    pub fn send(&self, command: VolumeCommand) -> Result<(), String> {
        self.tx
            .lock()
            .expect("volume command mutex")
            .send(command)
            .map_err(|error| error.to_string())
    }
}

fn quiet() -> VolumeState {
    VolumeState {
        volume: 0,
        muted: false,
    }
}

/// The level the machine was already at when Miro started.
///
/// That level is state, not an event. Seeding the cache with it makes the first
/// `app_snapshot` answer with the real number; a cached 0 corrected by the
/// first poll would instead publish the launch level as though the user had
/// just turned the dial, and the volume HUD would open on its own at launch.
/// A missing device (or no COM) leaves the quiet 0: the poll fills the cache in
/// later without publishing.
fn seed_level() -> VolumeState {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    match open_endpoint() {
        Some(endpoint) => read_level(&endpoint).unwrap_or_else(quiet),
        None => quiet(),
    }
}

pub fn spawn(app: AppHandle, rx: Receiver<VolumeCommand>) {
    thread::Builder::new()
        .name(String::from("miro-volume"))
        .spawn(move || run(app, rx))
        .expect("failed to start the volume thread");
}

fn open_endpoint() -> Option<IAudioEndpointVolume> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .ok()?;
        device
            .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            .ok()
    }
}

fn read_level(endpoint: &IAudioEndpointVolume) -> Option<VolumeState> {
    unsafe {
        let scalar = endpoint.GetMasterVolumeLevelScalar().ok()?;
        let muted = endpoint.GetMute().is_ok_and(|mute| mute.as_bool());
        Some(VolumeState {
            volume: (scalar * 100.0).round().clamp(0.0, 100.0) as u32,
            muted,
        })
    }
}

fn run(app: AppHandle, rx: Receiver<VolumeCommand>) {
    unsafe {
        // Apartment for this thread; the endpoint lives and dies here.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    // The first read is the machine's state, not an event: the level that was
    // set before Miro started must not raise the notch at launch.
    let mut first_read = true;

    loop {
        let Some(endpoint) = open_endpoint() else {
            // No audio device (yet? RDP session without audio?) — retry.
            thread::sleep(Duration::from_millis(POLL_MS * 4));
            continue;
        };

        loop {
            while let Ok(command) = rx.try_recv() {
                match command {
                    VolumeCommand::Set(value) => unsafe {
                        let _ = endpoint.SetMasterVolumeLevelScalar(
                            value.clamp(0.0, 1.0) as f32,
                            std::ptr::null(),
                        );
                    },
                    VolumeCommand::ToggleMute | VolumeCommand::SetMute(_) => unsafe {
                        let target = match command {
                            VolumeCommand::SetMute(mute) => mute,
                            _ => !endpoint.GetMute().is_ok_and(|mute| mute.as_bool()),
                        };
                        let _ = endpoint.SetMute(target, std::ptr::null());
                    },
                }
            }

            if let Some(level) = read_level(&endpoint) {
                let changed = {
                    let runtime = app.state::<VolumeRuntime>();
                    let mut last = runtime.last.lock().expect("volume cache mutex");
                    let changed = *last != level;
                    if changed {
                        *last = level.clone();
                    }
                    changed
                };
                // A published change is the user moving the level: the notch
                // rises for every source (keyboard keys, the Windows flyout)
                // and the HUD counts to the new number. The first read is never
                // an event, so it only fills the cache for the next snapshot.
                if changed && !first_read {
                    if let Some(notch) = app.try_state::<NotchRuntime>() {
                        notch.flash(Duration::from_millis(HUD_FLASH_MS));
                    }
                    let _ = app.emit("volume:update", level);
                }
                first_read = false;
            }

            thread::sleep(Duration::from_millis(POLL_MS));
        }
    }
}
