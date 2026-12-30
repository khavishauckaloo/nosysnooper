//! What a paired phone can do. This is the complete list: pair, read incidents
//! and settings shown on the overview, acknowledge incidents, copy saved
//! pictures and video when the owner has turned that on, turn protection on or
//! off with the PIN, and report on itself. There is no other remote command.

use nosysnooper_core::{Port, PortTrigger};
use crate::platform::watch;
use crate::media;
use nosysnooper_alarm::{wav, Tone};
use nosysnooper_core::Sound;
use crate::engine::{new_id, Engine};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use nosysnooper_core::{now_ms, CaptureMode, Config, Incident, IncidentKind};
use nosysnooper_notifications::http::{Request, Response};
use nosysnooper_notifications::{lan, relay, tls};
use nosysnooper_security::{ct_eq, sha256_hex, token};
use nosysnooper_storage::{Delivery, Device, DeviceSecrets};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const PAIR_WINDOW_MS: i64 = 300_000;
const MAX_DEVICES: usize = 10;
/// Saved files are handed over in pieces of this size.
const CHUNK: u64 = 1024 * 1024;

/// The address a request came from, and its hardware address when known.
fn address(r: &Request) -> (String, String) {
    let ip = r.peer.map(|a| a.to_string()).unwrap_or_default();
    let mac = watch::mac_of(&ip).unwrap_or_default();
    (ip, mac)
}

fn app_id(sent: Option<&str>) -> String {
    sent.filter(|v| v.len() <= 64 && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).unwrap_or("").into()
}

/// The entry this phone already has: by its app ID or, after the app was
/// installed afresh, by the same hardware address and name.
fn same_phone<'a>(devices: &'a [Device], new: &Pending) -> Option<&'a Device> {
    let by_id = devices.iter().find(|d| !new.app_id.is_empty() && d.app_id == new.app_id);
    by_id.or_else(|| devices.iter().find(|d| !new.mac.is_empty() && d.mac == new.mac && d.name == new.name))
}

/// Incidents the owner deleted on the computer, newest last.
fn removals(g: &crate::engine::Inner) -> Vec<String> {
    g.store.get("phone_removals").ok().flatten().unwrap_or_default()
}

/// The alarm sound chosen on the computer: an ID that changes with it, and the
/// owner's own file when one is chosen and can be read.
fn alarm_sound(c: &Config) -> (String, Option<std::path::PathBuf>) {
    let own = (!c.custom_sound.is_empty()).then(|| media::sound_path(&c.custom_sound)).flatten();
    let what = match &own {
        Some(path) => {
            let meta = path.metadata().ok();
            let changed = meta.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
            format!("own {} {:?} {:?}", c.custom_sound, meta.map(|m| m.len()), changed)
        }
        None => format!("built-in {:?}", c.sound),
    };
    (sha256_hex(what.as_bytes())[..16].to_string(), own)
}

/// Sealed and encoded, this stays within the relay's 2048 byte limit.
const MAX_STATE_JSON: usize = 1450;

/// Which ports are watched, and for what.
fn ports_row(c: &Config) -> String {
    let watched: Vec<String> = Port::ALL
        .into_iter()
        .filter_map(|p| c.port(p).map(|t| format!("{} {}", p.name(), if t == PortTrigger::PluggedIn { "in" } else { "out" })))
        .collect();
    if watched.is_empty() { "Off".into() } else { watched.join(", ") }
}

/// "On" only if it can actually happen.
fn needs_notify(c: &Config, on: bool) -> &'static str {
    match (on, c.remote_notify) {
        (false, _) => "Off",
        (true, true) => "On",
        (true, false) => "Off: notify is off",
    }
}

/// The overview's "Response" box, for the phone.
/// When the screen locks on arming. With no grace period there is nothing to wait for.
fn lock_on_arm(c: &Config) -> &'static str {
    match (c.auto_lock, c.lock_after_grace && c.grace_secs > 0) {
        (false, _) => "Off",
        (true, false) => "Immediately",
        (true, true) => "After grace period",
    }
}

