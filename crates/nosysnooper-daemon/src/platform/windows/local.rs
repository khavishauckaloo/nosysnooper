//! How the app and the command line reach the service, where the service keeps
//! its data, and how it starts and stops.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::OnceLock;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
use windows::Win32::Security::{IsWellKnownSid, WinBuiltinAdministratorsSid, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID};
use windows::Win32::UI::WindowsAndMessaging::*;

pub type Stream = nosysnooper_pipe::Stream;

/// Kept to end the input watching.
pub type InputCloser = nosysnooper_detect::client::Closer;

/// Files under the user's profile are private without further steps.
pub fn private_by_default() {}

fn app_data() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("NosySnooper"))
}

pub fn data_dir() -> Option<PathBuf> {
    app_data().map(|p| p.join("data"))
}

pub fn runtime_dir() -> Option<PathBuf> {
    app_data().map(|p| p.join("run"))
}

pub struct Listener(nosysnooper_pipe::Listener);

/// Nothing to tidy: the pipe goes when the process does.
pub struct Closing;

impl Drop for Closing {
    fn drop(&mut self) {}
}

impl Listener {
    pub fn bind(_runtime: &Path) -> anyhow::Result<Self> {
        nosysnooper_pipe::Listener::bind().map(Self).map_err(|e| match e.kind() {
            std::io::ErrorKind::AddrInUse => anyhow::anyhow!("nosysnooperd is already running"),
            _ => e.into(),
        })
    }

    /// Connections from this user. The pipe refuses anyone else.
    pub fn accept(self) -> (impl Iterator<Item = Stream>, Closing) {
        let mut listener = self.0;
        let streams = std::iter::from_fn(move || loop {
            match listener.accept() {
                Ok(stream) => return Some(stream),
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(100)),
            }
        });
        (streams, Closing)
    }
}

static STOP: OnceLock<Sender<()>> = OnceLock::new();

fn ask_to_stop() {
    if let Some(tx) = STOP.get() {
        let _ = tx.send(());
    }
}

unsafe extern "system" fn window(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        // Signing out, shutting down, or being asked to close.
        WM_CLOSE => ask_to_stop(),
        WM_ENDSESSION if wparam.0 != 0 => {
            ask_to_stop();
            // Windows ends the process once this returns.
            std::thread::sleep(std::time::Duration::from_secs(4));
        }
        _ => {}
    }
    // SAFETY: default handling of a message we were given.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

pub const WINDOW_CLASS: PCWSTR = w!("NosySnooperService");

pub struct StopSignals(Receiver<()>);

/// Listens through a window that is never shown.
pub fn stop_signals() -> std::io::Result<StopSignals> {
    let (tx, rx) = mpsc::channel();
    let _ = STOP.set(tx);
    std::thread::spawn(|| {
        // SAFETY: the window and its message loop live on this thread.
        unsafe {
            let class = WNDCLASSW { lpfnWndProc: Some(window), lpszClassName: WINDOW_CLASS, ..Default::default() };
            RegisterClassW(&class);
            let title = HSTRING::from("NosySnooper service");
            let made = CreateWindowExW(WINDOW_EX_STYLE(0), WINDOW_CLASS, PCWSTR(title.as_ptr()), WS_OVERLAPPED, 0, 0, 0, 0, None, None, None, None);
            if made.is_ok() {
                let mut message = MSG::default();
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                    DispatchMessageW(&message);
                }
            }
        }
    });
    Ok(StopSignals(rx))
}

/// Returns once the system or the user asks the service to stop.
pub fn wait_for_stop(signals: StopSignals) {
    let _ = signals.0.recv();
}

/// Asks this process to stop the normal way.
pub fn stop_self() {
    ask_to_stop();
}

/// When an administrator asked for the PIN to be cleared, in milliseconds.
/// `reset-pin.ps1`, run as administrator, leaves a file for this.
pub fn admin_reset_ms() -> Option<i64> {
    let folder = std::env::var_os("ProgramData")?;
    let path = PathBuf::from(folder).join("NosySnooper").join("reset").join(nosysnooper_pipe::user_sid().ok()?);
    let changed = std::fs::metadata(&path).ok()?.modified().ok()?;
    // Only a file that administrators own counts.
    let name = HSTRING::from(path.as_os_str());
    let (mut owner, mut descriptor) = (PSID::default(), PSECURITY_DESCRIPTOR::default());
    // SAFETY: the owner points into the descriptor, which is freed afterwards.
    let by_admin = unsafe {
        let found = GetNamedSecurityInfoW(&name, SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION, Some(&mut owner), None, None, None, &mut descriptor);
        let by_admin = found.is_ok() && IsWellKnownSid(owner, WinBuiltinAdministratorsSid).as_bool();
        windows::Win32::Foundation::LocalFree(Some(windows::Win32::Foundation::HLOCAL(descriptor.0)));
        by_admin
    };
    by_admin.then(|| changed.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_millis() as i64))?
}
