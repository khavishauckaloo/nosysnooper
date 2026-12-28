//! nosysnooperd: the per-user background service.

mod auth;
mod drill;
mod engine;
mod media;
mod ipc;
mod net;
mod shortcuts;
mod sound;
mod system;
mod watch;

use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;

fn env_path(name: &str, fallback: impl FnOnce() -> Option<PathBuf>) -> anyhow::Result<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .or_else(fallback)
        .ok_or_else(|| anyhow::anyhow!("set {name}"))
}

fn main() -> anyhow::Result<()> {
    // Files are private to this user unless stated otherwise.
    // SAFETY: umask cannot fail.
    unsafe { libc::umask(0o077) };
    let data = env_path("NOSYSNOOPER_DATA_DIR", || {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .map(|p| p.join("nosysnooper"))
    })?;
    let runtime = env_path("NOSYSNOOPER_RUNTIME_DIR", || std::env::var_os("XDG_RUNTIME_DIR").map(|p| PathBuf::from(p).join("nosysnooper")))?;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&runtime)?;

    // One instance only. The lock is released by the kernel if we crash.
    let lock = std::fs::File::create(runtime.join("daemon.lock"))?;
    // SAFETY: flock on an open descriptor.
    if unsafe { libc::flock(std::os::fd::AsRawFd::as_raw_fd(&lock), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        anyhow::bail!("nosysnooperd is already running");
    }

    let socket = runtime.join("daemon.sock");
    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket)?;
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600))?;

    let input = std::env::var("NOSYSNOOPER_INPUT_SOCKET").unwrap_or_else(|_| nosysnooper_detect::DEFAULT_SOCKET.into());
    let engine = engine::Engine::new(data, input)?;
    let net = net::Net::new(engine.clone());
    net.apply_config();
    engine.recover();
    let cfg = engine.lock().cfg.clone();
    std::thread::spawn(move || shortcuts::apply(&cfg));

    let e = engine.clone();
    std::thread::spawn(move || e.ticker());
    let e = engine.clone();
    std::thread::spawn(move || e.screen_loop());
    let n = net.clone();
    std::thread::spawn(move || n.relay_loop());
    let n = net.clone();
    std::thread::spawn(move || n.state_loop());
    let (e, n) = (engine.clone(), net.clone());
    std::thread::spawn(move || ipc::serve(listener, e, n));

    let mut signals = signal_hook::iterator::Signals::new([signal_hook::consts::SIGTERM, signal_hook::consts::SIGINT])?;
    signals.forever().next();
    drill::stop(&engine);
    engine.restore_sound_now();
    engine.finish_recordings();
    if engine.shutting_down() {
        net.flush();
    }
    let _ = std::fs::remove_file(socket);
    Ok(())
}
