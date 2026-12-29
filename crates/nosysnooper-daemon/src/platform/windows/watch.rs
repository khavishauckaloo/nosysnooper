//! The lid, the charger, the ports and the network, read while protection is on.
//!
//! Each reading is `None` when this computer cannot tell, so a missing sensor
//! is never reported as a change.

use nosysnooper_core::Port;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::sync::Once;
use windows::core::{GUID, HSTRING};
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Media::Audio::{eRender, PKEY_AudioEndpoint_FormFactor, DEVICE_STATE_ACTIVE};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetBestInterface, GetIfTable2, GetIpNetTable2, MIB_IF_TABLE2, MIB_IPNET_TABLE2};
use windows::Win32::Networking::WinSock::AF_INET;
use windows::Win32::System::Com::STGM_READ;
use windows::Win32::System::Power::*;
use windows::Win32::System::SystemServices::{GUID_CONSOLE_DISPLAY_STATE, GUID_LIDSWITCH_STATE_CHANGE};
use windows::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_CALLBACK;

#[cfg(feature = "test-hooks")]
fn hooked(name: &str) -> Option<Option<bool>> {
    let dir = std::env::var_os("NOSYSNOOPER_TEST_SYS")?;
    Some(std::fs::read_to_string(std::path::Path::new(&dir).join(name)).ok().map(|v| v.trim() == "1"))
}

/// What is plugged into one kind of port, keyed by an identity, with a name.
/// `None` when this computer cannot tell, so nothing is ever reported for it.
pub type Plugged = std::collections::BTreeMap<String, String>;

// The last state Windows reported: UNKNOWN until it has.
const UNKNOWN: u32 = u32::MAX;
static LID: AtomicU32 = AtomicU32::new(UNKNOWN);
static DISPLAY: AtomicU32 = AtomicU32::new(UNKNOWN);

unsafe extern "system" fn power_setting(context: *const core::ffi::c_void, _kind: u32, data: *const core::ffi::c_void) -> u32 {
    if !data.is_null() {
        // SAFETY: Windows passes a POWERBROADCAST_SETTING, and `context` is one
        // of the two statics registered below.
        unsafe {
            let setting = &*(data.cast::<POWERBROADCAST_SETTING>());
            (*context.cast::<AtomicU32>()).store(u32::from(setting.Data[0]), Ordering::SeqCst);
        }
    }
    0
}

/// Asks Windows to report the lid and the display. It gives the present state
/// straight away, so this waits a moment the first time.
fn listen() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        for (guid, state) in [(&GUID_LIDSWITCH_STATE_CHANGE, &LID), (&GUID_CONSOLE_DISPLAY_STATE, &DISPLAY)] {
            // SAFETY: the parameters live as long as the process, like the
            // registration itself.
            unsafe {
                let parameters = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(power_setting), Context: std::ptr::from_ref(state).cast_mut().cast() }));
                let mut registration = std::ptr::null_mut();
                let _ = PowerSettingRegisterNotification(guid as *const GUID, DEVICE_NOTIFY_CALLBACK, HANDLE(std::ptr::from_mut(parameters).cast()), &mut registration);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    });
}

pub fn lid_closed() -> Option<bool> {
    #[cfg(feature = "test-hooks")]
    if let Some(v) = hooked("lid") {
        return v;
    }
    let mut able = SYSTEM_POWER_CAPABILITIES::default();
    // SAFETY: a structure to fill in.
    if !unsafe { GetPwrCapabilities(&mut able) } || !able.LidPresent {
        return None;
    }
    listen();
    match LID.load(Ordering::SeqCst) {
        UNKNOWN => None,
        open => Some(open == 0),
    }
}

pub fn display_off() -> bool {
    listen();
    DISPLAY.load(Ordering::SeqCst) == 0
}

