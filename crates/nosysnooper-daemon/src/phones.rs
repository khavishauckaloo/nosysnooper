//! What paired phones report about themselves: whether they are protected, and
//! what happened to them. A phone can only add to its own records here. Nothing
//! it sends can change this computer's protection.

use crate::engine::{human_duration, Engine, Inner};
use crate::media;
use crate::platform::{files, system, watch};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use nosysnooper_core::*;
use nosysnooper_storage::Device;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

/// A protected phone looks in at least once a minute, by either route.
const LOST: Duration = Duration::from_secs(180);
const MAX_FILE: u64 = 1_500_000_000;
const MAX_FILES: usize = 20_000;

/// When each phone was last heard from, and whether its silence was reported.
#[derive(Default)]
pub struct Seen(HashMap<String, (Instant, bool)>);

impl Seen {
    pub fn heard(&mut self, device: &str) {
        self.0.insert(device.into(), (Instant::now(), false));
    }

    fn lost(&self, device: &str) -> bool {
        self.0.get(device).is_some_and(|s| s.1)
    }

    /// This computer was asleep or offline: the silence was its own.
    pub fn restart(&mut self) {
        for s in self.0.values_mut().filter(|s| !s.1) {
            s.0 = Instant::now();
        }
    }
}

fn limit() -> Duration {
    #[cfg(feature = "test-hooks")]
    if let Some(ms) = std::env::var("NOSYSNOOPER_TEST_PHONE_LOST_MS").ok().and_then(|v| v.parse().ok()) {
        return Duration::from_millis(ms);
    }
    LOST
}

fn key(device: &str) -> String {
    format!("phone_guard:{device}")
}

fn short(v: &Value, most: usize) -> String {
    v.as_str().unwrap_or_default().chars().filter(|c| !c.is_control()).take(most).collect()
}

fn saved(g: &Inner, device: &str) -> Option<Value> {
    g.store.get(&key(device)).ok().flatten()
}

/// A phone's own protection as last heard, for the screens. Null if it never said.
pub fn guard(g: &Inner, device: &str) -> Value {
    let Some(mut s) = saved(g, device) else { return Value::Null };
    let left = (s["starts_at_ms"].as_i64().unwrap_or(0) - now_ms()).max(0);
    if s["state"] == "starting" && left == 0 {
        s["state"] = "on".into();
    }
    s["starts_in_ms"] = left.into();
    s["lost"] = g.phones.lost(device).into();
    s
}

pub fn forget(g: &mut Inner, device: &str) {
    let _ = g.store.remove(&key(device));
    g.phones.0.remove(device);
}

/// Remembers that the owner deleted this one here, so the phone does not bring it back.
pub fn deleted(g: &Inner, id: &str) {
    let mut list: Vec<String> = g.store.get("phone_deleted").ok().flatten().unwrap_or_default();
    list.push(id.into());
    let drop = list.len().saturating_sub(1000);
    list.drain(..drop);
    let _ = g.store.put("phone_deleted", &list);
}

fn device(g: &Inner, id: &str) -> Option<Device> {
    g.store.devices().ok()?.into_iter().find(|d| d.id == id)
}

/// Not while protection is on here: a message would tell a passer-by it is there.
fn tell(g: &Inner, text: &str) {
    if g.cfg.phone_watch && !g.machine.is_armed() {
        system::notify(text, None);
    }
}

impl Engine {
    /// A message from a phone. `relayed` ones can arrive late or twice.
    pub fn phone_report(&self, from: &str, m: &Value, relayed: bool) -> Result<Value, String> {
        let mut g = self.lock();
        let Some(phone) = device(&g, from) else { return Err("not paired".into()) };
        if m["status"].is_object() {
            Self::phone_status(&mut g, &phone, &m["status"], relayed)?;
        }
        if m["incident"].is_object() {
            return Self::phone_incident(&mut g, &phone, &m["incident"]);
        }
        Ok(json!({}))
    }

