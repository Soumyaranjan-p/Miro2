//! Master output volume.
//!
//! The notch's music page drives the machine's master endpoint — the same
//! one the Windows volume flyout and the keyboard keys move — through Core
//! Audio (`IAudioEndpointVolume`). One thread owns the COM endpoint: it
//! applies commands, re-reads the level four times a second and publishes
//! `volume:update` on change, so an outside change (keyboard keys, the
//! flyout) is reflected in the notch within a beat.
//!
//! The endpoint follows the default output: Windows moves it when a headset
//! is plugged in or a Bluetooth device connects, and the handle held for the
//! old device would otherwise serve stale levels forever. Reopening only
//! syncs the cache and snapshot (`volume:sync`); the newly default device's
//! level is state, not a volume event, so it never raises the HUD.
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
use windows::Win32::Media::Audio::{
    IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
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
/// How often the poll re-checks which endpoint Windows calls default. The
/// check resolves a device for the current default, so it runs every second
/// rather than on every 250 ms level read.
const DEVICE_CHECK_EVERY: u32 = 4;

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
    match open_output() {
        Some(output) => read_level(&output.volume).unwrap_or_else(quiet),
        None => quiet(),
    }
}

pub fn spawn(app: AppHandle, rx: Receiver<VolumeCommand>) {
    thread::Builder::new()
        .name(String::from("miro-volume"))
        .spawn(move || run(app, rx))
        .expect("failed to start the volume thread");
}

/// The default render endpoint this thread is watching. The enumerator is
/// kept with it so the periodic default check does not build a new one.
struct Output {
    enumerator: IMMDeviceEnumerator,
    /// Stable id of the endpoint, when Windows reports one.
    id: Option<String>,
    volume: IAudioEndpointVolume,
}

fn open_output() -> Option<Output> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .ok()?;
        let volume = device
            .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            .ok()?;
        Some(Output {
            enumerator,
            id: device_id(&device),
            volume,
        })
    }
}

fn device_id(device: &IMMDevice) -> Option<String> {
    unsafe {
        let raw = device.GetId().ok()?;
        let id = raw.to_string().ok();
        // `GetId` hands back a COM-allocated string; copy it out before free.
        CoTaskMemFree(Some(raw.as_ptr() as *const core::ffi::c_void));
        id
    }
}

fn default_endpoint_id(enumerator: &IMMDeviceEnumerator) -> Option<String> {
    unsafe {
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .ok()?;
        device_id(&device)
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

    // The first read of an endpoint is the machine's state, not an event: the
    // level that was set before Miro started -- or on the device Windows just
    // made default -- must not raise the notch.
    let mut first_read = true;
    let mut output: Option<Output> = None;
    let mut since_check = 0u32;

    loop {
        if output.is_none() {
            output = open_output();
            if output.is_none() {
                // No audio device (yet? RDP session without audio?) — retry.
                thread::sleep(Duration::from_millis(POLL_MS * 4));
                continue;
            }
            first_read = true;
            since_check = 0;
        }

        let Some(out) = output.as_ref() else {
            continue;
        };

        while let Ok(command) = rx.try_recv() {
            match command {
                VolumeCommand::Set(value) => unsafe {
                    let _ = out.volume.SetMasterVolumeLevelScalar(
                        value.clamp(0.0, 1.0) as f32,
                        std::ptr::null(),
                    );
                },
                VolumeCommand::ToggleMute | VolumeCommand::SetMute(_) => unsafe {
                    let target = match command {
                        VolumeCommand::SetMute(mute) => mute,
                        _ => !out.volume.GetMute().is_ok_and(|mute| mute.as_bool()),
                    };
                    let _ = out.volume.SetMute(target, std::ptr::null());
                },
            }
        }

        let Some(level) = read_level(&out.volume) else {
            // The endpoint stopped answering (unplugged or disabled): drop
            // it and pick up whatever Windows made default, after a beat so
            // a dead device cannot spin this loop.
            output = None;
            thread::sleep(Duration::from_millis(POLL_MS * 4));
            continue;
        };

        let changed = {
            let runtime = app.state::<VolumeRuntime>();
            let mut last = runtime.last.lock().expect("volume cache mutex");
            let changed = *last != level;
            if changed {
                *last = level.clone();
            }
            changed
        };
        if changed {
            if first_read {
                // State, not an event: sync the snapshot without raising the
                // HUD (a new default output, or a device appearing late).
                let _ = app.emit("volume:sync", level);
            } else {
                // A published change is the user moving the level: the notch
                // rises for every source (keyboard keys, the Windows flyout)
                // and the HUD counts to the new number.
                if let Some(notch) = app.try_state::<NotchRuntime>() {
                    notch.flash(Duration::from_millis(HUD_FLASH_MS));
                }
                let _ = app.emit("volume:update", level);
            }
        }
        first_read = false;

        // Windows moves the default endpoint when a headset is plugged in or
        // a Bluetooth output connects. Without this check the handle above
        // would keep reading the old device forever. Switching is state, not
        // an event: the new device's first read only refreshes the cache.
        since_check += 1;
        if since_check >= DEVICE_CHECK_EVERY {
            since_check = 0;
            if let Some(id) = &out.id {
                if default_endpoint_id(&out.enumerator).as_deref() != Some(id.as_str()) {
                    output = None;
                    continue;
                }
            }
        }

        thread::sleep(Duration::from_millis(POLL_MS));
    }
}