fn response_rows(c: &Config) -> Value {
    let on = |b: bool| if b { "On" } else { "Off" };
    let profile = format!("{:?} profile", c.profile);
    let camera = match (c.photo_enabled, c.capture_mode) {
        (false, _) => "Off".to_string(),
        (true, CaptureMode::Video) => "Video".to_string(),
        (true, CaptureMode::Photo) if c.photo_count == 1 => "One photo".to_string(),
        (true, CaptureMode::Photo) if c.photo_count == 0 => format!("Photo every {} s", c.photo_interval_secs),
        (true, CaptureMode::Photo) => format!("Photo every {} s, {} in total", c.photo_interval_secs, c.photo_count),
    };
    let lock = match (c.lock_after_detect, c.lock_delay_secs) {
        (false, _) => "Off".to_string(),
        (true, 0) => "At once".to_string(),
        (true, s) => format!("After {s} s"),
    };
    let lid = match (c.lid_alert, c.lid_awake_mins) {
        (false, _) => "Off".to_string(),
        (true, 0) => "On, stays awake".to_string(),
        (true, m) => format!("On, awake {m} min"),
    };
    let arm = match (c.arm_on_lock, c.arm_on_idle_lock) {
        (false, false) => "Off",
        (true, false) => "When you lock",
        (false, true) => "On idle lock",
        (true, true) => "On any lock",
    };
    let grace = match c.grace_secs {
        0 => "None".to_string(),
        s => format!("{s} s"),
    };
    json!([["Detection", profile], ["Grace period", grace], ["Active sound", on(c.ready_sound)], ["Camera", camera], ["View blocked alert", on(c.block_alert && c.photo_enabled)], ["Lock screen", lock_on_arm(c)], ["Lock on activity", lock], ["Arm on lock", arm],
           ["Lid alert", lid], ["Charger alert", on(c.power_alert)], ["Ports", ports_row(c)], ["Connection alert", on(c.network_alert)], ["Battery warning", on(c.battery_alert)],
           ["Keep unmuted", on(c.keep_unmuted)], ["Notify phone", on(c.remote_notify)],
           ["PC alarm", on(c.pc_alarm)], ["Phone alarm", needs_notify(c, c.phone_alarm)], ["Media to phone", needs_notify(c, c.live_media)]])
}

#[derive(Default)]
struct Pairing {
    code: Option<(String, i64)>,
    pending: Option<Pending>,
}

struct Pending {
    request: String,
    name: String,
    confirm: String,
    expires: i64,
    /// Filled in on approval and handed to the phone exactly once.
    grant: Option<Value>,
    app_id: String,
    ip: String,
    mac: String,
}

