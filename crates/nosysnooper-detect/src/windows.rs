//! Keyboard, mouse and touch input on Windows, with the same interface as the
//! Linux client. Only the kind of event is kept, never which key.
//!
//! Low-level hooks see input while the desktop is unlocked. Windows does not
//! pass lock-screen input to them, so there the session's last input time is
//! watched instead.

use nosysnooper_core::{EventKind, InputEvent, InputMessage, Source};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::StationsAndDesktops::{CloseDesktop, OpenInputDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_SWITCHDESKTOP, SwitchDesktop};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Input::{GetRawInputDeviceList, RAWINPUTDEVICELIST, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Mouse messages that Windows makes from a touch or a pen carry this.
const FROM_TOUCH: usize = 0xFF51_5700;

/// Everyone who is listening. The hooks are shared between them.
static LISTENERS: Mutex<Vec<Sender<InputEvent>>> = Mutex::new(Vec::new());
static HOOKS: OnceLock<bool> = OnceLock::new();
/// Keys held down, one bit each, so a key held down counts once.
static HELD: [AtomicU64; 4] = [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];
static LAST_POINT: AtomicU64 = AtomicU64::new(u64::MAX);
/// When a hook last saw anything.
static HOOKED_AT: AtomicU32 = AtomicU32::new(0);

fn publish(kind: EventKind, source: Source, synthetic: bool, magnitude: u32) {
    // SAFETY: no preconditions.
    HOOKED_AT.store(unsafe { GetTickCount() }, Ordering::SeqCst);
    let device = match source {
        Source::Keyboard => "Keyboard",
        Source::Touchscreen => "Touchscreen",
        Source::Tablet => "Pen",
        _ => "Mouse or touchpad",
    };
    if let Ok(mut all) = LISTENERS.lock() {
        // One that has gone is dropped here.
        all.retain(|tx| tx.send(InputEvent { kind, device: device.into(), synthetic, magnitude, source }).is_ok());
    }
}

unsafe extern "system" fn keyboard(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for this hook `data` points to a KBDLLHOOKSTRUCT.
        let k = unsafe { &*(data.0 as *const KBDLLHOOKSTRUCT) };
        let (word, bit) = ((k.vkCode as usize / 64) & 3, 1u64 << (k.vkCode % 64));
        let message = message.0 as u32;
        if message == WM_KEYDOWN || message == WM_SYSKEYDOWN {
            if HELD[word].fetch_or(bit, Ordering::SeqCst) & bit == 0 {
                publish(EventKind::Key, Source::Keyboard, k.flags.0 & LLKHF_INJECTED.0 != 0, 0);
            }
        } else {
            HELD[word].fetch_and(!bit, Ordering::SeqCst);
        }
    }
    // SAFETY: passing the event on unchanged.
    unsafe { CallNextHookEx(None, code, message, data) }
}

unsafe extern "system" fn mouse(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for this hook `data` points to a MSLLHOOKSTRUCT.
        let m = unsafe { &*(data.0 as *const MSLLHOOKSTRUCT) };
        let synthetic = m.flags & LLMHF_INJECTED != 0;
        let extra = m.dwExtraInfo;
        let source = match extra & 0xFFFF_FF00 == FROM_TOUCH {
            true if extra & 0x80 != 0 => Source::Touchscreen,
            true => Source::Tablet,
            false => Source::Mouse,
        };
        let point = (m.pt.x as u32 as u64) << 32 | m.pt.y as u32 as u64;
        match message.0 as u32 {
            WM_MOUSEMOVE => {
                let before = LAST_POINT.swap(point, Ordering::SeqCst);
                if before != u64::MAX {
                    let moved = (m.pt.x - (before >> 32) as u32 as i32).unsigned_abs() + (m.pt.y - before as u32 as i32).unsigned_abs();
                    if moved > 0 {
                        publish(EventKind::Motion, source, synthetic, moved);
                    }
                }
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => {
                let kind = if source == Source::Mouse { EventKind::Click } else { EventKind::Touch };
                publish(kind, source, synthetic, 0);
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => publish(EventKind::Scroll, source, synthetic, 0),
            _ => {}
        }
    }
    // SAFETY: passing the event on unchanged.
    unsafe { CallNextHookEx(None, code, message, data) }
}

/// Whether the lock screen or another secure desktop is in front.
pub fn secure_desktop() -> bool {
    // SAFETY: the handle is closed again.
    unsafe {
        match OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_SWITCHDESKTOP) {
            Ok(desktop) => {
                let locked = SwitchDesktop(desktop).is_err();
                let _ = CloseDesktop(desktop);
                locked
            }
            Err(_) => true,
        }
    }
}

