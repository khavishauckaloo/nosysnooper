//! Local control socket for the desktop app and the `nosysnooper` command. Only the same
//! user may connect. Anything that changes or destroys something needs the PIN.

use crate::shortcuts;
use nosysnooper_core::{shortcut, Port};
use crate::engine::Engine;
use crate::net::Net;
use crate::{auth, drill, media, system, watch};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use nosysnooper_core::{Config, Incident, IncidentKind, Source};
use nosysnooper_storage::Store;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Arc;

pub struct Fail {
    code: &'static str,
    message: String,
}

impl<E: std::fmt::Display> From<E> for Fail {
    fn from(e: E) -> Self {
        Fail { code: "error", message: e.to_string() }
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

pub fn serve(listener: UnixListener, engine: Arc<Engine>, net: Arc<Net>) {
    for stream in listener.incoming().flatten() {
        if !peer_is_me(&stream) {
            continue;
        }
        let (engine, net) = (engine.clone(), net.clone());
        std::thread::spawn(move || {
            let _ = client(stream, engine, net);
        });
    }
}

fn client(stream: UnixStream, engine: Arc<Engine>, net: Arc<Net>) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut out = stream;
    loop {
        let mut line = String::new();
        if (&mut reader).take(64 * 1024).read_line(&mut line)? == 0 {
            return Ok(());
        }
        let mut stop = false;
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(req) => match dispatch(&req, &engine, &net) {
                Ok(data) => {
                    stop = req["cmd"] == "shutdown";
                    json!({ "ok": true, "data": data })
                }
                Err(f) => json!({ "ok": false, "code": f.code, "error": f.message }),
            },
            Err(_) => json!({ "ok": false, "code": "error", "error": "bad request" }),
        };
        let sent = out.write_all(format!("{reply}\n").as_bytes());
        // Only after replying, or the process can exit before the caller hears.
        if stop {
            // SAFETY: signalling our own process; handled as a normal stop.
            unsafe { libc::kill(libc::getpid(), libc::SIGTERM) };
        }
        sent?;
    }
}

fn not_found(message: &str) -> Fail {
    Fail { code: "not_found", message: message.into() }
}

/// `ids` names particular records; `all: true` means every one. Unknown ids
/// are refused before anything is changed.
fn chosen(req: &Value, known: Vec<String>, what: &str) -> Result<Vec<String>, Fail> {
    if req["all"] == true {
        return Ok(known);
    }
    let ids: Vec<String> = req["ids"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
    if ids.is_empty() {
        return Err(Fail { code: "error", message: format!("Choose at least one {what}.") });
    }
    if let Some(bad) = ids.iter().find(|i| !known.contains(i)) {
        return Err(not_found(&format!("No such {what}: {bad}")));
    }
    Ok(ids)
}

fn incident_ids(req: &Value, store: &Store) -> Result<Vec<String>, Fail> {
    chosen(req, store.incidents(u32::MAX)?.into_iter().map(|i| i.id).collect(), "incident")
}

/// Deleting by hand also removes the copies in the save folder unless asked to
/// keep them. Automatic
/// clean-up of old incidents leaves those files alone.
fn delete(store: &Store, id: &str, keep_files: bool) -> Result<(), Fail> {
    if let Some(i) = store.incident(id)?.filter(|_| !keep_files) {
        for f in &i.files {
            match std::fs::remove_file(f) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("Could not delete {f}: {e}").into()),
                _ => {}
            }
        }
        media::tidy(&i.folder);
    }
    Ok(store.delete_incident(id)?)
}

/// Remembers what the owner deleted here on purpose, so paired phones delete
/// their copies too. Automatic clean-up does not count.
fn forget_on_phones(store: &Store, ids: &[String]) -> Result<(), Fail> {
    let mut list: Vec<String> = store.get("phone_removals")?.unwrap_or_default();
    list.extend(ids.iter().cloned());
    let drop = list.len().saturating_sub(500);
    list.drain(..drop);
    Ok(store.put("phone_removals", &list)?)
}