pub struct Net {
    engine: Arc<Engine>,
    pairing: Mutex<Pairing>,
    server: Mutex<Option<lan::Server>>,
    /// The answer to the last command that came through the relay.
    reply: Mutex<Option<Value>>,
    fingerprint: Mutex<String>,
    pub error: Mutex<Option<String>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Net {
    pub fn new(engine: Arc<Engine>) -> Arc<Self> {
        Arc::new(Self {
            engine,
            pairing: Default::default(),
            server: Default::default(),
            reply: Default::default(),
            fingerprint: Default::default(),
            error: Default::default(),
        })
    }

    /// Starts, stops or moves the listener to match the settings.
    pub fn apply_config(self: &Arc<Self>) {
        let (enabled, port) = {
            let g = self.engine.lock();
            (g.cfg.lan_enabled, g.cfg.lan_port)
        };
        let mut server = lock(&self.server);
        if server.as_ref().is_some_and(|s| enabled && s.port == port) {
            return;
        }
        *server = None;
        *lock(&self.error) = None;
        if !enabled {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
        let result = tls::load_or_create(&self.engine.data_dir).and_then(|id| {
            *lock(&self.fingerprint) = id.fingerprint;
            let net = self.clone();
            Ok(lan::serve(port, id.server, Arc::new(move |r| net.handle(r)))?)
        });
        match result {
            Ok(s) => *server = Some(s),
            Err(e) => {
                let msg = format!("Cannot listen on port {port}: {e}");
                self.engine.lock().log(msg.clone());
                *lock(&self.error) = Some(msg);
            }
        }
    }

    pub fn listening_port(&self) -> Option<u16> {
        lock(&self.server).as_ref().map(|s| s.port)
    }

    // ---- pairing, desktop side ----

    pub fn pair_start(&self) -> Result<Value, String> {
        let port = self.listening_port().ok_or("Turn on local network access first.")?;
        let hosts = lan::local_addresses();
        if hosts.is_empty() {
            return Err("This computer has no network address. Connect to a network first.".into());
        }
        let code = token::<16>();
        let expires = now_ms() + PAIR_WINDOW_MS;
        *lock(&self.pairing) = Pairing { code: Some((code.clone(), expires)), pending: None };
        let name: String = self.engine.lock().cfg.device_name.bytes().map(|b| format!("%{b:02X}")).collect();
        let fp = lock(&self.fingerprint).clone();
        Ok(json!({
            "uri": format!("nosysnooper://pair?h={}&p={port}&f={fp}&c={code}&n={name}", hosts.join(",")),
            "expires_ms": expires,
        }))
    }

    pub fn pair_status(&self) -> Value {
        let mut p = lock(&self.pairing);
        if p.pending.as_ref().is_some_and(|x| x.expires < now_ms()) {
            p.pending = None;
        }
        match &p.pending {
            Some(x) if x.grant.is_none() => {
                let devices = self.engine.lock().store.devices().unwrap_or_default();
                json!({ "stage": "confirm", "name": x.name, "confirm": x.confirm, "ip": x.ip, "mac": x.mac,
                        "replaces": same_phone(&devices, x).map(|d| d.name.clone()) })
            }
            Some(_) => json!({ "stage": "approved" }),
            None if p.code.as_ref().is_some_and(|(_, e)| *e > now_ms()) => json!({ "stage": "waiting" }),
            None => json!({ "stage": "idle" }),
        }
    }

    pub fn pair_cancel(&self) {
        *lock(&self.pairing) = Pairing::default();
    }

    /// The person at the computer confirms the digits match the phone.
    pub fn pair_decide(&self, approve: bool) -> Result<Value, String> {
        let mut p = lock(&self.pairing);
        let Some(pending) = p.pending.as_mut().filter(|x| x.grant.is_none() && x.expires > now_ms()) else {
            return Err("There is no pairing request to answer.".into());
        };
        if !approve {
            p.pending = None;
            return Ok(json!({ "name": null, "replaced": false }));
        }
        let mut g = self.engine.lock();
        let devices = g.store.devices().map_err(|e| e.to_string())?;
        // The same phone pairing again takes the place of its old entry.
        let old = same_phone(&devices, pending).cloned();
        if old.is_none() && devices.len() >= MAX_DEVICES {
            return Err("Remove a device first.".into());
        }
        let bearer = token::<32>();
        let key = nosysnooper_security::random_bytes::<32>();
        let (write, read) = (token::<32>(), token::<32>());
        let device = Device {
            id: new_id(),
            name: pending.name.clone(),
            added_ms: now_ms(),
            last_seen_ms: 0,
            notify: old.as_ref().is_none_or(|d| d.notify),
            app_id: pending.app_id.clone(),
            ip: pending.ip.clone(),
            mac: pending.mac.clone(),
        };
        let secrets = DeviceSecrets {
            token_hash: sha256_hex(bearer.as_bytes()),
            relay_key: key,
            relay_write: write.clone(),
            relay_read: read.clone(),
        };
        if let Some(old) = &old {
            g.store.remove_device(&old.id).map_err(|e| e.to_string())?;
            crate::phones::forget(&mut g, &old.id);
        }
        g.store.add_device(&device, &secrets).map_err(|e| e.to_string())?;
        let relay = g.cfg.relay_url.as_ref().map(|url| {
            json!({ "url": url, "secret": g.cfg.relay_secret, "channel": relay::channel_id(&write),
                    "read": read, "key": STANDARD.encode(key) })
        });
        pending.grant = Some(json!({ "status": "approved", "device_id": device.id, "token": bearer, "relay": relay,
                                    "replaced": old.is_some() }));
        Ok(json!({ "name": device.name, "replaced": old.is_some() }))
    }

    // ---- network requests ----

    fn handle(&self, r: Request) -> Response {
        match (r.method.as_str(), r.path.as_str()) {
            ("POST", "/v1/pair") => self.pair_request(&r),
            ("GET", "/v1/pair") => self.pair_poll(&r),
            _ => {
                let id = r.bearer().and_then(|t| self.engine.lock().store.device_by_token(&sha256_hex(t.as_bytes())).ok().flatten());
                let Some(device) = id else { return Response::error(401, "not paired") };
                let (ip, mac) = address(&r);
                let app = app_id(r.param("app"));
                {
                    let mut g = self.engine.lock();
                    let _ = g.store.touch_device(&device, &ip, &mac, &app);
                    g.phones.heard(&device);
                }
                self.authorised(&r, &device)
            }
        }
    }

    fn pair_request(&self, r: &Request) -> Response {
        let body: Value = serde_json::from_slice(&r.body).unwrap_or_default();
        let (Some(code), Some(name)) = (body["code"].as_str(), body["name"].as_str()) else {
            return Response::error(400, "code and name are required");
        };
        let mut p = lock(&self.pairing);
        let valid = p.code.as_ref().is_some_and(|(c, e)| *e > now_ms() && ct_eq(c.as_bytes(), code.as_bytes()));
        if !valid {
            return Response::error(403, "pairing code is wrong or expired");
        }
        let expires = p.code.take().map_or(0, |c| c.1); // single use
        let name: String = name.chars().filter(|c| !c.is_control()).take(48).collect();
        let request = token::<16>();
        let n = u32::from_le_bytes(nosysnooper_security::random_bytes::<4>()) % 1_000_000;
        let confirm = format!("{n:06}");
        let (ip, mac) = address(r);
        let app_id = app_id(body["app_id"].as_str());
        p.pending = Some(Pending { request: request.clone(), name, confirm: confirm.clone(), expires, grant: None, app_id, ip, mac });
        Response::json(200, json!({ "request": request, "confirm": confirm }))
    }

    fn pair_poll(&self, r: &Request) -> Response {
        let mut p = lock(&self.pairing);
        let matches = p.pending.as_ref().is_some_and(|x| {
            x.expires > now_ms() && r.param("request").is_some_and(|q| ct_eq(q.as_bytes(), x.request.as_bytes()))
        });
        if !matches {
            return Response::error(403, "pairing was declined or has expired");
        }
        if p.pending.as_ref().is_some_and(|x| x.grant.is_some()) {
            let grant = p.pending.take().and_then(|x| x.grant).unwrap_or_default();
            return Response::json(200, grant);
        }
        Response::json(200, json!({ "status": "pending" }))
    }

    fn authorised(&self, r: &Request, device: &str) -> Response {
        match (r.method.as_str(), r.path.as_str()) {
            ("GET", "/v1/events") => {
                let after: i64 = r.param("after").and_then(|v| v.parse().ok()).unwrap_or(0);
                let wait: u64 = r.param("wait").and_then(|v| v.parse().ok()).unwrap_or(0).min(25);
                let end = Instant::now() + Duration::from_secs(wait);
                // What the phone already shows. Answer as soon as it is wrong.
                let known = r.param("state");
                let known_alarm = r.param("alarm").map(|v| v == "true");
                let known_rev = r.param("rev");
                loop {
                    let mut g = self.engine.lock();
                    let test = g.phone_test();
                    let over = g.tests_over();
                    let pending = g.store.unacked(device, after).unwrap_or_default();
                    let state = serde_json::to_value(g.machine.state()).unwrap_or_default();
                    let alarm = g.alarm.as_ref().is_some_and(|a| a.is_active());
                    let response = response_rows(&g.cfg);
                    let media = self.shared_media(&g, device);
                    let removed = removals(&g);
                    let sound = alarm_sound(&g.cfg).0;
                    // The arming time, so disarming and arming again between two looks is seen.
                    let armed_at = g.machine.is_armed().then_some(g.armed_at);
                    let rev = sha256_hex(format!("{response}{}{removed:?}{sound}{armed_at:?}{test:?}{over:?}", Value::Array(media.clone())).as_bytes())[..16].to_string();
                    let changed = known.is_some_and(|k| state["name"] != k)
                        || known_alarm.is_some_and(|k| k != alarm)
                        || known_rev.is_some_and(|k| k != rev);
                    if !pending.is_empty() || changed || Instant::now() >= end {
                        let events: Vec<Value> = pending
                            .iter()
                            .filter_map(|d| g.store.incident(&d.incident_id).ok().flatten().map(|i| json!({ "seq": d.seq, "incident": i })))
                            .collect();
                        return Response::json(200, json!({
                            "name": g.cfg.device_name, "state": state, "alarm_active": alarm, "events": events,
                            "response": response, "media": media, "rev": rev, "removed": removed, "sound": sound,
                            "starts_in_ms": g.starts_in_ms(), "phone_alarm": g.cfg.phone_alarm && g.cfg.remote_notify,
                            "armed_id": g.armed_since().0, "active_for_ms": g.armed_since().1,
                            "phone_test": test, "tests_over": over,
                        }));
                    }
                    drop(g);
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
            ("GET", "/v1/photo") => {
                let Some(id) = r.param("id") else { return Response::error(400, "id is required") };
                match self.engine.lock().store.photo(id) {
                    Ok(Some(body)) => Response { status: 200, content_type: "image/jpeg", body },
                    Ok(None) => Response::error(404, "no photo"),
                    Err(e) => Response::error(400, &e.to_string()),
                }
            }
            ("POST", "/v1/ack") => {
                let body: Value = serde_json::from_slice(&r.body).unwrap_or_default();
                let Some(id) = body["incident_id"].as_str() else { return Response::error(400, "incident_id is required") };
                match self.engine.lock().store.ack(device, id) {
                    Ok(()) => Response::json(200, json!({})),
                    Err(e) => Response::error(500, &e.to_string()),
                }
            }
            ("POST", "/v1/phone") => {
                let body: Value = serde_json::from_slice(&r.body).unwrap_or_default();
                match self.engine.phone_report(device, &body, false) {
                    Ok(v) => Response::json(200, v),
                    Err(e) => Response::error(400, &e),
                }
            }
            ("POST", "/v1/phone/file") => {
                let number = |k: &str| r.param(k).and_then(|v| v.parse::<u64>().ok());
                let (Some(id), Some(name), Some(size), Some(offset)) = (r.param("incident"), r.param("name"), number("size"), number("offset")) else {
                    return Response::error(400, "incident, name, size and offset are required");
                };
                match self.engine.phone_file(device, id, name, size, offset, &r.body) {
                    Ok(v) => Response::json(200, v),
                    Err((status, e)) => Response::error(status, &e),
                }
            }
            ("GET", "/v1/file") => self.file_piece(r, device),
            ("GET", "/v1/sound") => self.sound_piece(r),
            ("POST", "/v1/protect") => {
                let body: Value = serde_json::from_slice(&r.body).unwrap_or_default();
                let (Some(arm), Some(pin)) = (body["arm"].as_bool(), body["pin"].as_str()) else {
                    return Response::error(400, "arm and pin are required");
                };
                let result = self.engine.remote_protect(arm, pin);
                Response::json(200, json!({ "ok": result.is_ok(), "error": result.err() }))
            }
            ("POST", "/v1/stop_test") => {
                // No PIN: it can only silence the test it names.
                let body: Value = serde_json::from_slice(&r.body).unwrap_or_default();
                let Some(id) = body["id"].as_str() else { return Response::error(400, "id is required") };
                self.engine.stop_phone_test(Some(id));
                Response::json(200, json!({ "ok": true }))
            }
            _ => Response::error(404, "unknown route"),
        }
    }

    /// Whether this phone may be sent saved files, and since when.
    fn media_since(g: &crate::engine::Inner, device: &str) -> Option<i64> {
        // Phones that are told nothing are sent nothing.
        if !g.cfg.live_media || !g.cfg.remote_notify {
            return None;
        }
        let phone = g.store.devices().unwrap_or_default().into_iter().find(|d| d.id == device && d.notify)?;
        Some(g.store.get::<i64>("live_since").ok().flatten().unwrap_or(0).max(phone.added_ms))
    }

    fn shared(i: &Incident, since: i64) -> bool {
        i.phone.is_empty() && i.kind == IncidentKind::Interaction && i.at_ms >= since && i.done_files > 0
    }

    /// The latest incidents' complete files, by name.
    fn shared_media(&self, g: &crate::engine::Inner, device: &str) -> Vec<Value> {
        let Some(since) = Self::media_since(g, device) else { return Vec::new() };
        let name = |p: &str| std::path::Path::new(p).file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
        g.store
            .incidents(200)
            .unwrap_or_default()
            .into_iter()
            .filter(|i| i.phone.is_empty())
            .take(10)
            .filter(|i| Self::shared(i, since))
            .map(|i| {
                json!({ "id": i.id, "at_ms": i.at_ms, "media": i.media, "folder": name(&i.folder), "secs": i.media_secs,
                        "files": i.files.iter().take(i.done_files as usize).map(|f| name(f)).collect::<Vec<_>>() })
            })
            .collect()
    }

    fn file_piece(&self, r: &Request, device: &str) -> Response {
        use std::io::{Read, Seek};
        let (Some(id), Some(index)) = (r.param("id"), r.param("index").and_then(|v| v.parse::<usize>().ok())) else {
            return Response::error(400, "id and index are required");
        };
        let offset: u64 = r.param("offset").and_then(|v| v.parse().ok()).unwrap_or(0);
        let path = {
            let g = self.engine.lock();
            let Some(since) = Self::media_since(&g, device) else { return Response::error(403, "sending media is turned off") };
            g.store
                .incident(id)
                .ok()
                .flatten()
                .filter(|i| Self::shared(i, since) && index < i.done_files as usize)
                .and_then(|i| i.files.get(index).cloned())
        };
        let Some(path) = path else { return Response::error(404, "no such file") };
        let piece = std::fs::File::open(path).and_then(|mut f| {
            f.seek(std::io::SeekFrom::Start(offset))?;
            let mut body = Vec::new();
            f.take(CHUNK).read_to_end(&mut body)?;
            Ok(body)
        });
        match piece {
            Ok(body) => Response { status: 200, content_type: "application/octet-stream", body },
            Err(_) => Response::error(404, "the file is no longer there"),
        }
    }

    /// A piece of the chosen alarm sound, so phones ring with the same one.
    fn sound_piece(&self, r: &Request) -> Response {
        use std::io::{Read, Seek};
        let (id, own, tone) = {
            let g = self.engine.lock();
            let (id, own) = alarm_sound(&g.cfg);
            let tone = match g.cfg.sound {
                Sound::Siren => Tone::Siren,
                Sound::Beep => Tone::Beep,
                Sound::Chime => Tone::Chime,
            };
            (id, own, tone)
        };
        // The choice changed while it was being copied.
        if r.param("id") != Some(id.as_str()) {
            return Response::error(404, "that sound is no longer chosen");
        }
        let offset: u64 = r.param("offset").and_then(|v| v.parse().ok()).unwrap_or(0);
        let piece = match own {
            Some(path) => std::fs::File::open(path).and_then(|mut f| {
                f.seek(std::io::SeekFrom::Start(offset))?;
                let mut body = Vec::new();
                f.take(CHUNK).read_to_end(&mut body)?;
                Ok(body)
            }),
            None => {
                let all = wav(tone, 100);
                let from = (offset as usize).min(all.len());
                Ok(all[from..(from + CHUNK as usize).min(all.len())].to_vec())
            }
        };
        match piece {
            Ok(body) => Response { status: 200, content_type: "application/octet-stream", body },
            Err(_) => Response::error(404, "the sound is no longer there"),
        }
    }

    /// Last chance to get queued incidents out before the process exits.
    pub fn flush(&self) {
        let (url, secret, due) = {
            let g = self.engine.lock();
            (g.cfg.relay_url.clone(), g.cfg.relay_secret.clone(), g.store.due_for_relay().unwrap_or_default())
        };
        if let Some(url) = url {
            for d in due.iter().rev().take(2) {
                let _ = self.publish(&url, secret.as_deref(), d);
            }
        }
        let _ = self.send_state(true);
        // Long polling phones look twice a second.
        std::thread::sleep(Duration::from_millis(1200));
    }

    // ---- relay ----

    /// Puts the current status on the relay for every phone that is sent
    /// incidents. `stopping` says the service is about to exit.
    fn send_state(&self, stopping: bool) -> anyhow::Result<()> {
        let (url, secret, state, targets) = {
            let mut g = self.engine.lock();
            let Some(url) = g.cfg.relay_url.clone() else { return Ok(()) };
            let test = g.phone_test();
            let mut targets = Vec::new();
            for d in g.store.devices()?.into_iter().filter(|d| d.notify) {
                targets.extend(g.store.secrets(&d.id)?);
            }
            let name = serde_json::to_value(g.machine.state())?["name"].clone();
            let mut state = json!({
                "state": if stopping { json!("off") } else { name },
                "alarm_active": !stopping && g.alarm.as_ref().is_some_and(|a| a.is_active()),
                "at_ms": now_ms(),
                "starts_in_ms": if stopping { 0 } else { g.starts_in_ms() },
                "phone_alarm": g.cfg.phone_alarm && g.cfg.remote_notify,
                "armed_id": g.armed_since().0,
                "active_for_ms": g.armed_since().1,
                "response": response_rows(&g.cfg),
                "removed": removals(&g).iter().rev().take(20).collect::<Vec<_>>(),
                "reply": lock(&self.reply).clone(),
                "phone_test": test,
                "tests_over": g.tests_over(),
            });
            // The relay takes a small status only; older deletions wait for the local network.
            while state.to_string().len() > MAX_STATE_JSON && state["removed"].as_array_mut().is_some_and(|r| r.pop().is_some()) {}
            (url, g.cfg.relay_secret.clone(), state, targets)
        };
        let api = relay::Relay { url: &url, secret: secret.as_deref() };
        for s in targets {
            api.set_state(&s.relay_write, &s.relay_read, &s.relay_key, &state)?;
        }
        Ok(())
    }

    /// Publishes a change within a second, and repeats it every minute so a
    /// phone can tell a quiet computer from one that has gone. It has its own
    /// thread so it never delays an incident.
    pub fn state_loop(&self) {
        let mut sent: Option<(String, Instant)> = None;
        let mut failing = false;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let current = {
                let mut g = self.engine.lock();
                if g.cfg.relay_url.is_none() {
                    continue;
                }
                let phones: String = g.store.devices().unwrap_or_default().into_iter().filter(|d| d.notify).map(|d| d.id).collect();
                let test = g.phone_test();
                format!("{test:?} {:?} {} {} {phones} {:?} {} {:?} {:?}", g.machine.state(), g.armed_at, g.alarm.as_ref().is_some_and(|a| a.is_active()), g.cfg.relay_url,
                        response_rows(&g.cfg), lock(&self.reply), removals(&g).last())
            };
            // After a failure, wait longer before trying again.
            let repeat = Duration::from_secs(if failing { 15 } else { 60 });
            if sent.as_ref().is_some_and(|(s, at)| *s == current && at.elapsed() < repeat) {
                continue;
            }
            let result = self.send_state(false);
            if let Err(e) = &result {
                if !failing {
                    self.engine.lock().log(format!("could not send status to the relay (is it up to date?): {e}"));
                }
            }
            failing = result.is_err();
            sent = Some((current, Instant::now()));
        }
    }

    fn publish(&self, url: &str, secret: Option<&str>, d: &Delivery) -> anyhow::Result<()> {
        let (secrets, incident, photo) = {
            let g = self.engine.lock();
            let secrets = g.store.secrets(&d.device_id)?;
            let incident = g.store.incident(&d.incident_id)?;
            let photo = match &incident {
                Some(i) if i.kind == IncidentKind::Interaction => g.store.photo(&i.id)?,
                _ => None,
            };
            (secrets, incident, photo)
        };
        let (Some(s), Some(i)) = (secrets, incident) else { return Ok(()) };
        let payload = json!({ "incident": i, "photo": photo.map(|p| STANDARD.encode(p)) });
        relay::Relay { url, secret }.publish(&s.relay_write, &s.relay_read, &s.relay_key, &payload)
    }

    /// Turns protection on or off for a command that came through the relay.
    /// Each command is obeyed once, and only while it is fresh.
    fn relay_protect(&self, c: &Value, device: &str) {
        let (Some(at), Some(arm), Some(pin)) = (c["at_ms"].as_i64(), c["arm"].as_bool(), c["pin"].as_str()) else { return };
        {
            let g = self.engine.lock();
            let seen = format!("protect_at:{device}");
            if at <= g.store.get::<i64>(&seen).ok().flatten().unwrap_or(0) || g.store.put(&seen, &at).is_err() {
                return;
            }
            if (now_ms() - at).abs() >= 120_000 {
                let error = "The request was too old when it arrived. Check the clocks on the phone and the computer.";
                *lock(&self.reply) = Some(json!({ "to": at, "ok": false, "error": error }));
                return;
            }
        }
        let result = self.engine.remote_protect(arm, pin);
        *lock(&self.reply) = Some(json!({ "to": at, "ok": result.is_ok(), "error": result.err() }));
    }

    /// Sends queued incidents, and collects acknowledgements and commands from
    /// phones.
    pub fn relay_loop(&self) {
        let mut cursors = std::collections::HashMap::<String, i64>::new();
        let mut last_poll = Instant::now();
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let (url, secret, due, phones) = {
                let g = self.engine.lock();
                let Some(url) = g.cfg.relay_url.clone() else { continue };
                let phones: Vec<String> = g.store.devices().unwrap_or_default().into_iter().filter(|d| d.notify).map(|d| d.id).collect();
                (url, g.cfg.relay_secret.clone(), g.store.due_for_relay().unwrap_or_default(), phones)
            };
            for d in due {
                let result = self.publish(&url, secret.as_deref(), &d);
                let mut g = self.engine.lock();
                let _ = match result {
                    Ok(()) => g.store.mark_relayed(d.seq),
                    Err(e) => {
                        g.log(format!("delivery failed, will retry: {e}"));
                        g.store.mark_failed(d.seq, &e.to_string())
                    }
                };
            }
            if phones.is_empty() || last_poll.elapsed() < Duration::from_secs(5) {
                continue;
            }
            last_poll = Instant::now();
            for device in phones {
                let Some(s) = self.engine.lock().store.secrets(&device).ok().flatten() else { continue };
                let after = cursors.get(&device).copied().unwrap_or(0);
                let api = relay::Relay { url: &url, secret: secret.as_deref() };
                let Ok(commands) = api.commands(&s.relay_write, &s.relay_key, after) else { continue };
                for (n, c) in commands {
                    cursors.insert(device.clone(), n);
                    match c["cmd"].as_str() {
                        Some("ack") => {
                            if let Some(id) = c["incident_id"].as_str() {
                                let _ = self.engine.lock().store.ack(&device, id);
                            }
                        }
                        Some("phone") => {
                            // The relay keeps old messages for a day. Only a new one says the phone is there.
                            if (now_ms() - c["sent_ms"].as_i64().unwrap_or(0)).abs() < 180_000 {
                                self.engine.lock().phones.heard(&device);
                            }
                            let _ = self.engine.phone_report(&device, &c, true);
                        }
                        Some("protect") => self.relay_protect(&c, &device),
                        Some("stop_test") => {
                            if let Some(id) = c["id"].as_str() {
                                self.engine.stop_phone_test(Some(id));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}
