//! Device discovery, hotplug and event classification.

use evdev::{Device, InputEventKind, Key, PropType, RelativeAxisType};
use nosysnooper_core::{EventKind, InputEvent, Source as Class};
use std::collections::HashMap;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};

pub struct Source {
    devices: HashMap<PathBuf, Tracked>,
    inotify: OwnedFd,
    /// Why the last scan could not open any device, shown to the user.
    pub error: Option<String>,
}

struct Tracked {
    dev: Device,
    name: String,
    synthetic: bool,
    class: Class,
}

/// uinput devices live directly under /devices/virtual/input. Bluetooth LE
/// keyboards and mice sit under /devices/virtual/misc/uhid and are physical.
pub fn is_synthetic_sysfs(path: &Path) -> bool {
    path.to_string_lossy().contains("/devices/virtual/input/")
}

/// Only devices a person can touch. Lid switches, power buttons on the chassis,
/// audio jacks and accelerometers are left alone.
fn interesting(d: &Device) -> bool {
    let key = |k: Key| d.supported_keys().is_some_and(|s| s.contains(k));
    let keyboard = key(Key::KEY_A) || key(Key::KEY_ENTER) || key(Key::KEY_KP1);
    let pointer = d.supported_relative_axes().is_some_and(|s| s.contains(RelativeAxisType::REL_X));
    let touch = key(Key::BTN_TOUCH) || key(Key::BTN_LEFT);
    keyboard || pointer || touch
}

/// Which filter this device belongs under.
fn class_of(d: &Device) -> Class {
    let key = |k: Key| d.supported_keys().is_some_and(|s| s.contains(k));
    let direct = d.properties().contains(PropType::DIRECT);
    if key(Key::BTN_TOOL_PEN) {
        Class::Tablet
    } else if key(Key::BTN_TOUCH) && direct {
        Class::Touchscreen
    } else if key(Key::BTN_TOOL_FINGER) {
        Class::Touchpad
    } else if d.supported_relative_axes().is_some_and(|s| s.contains(RelativeAxisType::REL_X)) {
        Class::Mouse
    } else if key(Key::KEY_A) || key(Key::KEY_ENTER) || key(Key::KEY_KP1) {
        Class::Keyboard
    } else {
        Class::Other
    }
}

/// Turns a raw event into a coarse one. Key codes are dropped here.
pub fn classify(kind: InputEventKind, value: i32) -> Option<(EventKind, u32)> {
    match kind {
        InputEventKind::Key(k) if value == 1 => {
            let c = k.code();
            if k == Key::BTN_TOUCH || (Key::BTN_TOOL_PEN.code()..=Key::BTN_TOOL_QUADTAP.code()).contains(&c) {
                Some((EventKind::Touch, 0))
            } else if (0x110..0x120).contains(&c) {
                Some((EventKind::Click, 0))
            } else {
                Some((EventKind::Key, 0))
            }
        }
        InputEventKind::RelAxis(a) if value != 0 => match a {
            RelativeAxisType::REL_X | RelativeAxisType::REL_Y => Some((EventKind::Motion, value.unsigned_abs())),
            RelativeAxisType::REL_WHEEL | RelativeAxisType::REL_HWHEEL => Some((EventKind::Scroll, 0)),
            _ => None,
        },
        _ => None,
    }
}

impl Source {
    pub fn new() -> std::io::Result<Self> {
        // SAFETY: plain syscalls; the descriptor is checked before being owned.
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        let inotify = unsafe { OwnedFd::from_raw_fd(fd) };
        // IN_ATTRIB covers udev applying permissions after the node appears.
        unsafe {
            libc::inotify_add_watch(fd, c"/dev/input".as_ptr(), libc::IN_CREATE | libc::IN_DELETE | libc::IN_ATTRIB);
        }
        let mut s = Self { devices: HashMap::new(), inotify, error: None };
        s.rescan();
        Ok(s)
    }

    pub fn count(&self) -> usize {
        self.devices.len()
    }