/// Present devices of one enumerator, or of every one.
fn devices(enumerator: &str, mut each: impl FnMut(HDEVINFO, &SP_DEVINFO_DATA)) -> bool {
    let name = HSTRING::from(enumerator);
    // SAFETY: the set is destroyed after it has been walked.
    unsafe {
        let Ok(set) = SetupDiGetClassDevsW(None, &name, None, DIGCF_PRESENT | DIGCF_ALLCLASSES) else { return false };
        let mut data = SP_DEVINFO_DATA { cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
        for i in 0.. {
            if SetupDiEnumDeviceInfo(set, i, &mut data).is_err() {
                break;
            }
            each(set, &data);
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    true
}

fn property(set: HDEVINFO, data: &SP_DEVINFO_DATA, which: SETUP_DI_REGISTRY_PROPERTY) -> Option<Vec<u8>> {
    let mut buffer = vec![0u8; 512];
    let mut length = 0;
    // SAFETY: the buffer's length is passed with it.
    unsafe { SetupDiGetDeviceRegistryPropertyW(set, data, which, None, Some(&mut buffer), Some(&mut length)) }.ok()?;
    buffer.truncate(length as usize);
    Some(buffer)
}

fn text(bytes: Option<Vec<u8>>) -> Option<String> {
    let wide: Vec<u16> = bytes?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    Some(String::from_utf16_lossy(&wide)).filter(|s| !s.is_empty())
}

fn identity(set: HDEVINFO, data: &SP_DEVINFO_DATA) -> String {
    let mut buffer = [0u16; 512];
    // SAFETY: the buffer's length is passed with it.
    if unsafe { SetupDiGetDeviceInstanceIdW(set, data, Some(&mut buffer), None) }.is_err() {
        return String::new();
    }
    String::from_utf16_lossy(&buffer).trim_end_matches('\0').to_string()
}

fn name(set: HDEVINFO, data: &SP_DEVINFO_DATA) -> String {
    text(property(set, data, SPDRP_FRIENDLYNAME)).or_else(|| text(property(set, data, SPDRP_DEVICEDESC))).unwrap_or_else(|| "device".into()).chars().take(60).collect()
}

/// Devices on a USB port that can be taken out. Built-in parts are left out.
fn usb() -> Option<Plugged> {
    let mut found = Plugged::new();
    devices("USB", |set, data| {
        let removal = property(set, data, SPDRP_REMOVAL_POLICY).and_then(|b| b.first().copied()).unwrap_or(1);
        // 1 means it is not expected to be removed.
        if removal != 1 {
            found.insert(identity(set, data), name(set, data));
        }
    })
    .then_some(found)
}

/// SD cards in a built-in slot, or in a reader that says it is one.
fn sd_card() -> Option<Plugged> {
    let mut found = Plugged::new();
    let mut slot = false;
    devices("SD", |set, data| {
        slot = true;
        found.insert(identity(set, data), "SD card".into());
    });
    devices("USBSTOR", |set, data| {
        let called = name(set, data).to_ascii_lowercase();
        if ["card", "sd/mmc", "sdmmc", "sd/ms"].iter().any(|k| called.contains(k)) {
            slot = true;
            found.insert(identity(set, data), "card in a reader".into());
        }
    });
    slot.then_some(found)
}

/// Screens in use on a socket. The laptop's own panel is not one.
fn display() -> Option<Plugged> {
    let (mut paths, mut modes) = (0u32, 0u32);
    // SAFETY: the arrays are as long as Windows says they must be.
    unsafe {
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes).0 != 0 {
            return None;
        }
        let mut path = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
        let mut mode = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut paths, path.as_mut_ptr(), &mut modes, mode.as_mut_ptr(), None).0 != 0 {
            return None;
        }
        let built_in = [
            DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL,
            DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS,
            DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED,
            DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED,
        ];
        Some(
            path.iter()
                .take(paths as usize)
                .filter(|p| !built_in.contains(&p.targetInfo.outputTechnology))
                .map(|p| (format!("screen {}", p.targetInfo.id), format!("screen {}", p.targetInfo.id)))
                .collect(),
        )
    }
}

/// Headphones or a headset on a socket. USB and Bluetooth sets are not sockets.
fn headphones() -> Option<Plugged> {
    let all = super::sound::outputs().ok()?;
    let mut found = Plugged::new();
    // SAFETY: COM calls on objects we hold.
    unsafe {
        let active = all.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE).ok()?;
        let count = active.GetCount().ok()?;
        for i in 0..count {
            let Ok(store) = active.Item(i).and_then(|d| d.OpenPropertyStore(STGM_READ)) else { continue };
            let form = store.GetValue(&PKEY_AudioEndpoint_FormFactor).map(|v| v.to_string()).unwrap_or_default();
            let bus = store.GetValue(&windows::Win32::Devices::FunctionDiscovery::PKEY_Device_EnumeratorName).map(|v| v.to_string().to_ascii_uppercase()).unwrap_or_default();
            // 3 is headphones, 5 a headset.
            if (form == "3" || form == "5") && !bus.contains("USB") && !bus.contains("BTH") {
                found.insert("jack".into(), "headphone socket".into());
            }
        }
        (count > 0).then_some(found)
    }
}