fn last_input() -> u32 {
    let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: a correctly sized structure to fill in.
    let _ = unsafe { GetLastInputInfo(&mut info) };
    info.dwTime
}

/// Keyboards and pointing devices that are attached.
fn device_count() -> usize {
    let size = std::mem::size_of::<RAWINPUTDEVICELIST>() as u32;
    let mut count = 0u32;
    // SAFETY: the first call asks how many, the second fills a list that long.
    unsafe {
        if GetRawInputDeviceList(None, &mut count, size) == u32::MAX {
            return 0;
        }
        let mut list = vec![RAWINPUTDEVICELIST::default(); count as usize];
        let n = GetRawInputDeviceList(Some(list.as_mut_ptr()), &mut count, size);
        if n == u32::MAX {
            return 0;
        }
        list.iter().take(n as usize).filter(|d| d.dwType == RIM_TYPEKEYBOARD || d.dwType == RIM_TYPEMOUSE).count()
    }
}

/// Ends the watching from another thread.
#[derive(Clone)]
pub struct Closer(Arc<AtomicBool>);

impl Closer {
    pub fn shutdown(&self, _how: std::net::Shutdown) -> std::io::Result<()> {
        self.0.store(true, Ordering::SeqCst);
        Ok(())
    }
}

pub struct Connection {
    events: Receiver<InputEvent>,
    closed: Arc<AtomicBool>,
    pending: Option<InputMessage>,
    seen_input: u32,
    pub devices: usize,
}

/// Puts the hooks in place, once, on a thread that runs for as long as the
/// program does.
fn install_hooks() -> bool {
    let (ready, started) = mpsc::channel();
    std::thread::spawn(move || {
        // SAFETY: the hooks live on this thread, which runs their message loop.
        unsafe {
            let k = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), None, 0);
            let m = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), None, 0);
            let ok = k.is_ok() && m.is_ok();
            let _ = ready.send(ok);
            if ok {
                let mut message = MSG::default();
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {}
            }
        }
    });
    started.recv().unwrap_or(false)
}

/// Starts watching. The path is only used on Linux.
pub fn connect(_path: &str) -> Result<Connection, String> {
    if !*HOOKS.get_or_init(install_hooks) {
        return Err("Windows did not allow input to be watched.".into());
    }
    let (tx, events) = mpsc::channel();
    LISTENERS.lock().map_err(|_| "Input detection could not start.")?.push(tx);
    Ok(Connection { events, closed: Arc::new(AtomicBool::new(false)), pending: None, seen_input: last_input(), devices: device_count() })
}

impl Connection {
    pub fn closer(&self) -> std::io::Result<Closer> {
        Ok(Closer(self.closed.clone()))
    }

    /// `None` when watching was ended.
    pub fn next_message(&mut self) -> Option<InputMessage> {
        if let Some(m) = self.pending.take() {
            return Some(m);
        }
        let mut idle = 0;
        loop {
            if self.closed.load(Ordering::SeqCst) {
                return None;
            }
            match self.events.recv_timeout(Duration::from_millis(200)) {
                Ok(event) => return Some(InputMessage::Input(event)),
                Err(RecvTimeoutError::Disconnected) => return None,
                Err(RecvTimeoutError::Timeout) => {}
            }
            let at = last_input();
            // Input the hooks did not see, with the lock screen in front.
            if at != self.seen_input {
                self.seen_input = at;
                if secure_desktop() && at.wrapping_sub(HOOKED_AT.load(Ordering::SeqCst)) > 500 {
                    let event = InputEvent { kind: EventKind::Key, device: "Keyboard or mouse at the lock screen".into(), synthetic: false, magnitude: 0, source: Source::Keyboard };
                    return Some(InputMessage::Input(event));
                }
            }
            idle += 1;
            if idle >= 10 {
                idle = 0;
                let now = device_count();
                if now != self.devices {
                    let kind = if now > self.devices { EventKind::DeviceAdded } else { EventKind::DeviceRemoved };
                    self.devices = now;
                    self.pending = Some(InputMessage::Devices { count: now });
                    let event = InputEvent { kind, device: "Keyboard or pointing device".into(), synthetic: false, magnitude: 0, source: Source::Other };
                    return Some(InputMessage::Input(event));
                }
            }
        }
    }
}