    fn phone_status(g: &mut Inner, phone: &Device, s: &Value, relayed: bool) -> Result<(), String> {
        let state = s["state"].as_str().filter(|v| ["off", "starting", "on", "alarm", "private"].contains(v)).ok_or("unknown state")?;
        let at = s["at_ms"].as_i64().unwrap_or(0);
        let before = saved(g, &phone.id);
        if relayed && before.as_ref().is_some_and(|b| b["at_ms"].as_i64().unwrap_or(0) >= at) {
            return Ok(());
        }
        let rows: Vec<Value> = s["rows"].as_array().into_iter().flatten().take(12).map(|r| json!([short(&r[0], 40), short(&r[1], 600)])).collect();
        let starts = s["starts_in_ms"].as_i64().unwrap_or(0).clamp(0, 3_600_000);
        let now = json!({
            "state": state, "at_ms": at, "since_ms": s["since_ms"].as_i64().unwrap_or(0), "starts_at_ms": if starts > 0 { now_ms() + starts } else { 0 },
            "battery": s["battery"].as_i64().filter(|b| (0..=100).contains(b)), "charging": s["charging"] == true,
            "trigger": short(&s["trigger"], 40), "rows": rows, "heard_ms": now_ms(),
        });
        g.store.put(&key(&phone.id), &now).map_err(|e| e.to_string())
    }

