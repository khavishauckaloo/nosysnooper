//! Lock, suspend, notifications, start at sign-in and the session's state.

use std::time::Duration;
use windows::core::HSTRING;
use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::SystemInformation::{GetTickCount, GetTickCount64};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

/// The name Windows files notifications under.
const APP_ID: &str = "NosySnooper";

pub fn lock_screen() -> bool {
    // SAFETY: no arguments.
    unsafe { LockWorkStation() }.is_ok()
}

pub fn suspend() -> bool {
    // SAFETY: sleep, not hibernate; programs may not refuse; wake events kept.
    unsafe { SetSuspendState(false, false, false) }
}

/// Tells Windows the app's name and icon for its notifications.
fn register_app() {
    let Ok((key, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(format!(r"Software\Classes\AppUserModelId\{APP_ID}")) else { return };
    let _ = key.set_value("DisplayName", &APP_ID);
    if let Some(icon) = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("nosysnooper.png"))).filter(|p| p.exists()) {
        let _ = key.set_value("IconUri", &icon.as_os_str());
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn show(text: &str, close_after: Option<Duration>) -> windows::core::Result<()> {
    // SAFETY: may be called again on a thread that already did.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    register_app();
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(format!(
        "<toast><visual><binding template='ToastGeneric'><text>{}</text></binding></visual><audio silent='true'/></toast>",
        escape(text)
    )))?;
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?;
    notifier.Show(&toast)?;
    match close_after {
        Some(after) => {
            std::thread::sleep(after);
            notifier.Hide(&toast)
        }
        None => Ok(()),
    }
}

/// A notification that takes itself away after `close_after`, or stays when
/// there is a problem the owner must not miss.
pub fn notify(text: &str, close_after: Option<Duration>) {
    let text = text.to_string();
    std::thread::spawn(move || {
        let _ = show(&text, close_after);
    });
}

/// Whether the lock screen is in front.
pub fn screen_locked() -> bool {
    nosysnooper_detect::client::secure_desktop()
}

/// How long since the last input.
pub fn idle_ms() -> Option<u64> {
    let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: a correctly sized structure to fill in.
    let ok = unsafe { GetLastInputInfo(&mut info) }.as_bool();
    // SAFETY: no preconditions.
    ok.then(|| u64::from(unsafe { GetTickCount() }.wrapping_sub(info.dwTime)))
}

/// `false` when it cannot be determined, so input still counts.
pub fn display_is_off() -> bool {
    super::watch::display_off()
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// Starts the service and the tray icon at sign-in, so a running service is visible.
pub fn set_autostart(enabled: bool) -> bool {
    let Ok((run, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN) else { return false };
    let folder = std::env::current_exe().ok().and_then(|p| p.parent().map(std::path::Path::to_path_buf));
    let entries = [("NosySnooper", "nosysnooperd.exe", ""), ("NosySnooperTray", "nosysnooper-desktop.exe", " --tray")];
    entries.into_iter().all(|(name, program, arguments)| match (&folder, enabled) {
        (Some(folder), true) => run.set_value(name, &format!("\"{}\"{arguments}", folder.join(program).display())).is_ok(),
        (None, true) => false,
        (_, false) => run.delete_value(name).map_or_else(|e| e.kind() == std::io::ErrorKind::NotFound, |()| true),
    })
}

/// Time spent asleep since the computer started, in milliseconds.
pub fn suspended_ms() -> i64 {
    // In tenths of microseconds, and without the time asleep.
    let mut awake = 0u64;
    // SAFETY: a number to fill in.
    let _ = unsafe { windows::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTime(&mut awake) };
    // SAFETY: no preconditions.
    (unsafe { GetTickCount64() } as i64 - (awake / 10_000) as i64).max(0)
}

/// The version of Windows, for the diagnostics page.
pub fn desktop() -> (String, String) {
    let version = RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        .and_then(|k| k.get_value::<String, _>("CurrentBuildNumber"))
        .unwrap_or_else(|_| "unknown".into());
    ("Windows".into(), format!("build {version}"))
}

pub fn os_name() -> String {
    let key = RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let read = |name: &str| key.as_ref().ok().and_then(|k| k.get_value::<String, _>(name).ok());
    let name = read("ProductName").unwrap_or_else(|| "Windows".into());
    // Windows 11 still calls itself 10 there; the build number tells them apart.
    match read("CurrentBuildNumber").and_then(|b| b.parse::<u32>().ok()) {
        Some(build) if build >= 22_000 => name.replace("Windows 10", "Windows 11"),
        _ => name,
    }
}
