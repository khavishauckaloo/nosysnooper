//! Store-and-forward for phones away from home. It holds ciphertext only, in
//! memory, for a day. Run it behind a TLS reverse proxy.
//!
//!   nosysnooper-relay [address:port]      NOSYSNOOPER_RELAY_SECRET limits who may post

use nosysnooper_notifications::http::{read_request, write_response, Request, Response, MAX_BODY};
use nosysnooper_security::{ct_eq, sha256_hex};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_CHANNELS: usize = 100;
const MAX_PER_QUEUE: usize = 20;
const MAX_TOTAL_BYTES: usize = 128 * 1024 * 1024;
const MAX_CONNECTIONS: usize = 64;
const MAX_STATE_BYTES: usize = 2048;
const TTL: Duration = Duration::from_secs(86_400);

#[derive(Default)]
struct Channel {
    read_hash: String,
    down: VecDeque<(i64, Instant, String)>,
    /// The computer's latest status. Each one replaces the last.
    state: Option<(Instant, String)>,
    up: VecDeque<(i64, Instant, String)>,
    next: i64,
}

#[derive(Default)]
struct State {
    channels: HashMap<String, Channel>,
    secret: Option<String>,
}

fn handle(state: &Mutex<State>, r: Request) -> Response {
    let parts: Vec<&str> = r.path.split('/').collect();
    let ["", "c", ch, dir @ ("down" | "up" | "state")] = parts[..] else { return Response::error(404, "unknown route") };
    let Some(token) = r.bearer() else { return Response::error(401, "token required") };
    let hash = sha256_hex(token.as_bytes());
    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
    // Only the holder of the write token matches the channel name.
    let is_writer = ch.len() == 32 && hash.starts_with(ch);
    let is_reader = s.channels.get(ch).is_some_and(|c| ct_eq(c.read_hash.as_bytes(), hash.as_bytes()));
    let secret_ok = s.secret.as_ref().is_none_or(|k| r.header("x-relay-secret").is_some_and(|h| ct_eq(h.as_bytes(), k.as_bytes())));
    let posting = r.method == "POST";
    let allowed = match (posting, dir) {
        (true, "up") => is_reader,
        (true, _) => is_writer && secret_ok,
        (false, "up") => is_writer,
        (false, _) => is_reader,
    };
    if !allowed {
        return Response::error(403, "not allowed");
    }
    for c in s.channels.values_mut() {
        c.down.retain(|m| m.1.elapsed() < TTL);
        c.up.retain(|m| m.1.elapsed() < TTL);
        c.state = c.state.take().filter(|s| s.0.elapsed() < TTL);
    }
    if posting {
        let Ok(data) = String::from_utf8(r.body.clone()) else { return Response::error(400, "text body expected") };
        let total: usize = s.channels.values().flat_map(|c| c.down.iter().chain(&c.up)).map(|m| m.2.len()).sum();
        if dir == "state" && data.len() > MAX_STATE_BYTES {
            return Response::error(413, "status too large");
        }
        if total + data.len() > MAX_TOTAL_BYTES || (!s.channels.contains_key(ch) && s.channels.len() >= MAX_CHANNELS) {
            return Response::error(507, "relay is full");
        }
        let read_hash = r.header("x-read-hash").map(String::from);
        let c = s.channels.entry(ch.to_string()).or_default();
        if let Some(h) = read_hash.filter(|_| dir != "up") {
            c.read_hash = h;
        }
        if dir == "state" {
            c.state = Some((Instant::now(), data));
            return Response::json(200, json!({}));
        }
        // Starting from the clock keeps numbers rising across restarts.
        let clock = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        c.next = (c.next + 1).max(clock);
        let n = c.next;
        let q = if dir == "down" { &mut c.down } else { &mut c.up };
        q.push_back((n, Instant::now(), data));
        while q.len() > MAX_PER_QUEUE {
            q.pop_front();
        }
        return Response::json(200, json!({ "n": n }));
    }
    let after: i64 = r.param("after").and_then(|v| v.parse().ok()).unwrap_or(0);
    let Some(c) = s.channels.get(ch) else { return Response::json(200, json!({ "messages": [] })) };
    if dir == "state" {
        return Response::json(200, json!({ "data": c.state.as_ref().map(|s| &s.1) }));
    }
    let q = if dir == "down" { &c.down } else { &c.up };
    // One large envelope at a time keeps responses bounded.
    let limit = if dir == "down" { 1 } else { MAX_PER_QUEUE };
    // A cursor ahead of us means the relay restarted.
    let after = if after > c.next { 0 } else { after };
    let messages: Vec<Value> = q.iter().filter(|m| m.0 > after).take(limit).map(|m| json!({ "n": m.0, "data": m.2 })).collect();
    Response::json(200, json!({ "messages": messages }))
}

fn main() -> std::io::Result<()> {
    let addr = std::env::args().nth(1).unwrap_or_else(|| "127.0.0.1:47601".into());
    let secret = std::env::var("NOSYSNOOPER_RELAY_SECRET").ok().filter(|s| !s.is_empty());
    let state = Arc::new(Mutex::new(State { secret, ..Default::default() }));
    let live = Arc::new(AtomicUsize::new(0));
    let listener = TcpListener::bind(&addr)?;
    eprintln!("nosysnooper-relay listening on {addr}");
    for stream in listener.incoming().flatten() {
        if live.load(Ordering::SeqCst) >= MAX_CONNECTIONS {
            continue;
        }
        live.fetch_add(1, Ordering::SeqCst);
        let (state, live) = (state.clone(), live.clone());
        std::thread::spawn(move || {
            let mut stream = stream;
            let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(20)));
            if let Ok(req) = read_request(&mut stream, MAX_BODY) {
                let _ = write_response(&mut stream, &handle(&state, req));
            }
            live.fetch_sub(1, Ordering::SeqCst);
        });
    }
    Ok(())
}