/// Wired network sockets with a live cable in them.
fn cable() -> Option<Plugged> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    // SAFETY: the table is read within its stated length, then freed.
    unsafe {
        if GetIfTable2(&mut table).0 != 0 {
            return None;
        }
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        let mut sockets = 0;
        let mut found = Plugged::new();
        for row in rows {
            // Real Ethernet hardware: type 6, wired medium, and marked as hardware.
            if row.Type != 6 || row.PhysicalMediumType.0 != 14 || row.InterfaceAndOperStatusFlags._bitfield & 1 == 0 {
                continue;
            }
            sockets += 1;
            if row.MediaConnectState.0 == 1 {
                let length = row.Alias.iter().position(|c| *c == 0).unwrap_or(row.Alias.len());
                let alias = String::from_utf16_lossy(&row.Alias[..length]);
                found.insert(alias.clone(), alias);
            }
        }
        FreeMibTable(table as *const _);
        (sockets > 0).then_some(found)
    }
}

pub fn port(port: Port) -> Option<Plugged> {
    #[cfg(feature = "test-hooks")]
    if let Some(dir) = std::env::var_os("NOSYSNOOPER_TEST_SYS") {
        let list = std::fs::read_to_string(std::path::Path::new(&dir).join(port.id())).ok()?;
        return Some(list.lines().filter_map(|l| l.split_once(' ')).map(|(id, name)| (id.into(), name.into())).collect());
    }
    match port {
        Port::Usb => usb(),
        Port::Display => display(),
        Port::Headphones => headphones(),
        Port::Cable => cable(),
        Port::SdCard => sd_card(),
        // Windows gives ordinary programs nothing to read about these sockets.
        Port::TypeC => None,
    }
}

fn power() -> Option<SYSTEM_POWER_STATUS> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: a structure to fill in.
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    Some(status)
}

