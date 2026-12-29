//! The two keyboard shortcuts. The service registers them with Windows, so they
//! work while the app is closed.

use nosysnooper_core::{shortcut, Config};
use std::sync::mpsc::{self, Sender};
use std::sync::OnceLock;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN};
use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, PeekMessageW, PostThreadMessageW, MSG, PM_NOREMOVE, WM_APP, WM_HOTKEY};

const OPEN: i32 = 1;
const ARM: i32 = 2;
/// Only used to ask whether a shortcut is free.
const PROBE: i32 = 3;

enum Request {
    Apply(String, String),
    Taken(String, Sender<bool>),
}

/// (modifiers, key) for a shortcut written as `<Control><Alt>v`.
fn parse(binding: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let canonical = shortcut::canonical(binding)?;
    let mut modifiers = MOD_NOREPEAT;
    for (name, flag) in [("<Control>", MOD_CONTROL), ("<Alt>", MOD_ALT), ("<Shift>", MOD_SHIFT), ("<Super>", MOD_WIN)] {
        if canonical.contains(name) {
            modifiers |= flag;
        }
    }
    let key = canonical.rsplit('>').next()?;
    let code = match key.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        // VK_F1 is 0x70. Letters and digits are their own capital's code.
        Some(n) => 0x6F + n,
        None => u32::from(key.bytes().next()?.to_ascii_uppercase()),
    };
    Some((modifiers, code))
}

fn run(flag: &str) {
    let Ok(service) = std::env::current_exe() else { return };
    let _ = std::process::Command::new(service.with_file_name("nosysnooper-desktop.exe")).arg(flag).spawn();
}

static WORKER: OnceLock<(Sender<Request>, u32)> = OnceLock::new();

/// Hot keys belong to the thread that registers them, so one thread does it all.
fn worker() -> Option<&'static (Sender<Request>, u32)> {
    if cfg!(feature = "test-hooks") {
        return None;
    }
    Some(WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        let (ready, started) = mpsc::channel();
        std::thread::spawn(move || {
            let mut message = MSG::default();
            // SAFETY: all calls concern this thread's own queue and hot keys.
            unsafe {
                let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
                let _ = ready.send(GetCurrentThreadId());
                let mut mine: [Option<(HOT_KEY_MODIFIERS, u32)>; 2] = [None, None];
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                    if message.message == WM_HOTKEY {
                        match message.wParam.0 as i32 {
                            OPEN => run("--open"),
                            ARM => run("--arm"),
                            _ => {}
                        }
                        continue;
                    }
                    while let Ok(request) = rx.try_recv() {
                        match request {
                            Request::Apply(open, arm) => {
                                for (slot, (id, binding)) in [(OPEN, open), (ARM, arm)].into_iter().enumerate() {
                                    let _ = UnregisterHotKey(None, id);
                                    // One already used elsewhere is left unset.
                                    mine[slot] = parse(&binding).filter(|(m, k)| RegisterHotKey(None, id, *m, *k).is_ok());
                                }
                            }
                            Request::Taken(binding, answer) => {
                                let taken = parse(&binding).is_some_and(|wanted| {
                                    if mine.contains(&Some(wanted)) {
                                        return false;
                                    }
                                    let free = RegisterHotKey(None, PROBE, wanted.0, wanted.1).is_ok();
                                    let _ = UnregisterHotKey(None, PROBE);
                                    !free
                                });
                                let _ = answer.send(taken);
                            }
                        }
                    }
                }
            }
        });
        (tx, started.recv().unwrap_or(0))
    }))
}

fn ask(request: Request) {
    if let Some((tx, thread)) = worker() {
        if tx.send(request).is_ok() {
            // SAFETY: waking our own thread.
            let _ = unsafe { PostThreadMessageW(*thread, WM_APP, Default::default(), Default::default()) };
        }
    }
}

pub fn available() -> bool {
    worker().is_some()
}

/// What else already answers to a shortcut. Windows does not say which program.
pub fn taken(binding: &str) -> Option<String> {
    worker()?;
    let (answer, result) = mpsc::channel();
    ask(Request::Taken(binding.into(), answer));
    result.recv_timeout(std::time::Duration::from_secs(2)).ok()?.then(|| "Windows or another program".into())
}

pub fn apply(cfg: &Config) {
    ask(Request::Apply(cfg.open_shortcut.clone(), cfg.arm_shortcut.clone()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_become_windows_hot_keys() {
        assert_eq!(parse("<Control><Alt>v"), Some((MOD_NOREPEAT | MOD_CONTROL | MOD_ALT, 0x56)));
        assert_eq!(parse("<Super>F5"), Some((MOD_NOREPEAT | MOD_WIN, 0x74)));
        assert_eq!(parse("v"), None);
    }
}
