//! The local network listener. Routing and authorisation live in the handler
//! supplied by the daemon.

use crate::http::{read_request, write_response, Request, Response};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

const MAX_CONNECTIONS: usize = 16;
/// A piece of a phone's picture or video, or a small JSON message.
const MAX_REQUEST_BODY: usize = 300 * 1024;

pub type Handler = Arc<dyn Fn(Request) -> Response + Send + Sync>;

pub struct Server {
    stop: Arc<AtomicBool>,
    pub port: u16,
}

pub fn serve(port: u16, tls: Arc<rustls::ServerConfig>, handler: Handler) -> std::io::Result<Server> {
    let listener = TcpListener::bind(("0.0.0.0", port))?;
    let port = listener.local_addr()?.port();
    let stop = Arc::new(AtomicBool::new(false));
    let live = Arc::new(AtomicUsize::new(0));
    let s = stop.clone();
    std::thread::spawn(move || {
        for tcp in listener.incoming() {
            if s.load(Ordering::SeqCst) {
                break;
            }
            let Ok(tcp) = tcp else { continue };
            if live.load(Ordering::SeqCst) >= MAX_CONNECTIONS {
                continue;
            }
            live.fetch_add(1, Ordering::SeqCst);
            let (tls, handler, live) = (tls.clone(), handler.clone(), live.clone());
            std::thread::spawn(move || {
                let _ = handle(tcp, tls, handler);
                live.fetch_sub(1, Ordering::SeqCst);
            });
        }
    });
    Ok(Server { stop, port })
}

fn handle(tcp: TcpStream, tls: Arc<rustls::ServerConfig>, handler: Handler) -> anyhow::Result<()> {
    tcp.set_read_timeout(Some(Duration::from_secs(10)))?;
    tcp.set_write_timeout(Some(Duration::from_secs(20)))?;
    let peer = tcp.peer_addr().ok().map(|a| a.ip().to_canonical());
    let conn = rustls::ServerConnection::new(tls)?;
    let mut stream = rustls::StreamOwned::new(conn, tcp);
    let mut req = read_request(&mut stream, MAX_REQUEST_BODY)?;
    req.peer = peer;
    write_response(&mut stream, &handler(req))?;
    stream.conn.send_close_notify();
    let _ = std::io::Write::flush(&mut stream);
    Ok(())
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the accept loop so the port is released.
        let _ = TcpStream::connect(("127.0.0.1", self.port));
    }
}

/// Addresses a phone on the same network could use.
pub fn local_addresses() -> Vec<String> {
    // Asking the kernel which source address it would use sends no packets.
    let mut out = Vec::new();
    for target in ["192.0.2.1:9", "10.255.255.255:9", "192.168.255.255:9"] {
        let Ok(s) = std::net::UdpSocket::bind("0.0.0.0:0") else { continue };
        let _ = s.set_broadcast(true);
        if s.connect(target).is_ok() {
            if let Ok(a) = s.local_addr() {
                let ip = a.ip();
                if !ip.is_loopback() && !ip.is_unspecified() && !out.contains(&ip.to_string()) {
                    out.push(ip.to_string());
                }
            }
        }
    }
    out
}