    fn phone_incident(g: &mut Inner, phone: &Device, m: &Value) -> Result<Value, String> {
        let id = m["id"].as_str().filter(|i| i.len() <= 64 && i.starts_with('p') && i.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')).ok_or("bad id")?;
        let at = m["at_ms"].as_i64().unwrap_or(0).clamp(0, now_ms() + 86_400_000);
        let gone: Vec<String> = g.store.get("phone_deleted").ok().flatten().unwrap_or_default();
        let days = i64::from(g.cfg.retention_days);
        if gone.iter().any(|x| x == id) || days > 0 && at < now_ms() - days * 86_400_000 {
            return Ok(json!({ "gone": true }));
        }
        let old = g.store.incident(id).map_err(|e| e.to_string())?;
        // The same phone paired again has a new ID here.
        if old.as_ref().is_some_and(|o| o.phone.is_empty() || o.phone != phone.id && device(g, &o.phone).is_some()) {
            return Err("not yours".into());
        }
        let revision = m["revision"].as_u64().unwrap_or(0).min(u64::from(u32::MAX)) as u32;
        if old.as_ref().is_some_and(|o| o.phone == phone.id && o.revision > revision) {
            return Ok(json!({}));
        }
        let kind = if m["kind"] == "diagnostic" { IncidentKind::Diagnostic } else { IncidentKind::Interaction };
        let small = |k: &str| m[k].as_u64().unwrap_or(0).min(u64::from(u32::MAX)) as u32;
        let alarm_at = m["alarm_at_ms"].as_i64().unwrap_or(0);
        let mut capture: CaptureStatus = serde_json::from_value(m["capture"].clone()).unwrap_or(CaptureStatus::Disabled);
        if let CaptureStatus::Failed { reason } = &mut capture {
            *reason = short(&json!(reason), 300);
        }
        let mut i = old.clone().unwrap_or(Incident {
            id: id.into(),
            kind,
            at_ms: at,
            device_name: phone.name.clone(),
            trigger: short(&m["trigger"], 40),
            source: "other".into(),
            detail: String::new(),
            capture: CaptureStatus::Disabled,
            alarm: AlarmStatus::Disabled,
            media: String::new(),
            files: Vec::new(),
            phone_alarm: false,
            repeats: 0,
            notes: String::new(),
            acknowledged: false,
            folder: String::new(),
            done_files: 0,
            media_secs: 0,
            alarm_at_ms: 0,
            disarmed_at_ms: 0,
            problems: Vec::new(),
            report: false,
            phone: phone.id.clone(),
            expected_files: 0,
            revision: 0,
            test: false,
        });
        i.phone = phone.id.clone();
        i.revision = revision;
        i.detail = short(&m["detail"], 3000);
        i.media = m["media"].as_str().filter(|v| ["photo", "video"].contains(v)).unwrap_or_default().into();
        i.repeats = small("repeats");
        i.media_secs = small("secs");
        i.expected_files = small("count");
        i.alarm_at_ms = alarm_at;
        i.alarm = if alarm_at > 0 { AlarmStatus::Sounded } else { AlarmStatus::Disabled };
        i.disarmed_at_ms = m["disarmed_at_ms"].as_i64().unwrap_or(0);
        i.problems = m["problems"].as_array().into_iter().flatten().take(10).map(|p| short(p, 300)).collect();
        g.store.save_incident(&i).map_err(|e| e.to_string())?;
        if let Some(jpeg) = m["photo"].as_str().and_then(|p| STANDARD.decode(p).ok()).filter(|p| p.starts_with(&[0xff, 0xd8])) {
            g.store.save_photo(id, &jpeg).map_err(|e| e.to_string())?;
        }
        g.store.update_incident(id, |i| i.capture = capture).map_err(|e| e.to_string())?;
        if old.is_none() {
            g.log(format!("{}: {}", phone.name, i.detail));
            if now_ms() - at < 600_000 {
                tell(g, &format!("{}: {}", phone.name, i.detail));
            }
        }
        Ok(json!({}))
    }

    /// One piece of a picture or video. Answers how much of the file is here.
    pub fn phone_file(&self, from: &str, id: &str, name: &str, size: u64, offset: u64, piece: &[u8]) -> Result<Value, (u16, String)> {
        let bad = |m: &str| (400, m.to_string());
        let failed = |e: std::io::Error| (500, e.to_string());
        let kind = name.split_once('.').filter(|(n, _)| n.len() == 5 && n.bytes().all(|b| b.is_ascii_digit())).map(|(_, k)| k);
        if !matches!(kind, Some("jpg" | "mp4")) || size == 0 || size > MAX_FILE {
            return Err(bad("not a file this computer takes"));
        }
        let g = self.lock();
        let gone: Vec<String> = g.store.get("phone_deleted").ok().flatten().unwrap_or_default();
        if gone.iter().any(|x| x == id) {
            return Ok(json!({ "gone": true }));
        }
        let Some(i) = g.store.incident(id).ok().flatten().filter(|i| i.phone == from) else { return Ok(json!({ "unknown": true })) };
        if i.files.iter().any(|f| Path::new(f).file_name().is_some_and(|n| n == name)) {
            return Ok(json!({ "have": size }));
        }
        if i.files.len() >= MAX_FILES {
            return Err(bad("too many files"));
        }
        if offset == 0 {
            if let Some(why) = Self::no_room(&g.cfg) {
                let _ = g.store.update_incident(id, |i| {
                    let message = format!("Some pictures or video stayed on the phone. {why}");
                    if !i.problems.contains(&message) {
                        i.problems.push(message);
                    }
                });
                return Err((507, why));
            }
        }
        let dir = if !i.folder.is_empty() && Path::new(&i.folder).is_dir() {
            i.folder.clone().into()
        } else {
            let dir = media::new_folder(media::Kind::Phone, i.at_ms).map_err(|e| (500, e))?;
            g.store.update_incident(id, |i| i.folder = dir.display().to_string()).map_err(|e| (500, e.to_string()))?;
            dir
        };
        let part = dir.join(format!("{name}.part"));
        let have = part.metadata().map_or(0, |m| m.len());
        // Also the answer after a piece was sent twice, or lost.
        if offset != have {
            return Ok(json!({ "have": have }));
        }
        if have + piece.len() as u64 > size || piece.is_empty() {
            let _ = std::fs::remove_file(&part);
            return Err(bad("the pieces do not fit"));
        }
        if !part.exists() {
            files::create_private_file(&part).map_err(failed)?;
        }
        std::fs::OpenOptions::new().append(true).open(&part).and_then(|mut f| f.write_all(piece)).map_err(failed)?;
        let have = have + piece.len() as u64;
        if have == size {
            let done = dir.join(name);
            std::fs::rename(&part, &done).map_err(failed)?;
            g.store
                .update_incident(id, |i| {
                    i.files.push(done.display().to_string());
                    i.done_files = i.files.len() as u32;
                })
                .map_err(|e| (500, e.to_string()))?;
        }
        Ok(json!({ "have": have }))
    }

    /// Says so once when a protected phone has gone quiet.
    pub fn check_phones(&self) {
        let mut g = self.lock();
        for d in g.store.devices().unwrap_or_default() {
            let Some(mut s) = saved(&g, &d.id) else { continue };
            if !matches!(s["state"].as_str(), Some("starting" | "on" | "alarm")) {
                continue;
            }
            // Just started: give it time to look in.
            let (at, reported) = *g.phones.0.entry(d.id.clone()).or_insert((Instant::now(), s["lost"] == true));
            if reported || at.elapsed() < limit() {
                continue;
            }
            if !watch::online() {
                g.phones.heard(&d.id);
                continue;
            }
            g.phones.0.insert(d.id.clone(), (at, true));
            // Also remembered across a restart, so it is said once.
            s["lost"] = true.into();
            let _ = g.store.put(&key(&d.id), &s);
            let ago = human_duration(now_ms() - s["heard_ms"].as_i64().unwrap_or(0));
            let detail = format!("{} was protected and has not been heard from for {ago}. It may be switched off, out of battery, in flight mode or away from the network.", d.name);
            let id = self.diagnostic_for(&mut g, "phone_lost", &detail, &d);
            tell(&g, &format!("Lost contact with {} while it was protected.", d.name));
            g.log(format!("incident {id}: lost contact with a phone"));
        }
    }
}