fn describe(store: &Store, i: &Incident) -> Value {
    let mut v = serde_json::to_value(i).unwrap_or_default();
    // Older incidents have no source.
    if i.source.is_empty() && i.kind == IncidentKind::Interaction {
        v["source"] = Source::guess(&i.detail, &i.trigger).as_str().into();
    }
    v["deliveries"] = serde_json::to_value(store.deliveries_for_incident(&i.id).unwrap_or_default()).unwrap_or_default();
    v
}

fn export(store: &Store, id: &str) -> Result<std::path::PathBuf, Fail> {
    let incident = store.incident(id)?.ok_or_else(|| not_found("No such incident"))?;
    // The destination is fixed so this cannot write anywhere else.
    let dir = std::path::PathBuf::from(std::env::var("HOME")?).join("Downloads").join(format!("nosysnooper-{}", incident.id));
    std::fs::create_dir_all(&dir)?;
    nosysnooper_storage::write_private(&dir.join("incident.json"), &serde_json::to_vec_pretty(&incident)?)?;
    if let Some(p) = store.photo(id)? {
        nosysnooper_storage::write_private(&dir.join("photo.jpg"), &p)?;
    }
    for f in incident.files.iter().map(std::path::Path::new) {
        if let Some(name) = f.file_name().filter(|_| f.is_file()) {
            std::fs::copy(f, dir.join(name))?;
        }
    }
    Ok(dir)
}

/// The settings each "reset to defaults" choice covers.
const SECTIONS: &[(&str, &[&str])] = &[
    ("detection", &["profile", "custom", "grace_secs", "ready_sound", "arm_notice", "motion_threshold", "ignore_synthetic", "count_wake_input"]),
    ("locking", &["auto_lock", "lock_after_grace", "lock_after_detect", "lock_delay_secs", "arm_on_lock", "arm_on_idle_lock"]),
    ("sensors", &["lid_alert", "lid_awake_mins", "power_alert", "network_alert", "battery_alert"]),
    ("ports", &["usb_alert", "usb_trigger", "display_alert", "display_trigger", "headphone_alert", "headphone_trigger", "cable_alert", "cable_trigger", "sdcard_alert", "sdcard_trigger", "typec_alert", "typec_trigger"]),
    ("evidence", &["photo_enabled", "block_alert", "capture_mode", "photo_interval_secs", "photo_count", "camera_path", "quality", "live_media", "remote_notify", "storage_limit_mb"]),
    ("alarms", &["pc_alarm", "phone_alarm", "sound", "custom_sound", "volume", "keep_unmuted", "alarm_start_delay_secs"]),
    ("computer", &["start_on_login", "retention_days"]),
    ("shortcuts", &["open_shortcut", "arm_shortcut"]),
    ("network", &["lan_enabled", "lan_port", "relay_url", "relay_secret"]),
];

fn save_config(engine: &Arc<Engine>, net: &Arc<Net>, mut cfg: Config) -> Result<Value, Fail> {
    cfg.validate()?;
    let before = engine.lock().cfg.clone();
    let mut rebind = false;
    for (new, old) in [(&mut cfg.open_shortcut, &before.open_shortcut), (&mut cfg.arm_shortcut, &before.arm_shortcut)] {
        *new = shortcut::canonical(new).unwrap_or_default();
        if new != old {
            rebind = true;
            if let Some(by) = shortcuts::taken(new) {
                return Err(format!("That shortcut is already used by: {by}. Choose another.").into());
            }
        }
    }
    let mut cut_off = Vec::new();
    let autostart_changed = {
        let mut g = engine.lock();
        if g.drill.is_some() {
            return Err("Complete the running test before changing settings.".into());
        }
        let changed = g.cfg.start_on_login != cfg.start_on_login;
        // Phones are only sent media saved after this was turned on.
        if cfg.live_media && !g.cfg.live_media {
            g.store.put("live_since", &nosysnooper_core::now_ms())?;
        }
        if !g.store.devices()?.is_empty() {
            if cfg.lan_port != g.cfg.lan_port {
                cut_off.push("Paired phones still use the old port. Pair them again.".to_string());
            }
            if (&cfg.relay_url, &cfg.relay_secret) != (&g.cfg.relay_url, &g.cfg.relay_secret) {
                cut_off.push("Pair your phones again so they use the new relay settings.".to_string());
            }
            if !cfg.lan_enabled && g.cfg.lan_enabled && cfg.relay_url.is_none() {
                cut_off.push("Paired phones cannot be reached while local network access is off and no relay is set.".to_string());
            }
        }
        g.store.put("config", &cfg)?;
        g.cfg = cfg.clone();
        changed
    };
    net.apply_config();
    if rebind {
        shortcuts::apply(&engine.lock().cfg.clone());
    }
    let mut warnings: Vec<String> = net.error.lock().ok().and_then(|e| e.clone()).into_iter().collect();
    warnings.append(&mut cut_off);
    if autostart_changed && !system::set_autostart(cfg.start_on_login) {
        warnings.push("Start on login could not be changed. Is nosysnooperd.service installed?".into());
    }
    Ok(json!({ "warnings": warnings }))
}

