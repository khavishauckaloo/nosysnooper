//! The privileged side. It opens input devices only while at least one client
//! is connected, so nothing is read while NosySnooper is disarmed.

use crate::{evdev_source::Source, PROTOCOL_VERSION};
use nosysnooper_core::InputMessage;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::mpsc;
use std::time::Duration;

const MAX_CLIENTS: usize = 8;

fn send(s: &mut UnixStream, m: &InputMessage) -> bool {
    let Ok(mut line) = serde_json::to_vec(m) else { return false };
    line.push(b'\n');
    s.write_all(&line).is_ok()
}

/// True once the peer has closed. Clients never send anything.
fn closed(s: &UnixStream) -> bool {
    use std::os::fd::AsRawFd;
    let mut p = libc::pollfd { fd: s.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    // SAFETY: one valid pollfd, zero timeout.
    unsafe { libc::poll(&mut p, 1, 0) > 0 }
}

/// `mode` is applied to the socket; the systemd unit's group decides who that
/// admits.
pub fn run(path: &str, mode: u32) -> anyhow::Result<()> {
    let _ = std::fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
    let (tx, rx) = mpsc::channel::<UnixStream>();
    std::thread::spawn(move || {
        for s in listener.incoming().flatten() {
            if tx.send(s).is_err() {
                break;
            }
        }
    });

    loop {
        // Idle: no devices open, no CPU used.
        let first = rx.recv()?;
        let mut source = Source::new()?;
        let mut clients = Vec::new();
        let mut pending = vec![first];
        loop {
            pending.extend(rx.try_iter());
            for mut c in pending.drain(..) {
                let _ = c.set_write_timeout(Some(Duration::from_millis(200)));
                let hello = InputMessage::Hello { version: PROTOCOL_VERSION, devices: source.count(), error: source.error.clone() };
                if clients.len() < MAX_CLIENTS && send(&mut c, &hello) {
                    clients.push(c);
                }
            }
            let before = source.count();
            let events = source.wait(500);
            clients.retain(|c| !closed(c));
            for ev in events {
                let msg = InputMessage::Input(ev);
                clients.retain_mut(|c| send(c, &msg));
            }
            if source.count() != before {
                let msg = InputMessage::Devices { count: source.count() };
                clients.retain_mut(|c| send(c, &msg));
            }
            if clients.is_empty() {
                break;
            }
        }
    }
}
