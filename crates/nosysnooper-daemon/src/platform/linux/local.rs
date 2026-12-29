//! How the app and the command line reach the service, where the service keeps
//! its data, and how it starts and stops.

use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};

pub type Stream = UnixStream;

/// Kept to end the connection to the input service.
pub type InputCloser = UnixStream;

/// Files are private to this user unless stated otherwise.
pub fn private_by_default() {
    // SAFETY: umask cannot fail.
    unsafe { libc::umask(0o077) };
}

pub fn data_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| super::files::home().map(|h| h.join(".local/share")))
        .map(|p| p.join("nosysnooper"))
}

pub fn runtime_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|p| PathBuf::from(p).join("nosysnooper"))
}

pub struct Listener {
    socket: PathBuf,
    listener: UnixListener,
    /// One instance only. The lock is released by the kernel if we crash.
    _lock: std::fs::File,
}

impl Listener {
    pub fn bind(runtime: &Path) -> anyhow::Result<Self> {
        let lock = std::fs::File::create(runtime.join("daemon.lock"))?;
        // SAFETY: flock on an open descriptor.
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            anyhow::bail!("nosysnooperd is already running");
        }
        let socket = runtime.join("daemon.sock");
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket)?;
        std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600))?;
        Ok(Self { socket, listener, _lock: lock })
    }

    /// Connections from this user. Anyone else's are dropped.
    pub fn accept(self) -> (impl Iterator<Item = Stream>, Closing) {
        let Self { socket, listener, _lock } = self;
        let streams = std::iter::from_fn(move || Some(listener.accept())).filter_map(|c| c.ok().map(|c| c.0)).filter(peer_is_me);
        (streams, Closing { socket, _lock })
    }
}

/// Removes the socket and releases the instance lock when the service ends.
pub struct Closing {
    socket: PathBuf,
    _lock: std::fs::File,
}

impl Drop for Closing {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.socket);
    }
}

fn peer_is_me(s: &UnixStream) -> bool {
    let mut cred = libc::ucred { pid: 0, uid: u32::MAX, gid: 0 };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: `cred` and `len` describe a buffer of the right size.
    let ok = unsafe {
        libc::getsockopt(s.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&mut cred as *mut libc::ucred).cast(), &mut len) == 0
    };
    ok && cred.uid == unsafe { libc::getuid() }
}

/// Asks this process to stop the normal way.
pub fn stop_self() {
    // SAFETY: signalling our own process; handled as a normal stop.
    unsafe { libc::kill(libc::getpid(), libc::SIGTERM) };
}

/// Returns once the system or the user asks the service to stop.
pub fn wait_for_stop(mut signals: StopSignals) {
    signals.0.forever().next();
}

pub struct StopSignals(signal_hook::iterator::Signals);

pub fn stop_signals() -> std::io::Result<StopSignals> {
    signal_hook::iterator::Signals::new([signal_hook::consts::SIGTERM, signal_hook::consts::SIGINT]).map(StopSignals)
}

/// When an administrator asked for the PIN to be cleared, in milliseconds.
/// `sudo nosysnooper-reset-pin` leaves a root-owned file for this.
pub fn admin_reset_ms() -> Option<i64> {
    // SAFETY: getuid cannot fail.
    let path = format!("/var/lib/nosysnooper/reset/{}", unsafe { libc::getuid() });
    let m = std::fs::metadata(path).ok()?;
    (m.uid() == 0).then(|| m.mtime() * 1000 + m.mtime_nsec() / 1_000_000)
}
