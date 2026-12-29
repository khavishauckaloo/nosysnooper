//! The computer's own volume while the alarm sounds: raised to the chosen
//! level and unmuted, then put back. The speakers are used when they can be
//! told apart from other outputs, which is also where the alarm plays.

use serde::{Deserialize, Serialize};
use windows::core::HSTRING;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Saved {
    /// The output the alarm uses.
    device: String,
    volume: u32,
    muted: bool,
}

pub(super) fn outputs() -> windows::core::Result<IMMDeviceEnumerator> {
    // SAFETY: COM may be started again on a thread that already did.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
    }
}

fn friendly_name(device: &IMMDevice) -> String {
    // SAFETY: COM calls on a device we hold.
    unsafe { device.OpenPropertyStore(STGM_READ).and_then(|s| s.GetValue(&PKEY_Device_FriendlyName)).map(|v| v.to_string()).unwrap_or_default() }
}

/// The built-in speakers if there are any, else the default output.
fn speakers() -> windows::core::Result<IMMDevice> {
    let all = outputs()?;
    // SAFETY: COM calls on objects we hold.
    unsafe {
        let active = all.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for i in 0..active.GetCount()? {
            let device = active.Item(i)?;
            if friendly_name(&device).to_ascii_lowercase().contains("speaker") {
                return Ok(device);
            }
        }
        all.GetDefaultAudioEndpoint(eRender, eConsole)
    }
}

fn control(device: &IMMDevice) -> windows::core::Result<IAudioEndpointVolume> {
    // SAFETY: asking a device for its volume control.
    unsafe { device.Activate(CLSCTX_ALL, None) }
}

fn of(id: &str) -> windows::core::Result<IAudioEndpointVolume> {
    // SAFETY: a valid identifier string.
    control(&unsafe { outputs()?.GetDevice(&HSTRING::from(id))? })
}

fn percent(c: &IAudioEndpointVolume) -> u32 {
    // SAFETY: COM call on an object we hold.
    (unsafe { c.GetMasterVolumeLevelScalar() }.unwrap_or(0.0) * 100.0).round() as u32
}

fn muted(c: &IAudioEndpointVolume) -> bool {
    // SAFETY: COM call on an object we hold.
    unsafe { c.GetMute() }.is_ok_and(|m| m.as_bool())
}

fn set(c: &IAudioEndpointVolume, volume: u32, mute: bool) {
    // SAFETY: COM calls on an object we hold.
    unsafe {
        let _ = c.SetMasterVolumeLevelScalar(volume.min(100) as f32 / 100.0, std::ptr::null());
        let _ = c.SetMute(mute, std::ptr::null());
    }
}

/// Remembers how things are. `None` when the sound system cannot be asked.
pub fn read() -> Option<Saved> {
    let device = speakers().ok()?;
    // SAFETY: the returned string is read and then freed.
    let id = unsafe {
        let raw = device.GetId().ok()?;
        let id = raw.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(raw.0 as *const _));
        id?
    };
    let c = control(&device).ok()?;
    Some(Saved { device: id, volume: percent(&c), muted: muted(&c) })
}

/// Makes the alarm audible. True if something had to be changed.
pub fn enforce(saved: &Saved, level: u8) -> bool {
    let Ok(c) = of(&saved.device) else { return false };
    let changed = muted(&c) || percent(&c) != u32::from(level);
    if changed {
        set(&c, u32::from(level), false);
    }
    changed
}

/// Mutes the output, for the test that proves the alarm gets through.
pub fn mute() -> bool {
    let Some(saved) = read() else { return false };
    let Ok(c) = of(&saved.device) else { return false };
    set(&c, saved.volume, true);
    true
}

pub fn restore(saved: &Saved) {
    if let Ok(c) = of(&saved.device) {
        set(&c, saved.volume, saved.muted);
    }
}