/// The arm shortcut: arms, never disarms, and says in a few words how it went.
fn arm_shortcut(engine: &Arc<Engine>) -> Result<Value, Fail> {
    let (armed, testing, pin_set) = {
        let g = engine.lock();
        (g.machine.is_armed(), g.drill.is_some(), auth::is_set(&g.store))
    };
    let failed = |why: &str| {
        system::notify(&format!("Not armed: {why}"), None);
        Fail::from(why.to_string())
    };
    if testing {
        return Err(failed("a test is running."));
    }
    if armed {
        return Ok(json!({ "changed": false }));
    }
    if !pin_set {
        return Err(failed("set a PIN first."));
    }
    let warnings = engine.arm_quietly().map_err(|e| failed(&e))?;
    Ok(json!({ "changed": true, "warnings": warnings }))
}

/// One line of "Check my setup". `ok` false comes with what to do about it.
fn check(engine: &Arc<Engine>, item: &str) -> Result<Value, Fail> {
    let done = |ok: bool, detail: String| json!({ "ok": ok, "detail": detail });
    let (camera, quality, generation) = {
        let g = engine.lock();
        (g.cfg.camera_path.clone(), g.cfg.quality, g.generation)
    };
    Ok(match item {
        "camera" => match engine.take_photo(camera.as_deref(), quality, generation) {
            Ok(jpg) => json!({ "ok": true, "detail": "A test picture was taken. It is not saved.", "image": STANDARD.encode(jpg) }),
            Err(e) => done(false, format!("{e}. Close other camera apps, or choose a camera in Protection.")),
        },
        "input" => match nosysnooper_detect::client::connect(&engine.input_socket) {
            Ok(c) if c.devices > 0 => done(true, format!("Watching {} input devices.", c.devices)),
            Ok(_) => done(false, "No keyboard, mouse or touch device was found.".into()),
            Err(e) => done(false, e),
        },
        "lid" => match watch::lid_closed() {
            None => done(false, "No lid sensor was found, so closing the lid cannot be detected.".into()),
            Some(_) => match watch::Awake::hold("handle-lid-switch") {
                Ok(_) => done(true, "The lid sensor works and this computer can be kept awake.".into()),
                Err(e) => done(false, format!("The computer may sleep when the lid closes: {e}.")),
            },
        },
        "charger" => match watch::plugged() {
            None => done(false, "No charger sensor was found.".into()),
            Some(plugged) => json!({ "ok": true, "plugged": plugged, "detail": if plugged { "The charger is connected." } else { "The charger is not connected." } }),
        },
        "ports" => {
            let (mut seen, mut missing) = (Vec::new(), Vec::new());
            for port in Port::ALL {
                match watch::port(port) {
                    None => missing.push(port.name()),
                    Some(found) if found.is_empty() => seen.push(format!("{} (nothing in)", port.name())),
                    Some(found) => seen.push(format!("{} ({})", port.name(), found.into_values().collect::<Vec<_>>().join(", "))),
                }
            }
            let mut detail = if seen.is_empty() { "No port can be watched.".into() } else { format!("Can be watched: {}.", seen.join("; ")) };
            if !missing.is_empty() {
                detail.push_str(&format!(" Not detected on this computer: {}.", missing.join(", ")));
            }
            done(!seen.is_empty(), detail)
        }
        "connection" => {
            if watch::online() {
                done(true, "Connected.".into())
            } else {
                done(false, "Not connected. Check Wi-Fi.".into())
            }
        }
        "disk" => {
            let free = media::free_bytes(&media::prepare()?).unwrap_or(0);
            done(free > 1_000_000_000, format!("{:.1} GB free for photos and videos.", free as f64 / 1e9))
        }
        _ => return Err(not_found("No such check")),
    })
}