/// Whether external power is connected.
pub fn plugged() -> Option<bool> {
    #[cfg(feature = "test-hooks")]
    if let Some(v) = hooked("power") {
        return v;
    }
    match power()?.ACLineStatus {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// The computer's own battery, in percent.
pub fn battery() -> Option<u32> {
    #[cfg(feature = "test-hooks")]
    if let Some(dir) = std::env::var_os("NOSYSNOOPER_TEST_SYS") {
        return std::fs::read_to_string(std::path::Path::new(&dir).join("battery")).ok()?.trim().parse().ok();
    }
    let status = power()?;
    // 128 means there is no battery; 255 that the charge is unknown.
    (status.BatteryFlag & 128 == 0 && status.BatteryLifePercent <= 100).then(|| u32::from(status.BatteryLifePercent))
}

/// The hardware address the local network gives for an address, if it is known.
pub fn mac_of(ip: &str) -> Option<String> {
    #[cfg(feature = "test-hooks")]
    if let Some(dir) = std::env::var_os("NOSYSNOOPER_TEST_SYS") {
        let table = std::fs::read_to_string(std::path::Path::new(&dir).join("arp")).ok()?;
        return table.lines().find_map(|line| {
            let f: Vec<&str> = line.split_whitespace().collect();
            (f.len() > 3 && f[0] == ip && f[3] != "00:00:00:00:00:00").then(|| f[3].to_ascii_uppercase())
        });
    }
    let wanted: std::net::Ipv4Addr = ip.parse().ok()?;
    let mut table: *mut MIB_IPNET_TABLE2 = std::ptr::null_mut();
    // SAFETY: the table is read within its stated length, then freed.
    unsafe {
        if GetIpNetTable2(AF_INET, &mut table).0 != 0 {
            return None;
        }
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        let found = rows.iter().find_map(|row| {
            let address = std::net::Ipv4Addr::from(row.Address.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes());
            let mac = &row.PhysicalAddress[..(row.PhysicalAddressLength as usize).min(6)];
            (address == wanted && mac.len() == 6 && mac.iter().any(|b| *b != 0))
                .then(|| mac.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":"))
        });
        FreeMibTable(table as *const _);
        found
    }
}

/// A network to leave by.
pub fn online() -> bool {
    #[cfg(feature = "test-hooks")]
    if let Some(v) = hooked("online") {
        return v.unwrap_or(true);
    }
    let mut interface = 0;
    // Whether there is a route towards a public address. Nothing is sent.
    // SAFETY: a number to fill in.
    unsafe { GetBestInterface(u32::from_ne_bytes([1, 1, 1, 1]), &mut interface) == 0 }
}

/// Holds off sleeping for as long as it lives.
pub struct Awake(
    /// Dropping it ends the thread that holds the request.
    #[allow(dead_code)]
    Option<mpsc::Sender<()>>,
);

/// Whether closing the lid already does nothing, on mains and on battery.
fn lid_does_nothing() -> bool {
    const BUTTONS: GUID = GUID::from_u128(0x4f971e89_eebd_4455_a8de_9e59040e7347);
    const LID_ACTION: GUID = GUID::from_u128(0x5ca83367_6e45_459f_a27b_476b1d01c936);
    // SAFETY: the active scheme's identifier is freed after use.
    unsafe {
        let mut scheme: *mut GUID = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut scheme).0 != 0 {
            return false;
        }
        let (mut mains, mut battery) = (1, 1);
        let read = PowerReadACValueIndex(None, Some(scheme), Some(&BUTTONS), Some(&LID_ACTION), &mut mains).0 == 0
            && PowerReadDCValueIndex(None, Some(scheme), Some(&BUTTONS), Some(&LID_ACTION), &mut battery) == 0;
        windows::Win32::Foundation::LocalFree(Some(windows::Win32::Foundation::HLOCAL(scheme.cast())));
        read && mains == 0 && battery == 0
    }
}

impl Awake {
    pub fn hold(what: &str) -> Result<Self, String> {
        // What closing the lid does is a Windows setting, which is left alone.
        if what == "handle-lid-switch" {
            return match lid_does_nothing() {
                true => Ok(Self(None)),
                false => Err("set closing the lid to \"Do nothing\" in Windows power settings".into()),
            };
        }
        let (tx, rx) = mpsc::channel::<()>();
        // The request belongs to the thread that makes it.
        std::thread::spawn(move || {
            // SAFETY: setting and then clearing this thread's own request.
            unsafe {
                SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
                let _ = rx.recv();
                SetThreadExecutionState(ES_CONTINUOUS);
            }
        });
        Ok(Self(Some(tx)))
    }
}
