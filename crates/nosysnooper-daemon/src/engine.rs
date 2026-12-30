//! Owns all state. Detection, evidence, alarm and notification are separate
//! steps here: turning one off never skips another.

use nosysnooper_camera::view::View;
use crate::platform::{local, sound, system, watch};
use crate::{auth, drill, media};
use nosysnooper_alarm::{Alarm, Tone};
use std::path::Path;
use nosysnooper_core::*;
use nosysnooper_detect::client;
use nosysnooper_storage::Store;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

const VIDEO_FPS: u32 = 10;
/// A long recording is split so no file grows unwieldy.
const VIDEO_PART_BYTES: u64 = 1_000_000_000;
/// Recording stops rather than filling the disk.
const DISK_RESERVE: u64 = 500_000_000;
/// Video is cut this often when it is being sent to phones, so it arrives while recording goes on.
const LIVE_PART: Duration = Duration::from_secs(30);
const NO_PHOTO: &str = "Incidents will be recorded without a photo until it is free.";

struct Recording {
    stop: Arc<AtomicBool>,
    incident: String,
    video: bool,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// How long phones ring for a test nobody stops.
pub const PHONE_TEST: Duration = Duration::from_secs(30);

pub struct Inner {
    /// The test phones are ringing for now, and since when.
    phone_test: Option<(String, std::time::Instant)>,
    /// Recent tests that are over. A phone that hears late stays quiet.
    tests_over: VecDeque<String>,
    pub store: Store,
    /// When paired phones were last heard from.
    pub phones: crate::phones::Seen,
    pub cfg: Config,
    pub machine: StateMachine,
    detector: Detector,
    pub alarm: Option<Alarm>,
    alarm_incident: Option<String>,
    input: Option<local::InputCloser>,
    /// Bumped on every arm and disarm so stale threads know to exit.
    pub generation: u64,
    /// The running "Simulate Intruder" test, if any.
    pub drill: Option<drill::Drill>,
    /// The volume to put back once the alarm stops.
    sound_saved: Option<sound::Saved>,
    /// The short sound that says protection is active.
    ready: Option<Alarm>,
    /// Armed by shortcut, so this computer makes no sound about it.
    quiet: bool,
    sound_keeper: u64,
    session: Option<i64>,
    pub devices_watched: usize,
    pub warnings: Vec<String>,
    pub armed_at: i64,
    last_incident: Option<String>,
    ignore_until: i64,
    pub log: VecDeque<String>,
    recording: Option<Recording>,
    /// Stopped recordings that may still be finishing their file.
    finishing: Vec<std::thread::JoinHandle<()>>,
    /// Incidents since protection was turned on, summarised when it is turned off.
    session_incidents: Vec<String>,
    /// Set when the chosen alarm sound could not be used.
    pub sound_problem: Option<String>,
    /// When NosySnooper last locked the screen itself.
    own_lock: Option<std::time::Instant>,
}

impl Inner {
    /// Something the owner should be told when the session ends.
    pub fn problem(&mut self, id: &str, message: impl Into<String>) {
        let message = message.into();
        self.log(format!("incident {id}: {message}"));
        let _ = self.store.update_incident(id, |i| {
            if i.problems.len() < 10 && !i.problems.contains(&message) {
                i.problems.push(message);
            }
        });
    }

    /// The test phones should be ringing for. Ends it first if its time is up,
    /// or if no phone is meant to ring any more.
    pub fn phone_test(&mut self) -> Option<String> {
        let (id, since) = self.phone_test.clone()?;
        let wanted = self.cfg.phone_alarm && self.cfg.remote_notify
            && self.store.devices().unwrap_or_default().iter().any(|d| d.notify);
        if since.elapsed() >= PHONE_TEST || !wanted {
            self.end_phone_test();
            return None;
        }
        Some(id)
    }

    pub fn end_phone_test(&mut self) {
        if let Some((id, _)) = self.phone_test.take() {
            self.tests_over.push_back(id);
            while self.tests_over.len() > 4 {
                self.tests_over.pop_front();
            }
        }
    }

    pub fn tests_over(&self) -> Vec<String> {
        self.tests_over.iter().cloned().collect()
    }

    /// What is left of the grace period. 0 once protection is active, or off.
    pub fn starts_in_ms(&self) -> i64 {
        if self.machine.is_armed() { self.detector.grace_remaining_ms(now_ms()) } else { 0 }
    }

    /// Which arming this is, and how long it has been active.
    pub fn armed_since(&self) -> (Option<i64>, Option<i64>) {
        if !self.machine.is_armed() {
            return (None, None);
        }
        (Some(self.armed_at), self.detector.active_for_ms(now_ms()))
    }