fn dispatch(req: &Value, engine: &Arc<Engine>, net: &Arc<Net>) -> Result<Value, Fail> {
    let cmd = req["cmd"].as_str().unwrap_or("");
    let text = |k: &str| req[k].as_str().ok_or_else(|| Fail { code: "error", message: format!("{k} is required") });
    let pin = req["pin"].as_str();
    // Commands that could be used to defeat or erase protection.
    const GUARDED: &[&str] = &[
        "verify_pin", "disarm", "set_config", "delete_incident", "export", "acknowledge", "set_notes", "pair_start", "pair_decide",
        "remove_device", "set_device_notify", "stop_alarm", "test_alarm", "test_remote", "delete_incidents",
        "acknowledge_incidents", "note_incidents", "export_incidents", "remove_devices", "authorize_uninstall", "dismiss_report", "add_sound",
        "remove_sound", "drill_start", "drill_stop", "drill_answer", "reset_defaults", "check",
    ];
    if GUARDED.contains(&cmd) {
        let g = engine.lock();
        auth::check(&g.store, pin).map_err(|d| Fail { code: d.code, message: d.message })?;
    }
    Ok(match cmd {
        "status" => engine.status(),
        "arm" => {
            if !auth::is_set(&engine.lock().store) {
                return Err(Fail { code: "pin_unset", message: "Set a PIN before turning protection on.".into() });
            }
            if engine.lock().drill.is_some() {
                return Err("A test is running. Complete it first.".into());
            }
            json!({ "warnings": engine.arm()? })
        }
        "arm_shortcut" => arm_shortcut(engine)?,
        "shortcuts" => {
            let cfg = engine.lock().cfg.clone();
            json!({ "available": shortcuts::available(), "open_taken": shortcuts::taken(&cfg.open_shortcut), "arm_taken": shortcuts::taken(&cfg.arm_shortcut) })
        }
        // Signing in to the app. The check itself happens above.
        "verify_pin" => Value::Null,
        "disarm" => {
            engine.disarm();
            Value::Null
        }
        // Lets the app quit completely. Refused while protection is on.
        "shutdown" => {
            if engine.lock().machine.is_armed() {
                return Err("Disarm protection before stopping the service.".into());
            }
            Value::Null
        }
        "authorize_uninstall" => {
            if !auth::is_set(&engine.lock().store) {
                return Err("Set a PIN before uninstalling from the app.".into());
            }
            engine.disarm();
            Value::Null
        }
        "get_config" => {
            let g = engine.lock();
            serde_json::to_value(g.drill.as_ref().map_or(&g.cfg, |d| &d.own))?
        }
        "set_config" => save_config(engine, net, serde_json::from_value(req["config"].clone())?)?,
        // Puts the chosen groups of settings back to how a new install has them.
        "reset_defaults" => {
            let wanted: Vec<&str> = req["sections"].as_array().into_iter().flatten().filter_map(|v| v.as_str()).collect();
            if wanted.is_empty() {
                return Err("Choose at least one section to reset.".into());
            }
            let mut now = serde_json::to_value(&engine.lock().cfg)?;
            let fresh = serde_json::to_value(Config::default())?;
            for section in wanted {
                let keys = SECTIONS.iter().find(|(id, _)| *id == section).ok_or_else(|| not_found("No such section"))?.1;
                for key in keys {
                    now[*key] = fresh[*key].clone();
                }
            }
            save_config(engine, net, serde_json::from_value(now)?)?
        }
        "drills" => drill::list(engine),
        "drill_start" => {
            if !auth::is_set(&engine.lock().store) {
                return Err("Set a PIN first.".into());
            }
            drill::start(engine, text("id")?)?;
            Value::Null
        }
        "drill_status" => drill::status(engine),
        "drill_answer" => {
            drill::answer(engine, req["yes"] == true)?;
            Value::Null
        }
        "drill_stop" => {
            drill::stop(engine);
            Value::Null
        }
        "check" => check(engine, text("item")?)?,
        "set_pin" => {
            let g = engine.lock();
            let code = auth::set(&g.store, text("new")?, req["current"].as_str(), req["recovery"].as_str())
                .map_err(|d| Fail { code: d.code, message: d.message })?;
            json!({ "recovery_code": code })
        }
        "incidents" => {
            let g = engine.lock();
            let list = g.store.incidents(req["limit"].as_u64().unwrap_or(200).min(1000) as u32)?;
            Value::Array(list.iter().filter(|i| !i.test).map(|i| describe(&g.store, i)).collect())
        }
        "incident" => {
            let g = engine.lock();
            let i = g.store.incident(text("id")?)?.ok_or_else(|| not_found("No such incident"))?;
            describe(&g.store, &i)
        }
        "photo" => {
            let photo = engine.lock().store.photo(text("id")?)?;
            json!(photo.map(|p| STANDARD.encode(p)))
        }
        "set_notes" => {
            let notes: String = text("notes")?.chars().take(2000).collect();
            engine.lock().store.update_incident(text("id")?, |i| i.notes = notes)?;
            Value::Null
        }
        "acknowledge" => {
            engine.lock().store.update_incident(text("id")?, |i| i.acknowledged = true)?;
            Value::Null
        }
        // Where an incident's photo or video is, for the app to open.
        "incident_files" => {
            let g = engine.lock();
            let i = g.store.incident(text("id")?)?.ok_or_else(|| not_found("No such incident"))?;
            json!(i.files.into_iter().filter(|f| std::path::Path::new(f).is_file()).collect::<Vec<_>>())
        }
        // Sessions the owner has not yet dismissed, newest first.
        "reports" => {
            let g = engine.lock();
            let list = g.store.incidents(u32::MAX)?;
            Value::Array(list.iter().filter(|i| i.report && !i.test).map(|i| describe(&g.store, i)).collect())
        }
        "dismiss_report" => {
            engine.lock().store.update_incident(text("id")?, |i| i.report = false)?;
            Value::Null
        }
        // One saved picture, for the slideshow.
        "media" => {
            let index = req["index"].as_u64().unwrap_or(0) as usize;
            let file = engine.lock().store.incident(text("id")?)?.filter(|i| i.media == "photo").and_then(|i| i.files.get(index).cloned());
            let data = file.and_then(|f| std::fs::read(f).ok()).filter(|d| d.len() <= 8 * 1024 * 1024);
            json!(data.map(|d| STANDARD.encode(d)))
        }
        // What "Open folder" should show: the folder, and a file to pick out if there is only one.
        "open_target" => {
            let incident = match req["id"].as_str() {
                Some(id) => Some(engine.lock().store.incident(id)?.ok_or_else(|| not_found("No such incident"))?),
                None => None,
            };
            let root = media::prepare()?;
            let Some(i) = incident else { return Ok(json!({ "folder": root, "file": null })) };
            let present: Vec<&String> = i.files.iter().filter(|f| std::path::Path::new(f).is_file()).collect();
            let Some(first) = present.first() else {
                return Err("The files of this incident are no longer in the folder.".into());
            };
            let folder = std::path::Path::new(first.as_str()).parent().unwrap_or(&root);
            json!({ "folder": folder, "file": (present.len() == 1).then_some(first) })
        }
        "storage" => json!({ "used": media::used_bytes(), "free": media::free_bytes(&media::prepare()?) }),
        "sounds" => json!({ "files": media::sounds(), "folder": media::sounds_dir()? }),
        "add_sound" => json!({ "name": media::add_sound(std::path::Path::new(text("path")?))? }),
        "remove_sound" => {
            let name = text("name")?;
            let path = media::sound_path(name).ok_or_else(|| not_found("No such sound"))?;
            std::fs::remove_file(path)?;
            Value::Null
        }
        "delete_incident" => {
            let g = engine.lock();
            let id = text("id")?;
            delete(&g.store, id, req["keep_files"] == true)?;
            if req["keep_on_phones"] != true {
                forget_on_phones(&g.store, &[id.to_string()])?;
            }
            Value::Null
        }
        "export" => json!({ "path": export(&engine.lock().store, text("id")?)? }),
        "acknowledge_incidents" => {
            let g = engine.lock();
            let ids = incident_ids(req, &g.store)?;
            for id in &ids {
                g.store.update_incident(id, |i| i.acknowledged = true)?;
            }
            json!({ "count": ids.len() })
        }
        // Added after any existing note, so nothing written earlier is lost.
        "note_incidents" => {
            let note = text("notes")?.trim().to_string();
            if note.is_empty() {
                return Err("The note is empty.".into());
            }
            let g = engine.lock();
            let ids = incident_ids(req, &g.store)?;
            for id in &ids {
                g.store.update_incident(id, |i| {
                    let joined = if i.notes.is_empty() { note.clone() } else { format!("{}\n{note}", i.notes) };
                    i.notes = joined.chars().take(2000).collect();
                })?;
            }
            json!({ "count": ids.len() })
        }
        "delete_incidents" => {
            let g = engine.lock();
            let ids = incident_ids(req, &g.store)?;
            for id in &ids {
                delete(&g.store, id, req["keep_files"] == true)?;
                if req["keep_on_phones"] != true {
                    forget_on_phones(&g.store, std::slice::from_ref(id))?;
                }
            }
            json!({ "count": ids.len() })
        }
        "export_incidents" => {
            let g = engine.lock();
            let mut paths = Vec::new();
            for id in incident_ids(req, &g.store)? {
                paths.push(export(&g.store, &id)?);
            }
            json!({ "count": paths.len(), "paths": paths })
        }
        "devices" => {
            // Read the listener state before taking the engine lock: applying
            // settings takes these two in the opposite order.
            let port = net.listening_port();
            let error = net.error.lock().map_err(|_| "lock")?.clone();
            json!({ "devices": engine.lock().store.devices()?, "port": port, "error": error })
        }
        "pair_start" => net.pair_start()?,
        "pair_status" => net.pair_status(),
        "pair_cancel" => {
            net.pair_cancel();
            Value::Null
        }
        "pair_decide" => net.pair_decide(req["approve"].as_bool().unwrap_or(false))?,
        "remove_device" => {
            engine.lock().store.remove_device(text("id")?)?;
            Value::Null
        }
        "remove_devices" => {
            let g = engine.lock();
            let known: Vec<String> = g.store.devices()?.into_iter().map(|d| d.id).collect();
            let ids = chosen(req, known, "device")?;
            for id in &ids {
                g.store.remove_device(id)?;
            }
            json!({ "count": ids.len() })
        }
        "set_device_notify" => {
            engine.lock().store.set_device_notify(text("id")?, req["notify"].as_bool().unwrap_or(true))?;
            Value::Null
        }
        "stop_alarm" => {
            engine.stop_alarm();
            Value::Null
        }
        "test_alarm" => {
            engine.test_alarm(req["sound"].as_str())?;
            Value::Null
        }
        "test_remote" => json!({ "id": engine.test_remote()? }),
        "cameras" => json!(engine.cameras()),
        "ports" => Port::ALL
            .into_iter()
            .map(|p| {
                let found = watch::port(p);
                json!({ "id": p.id(), "supported": found.is_some(), "connected": found.map(|f| f.into_values().collect::<Vec<_>>()).unwrap_or_default() })
            })
            .collect(),
        "test_camera" => {
            let configured = engine.lock().cfg.camera_path.clone();
            match engine.check_camera(configured.as_deref()) {
                Ok(p) => json!({ "available": true, "detail": p }),
                Err(e) => json!({ "available": false, "detail": e }),
            }
        }
        "diagnostics" => {
            let input = match nosysnooper_detect::client::connect(&engine.input_socket) {
                Ok(c) => json!({ "ok": true, "detail": format!("{} input devices", c.devices) }),
                Err(e) => json!({ "ok": false, "detail": e }),
            };
            let os = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
            let os = os.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).unwrap_or("Linux").trim_matches('"').to_string();
            let g = engine.lock();
            json!({
                "input": input,
                "os": os,
                "desktop": std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "unknown".into()),
                "session": std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "unknown".into()),
                "data_dir": engine.data_dir,
                "log": g.log,
            })
        }
        _ => return Err(Fail { code: "error", message: "unknown command".into() }),
    })
}