    /// Returns events for devices that appeared or disappeared since last time.
    pub fn rescan(&mut self) -> Vec<InputEvent> {
        let mut changes = Vec::new();
        let mut present = Vec::new();
        let mut denied = false;
        for entry in std::fs::read_dir("/dev/input").into_iter().flatten().flatten() {
            let path = entry.path();
            let file = entry.file_name().to_string_lossy().into_owned();
            if !file.starts_with("event") {
                continue;
            }
            present.push(path.clone());
            if self.devices.contains_key(&path) {
                continue;
            }
            match Device::open(&path) {
                Ok(dev) if interesting(&dev) => {
                    // SAFETY: the fd belongs to `dev` for the whole call.
                    unsafe {
                        let f = libc::fcntl(dev.as_raw_fd(), libc::F_GETFL);
                        libc::fcntl(dev.as_raw_fd(), libc::F_SETFL, f | libc::O_NONBLOCK);
                    }
                    let name = dev.name().unwrap_or("input device").to_string();
                    let synthetic = std::fs::canonicalize(format!("/sys/class/input/{file}"))
                        .is_ok_and(|p| is_synthetic_sysfs(&p));
                    let class = class_of(&dev);
                    changes.push(InputEvent { kind: EventKind::DeviceAdded, device: name.clone(), synthetic, magnitude: 0, source: class });
                    self.devices.insert(path, Tracked { dev, name, synthetic, class });
                }
                Ok(_) => {}
                Err(e) => denied |= e.kind() == std::io::ErrorKind::PermissionDenied,
            }
        }
        let gone: Vec<PathBuf> = self.devices.keys().filter(|p| !present.contains(p)).cloned().collect();
        for p in gone {
            changes.extend(self.remove(&p));
        }
        self.error = match (self.devices.is_empty(), denied) {
            (true, true) => Some("Permission denied reading /dev/input".into()),
            (true, false) => Some("No keyboard, mouse or touch device found".into()),
            _ => None,
        };
        changes
    }

    fn remove(&mut self, path: &Path) -> Option<InputEvent> {
        self.devices.remove(path).map(|t| InputEvent {
            kind: EventKind::DeviceRemoved,
            device: t.name,
            synthetic: t.synthetic,
            magnitude: 0,
            source: t.class,
        })
    }

    /// Blocks until there is input, a hotplug change or the timeout passes.
    pub fn wait(&mut self, timeout_ms: i32) -> Vec<InputEvent> {
        let paths: Vec<PathBuf> = self.devices.keys().cloned().collect();
        let mut fds: Vec<libc::pollfd> = paths
            .iter()
            .map(|p| self.devices[p].dev.as_raw_fd())
            .chain([self.inotify.as_raw_fd()])
            .map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 })
            .collect();
        // SAFETY: `fds` is a valid array of the stated length.
        if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout_ms) } <= 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut dead = Vec::new();
        for (path, fd) in paths.iter().zip(&fds) {
            if fd.revents == 0 {
                continue;
            }
            let Some(t) = self.devices.get_mut(path) else { continue };
            match t.dev.fetch_events() {
                Ok(events) => {
                    for e in events {
                        if let Some((kind, magnitude)) = classify(e.kind(), e.value()) {
                            // Merge a burst of motion into one message.
                            match out.last_mut() {
                                Some(InputEvent { kind: EventKind::Motion, device, magnitude: m, .. })
                                    if kind == EventKind::Motion && *device == t.name =>
                                {
                                    *m = m.saturating_add(magnitude)
                                }
                                _ => out.push(InputEvent { kind, device: t.name.clone(), synthetic: t.synthetic, magnitude, source: t.class }),
                            }
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(_) => dead.push(path.clone()),
            }
        }
        for p in dead {
            out.extend(self.remove(&p));
        }
        if fds.last().is_some_and(|f| f.revents != 0) {
            let mut buf = [0u8; 4096];
            // SAFETY: reading into a stack buffer of the stated size.
            while unsafe { libc::read(self.inotify.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) } > 0 {}
            out.extend(self.rescan());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_without_keeping_key_codes() {
        assert_eq!(classify(InputEventKind::Key(Key::KEY_A), 1), Some((EventKind::Key, 0)));
        assert_eq!(classify(InputEventKind::Key(Key::KEY_A), 0), None);
        assert_eq!(classify(InputEventKind::Key(Key::BTN_LEFT), 1), Some((EventKind::Click, 0)));
        assert_eq!(classify(InputEventKind::Key(Key::BTN_TOUCH), 1), Some((EventKind::Touch, 0)));
        assert_eq!(classify(InputEventKind::RelAxis(RelativeAxisType::REL_X), -7), Some((EventKind::Motion, 7)));
        assert_eq!(classify(InputEventKind::RelAxis(RelativeAxisType::REL_WHEEL), 1), Some((EventKind::Scroll, 0)));
    }

    #[test]
    fn uinput_is_synthetic_but_bluetooth_is_not() {
        assert!(is_synthetic_sysfs(Path::new("/sys/devices/virtual/input/input31/event9")));
        assert!(!is_synthetic_sysfs(Path::new("/sys/devices/virtual/misc/uhid/0005:046D:B023.0004/input/input22/event7")));
        assert!(!is_synthetic_sysfs(Path::new("/sys/devices/pci0000:00/usb1/input/input3/event3")));
    }
}
