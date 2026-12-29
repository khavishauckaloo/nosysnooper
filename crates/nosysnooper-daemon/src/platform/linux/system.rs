//! Small calls into the desktop session, done through standard command line
//! tools so no D-Bus library is linked into the daemon.

use std::process::{Command, Stdio};

fn quiet(cmd: &str, args: &[&str]) -> bool {
    Command::new(cmd).args(args).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

pub fn lock_screen() -> bool {
    quiet("gdbus", &["call", "--session", "--dest", "org.gnome.ScreenSaver", "--object-path", "/org/gnome/ScreenSaver", "--method", "org.gnome.ScreenSaver.Lock"])
        || quiet("loginctl", &["lock-session"])
}

pub fn suspend() -> bool {
    quiet("systemctl", &["suspend"])
}

/// A notification that takes itself away after `close_after`, or stays when
/// there is a problem the owner must not miss.
pub fn notify(text: &str, close_after: Option<std::time::Duration>) {
    let Ok(child) = Command::new("notify-send").args(["--app-name=NosySnooper", "--icon=nosysnooper", "--transient", "--print-id", "--", text]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else { return };
    std::thread::spawn(move || {
        let Ok(o) = child.wait_with_output() else { return };
        let id = String::from_utf8_lossy(&o.stdout).trim().to_string();
        if let Some(after) = close_after.filter(|_| !id.is_empty()) {
            std::thread::sleep(after);
            quiet("gdbus", &["call", "--session", "--dest", "org.freedesktop.Notifications", "--object-path", "/org/freedesktop/Notifications",
                "--method", "org.freedesktop.Notifications.CloseNotification", &id]);
        }
    });
}

/// GNOME only. Whether the screen is locked.
pub fn screen_locked() -> bool {
    Command::new("gdbus")
        .args(["call", "--session", "--dest", "org.gnome.ScreenSaver", "--object-path", "/org/gnome/ScreenSaver", "--method", "org.gnome.ScreenSaver.GetActive"])
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("true"))
}

/// GNOME only. How long since the last input.
pub fn idle_ms() -> Option<u64> {
    let o = Command::new("gdbus")
        .args(["call", "--session", "--dest", "org.gnome.Mutter.IdleMonitor", "--object-path", "/org/gnome/Mutter/IdleMonitor/Core",
            "--method", "org.gnome.Mutter.IdleMonitor.GetIdletime"])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    // Printed as "(uint64 1234,)".
    String::from_utf8_lossy(&o.stdout).split("uint64 ").nth(1)?.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// GNOME only. `false` when it cannot be determined, so input still counts.
pub fn display_is_off() -> bool {
    let out = Command::new("gdbus")
        .args(["call", "--session", "--dest", "org.gnome.Mutter.DisplayConfig", "--object-path", "/org/gnome/Mutter/DisplayConfig",
            "--method", "org.freedesktop.DBus.Properties.Get", "org.gnome.Mutter.DisplayConfig", "PowerSaveMode"])
        .stderr(Stdio::null())
        .output();
    out.is_ok_and(|o| {
        let s = String::from_utf8_lossy(&o.stdout);
        s.contains("<1>") || s.contains("<2>") || s.contains("<3>")
    })
}

pub fn set_autostart(enabled: bool) -> bool {
    tray_autostart(enabled);
    quiet("systemctl", &["--user", if enabled { "enable" } else { "disable" }, "nosysnooperd.service"])
}

/// Brings the tray icon back at login, so a running service is visible.
fn tray_autostart(enabled: bool) {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")));
    let Some(dir) = config.map(|c| c.join("autostart")) else { return };
    let file = dir.join("nosysnooper-tray.desktop");
    if enabled {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(&file, "[Desktop Entry]\nType=Application\nName=NosySnooper tray\nExec=nosysnooper-desktop --tray\nNoDisplay=true\n");
    } else {
        let _ = std::fs::remove_file(file);
    }
}

/// Time spent suspended since boot, in milliseconds.
pub fn suspended_ms() -> i64 {
    let read = |clock| {
        let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: valid pointer to a timespec.
        unsafe { libc::clock_gettime(clock, &mut t) };
        t.tv_sec * 1000 + t.tv_nsec / 1_000_000
    };
    read(libc::CLOCK_BOOTTIME) - read(libc::CLOCK_MONOTONIC)
}

/// The desktop and session type, for the diagnostics page.
pub fn desktop() -> (String, String) {
    let read = |name| std::env::var(name).unwrap_or_else(|_| "unknown".into());
    (read("XDG_CURRENT_DESKTOP"), read("XDG_SESSION_TYPE"))
}

pub fn os_name() -> String {
    let os = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    os.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).unwrap_or("Linux").trim_matches('"').to_string()
}
