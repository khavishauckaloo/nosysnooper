//! nosysnooperd: the per-user background service.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod auth;
mod drill;
mod engine;
mod media;
mod ipc;
mod net;
mod phones;
mod platform;

use platform::{files, local, shortcuts};
use std::path::PathBuf;

fn env_path(name: &str, fallback: impl FnOnce() -> Option<PathBuf>) -> anyhow::Result<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .or_else(fallback)
        .ok_or_else(|| anyhow::anyhow!("set {name}"))
}

fn main() -> anyhow::Result<()> {
    // Used by the app on Windows, which has no program of its own for this.
    #[cfg(windows)]
    {
        let mut args = std::env::args().skip(1);
        if args.next().as_deref() == Some("--notify") {
            platform::system::notify(&args.next().unwrap_or_default(), None);
            std::thread::sleep(std::time::Duration::from_secs(1));
            return Ok(());
        }
    }
    local::private_by_default();
    let data = env_path("NOSYSNOOPER_DATA_DIR", local::data_dir)?;
    let runtime = env_path("NOSYSNOOPER_RUNTIME_DIR", local::runtime_dir)?;
    files::create_private_dirs(&runtime)?;
    let listener = local::Listener::bind(&runtime)?;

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
    let (streams, closing) = listener.accept();
    std::thread::spawn(move || ipc::serve(streams, e, n));

    local::wait_for_stop(local::stop_signals()?);
    drill::stop(&engine);
    engine.restore_sound_now();
    engine.finish_recordings();
    if engine.shutting_down() {
        net.flush();
    }
    drop(closing);
    Ok(())
}