    pub fn log(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        eprintln!("{msg}");
        self.log.push_back(format!("{} {msg}", now_ms()));
        while self.log.len() > 200 {
            self.log.pop_front();
        }
    }
}

pub struct Engine {
    inner: Mutex<Inner>,
    camera: Mutex<()>,
    pub data_dir: PathBuf,
    pub input_socket: String,
}

/// Sleeps, but returns as soon as `stop` is set.
fn wait(stop: &AtomicBool, time: Duration) {
    let end = std::time::Instant::now() + time;
    while !stop.load(Ordering::SeqCst) && std::time::Instant::now() < end {
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub fn new_id() -> String {
    format!("{:x}-{}", now_ms(), &nosysnooper_security::sha256_hex(&nosysnooper_security::random_bytes::<16>())[..8])
}

impl Engine {
    pub fn new(data_dir: PathBuf, input_socket: String) -> anyhow::Result<Arc<Self>> {
        let store = Store::open(&data_dir)?;
        let cfg = store.config()?;
        let inner = Inner {
            own_lock: None,
            phones: Default::default(),
            store,
            cfg,
            machine: StateMachine::default(),
            detector: Detector::new(0, 0),
            alarm: None,
            alarm_incident: None,
            input: None,
            generation: 0,
            drill: None,
            phone_test: None,
            tests_over: VecDeque::new(),
            sound_saved: None,
            ready: None,
            quiet: false,
            sound_keeper: 0,
            session: None,
            devices_watched: 0,
            warnings: Vec::new(),
            armed_at: 0,
            last_incident: None,
            ignore_until: 0,
            log: VecDeque::new(),
            recording: None,
            finishing: Vec::new(),
            session_incidents: Vec::new(),
            sound_problem: None,
        };
        Ok(Arc::new(Self { inner: Mutex::new(inner), camera: Mutex::new(()), data_dir, input_socket }))
    }

    pub fn lock(&self) -> MutexGuard<'_, Inner> {
        // A panic elsewhere must not stop protection.
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn status(&self) -> serde_json::Value {
        let mut g = self.lock();
        let grace = g.starts_in_ms();
        let phone_test = g.phone_test();
        serde_json::json!({
            "phone_test": phone_test,
            "state": g.machine.state(),
            "armed_at": if g.machine.is_armed() { Some(g.armed_at) } else { None },
            "grace_remaining_ms": grace,
            "devices_watched": g.devices_watched,
            "warnings": g.warnings,
            "alarm_active": g.alarm.as_ref().is_some_and(Alarm::is_active),
            "pin_set": auth::is_set(&g.store),
            "recording": g.recording.as_ref().is_some_and(|r| r.video),
            "taking_pictures": g.recording.as_ref().is_some_and(|r| !r.video),
            "sound_problem": g.sound_problem,
            "save_dir": media::root(),
            "test_alarm": g.alarm_incident.is_none() && g.alarm.as_ref().is_some_and(Alarm::is_active),
            "version": env!("CARGO_PKG_VERSION"),
            "open_shortcut": g.cfg.open_shortcut,
            "testing": g.drill.as_ref().map(drill::Drill::id),
        })
    }

    // ---- camera ----

    pub fn check_camera(&self, configured: Option<&str>) -> Result<String, String> {
        #[cfg(feature = "test-hooks")]
        if let Ok(p) = std::env::var("NOSYSNOOPER_TEST_PHOTO") {
            return std::fs::metadata(&p).map(|_| p).map_err(|_| "No camera found".into());
        }
        if self.lock().recording.is_some() {
            return Err("The camera is in use by NosySnooper".into());
        }
        let _one = self.camera.lock().unwrap_or_else(|e| e.into_inner());
        let path = nosysnooper_camera::find(configured).map_err(|e| e.to_string())?;
        nosysnooper_camera::probe(&path).map_err(|e| e.to_string())?;
        Ok(path)
    }

    pub fn take_photo(&self, configured: Option<&str>, quality: Quality, generation: u64) -> Result<Vec<u8>, String> {
        let still_armed = || {
            let g = self.lock();
            g.generation == generation
        };
        #[cfg(feature = "test-hooks")]
        if let Ok(p) = std::env::var("NOSYSNOOPER_TEST_PHOTO") {
            let _ = (configured, quality, still_armed);
            return std::fs::read(p).map_err(|_| "No camera found".into());
        }
        let _one = self.camera.lock().unwrap_or_else(|e| e.into_inner());
        // Checked after waiting for the camera, which can take a while.
        if !still_armed() {
            return Err("Protection was turned off before the photo was taken".into());
        }
        let path = nosysnooper_camera::find(configured).map_err(|e| e.to_string())?;
        nosysnooper_camera::capture(&path, quality).map_err(|e| e.to_string())
    }

    /// Capture devices and whether each is free. Asking allocates a buffer but
    /// never starts the stream, so no picture is taken and the light stays off.
    pub fn cameras(&self) -> Vec<serde_json::Value> {
        // While our own capture holds the lock, "busy" would only mean us.
        let free_to_ask = self.camera.try_lock().ok();
        #[allow(unused_mut)]
        let mut list: Vec<(String, String, bool)> = nosysnooper_camera::list()
            .into_iter()
            .map(|(path, name)| {
                let busy = free_to_ask.is_some() && nosysnooper_camera::is_busy(&path);
                (path, name, busy)
            })
            .collect();
        #[cfg(feature = "test-hooks")]
        if let Ok(flag) = std::env::var("NOSYSNOOPER_TEST_CAMERA_BUSY") {
            list = vec![("/dev/video0".into(), "Test camera".into(), std::path::Path::new(&flag).exists())];
        }
        list.into_iter().map(|(path, name, busy)| serde_json::json!({ "path": path, "name": name, "busy": busy })).collect()
    }

    // ---- arming ----

    pub fn arm(self: &Arc<Self>) -> Result<Vec<String>, String> {
        self.arm_with(Origin::Asked)
    }

    /// Arming from the keyboard shortcut: no sound here, and a moment's grace
    /// so that letting go of the keys is not taken for an intruder.
    pub fn arm_quietly(self: &Arc<Self>) -> Result<Vec<String>, String> {
        self.arm_with(Origin::Shortcut)
    }

    fn arm_with(self: &Arc<Self>, origin: Origin) -> Result<Vec<String>, String> {
        let quiet = origin == Origin::Shortcut;
        let cfg = {
            let mut g = self.lock();
            g.machine.begin_arming()?;
            // Protection takes over from a test.
            g.end_phone_test();
            g.cfg.clone()
        };
        // Slow checks run without the lock so the UI can show "Arming".
        let conn = client::connect(&self.input_socket);
        let mut warnings = Vec::new();
        let mut g = self.lock();
        if g.machine.state() != ProtectionState::Arming {
            return Err("Arming was cancelled.".into());
        }
        let conn = match conn.and_then(|c| c.closer().map(|closer| (c, closer)).map_err(|e| e.to_string())) {
            Ok(c) => c,
            Err(e) => {
                g.machine.finish_arming(false);
                g.log(format!("could not arm: {e}"));
                return Err(e);
            }
        };
        if cfg.remote_notify {
            let devices = g.store.devices().unwrap_or_default();
            if !devices.iter().any(|d| d.notify) {
                warnings.push("No paired phone will be notified.".into());
            } else if !cfg.lan_enabled && cfg.relay_url.is_none() {
                warnings.push("Phone delivery is off: enable local network or set a relay.".into());
            }
        }
        let (conn, closer) = conn;
        g.generation += 1;
        let generation = g.generation;
        g.input = Some(closer);
        g.devices_watched = conn.devices;
        g.armed_at = now_ms();
        g.quiet = quiet;
        g.detector = Detector::new(g.armed_at, if quiet { cfg.grace_secs.max(2) } else { cfg.grace_secs });
        // A sound being tried out ends here: arming means the real thing from now on.
        if g.alarm_incident.is_none() {
            self.stop_alarm_locked(&mut g);
        }
        g.machine.set_fault(None);
        g.machine.finish_arming(true);
        // A test is not protection: its end is never reported as an interruption.
        g.session = if g.drill.is_none() { g.store.start_session().ok() } else { None };
        g.warnings = warnings.clone();
        g.last_incident = None;
        g.session_incidents.clear();
        if cfg.lid_alert && watch::lid_closed().is_none() {
            warnings.push("No lid sensor was found, so closing the lid is not detected.".into());
        }
        if cfg.power_alert {
            match watch::plugged() {
                None => warnings.push("No charger sensor was found, so unplugging is not detected.".into()),
                Some(false) => warnings.push("The charger is not plugged in. Unplugging is detected once it has been.".into()),
                Some(true) => {}
            }
        }
        for port in Port::ALL {
            if cfg.port(port).is_some() && watch::port(port).is_none() {
                warnings.push(format!("{} cannot be detected on this computer, so that alert does nothing.", port.name()));
            }
        }
        g.warnings = warnings.clone();
        g.log("protection armed");
        drop(g);
        let engine = self.clone();
        std::thread::spawn(move || engine.sensor_loop(generation));
        let engine = self.clone();
        std::thread::spawn(move || engine.ports_loop(generation));
        let engine = self.clone();
        std::thread::spawn(move || engine.network_loop(generation));
        let engine = self.clone();
        std::thread::spawn(move || engine.input_loop(generation, conn));
        let engine = self.clone();
        // Nothing is shown about a lock-screen arming or a test.
        let drill = self.lock().drill.is_some();
        let notice = cfg.arm_notice && origin != Origin::ScreenLock && !drill;
        // The screen locks at once, or when the grace period ends if that was chosen.
        let lock_later = cfg.auto_lock && cfg.lock_after_grace && cfg.grace_secs > 0 && origin != Origin::ScreenLock && !drill;
        // A lock-screen arming has a locked screen already.
        let lock_now = cfg.auto_lock && !lock_later && origin != Origin::ScreenLock;
        // "Done" means protection is on. Until then, say how long is left.
        let done_first = notice && lock_now && cfg.grace_secs == 0;
        if done_first {
            system::notify("Done", Some(Duration::from_millis(1300)));
        } else if notice && cfg.grace_secs > 0 {
            system::notify(&format!("Arming in {} s", cfg.grace_secs), Some(Duration::from_millis(1300)));
        }
        std::thread::spawn(move || engine.announce_active(generation, notice && !done_first, lock_later));
        if cfg.block_alert {
            if cfg.photo_enabled {
                let engine = self.clone();
                std::thread::spawn(move || engine.view_loop(generation));
            } else {
                let warning = "The camera view alert needs Use the camera to be on.".to_string();
                self.lock().warnings.push(warning.clone());
                warnings.push(warning);
            }
        }
        // Checked after protection is on, so that looking at the camera never delays it.
        if cfg.photo_enabled {
            if let Err(e) = self.check_camera(cfg.camera_path.as_deref()) {
                let mut g = self.lock();
                // Already taking pictures means the camera works.
                if g.generation == generation && g.recording.is_none() {
                    let warning = format!("{e}. {NO_PHOTO}");
                    g.warnings.push(warning.clone());
                    warnings.push(warning);
                }
            }
        }
        // The app closes its window on arming, so problems are said out here too.
        if notice && !warnings.is_empty() {
            system::notify(&warnings.join(" "), None);
        }
        if lock_now {
            // A moment for the notice to be read first.
            let wait = if notice { Duration::from_millis(1500) } else { Duration::ZERO };
            if wait.is_zero() {
                self.lock_for(generation);
            } else {
                let engine = self.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(wait);
                    engine.lock_for(generation);
                });
            }
        }
        Ok(warnings)
    }

    /// Once the grace period is over: a brief "Done", and if the owner chose it,
    /// a short alarm at full volume. Disarming first cancels both.
    fn announce_active(self: Arc<Self>, generation: u64, notice: bool, lock: bool) {
        let sound = loop {
            let left = {
                let g = self.lock();
                if g.generation != generation || g.drill.is_some() {
                    return;
                }
                let left = g.detector.grace_remaining_ms(now_ms());
                if left == 0 {
                    break g.cfg.ready_sound && !g.quiet;
                }
                left
            };
            std::thread::sleep(Duration::from_millis(left.clamp(10, 100) as u64));
        };
        // Never on a lock screen, where anyone could read it.
        let said = notice && !system::screen_locked();
        if said {
            system::notify("Done", Some(Duration::from_secs(if lock { 1 } else { 3 })));
        }
        if lock {
            let engine = self.clone();
            std::thread::spawn(move || {
                if said {
                    std::thread::sleep(Duration::from_millis(1500));
                }
                engine.lock_for(generation);
            });
        }
        if !sound {
            return;
        }
        // All under one lock, so that an alarm starting at the same moment
        // cannot mistake the raised volume for the owner's own.
        let mut g = self.lock();
        if g.generation != generation || g.alarm.as_ref().is_some_and(Alarm::is_active) {
            return;
        }
        let found = g.sound_saved.clone().or_else(sound::read);
        if let Some(saved) = found {
            let _ = g.store.put("sound_saved", &saved);
            // Turned up before it starts, so that all of it is heard.
            sound::enforce(&saved, 100);
            g.sound_saved = Some(saved);
        }
        match Alarm::ready(&self.data_dir) {
            Ok(sound) => g.ready = Some(sound),
            Err(e) => g.log(format!("could not play the protection-active sound: {e}")),
        }
        // Also puts the volume back if nothing could be played.
        self.keep_loud(&mut g, Duration::ZERO);
    }

    /// The caller has already checked the PIN.
    pub fn disarm(&self) {
        let mut g = self.lock();
        if g.machine.state() == ProtectionState::Arming {
            g.machine.disarm();
            g.log("arming cancelled");
            return;
        }
        if !g.machine.is_armed() {
            return;
        }
        self.stop_alarm_locked(&mut g);
        self.stop_recording_locked(&mut g);
        // Its keeper notices, and puts the volume back.
        g.ready = None;
        g.generation += 1;
        if let Some(s) = g.input.take() {
            let _ = s.shutdown(std::net::Shutdown::Both);
        }
        if let Some(id) = g.session.take() {
            let _ = g.store.end_session(id, "disarmed");
        }
        g.machine.disarm();
        g.warnings.clear();
        let at = now_ms();
        for id in std::mem::take(&mut g.session_incidents) {
            let _ = g.store.update_incident(&id, |i| {
                i.disarmed_at_ms = at;
                i.report = !i.test;
            });
        }
        g.log("protection disarmed");
    }

    /// Arm or disarm on behalf of a paired phone, which must know the PIN.
    pub fn remote_protect(self: &Arc<Self>, arm: bool, pin: &str) -> Result<(), String> {
        {
            let g = self.lock();
            if !auth::is_set(&g.store) {
                return Err("Set a PIN on the computer first.".into());
            }
            auth::check(&g.store, Some(pin)).map_err(|d| d.message)?;
        }
        // A test only tries things out: saying "armed" during one would mislead.
        if arm && self.lock().drill.as_ref().is_some_and(|d| d.id() != "act-phone") {
            return Err("A test is running on the computer. Complete it there first.".into());
        }
        if !arm {
            self.disarm();
        } else if !self.lock().machine.is_armed() {
            self.arm()?;
        }
        if let Some(d) = self.lock().drill.as_mut() {
            if arm {
                d.seen.phone_armed += 1;
            } else {
                d.seen.phone_disarmed += 1;
            }
        }
        self.lock().log(if arm { "protection turned on from a paired phone" } else { "protection turned off from a paired phone" });
        Ok(())
    }

    fn stop_recording_locked(&self, g: &mut Inner) {
        if let Some(r) = g.recording.take() {
            r.stop.store(true, Ordering::SeqCst);
            g.finishing.retain(|t| !t.is_finished());
            g.finishing.extend(r.thread);
        }
    }

    /// Before the service exits: close any video file properly.
    pub fn finish_recordings(&self) {
        let threads: Vec<_> = {
            let mut g = self.lock();
            self.stop_recording_locked(&mut g);
            std::mem::take(&mut g.finishing)
        };
        for t in threads {
            let _ = t.join();
        }
    }

    /// A clearly labelled test incident, so paired phones can prove that they
    /// receive and ring.
    pub fn test_remote(&self) -> Result<(String, bool), String> {
        let mut g = self.lock();
        if !g.store.devices().map_err(|e| e.to_string())?.iter().any(|d| d.notify) {
            return Err("No paired phone is set to receive incidents.".into());
        }
        let id = new_id();
        let incident = Incident {
            id: id.clone(),
            kind: IncidentKind::Interaction,
            at_ms: now_ms(),
            device_name: g.cfg.device_name.clone(),
            trigger: "test".into(),
            source: "other".into(),
            detail: "Test requested on this computer".into(),
            capture: CaptureStatus::Disabled,
            alarm: AlarmStatus::Disabled,
            media: String::new(),
            files: Vec::new(),
            phone_alarm: g.cfg.phone_alarm,
            repeats: 0,
            notes: String::new(),
            acknowledged: true,
            folder: String::new(),
            done_files: 0,
            media_secs: 0,
            alarm_at_ms: 0,
            disarmed_at_ms: 0,
            problems: Vec::new(),
            report: false,
            phone: String::new(),
            expected_files: 0,
            revision: 0,
            test: false,
        };
        g.store.save_incident(&incident).map_err(|e| e.to_string())?;
        g.end_phone_test();
        g.phone_test = Some((id.clone(), std::time::Instant::now()));
        // Ends at once when the settings say phones do not ring.
        let ringing = g.phone_test().is_some();
        g.store.enqueue(&id).map_err(|e| e.to_string())?;
        Ok((id, ringing))
    }

    /// Silences the phones. With an id, only if that test is still the one.
    pub fn stop_phone_test(&self, id: Option<&str>) {
        let mut g = self.lock();
        if id.is_none() || id == g.phone_test.as_ref().map(|t| t.0.as_str()) {
            g.end_phone_test();
        }
    }

    /// Stopping the alarm for real activity turns protection off, so nothing
    /// starts it again until the owner arms. A test alarm is only silenced.
    /// The caller has checked the PIN or the phone's credentials.
    pub fn stop_alarm(&self) {
        let mut g = self.lock();
        if g.alarm_incident.is_some() && g.alarm.as_ref().is_some_and(Alarm::is_active) {
            drop(g);
            self.disarm();
        } else {
            self.stop_alarm_locked(&mut g);
        }
    }

    fn stop_alarm_locked(&self, g: &mut Inner) {
        if let Some(a) = g.alarm.take() {
            a.stop();
            if let Some(id) = g.alarm_incident.take() {
                // Only an alarm that never started is "cancelled".
                if g.store.incident(&id).ok().flatten().is_some_and(|i| i.alarm == AlarmStatus::Pending) {
                    let _ = g.store.set_alarm(&id, AlarmStatus::Cancelled);
                }
            }
        }
    }

    fn input_loop(self: Arc<Self>, generation: u64, mut conn: client::Connection) {
        loop {
            while let Some(msg) = conn.next_message() {
                match msg {
                    // A test that supplies its own input must not be decided by a hand on the mouse.
                    InputMessage::Input(ev) if !self.lock().drill.as_ref().is_some_and(drill::Drill::feeds) => self.on_input(generation, ev),
                    InputMessage::Input(_) => {}
                    InputMessage::Devices { count } | InputMessage::Hello { devices: count, .. } => {
                        let mut g = self.lock();
                        if g.generation != generation {
                            return;
                        }
                        g.devices_watched = count;
                        let fault = (count == 0).then(|| "No keyboard, mouse or touch device is connected.".to_string());
                        g.machine.set_fault(fault);
                    }
                }
            }
            // The connection ended and we did not ask for that.
            {
                let mut g = self.lock();
                if g.generation != generation {
                    return;
                }
                g.devices_watched = 0;
                g.machine.set_fault(Some("The input service stopped. Keyboard, mouse and touch are not being watched.".into()));
                self.diagnostic(&mut g, "input_lost", "The input service stopped while protection was on.");
            }
            let lost_at = now_ms();
            loop {
                std::thread::sleep(Duration::from_secs(2));
                if self.lock().generation != generation {
                    return;
                }
                let Ok(c) = client::connect(&self.input_socket) else { continue };
                let mut g = self.lock();
                if g.generation != generation {
                    return;
                }
                g.input = c.closer().ok();
                g.devices_watched = c.devices;
                g.machine.set_fault(None);
                let gap = human_duration(now_ms() - lost_at);
                self.diagnostic(&mut g, "input_restored", &format!("Input detection is back after {gap}."));
                conn = c;
                break;
            }
        }
    }

    /// The lid and the charger. Also keeps the computer awake for the lid alert.
    fn sensor_loop(self: Arc<Self>, generation: u64) {
        let (mut lid_hold, mut _sleep_hold) = (None, None);
        let mut closed_since: Option<std::time::Instant> = None;
        // The limit was reached: let the computer sleep until the lid is opened.
        let mut gave_up = false;
        let mut refused = false;
        let mut lid = watch::lid_closed();
        let mut power = watch::plugged();
        // The lowest warning already given since the charger was last connected.
        let mut warned = u32::MAX;
        loop {
            let cfg = {
                let g = self.lock();
                if g.generation != generation {
                    return;
                }
                g.cfg.clone()
            };
            if !cfg.lid_alert || lid.is_none() || gave_up {
                (lid_hold, _sleep_hold) = (None, None);
            } else if lid_hold.is_none() && !refused {
                match watch::Awake::hold("handle-lid-switch") {
                    Ok(hold) => lid_hold = Some(hold),
                    Err(e) => {
                        refused = true;
                        let warning = format!("The computer may still sleep when the lid is closed: {e}.");
                        let mut g = self.lock();
                        g.log(warning.clone());
                        g.warnings.push(warning);
                    }
                }
            }
            let now_lid = watch::lid_closed();
            if now_lid == Some(true) && lid == Some(false) {
                closed_since = Some(std::time::Instant::now());
                if cfg.lid_alert {
                    // Stops the idle timer from suspending it either.
                    _sleep_hold = watch::Awake::hold("sleep:idle").ok();
                    self.on_sensor(generation, EventKind::LidClosed);
                }
            } else if now_lid == Some(false) {
                (closed_since, _sleep_hold, gave_up) = (None, None, false);
            }
            lid = now_lid;
            let limit = u64::from(cfg.lid_awake_mins) * 60;
            if cfg.lid_alert && !gave_up && limit > 0 && closed_since.is_some_and(|t| t.elapsed().as_secs() >= limit) {
                gave_up = true;
                (lid_hold, _sleep_hold) = (None, None);
                self.lock().log(format!("lid closed for {} minutes: letting the computer sleep", cfg.lid_awake_mins));
                system::suspend();
            }
            let now_power = watch::plugged();
            if cfg.power_alert && power == Some(true) && now_power == Some(false) {
                self.on_sensor(generation, EventKind::ChargerUnplugged);
            }
            power = now_power;
            if now_power == Some(true) {
                warned = u32::MAX;
            } else if cfg.battery_alert && now_power == Some(false) {
                if let Some(level) = watch::battery() {
                    if let Some(step) = [10, 20].into_iter().find(|s| level <= *s).filter(|s| *s < warned) {
                        warned = step;
                        self.battery_warning(generation, level);
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    }

    /// Watches what is plugged in. A port is only read while its alert is on,
    /// and the first reading is what later ones are compared with.
    fn ports_loop(self: Arc<Self>, generation: u64) {
        let mut known: [Option<watch::Plugged>; Port::ALL.len()] = Default::default();
        let mut changed: [Option<watch::Plugged>; Port::ALL.len()] = Default::default();
        loop {
            let cfg = {
                let g = self.lock();
                if g.generation != generation {
                    return;
                }
                g.cfg.clone()
            };
            for (i, port) in Port::ALL.into_iter().enumerate() {
                let Some(trigger) = cfg.port(port) else {
                    (known[i], changed[i]) = (None, None);
                    continue;
                };
                let Some(now) = watch::port(port) else { continue };
                match &known[i] {
                    None => known[i] = Some(now),
                    Some(before) if *before == now => changed[i] = None,
                    // Two readings the same, so a flicker on the line is not a report.
                    Some(before) if changed[i].as_ref() == Some(&now) => {
                        let (plugged, from, other) = match trigger {
                            PortTrigger::PluggedIn => (true, &now, before),
                            PortTrigger::Unplugged => (false, before, &now),
                        };
                        // A hub with things on it is one event, not several.
                        if let Some((_, name)) = from.iter().find(|(id, _)| !other.contains_key(*id)) {
                            self.on_sensor_about(generation, port.event(plugged), name);
                        }
                        (known[i], changed[i]) = (Some(now), None);
                    }
                    Some(_) => changed[i] = Some(now),
                }
            }
            std::thread::sleep(Duration::from_millis(if cfg!(feature = "test-hooks") { 150 } else { 300 }));
        }
    }

    /// Looks through the camera every few seconds once protection is active.
    /// A view that had detail and then goes flat or black, twice running, is
    /// reported once; it is watched again when the view comes back.
    fn view_loop(self: Arc<Self>, generation: u64) {
        let pause = Duration::from_millis(if cfg!(feature = "test-hooks") { 300 } else { 3000 });
        let mut good: Option<View> = None;
        let (mut bad, mut looks, mut told) = (0u8, 0u8, false);
        loop {
            std::thread::sleep(pause);
            let (cfg, waiting, filming) = {
                let g = self.lock();
                if g.generation != generation {
                    return;
                }
                (g.cfg.clone(), g.detector.grace_remaining_ms(now_ms()) > 0, g.recording.as_ref().is_some_and(|r| r.video))
            };
            // A video holds the camera, and a setting may be switched off while armed.
            if !cfg.block_alert || !cfg.photo_enabled {
                good = None;
                continue;
            }
            if waiting || filming {
                continue;
            }
            let blocked = match self.take_photo(cfg.camera_path.as_deref(), cfg.quality, generation) {
                Ok(jpg) => match (View::of(&jpg), good) {
                    (Some(now), Some(before)) if now.blocked_since(before) => Some("The camera view was blocked."),
                    (Some(now), _) => {
                        if now.telling() {
                            if good.is_none() {
                                self.lock().warnings.retain(|w| w != TOO_DARK);
                            }
                            good = Some(now);
                        }
                        None
                    }
                    (None, _) => continue,
                },
                // Another app using the camera is not someone covering it.
                Err(e) if e.contains("in use") || e.contains("busy") => continue,
                Err(_) => good.map(|_| "The camera stopped answering."),
            };
            looks = looks.saturating_add(1);
            if good.is_none() && looks == 3 {
                let mut g = self.lock();
                g.warnings.push(TOO_DARK.into());
            }
            let Some(what) = blocked else {
                (bad, told) = (0, false);
                continue;
            };
            bad = bad.saturating_add(1);
            if bad >= 2 && !told {
                told = true;
                self.on_sensor_about(generation, EventKind::CameraBlocked, what);
            }
        }
    }

    /// Told to phones and noted in the summary. It is not an intrusion.
    pub fn battery_warning(&self, generation: u64, level: u32) {
        let mut g = self.lock();
        if g.generation != generation {
            return;
        }
        let note = format!("The battery is at {level}%. The computer may switch off soon.");
        if let Some(id) = g.last_incident.clone() {
            g.problem(&id, note.clone());
        }
        self.diagnostic(&mut g, "battery_low", &note);
    }

    /// Locks the screen and remembers that it did, for the tests.
    fn lock_screen(&self) -> bool {
        // So that our own lock is never taken for the owner locking the screen.
        if !system::screen_locked() {
            self.lock().own_lock = Some(std::time::Instant::now());
        }
        let done = system::lock_screen();
        if done {
            if let Some(d) = self.lock().drill.as_mut() {
                d.seen.locked += 1;
            }
        }
        done
    }

    /// Locks the screen for this arming, unless it has ended since.
    fn lock_for(&self, generation: u64) {
        if self.lock().generation != generation {
            return;
        }
        if !self.lock_screen() {
            self.lock().warnings.push("The screen could not be locked.".into());
            system::notify("The screen could not be locked.", None);
        }
    }

    /// Turns protection on when the screen is locked, if the owner asked for that.
    pub fn screen_loop(self: Arc<Self>) {
        let mut was_locked = true;
        loop {
            std::thread::sleep(Duration::from_millis(if cfg!(feature = "test-hooks") { 200 } else { 1000 }));
            let (manual, idle) = {
                let g = self.lock();
                (g.cfg.arm_on_lock, g.cfg.arm_on_idle_lock)
            };
            if !manual && !idle {
                // So that switching this on while locked does not arm at once.
                was_locked = true;
                continue;
            }
            let locked = system::screen_locked();
            let just_locked = locked && !was_locked;
            was_locked = locked;
            if !just_locked {
                continue;
            }
            // Disarming right after NosySnooper locked the screen must not arm again.
            if self.lock().own_lock.take().is_some_and(|at| at.elapsed() < Duration::from_secs(3)) {
                continue;
            }
            {
                let g = self.lock();
                if g.machine.state() != ProtectionState::Disarmed || !auth::is_set(&g.store) {
                    continue;
                }
            }
            // A lock that follows a long quiet spell was made by the idle timer.
            let by_itself = system::idle_ms().is_some_and(|ms| ms >= 20_000);
            if if by_itself { !idle } else { !manual } {
                continue;
            }
            match self.arm_with(Origin::ScreenLock) {
                Ok(_) => {
                    let mut g = self.lock();
                    if let Some(d) = g.drill.as_mut() {
                        d.seen.armed_by_lock += 1;
                    }
                    g.log("armed because the screen was locked");
                }
                Err(e) => {
                    let mut g = self.lock();
                    self.diagnostic(&mut g, "rearm_failed", &format!("The screen was locked but protection could not be turned on: {e}"));
                }
            }
        }
    }

    /// Raises the volume for as long as this alarm lasts, then puts it back.
    fn keep_loud(self: &Arc<Self>, g: &mut Inner, delay: Duration) {
        g.sound_keeper += 1;
        let (me, engine) = (g.sound_keeper, self.clone());
        std::thread::spawn(move || {
            std::thread::sleep(delay);
            let on = |a: &Option<Alarm>| a.as_ref().is_some_and(Alarm::is_active);
            let sounding = |g: &Inner| g.sound_keeper == me && (on(&g.alarm) || on(&g.ready));
            let mut first = true;
            loop {
                let (saved, level, keep) = {
                    let g = engine.lock();
                    if !sounding(&g) {
                        break;
                    }
                    // The short "active" sound is always at full volume and unmuted.
                    let (level, keep) = if on(&g.alarm) { (g.cfg.volume, g.cfg.keep_unmuted) } else { (100, true) };
                    (g.sound_saved.clone(), level, keep)
                };
                // Read once: a second alarm must not remember the raised volume.
                let Some(saved) = saved.or_else(|| {
                    let found = sound::read()?;
                    let mut g = engine.lock();
                    let _ = g.store.put("sound_saved", &found);
                    g.sound_saved = Some(found.clone());
                    Some(found)
                }) else {
                    break;
                };
                if (first || keep) && sound::enforce(&saved, level) && !first {
                    if let Some(d) = engine.lock().drill.as_mut() {
                        d.seen.unmuted += 1;
                    }
                }
                first = false;
                std::thread::sleep(Duration::from_millis(150));
            }
            engine.restore_sound(me);
        });
    }

    /// Puts the volume back, unless a newer alarm now owns it.
    fn restore_sound(&self, keeper: u64) {
        let saved = {
            let mut g = self.lock();
            if g.sound_keeper != keeper {
                return;
            }
            let _ = g.store.put("sound_saved", &None::<sound::Saved>);
            g.sound_saved.take()
        };
        if let Some(s) = saved {
            sound::restore(&s);
        }
    }

    /// The service is stopping: put the volume back before it goes.
    pub fn restore_sound_now(&self) {
        let keeper = self.lock().sound_keeper;
        self.restore_sound(keeper);
    }

    /// Watches for the connection going away. Two readings in a row, so a brief
    /// drop while moving between access points is not reported.
    fn network_loop(self: Arc<Self>, generation: u64) {
        let mut was_online = false;
        let mut misses = 0;
        loop {
            let wanted = {
                let g = self.lock();
                if g.generation != generation {
                    return;
                }
                g.cfg.network_alert
            };
            if wanted {
                if watch::online() {
                    (was_online, misses) = (true, 0);
                } else if was_online {
                    misses += 1;
                    if misses >= 2 {
                        (was_online, misses) = (false, 0);
                        self.on_sensor(generation, EventKind::ConnectionLost);
                    }
                } else if misses == 0 {
                    misses = 1;
                    self.lock().warnings.push("This computer is not connected, so losing the connection cannot be detected yet.".into());
                }
            }
            for _ in 0..10 {
                if self.lock().generation != generation {
                    return;
                }
                std::thread::sleep(Duration::from_millis(if cfg!(feature = "test-hooks") { 50 } else { 500 }));
            }
        }
    }

    /// The lid, charger or network changed while armed.
    pub fn on_sensor(self: &Arc<Self>, generation: u64, kind: EventKind) {
        self.on_sensor_about(generation, kind, "");
    }

    /// `about` names the device, where there is one to name.
    pub fn on_sensor_about(self: &Arc<Self>, generation: u64, kind: EventKind, about: &str) {
        let mut g = self.lock();
        if g.generation != generation {
            return;
        }
        let port = kind.port();
        let (trigger, note) = match (kind, port) {
            (_, Some((p, plugged))) => {
                let what = format!("{} was {}", p.name(), if plugged { "plugged in" } else { "unplugged" });
                let note = if about.is_empty() || about.eq_ignore_ascii_case(p.name()) { format!("{what}.") } else { format!("{what}: {about}.") };
                (trigger_name(kind), note)
            }
            (EventKind::LidClosed, _) => (trigger_name(kind), "The lid was closed.".to_string()),
            (EventKind::ChargerUnplugged, _) => (trigger_name(kind), "The charger was unplugged.".to_string()),
            (EventKind::CameraBlocked, _) => (trigger_name(kind), about.to_string()),
            _ => (trigger_name(kind), "The connection was lost. Phones may not be told until it returns.".to_string()),
        };
        let (trigger, note) = (trigger.as_str(), note.as_str());
        let ev = InputEvent { kind, device: note.into(), synthetic: false, magnitude: 0, source: Source::Other };
        let cfg = g.cfg.clone();
        let decision = g.detector.feed(&ev, &cfg, now_ms());
        if matches!(decision, Decision::Ignore | Decision::Grace) {
            return;
        }
        let current = g.last_incident.clone().filter(|id| g.store.incident(id).ok().flatten().is_some());
        match current {
            // Already recording this session: note it there and tell phones again.
            Some(id) if decision == Decision::Repeat => {
                // One plug into a dock is several things at once, and a USB mouse is also
                // seen as input. One alert is enough for what happens together.
                let physical = port.is_some() || kind == EventKind::ChargerUnplugged;
                let told = physical && g.store.incident(&id).ok().flatten().is_some_and(|i| {
                    (i.trigger.starts_with("device_") || i.trigger.ends_with("plugged")) && now_ms() - i.at_ms < 5_000
                });
                g.problem(&id, note);
                if !told {
                    self.diagnostic(&mut g, trigger, note);
                }
            }
            _ => {
                self.open_incident(&mut g, &ev);
                if kind == EventKind::ConnectionLost {
                    if let Some(id) = g.last_incident.clone() {
                        g.problem(&id, note);
                    }
                }
            }
        }
    }

    /// Locks the screen after the chosen delay, unless protection is turned off first.
    fn lock_later(self: &Arc<Self>, id: String, delay_secs: u32, generation: u64) {
        let engine = self.clone();
        std::thread::spawn(move || {
            let end = std::time::Instant::now() + Duration::from_secs(delay_secs.into());
            loop {
                if engine.lock().generation != generation {
                    return;
                }
                if std::time::Instant::now() >= end {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            if !engine.lock_screen() {
                engine.lock().problem(&id, "The screen could not be locked.");
            }
        });
    }

    pub fn on_input(self: &Arc<Self>, generation: u64, ev: InputEvent) {
        // Asked outside the lock because it runs a subprocess.
        let check_display = {
            let g = self.lock();
            !g.cfg.count_wake_input && now_ms() >= g.ignore_until
        };
        let display_off = check_display && system::display_is_off();
        let mut g = self.lock();
        if g.generation != generation {
            return;
        }
        let now = now_ms();
        if display_off {
            g.ignore_until = now + 3_000;
        }
        if now < g.ignore_until {
            return;
        }
        let cfg = g.cfg.clone();
        match g.detector.feed(&ev, &cfg, now) {
            Decision::Ignore | Decision::Grace => {}
            Decision::Repeat => {
                let known = g.last_incident.as_ref().is_some_and(|id| g.store.update_incident(id, |i| i.repeats += 1).is_ok() && g.store.incident(id).ok().flatten().is_some());
                // Deleted while armed: start a new one.
                if !known {
                    self.stop_recording_locked(&mut g);
                    self.open_incident(&mut g, &ev);
                }
            }
            Decision::Trigger => self.open_incident(&mut g, &ev),
        }
    }

    fn open_incident(self: &Arc<Self>, g: &mut Inner, ev: &InputEvent) {
        let cfg = g.cfg.clone();
        let id = new_id();
        let trigger = trigger_name(ev.kind);
        let incident = Incident {
            id: id.clone(),
            kind: IncidentKind::Interaction,
            at_ms: now_ms(),
            // Phones must be able to tell a test from the real thing.
            device_name: if g.drill.is_some() { format!("{} (test)", cfg.device_name) } else { cfg.device_name.clone() },
            trigger: trigger.clone(),
            source: match ev.source {
                Source::Other => Source::guess(&ev.device, &trigger),
                s => s,
            }
            .as_str()
            .into(),
            detail: ev.device.clone(),
            capture: if cfg.photo_enabled { CaptureStatus::Pending } else { CaptureStatus::Disabled },
            alarm: if cfg.pc_alarm { AlarmStatus::Pending } else { AlarmStatus::Disabled },
            phone_alarm: cfg.phone_alarm,
            media: String::new(),
            files: Vec::new(),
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
            phone: String::new(),
            expected_files: 0,
            revision: 0,
            test: g.drill.is_some(),
        };
        if let Err(e) = g.store.save_incident(&incident) {
            g.log(format!("could not record incident: {e}"));
        }
        g.last_incident = Some(id.clone());
        g.session_incidents.push(id.clone());
        g.machine.triggered();
        g.log(format!("incident {id}: {}", incident.trigger));
        if cfg.pc_alarm {
            self.start_alarm(g, Some(id.clone()), Duration::from_secs(cfg.alarm_start_delay_secs.into()), None);
        }
        if cfg.lock_after_detect {
            self.lock_later(id.clone(), cfg.lock_delay_secs, g.generation);
        }
        let engine = self.clone();
        let generation = g.generation;
        if !cfg.photo_enabled {
            std::thread::spawn(move || engine.announce(&id, &cfg));
            return;
        }
        let video = cfg.capture_mode == CaptureMode::Video;
        let stop = Arc::new(AtomicBool::new(false));
        g.recording = Some(Recording { stop: stop.clone(), incident: id.clone(), video, thread: None });
        let thread = std::thread::spawn(move || {
            if video {
                engine.record_incident(id, cfg, generation, stop)
            } else {
                engine.photo_series(id, cfg, generation, stop)
            }
        });
        if let Some(r) = g.recording.as_mut() {
            r.thread = Some(thread);
        }
    }

    /// Queues the incident for paired phones once its evidence is in place.
    fn announce(&self, id: &str, cfg: &Config) {
        let mut g = self.lock();
        if cfg.remote_notify {
            if let Err(e) = g.store.enqueue(id) {
                g.log(format!("could not queue notification: {e}"));
            }
        }
        g.machine.alerting();
    }

    fn capture_failed(&self, g: &mut Inner, id: &str, reason: String) {
        g.problem(id, format!("Camera: {reason}"));
        let _ = g.store.update_incident(id, |i| i.capture = CaptureStatus::Failed { reason });
    }

    /// Why capture must stop for lack of room, if it must.
    pub fn no_room(cfg: &Config) -> Option<String> {
        if media::root().exists() && media::free_bytes(&media::root()).is_some_and(|b| b < DISK_RESERVE) {
            return Some("The disk is almost full.".into());
        }
        let limit = u64::from(cfg.storage_limit_mb) * 1_000_000;
        (limit > 0 && media::used_bytes() >= limit)
            .then(|| format!("The storage limit of {} MB for photos and videos was reached.", cfg.storage_limit_mb))
    }

    /// Takes a picture, then another after each interval, until the chosen
    /// number is reached or protection is turned off.
    fn photo_series(self: Arc<Self>, id: String, cfg: Config, generation: u64, stop: Arc<AtomicBool>) {
        let (mut taken, mut tried) = (0u32, 0u32);
        let mut series = None;
        while !stop.load(Ordering::SeqCst) {
            if let Some(why) = Self::no_room(&cfg) {
                let mut g = self.lock();
                g.problem(&id, format!("Pictures stopped. {why}"));
                if taken == 0 {
                    let _ = g.store.update_incident(&id, |i| i.capture = CaptureStatus::Failed { reason: why });
                }
                drop(g);
                if tried == 0 {
                    self.announce(&id, &cfg);
                }
                break;
            }
            match self.photograph(&id, &cfg, generation, &mut series) {
                Ok(()) => taken += 1,
                // Said once; a busy camera is tried again at the next interval.
                Err(reason) if taken == 0 && tried == 0 => self.capture_failed(&mut self.lock(), &id, reason),
                Err(reason) if !stop.load(Ordering::SeqCst) => self.lock().problem(&id, format!("Some pictures were missed: {reason}")),
                Err(_) => {}
            }
            if tried == 0 {
                self.announce(&id, &cfg);
            }
            tried += 1;
            if cfg.photo_count > 0 && taken >= cfg.photo_count {
                break;
            }
            wait(&stop, Duration::from_secs(cfg.photo_interval_secs.into()));
        }
        let mut g = self.lock();
        if g.recording.as_ref().is_some_and(|r| r.incident == id) {
            g.recording = None;
        }
    }

    /// One picture. `series` remembers the folder and when the first one was taken.
    fn photograph(&self, id: &str, cfg: &Config, generation: u64, series: &mut Option<(std::path::PathBuf, i64)>) -> Result<(), String> {
        let jpg = self.take_photo(cfg.camera_path.as_deref(), cfg.quality, generation)?;
        let mut g = self.lock();
        g.warnings.retain(|w| !w.ends_with(NO_PHOTO));
        // Deleted in the meantime: nothing to put in the folder.
        let Some(incident) = g.store.incident(id).ok().flatten() else { return Ok(()) };
        let first = series.is_none();
        if first {
            g.store.save_photo(id, &jpg).map_err(|e| format!("Could not save the photo: {e}"))?;
        }
        let at = if first { incident.at_ms } else { now_ms() };
        // One picture goes straight into Photos; a series gets its own folder.
        let folder = match series {
            Some((dir, _)) => Ok(dir.clone()),
            None if cfg.photo_count == 1 => media::prepare().map(|r| r.join(media::PHOTOS)),
            None => media::new_folder(media::Kind::Photo, incident.at_ms),
        };
        let path = folder.and_then(|dir| {
            let first_at = series.get_or_insert((dir.clone(), now_ms())).1;
            media::write_photo(&dir, at, &jpg).map(|p| (dir, p, first_at))
        });
        let _ = g.store.update_incident(id, |i| {
            i.media = "photo".into();
            i.capture = CaptureStatus::Captured;
            if let Ok((dir, p, first_at)) = &path {
                i.folder = dir.display().to_string();
                i.files.push(p.display().to_string());
                i.done_files = i.files.len() as u32;
                i.media_secs = ((now_ms() - first_at) / 1000).max(0) as u32;
            }
        });
        if let Err(e) = path {
            g.problem(id, format!("A picture could not be saved: {e}"));
            return Err(e);
        }
        Ok(())
    }

    fn record_incident(self: Arc<Self>, id: String, cfg: Config, generation: u64, stop: Arc<AtomicBool>) {
        let _one = self.camera.lock().unwrap_or_else(|e| e.into_inner());
        let mut part: Option<(nosysnooper_camera::avi::AviWriter, std::path::PathBuf)> = None;
        let mut part_began = std::time::Instant::now();
        let mut video_began = 0;
        let mut started = false;
        let mut problem = None;
        let (mut count, at_ms) = (0u32, now_ms());
        let mut announced = false;
        let result = loop {
        let still_wanted = !stop.load(Ordering::SeqCst) && self.lock().generation == generation;
        let mut result = if still_wanted {
            self.frames(&cfg, &stop, |jpg, width, height| {
                if part.is_none() {
                    // A second part means the video gets a folder of its own.
                    let target = if started { self.video_folder(&id) } else { media::prepare().map(|r| r.join(media::VIDEOS)) };
                    let opened = target.and_then(|dir| media::new_file_in(&dir, "avi", now_ms())).and_then(|path| {
                        nosysnooper_camera::avi::AviWriter::create(&path, width, height, VIDEO_FPS)
                            .map(|w| (w, path))
                            .map_err(|e| format!("Could not create the video: {e}"))
                    });
                    match opened {
                        Ok(p) => {
                            part = Some(p);
                            part_began = std::time::Instant::now();
                        }
                        Err(e) => {
                            problem = Some(e);
                            return false;
                        }
                    }
                }
                let Some((writer, path)) = part.as_mut() else { return false };
                if let Err(e) = writer.frame(jpg) {
                    problem = Some(format!("Could not write the video: {e}"));
                    return false;
                }
                if !started {
                    started = true;
                    video_began = now_ms();
                    self.recording_started(&id, path, jpg);
                    if !announced {
                        self.announce(&id, &cfg);
                        announced = true;
                    }
                }
                count += 1;
                if count % 50 == 0 {
                    if let Some(why) = Self::no_room(&cfg) {
                        problem = Some(format!("Recording stopped. {why}"));
                        return false;
                    }
                }
                if writer.bytes() >= VIDEO_PART_BYTES || cfg.live_media && part_began.elapsed() >= LIVE_PART {
                    if let Some((writer, path)) = part.take() {
                        self.video_saved(&id, writer, &path, video_began);
                    }
                }
                true
            })
        } else {
            Err("Protection was turned off before recording began".into())
        };
        if !started && problem.is_none() {
            if let Some(why) = Self::no_room(&cfg) {
                problem = Some(why);
            }
        }
        // A busy camera is tried again, within the same incident.
        if still_wanted && !started && !stop.load(Ordering::SeqCst) {
            let reason = problem.take().or(result.err()).unwrap_or_else(|| "Nothing was recorded".into());
            self.capture_failed(&mut self.lock(), &id, reason);
            if !announced {
                self.announce(&id, &cfg);
                announced = true;
            }
            wait(&stop, Duration::from_secs(5));
            if !stop.load(Ordering::SeqCst) {
                continue;
            }
            result = Ok(());
        }
            break result;
        };
        if let Some((writer, path)) = part.take() {
            self.video_saved(&id, writer, &path, video_began);
        }
        let problem = problem.or(result.err());
        let mut g = self.lock();
        if g.recording.as_ref().is_some_and(|r| r.incident == id) {
            // Ended by itself, so the next activity may try again.
            g.recording = None;
        }
        if started {
            let _ = g.store.update_incident(&id, |i| i.capture = CaptureStatus::Captured);
            if let Some(e) = problem {
                g.problem(&id, e);
            }
        } else if !announced {
            self.capture_failed(&mut g, &id, problem.unwrap_or_else(|| format!("Nothing was recorded after {}.", human_duration(now_ms() - at_ms))));
            drop(g);
            self.announce(&id, &cfg);
        }
    }

    /// The first frame is on disk: keep it as the thumbnail and say so.
    fn recording_started(&self, id: &str, path: &std::path::Path, first: &[u8]) {
        let mut g = self.lock();
        g.warnings.retain(|w| !w.ends_with(NO_PHOTO));
        if let Err(e) = g.store.save_photo(id, first) {
            g.log(format!("incident {id}: no thumbnail: {e}"));
        }
        let _ = g.store.update_incident(id, |i| {
            i.media = "video".into();
            i.capture = CaptureStatus::Recording;
            i.folder = path.parent().map(|d| d.display().to_string()).unwrap_or_default();
            i.files.push(path.display().to_string());
        });
        g.log(format!("incident {id}: recording {}", path.display()));
    }

    fn video_saved(&self, id: &str, writer: nosysnooper_camera::avi::AviWriter, path: &Path, began: i64) {
        let done = writer.finish();
        let mut g = self.lock();
        match done {
            Ok(()) => {
                let name = path.display().to_string();
                let _ = g.store.update_incident(id, |i| {
                    if !i.files.contains(&name) {
                        i.files.push(name);
                    }
                    i.done_files = i.files.len() as u32;
                    i.media_secs = ((now_ms() - began) / 1000).max(0) as u32;
                });
                g.log(format!("saved {}", path.display()));
            }
            Err(e) => g.problem(id, format!("The video could not be finished: {e}")),
        }
    }

    /// The folder for a video in several parts, moving the first part into it.
    fn video_folder(&self, id: &str) -> Result<std::path::PathBuf, String> {
        let g = self.lock();
        let incident = g.store.incident(id).ok().flatten().ok_or("The incident was deleted")?;
        let videos = media::prepare()?.join(media::VIDEOS);
        let current = std::path::PathBuf::from(&incident.folder);
        if !incident.folder.is_empty() && current != videos {
            return Ok(current);
        }
        let dir = media::new_folder(media::Kind::Video, incident.at_ms)?;
        let moved: Vec<String> = incident
            .files
            .iter()
            .map(|f| match Path::new(f).file_name().map(|n| dir.join(n)) {
                Some(to) if std::fs::rename(f, &to).is_ok() => to.display().to_string(),
                _ => f.clone(),
            })
            .collect();
        let folder = dir.display().to_string();
        g.store
            .update_incident(id, |i| {
                i.files = moved;
                i.folder = folder;
            })
            .map_err(|e| e.to_string())?;
        Ok(dir)
    }

    /// Camera frames until `stop` is set or `sink` returns false.
    fn frames(&self, cfg: &Config, stop: &AtomicBool, mut sink: impl FnMut(&[u8], u32, u32) -> bool) -> Result<(), String> {
        #[cfg(feature = "test-hooks")]
        if let Ok(p) = std::env::var("NOSYSNOOPER_TEST_PHOTO") {
            let jpg = std::fs::read(p).map_err(|_| "No camera found".to_string())?;
            while !stop.load(Ordering::SeqCst) && sink(&jpg, 320, 240) {
                std::thread::sleep(Duration::from_millis(100));
            }
            return Ok(());
        }
        let path = nosysnooper_camera::find(cfg.camera_path.as_deref()).map_err(|e| e.to_string())?;
        nosysnooper_camera::record(&path, cfg.quality, VIDEO_FPS, stop, &mut sink).map_err(|e| e.to_string())
    }

    /// `choice` overrides the saved sound: a built-in name or "custom:file".
    fn start_alarm(self: &Arc<Self>, g: &mut Inner, incident: Option<String>, delay: Duration, choice: Option<&str>) {
        if g.alarm_incident.is_none() && incident.is_some() {
            self.stop_alarm_locked(g);
        }
        // A real or test alarm takes over from the short "active" sound, and
        // inherits the volume that sound remembered.
        g.ready = None;
        if g.alarm.as_ref().is_some_and(Alarm::is_active) {
            if let Some(id) = incident {
                let _ = g.store.set_alarm(&id, AlarmStatus::Sounded);
                let _ = g.store.update_incident(&id, |i| i.alarm_at_ms = now_ms());
            }
            return;
        }
        let (mut sound, mut custom) = (g.cfg.sound, g.cfg.custom_sound.clone());
        match choice.map(|c| c.strip_prefix("custom:").ok_or(c)) {
            Some(Ok(name)) => custom = name.to_string(),
            Some(Err(name)) => {
                custom.clear();
                sound = match name {
                    "beep" => Sound::Beep,
                    "chime" => Sound::Chime,
                    _ => Sound::Siren,
                };
            }
            None => {}
        }
        let file = media::sound_path(&custom);
        g.sound_problem = None;
        if file.is_none() && !custom.is_empty() {
            let message = format!("{custom} is no longer in Custom Alarms, so a built-in sound was used.");
            match &incident {
                Some(id) => g.problem(id, message.clone()),
                None => g.log(message.clone()),
            }
            g.sound_problem = Some(message);
        }
        let tone = match sound {
            Sound::Siren => Tone::Siren,
            Sound::Beep => Tone::Beep,
            Sound::Chime => Tone::Chime,
        };
        let engine = self.clone();
        let id = incident.clone();
        // With the system volume set for it, the player itself runs at full.
        let level = if sound::read().is_some() { 100 } else { g.cfg.volume };
        let result = Alarm::start(&self.data_dir, tone, level, file, delay, move |ok, fell_back| {
            let mut g = engine.lock();
            if let Some(id) = &id {
                let _ = g.store.set_alarm(id, if ok { AlarmStatus::Sounded } else { AlarmStatus::Failed });
                if ok {
                    let _ = g.store.update_incident(id, |i| i.alarm_at_ms = now_ms());
                }
            }
            let message = if !ok {
                "The alarm could not play: no working audio player."
            } else if fell_back {
                "Your alarm sound could not be played, so a built-in sound was used."
            } else {
                return;
            };
            match &id {
                Some(id) => g.problem(id, message),
                None => g.log(message),
            }
            g.sound_problem = Some(message.into());
        });
        match result {
            Ok(a) => {
                g.alarm = Some(a);
                g.alarm_incident = incident;
                self.keep_loud(g, delay);
            }
            Err(e) => {
                if let Some(id) = incident {
                    g.problem(&id, format!("The alarm could not start: {e}"));
                    let _ = g.store.set_alarm(&id, AlarmStatus::Failed);
                } else {
                    g.log(format!("alarm failed: {e}"));
                }
            }
        }
    }

    pub fn test_alarm(self: &Arc<Self>, choice: Option<&str>) -> Result<(), String> {
        let mut g = self.lock();
        // Never replaces the alarm for a real incident.
        if g.alarm_incident.is_some() && g.alarm.as_ref().is_some_and(Alarm::is_active) {
            return Err("The alarm is already sounding for real activity.".into());
        }
        self.stop_alarm_locked(&mut g);
        self.start_alarm(&mut g, None, Duration::ZERO, choice);
        match g.alarm {
            Some(_) => Ok(()),
            None => Err("The alarm could not be started. See the log on the About page.".into()),
        }
    }

    /// Records that protection was not working, and tells paired phones.
    pub fn diagnostic(&self, g: &mut Inner, trigger: &str, detail: &str) -> String {
        let i = Self::fresh_diagnostic(g, trigger, detail);
        let _ = g.store.save_incident(&i);
        if g.cfg.remote_notify && g.drill.as_ref().is_none_or(drill::Drill::tells_phones) {
            let _ = g.store.enqueue(&i.id);
        }
        g.log(detail.to_string());
        i.id
    }

    fn fresh_diagnostic(g: &Inner, trigger: &str, detail: &str) -> Incident {
        Incident {
            id: new_id(),
            kind: IncidentKind::Diagnostic,
            at_ms: now_ms(),
            device_name: g.cfg.device_name.clone(),
            trigger: trigger.into(),
            source: String::new(),
            detail: detail.into(),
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
            phone: String::new(),
            expected_files: 0,
            revision: 0,
            test: g.drill.is_some(),
        }
    }

    /// The same about a phone that was protecting itself. Other phones are not told.
    pub fn diagnostic_for(&self, g: &mut Inner, trigger: &str, detail: &str, phone: &nosysnooper_storage::Device) -> String {
        let i = Incident { device_name: phone.name.clone(), phone: phone.id.clone(), test: false, ..Self::fresh_diagnostic(g, trigger, detail) };
        let _ = g.store.save_incident(&i);
        i.id
    }

    /// Called at startup: did the last run end while protection was on?
    pub fn recover(&self) {
        let mut g = self.lock();
        if auth::apply_root_reset(&g.store) {
            self.diagnostic(&mut g, "pin_reset", "The PIN was reset with administrator rights.");
        }
        // Left behind if the service stopped during an alarm or a test.
        if let Some(saved) = g.store.get::<Option<sound::Saved>>("sound_saved").ok().flatten().flatten() {
            sound::restore(&saved);
            let _ = g.store.put("sound_saved", &None::<sound::Saved>);
        }
        drill::remove_leftovers(&g.store);
        // Every install sets the alarm back to full volume.
        let marker = self.data_dir.join("set-volume");
        if marker.exists() {
            g.cfg.volume = 100;
            if g.store.put("config", &g.cfg).is_ok() {
                let _ = std::fs::remove_file(marker);
            }
        }
        let _ = g.store.purge_older_than(g.cfg.retention_days);
        // The service stopped mid-recording: the file is there, unfinished.
        for i in g.store.incidents(50).unwrap_or_default() {
            if i.capture == CaptureStatus::Recording && i.phone.is_empty() {
                let _ = g.store.update_incident(&i.id, |i| i.capture = CaptureStatus::Captured);
            }
        }
        if let Ok(Some((id, last_alive))) = g.store.interrupted_session() {
            let _ = g.store.end_session(id, "interrupted");
            let gap = human_duration(now_ms() - last_alive);
            // Arming is always the owner's own act, so it stays off.
            self.diagnostic(&mut g, "interrupted", &format!("Protection was interrupted for about {gap}. It is inactive until you arm it."));
        }
    }

    /// Once a second: suspend detection, heartbeat, phase timeout, retention.
    pub fn ticker(&self) {
        let mut suspended = system::suspended_ms();
        let (mut beat, mut purge, mut reset_check) = (0, now_ms(), 0);
        loop {
            std::thread::sleep(Duration::from_secs(1));
            drill::expire(self);
            let now = now_ms();
            let s = system::suspended_ms();
            let slept = s - suspended;
            suspended = s;
            if slept > 5_000 {
                self.lock().phones.restart();
            } else {
                self.check_phones();
            }
            let mut g = self.lock();
            if now - reset_check > 10_000 {
                reset_check = now;
                if auth::apply_root_reset(&g.store) {
                    self.diagnostic(&mut g, "pin_reset", "The PIN was reset with administrator rights.");
                }
            }
            if g.machine.is_armed() {
                if slept > 5_000 {
                    let d = human_duration(slept);
                    self.diagnostic(&mut g, "suspended", &format!("The computer was suspended for {d}. Nothing was recorded during that time."));
                }
                if now - beat > 30_000 || slept > 5_000 {
                    beat = now;
                    if let Some(id) = g.session {
                        let _ = g.store.heartbeat(id);
                    }
                }
            }
            if now - purge > 86_400_000 {
                purge = now;
                let _ = g.store.purge_older_than(g.cfg.retention_days);
            // The service stopped mid-recording: the file is there, unfinished.
            for i in g.store.incidents(50).unwrap_or_default() {
                if i.capture == CaptureStatus::Recording && i.phone.is_empty() {
                    let _ = g.store.update_incident(&i.id, |i| i.capture = CaptureStatus::Captured);
                }
            }
            }
        }
    }

    /// The service is being stopped. An armed session is left open on purpose so
    /// the next start reports the interruption.
    pub fn shutting_down(&self) -> bool {
        let mut g = self.lock();
        if g.machine.is_armed() {
            self.stop_alarm_locked(&mut g);
            // What was collected is still summarised, without a disarm time.
            for id in std::mem::take(&mut g.session_incidents) {
                let _ = g.store.update_incident(&id, |i| i.report = true);
            }
            if let Some(id) = g.session {
                let _ = g.store.heartbeat(id);
            }
            let id = self.diagnostic(&mut g, "service_stopped", "The NosySnooper service was stopped while protection was on.");
            // The phone rings for this one, if the owner has its alarm on.
            if g.cfg.phone_alarm {
                let _ = g.store.update_incident(&id, |i| i.phone_alarm = true);
            }
            return true;
        }
        false
    }
}

const TOO_DARK: &str = "The view is too dark or plain to tell if the camera is covered.";

/// Who asked for protection to be turned on.
#[derive(Clone, Copy, PartialEq)]
enum Origin {
    /// From the app, the command line or a phone.
    Asked,
    Shortcut,
    ScreenLock,
}

/// The name an event has in stored incidents.
fn trigger_name(kind: EventKind) -> String {
    serde_json::to_value(kind).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
}

pub fn human_duration(ms: i64) -> String {
    let s = (ms / 1000).max(0);
    match s {
        0..=59 => format!("{s} seconds"),
        60..=3599 => format!("{} min {} s", s / 60, s % 60),
        _ => format!("{} h {} min", s / 3600, s / 60 % 60),
    }
}
