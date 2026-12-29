//! "Simulate Intruder": each test runs real protection with fixed settings,
//! watches for what should happen, and then removes everything it made.
//!
//! A simulated test feeds the event into the service, which proves the response.
//! An acted test waits for the owner to do it, which proves the detection.

use crate::engine::Engine;
use crate::media;
use crate::platform::{sound, watch};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;
use nosysnooper_core::*;

/// A test left open is ended, so it cannot stay armed unnoticed.
const EXPIRES_MS: i64 = 10 * 60 * 1000;

#[derive(Clone, Copy, PartialEq)]
pub enum How {
    Simulated,
    Act,
}

#[derive(Clone, Copy)]
pub enum Want {
    Detected(&'static str),
    /// Nothing may be recorded for this many seconds.
    Quiet(i64),
    Pictures(usize),
    Video,
    TextOnly,
    Alarm,
    Unmuted,
    Locked,
    Phone,
    ArmedByLock,
    PhoneArmed,
    PhoneDisarmed,
    /// Only the owner can tell.
    Ask,
}

#[derive(Clone, Copy)]
enum Feed {
    Nothing,
    Input(EventKind, u32),
    Sensor(EventKind),
    Battery,
}

pub struct Case {
    pub id: &'static str,
    title: &'static str,
    how: How,
    steps: &'static str,
    feed: Feed,
    set: fn(&mut Config),
    arm: bool,
    /// Seconds allowed for everything to happen.
    limit: i64,
    wants: &'static [(Want, &'static str)],
}

fn plain(_: &mut Config) {}

/// Which input counts in an acted test, so that other input cannot decide it.
fn only(keys: bool, pointer: bool) -> CustomEvents {
    CustomEvents { keys, clicks: pointer, motion: pointer, scroll: pointer, touch: pointer, device_changes: !keys && !pointer }
}

/// No input counts, so that a keyboard or mouse cannot decide a port test.
fn nothing() -> CustomEvents {
    CustomEvents { keys: false, clicks: false, motion: false, scroll: false, touch: false, device_changes: false }
}

macro_rules! case {
    ($id:literal, $title:literal, $how:ident, $steps:literal, $feed:expr, $set:expr, $arm:literal, $limit:literal, $wants:expr) => {
        Case { id: $id, title: $title, how: How::$how, steps: $steps, feed: $feed, set: $set, arm: $arm, limit: $limit, wants: $wants }
    };
}

use Want::*;

pub const CASES: &[Case] = &[
    case!("sim-key", "Someone presses a key", Simulated, "A key press is sent to the service.", Feed::Input(EventKind::Key, 0), plain, true, 20,
        &[(Detected("key"), "The key press is detected")]),
    case!("sim-click", "Someone clicks the mouse", Simulated, "A mouse click is sent to the service.", Feed::Input(EventKind::Click, 0), plain, true, 20,
        &[(Detected("click"), "The click is detected")]),
    case!("sim-motion", "Someone moves the mouse", Simulated, "A large mouse movement is sent to the service.", Feed::Input(EventKind::Motion, 500), plain, true, 20,
        &[(Detected("motion"), "The movement is detected")]),
    case!("sim-touch", "Someone touches the screen or touchpad", Simulated, "A touch is sent to the service.", Feed::Input(EventKind::Touch, 0), plain, true, 20,
        &[(Detected("touch"), "The touch is detected")]),
    case!("sim-bump", "A small bump of the desk is ignored", Simulated, "A tiny mouse movement is sent. Nothing should happen.", Feed::Input(EventKind::Motion, 2), plain, true, 20,
        &[(Quiet(6), "Nothing is recorded")]),
    case!("sim-grace", "Your own input just after arming is ignored", Simulated, "A key is sent during a 30 second grace period.", Feed::Input(EventKind::Key, 0), |c| c.grace_secs = 30, true, 20,
        &[(Quiet(6), "Nothing is recorded")]),
    case!("sim-photo", "One picture of the intruder", Simulated, "Look at the camera. One picture is taken.", Feed::Input(EventKind::Key, 0), |c| { c.photo_enabled = true; c.photo_count = 1; }, true, 30,
        &[(Detected("key"), "Activity is detected"), (Pictures(1), "A picture is saved")]),
    case!("sim-series", "A series of pictures", Simulated, "Three pictures, two seconds apart.", Feed::Input(EventKind::Key, 0), |c| { c.photo_enabled = true; c.photo_count = 3; c.photo_interval_secs = 2; }, true, 40,
        &[(Detected("key"), "Activity is detected"), (Pictures(3), "Three pictures are saved in their own folder")]),
    case!("sim-video", "Video of the intruder", Simulated, "A video starts and runs until you complete the test.", Feed::Input(EventKind::Key, 0), |c| { c.photo_enabled = true; c.capture_mode = CaptureMode::Video; }, true, 30,
        &[(Video, "A video is recording")]),
    case!("sim-nocam", "Camera turned off", Simulated, "Activity with the camera off.", Feed::Input(EventKind::Key, 0), plain, true, 20,
        &[(TextOnly, "The incident is recorded without a picture")]),
    case!("sim-alarm", "The alarm sounds", Simulated, "The siren plays at full volume until you complete the test.", Feed::Input(EventKind::Key, 0), |c| c.pc_alarm = true, true, 90,
        &[(Alarm, "The alarm starts"), (Ask, "Did you hear it clearly?")]),
    case!("sim-unmute", "The alarm gets through mute", Simulated, "The computer is muted while the alarm plays.", Feed::Input(EventKind::Key, 0), |c| c.pc_alarm = true, true, 40,
        &[(Alarm, "The alarm starts"), (Unmuted, "The sound is turned back on")]),
    case!("sim-lock", "The screen locks after activity", Simulated, "The screen locks 3 seconds after the key. Unlock it to see the result.", Feed::Input(EventKind::Key, 0), |c| { c.lock_after_detect = true; c.lock_delay_secs = 3; }, true, 30,
        &[(Detected("key"), "Activity is detected"), (Locked, "The screen is locked")]),
    case!("sim-lid", "Someone closes the lid", Simulated, "A closed lid is reported to the service.", Feed::Sensor(EventKind::LidClosed), plain, true, 20,
        &[(Detected("lid_closed"), "The closed lid raises an alert")]),
    case!("sim-charger", "Someone unplugs the charger", Simulated, "An unplugged charger is reported to the service.", Feed::Sensor(EventKind::ChargerUnplugged), plain, true, 20,
        &[(Detected("charger_unplugged"), "The unplugged charger raises an alert")]),
    case!("sim-usb-in", "Someone plugs in a USB device", Simulated, "A change on that port is reported to the service.", Feed::Sensor(EventKind::UsbPlugged), |c| { c.usb_alert = true; c.usb_trigger = PortTrigger::PluggedIn; }, true, 20,
        &[(Detected("usb_plugged"), "Plugging in raises an alert")]),
    case!("sim-usb-out", "Someone unplugs a USB device", Simulated, "A change on that port is reported to the service.", Feed::Sensor(EventKind::UsbUnplugged), |c| { c.usb_alert = true; c.usb_trigger = PortTrigger::Unplugged; }, true, 20,
        &[(Detected("usb_unplugged"), "Unplugging raises an alert")]),
    case!("sim-display-in", "Someone plugs in a screen cable", Simulated, "A change on that port is reported to the service.", Feed::Sensor(EventKind::DisplayPlugged), |c| { c.display_alert = true; c.display_trigger = PortTrigger::PluggedIn; }, true, 20,
        &[(Detected("display_plugged"), "Plugging in raises an alert")]),
    case!("sim-display-out", "Someone unplugs a screen cable", Simulated, "A change on that port is reported to the service.", Feed::Sensor(EventKind::DisplayUnplugged), |c| { c.display_alert = true; c.display_trigger = PortTrigger::Unplugged; }, true, 20,
        &[(Detected("display_unplugged"), "Unplugging raises an alert")]),
    case!("sim-headphones-in", "Someone plugs in headphones", Simulated, "A change on that port is reported to the service.", Feed::Sensor(EventKind::HeadphonesPlugged), |c| { c.headphone_alert = true; c.headphone_trigger = PortTrigger::PluggedIn; }, true, 20,
        &[(Detected("headphones_plugged"), "Plugging in raises an alert")]),
    case!("sim-headphones-out", "Someone unplugs headphones", Simulated, "A change on that port is reported to the service.", Feed::Sensor(EventKind::HeadphonesUnplugged), |c| { c.headphone_alert = true; c.headphone_trigger = PortTrigger::Unplugged; }, true, 20,
        &[(Detected("headphones_unplugged"), "Unplugging raises an alert")]),
    case!("sim-cable-in", "Someone plugs in a network cable", Simulated, "A change on that port is reported to the service.", Feed::Sensor(EventKind::CablePlugged), |c| { c.cable_alert = true; c.cable_trigger = PortTrigger::PluggedIn; }, true, 20,
        &[(Detected("cable_plugged"), "Plugging in raises an alert")]),
    case!("sim-cable-out", "Someone unplugs a network cable", Simulated, "A change on that port is reported to the service.", Feed::Sensor(EventKind::CableUnplugged), |c| { c.cable_alert = true; c.cable_trigger = PortTrigger::Unplugged; }, true, 20,
        &[(Detected("cable_unplugged"), "Unplugging raises an alert")]),
    case!("sim-sdcard-in", "Someone plugs in an SD card", Simulated, "A change on that port is reported to the service.", Feed::Sensor(EventKind::SdCardPlugged), |c| { c.sdcard_alert = true; c.sdcard_trigger = PortTrigger::PluggedIn; }, true, 20,
        &[(Detected("sd_card_plugged"), "Plugging in raises an alert")]),
    case!("sim-sdcard-out", "Someone unplugs an SD card", Simulated, "A change on that port is reported to the service.", Feed::Sensor(EventKind::SdCardUnplugged), |c| { c.sdcard_alert = true; c.sdcard_trigger = PortTrigger::Unplugged; }, true, 20,
        &[(Detected("sd_card_unplugged"), "Unplugging raises an alert")]),
    case!("sim-typec-in", "Someone plugs in a Type-C device", Simulated, "A change on that port is reported to the service.", Feed::Sensor(EventKind::TypeCPlugged), |c| { c.typec_alert = true; c.typec_trigger = PortTrigger::PluggedIn; }, true, 20,
        &[(Detected("type_c_plugged"), "Plugging in raises an alert")]),
    case!("sim-typec-out", "Someone unplugs a Type-C device", Simulated, "A change on that port is reported to the service.", Feed::Sensor(EventKind::TypeCUnplugged), |c| { c.typec_alert = true; c.typec_trigger = PortTrigger::Unplugged; }, true, 20,
        &[(Detected("type_c_unplugged"), "Unplugging raises an alert")]),
    case!("sim-camera-blocked", "Someone covers the camera", Simulated, "A blocked view is reported to the service.", Feed::Sensor(EventKind::CameraBlocked), |c| { c.photo_enabled = true; c.block_alert = true; }, true, 20,
        &[(Detected("camera_blocked"), "A blocked view raises an alert")]),
    case!("sim-network", "Someone cuts the connection", Simulated, "A lost connection is reported to the service.", Feed::Sensor(EventKind::ConnectionLost), plain, true, 20,
        &[(Detected("connection_lost"), "The lost connection raises an alert")]),
    case!("sim-battery", "The battery runs low", Simulated, "A battery at 10% is reported to the service.", Feed::Battery, plain, true, 20,
        &[(Detected("battery_low"), "A low battery warning is recorded")]),
    case!("sim-phone", "Your phone is told", Simulated, "An alert is sent to your paired phones.", Feed::Input(EventKind::Key, 0), |c| c.remote_notify = true, true, 60,
        &[(Detected("key"), "Activity is detected"), (Phone, "A phone confirms it received the alert")]),
    case!("act-key", "You press a key", Act, "Wait a moment after Start, then press any key. Other input is ignored.", Feed::Nothing, |c| { c.profile = Profile::Custom; c.custom = only(true, false); }, true, 90,
        &[(Detected("key"), "Your key press is detected")]),
    case!("act-mouse", "You move and click the mouse", Act, "Wait two seconds after Start, then move the mouse firmly or click.", Feed::Nothing, |c| { c.profile = Profile::Custom; c.custom = only(false, true); c.grace_secs = 2; }, true, 90,
        &[(Detected(""), "Your mouse or touchpad is detected")]),
    case!("act-lid", "You close the lid", Act, "Close the lid, wait ten seconds, then open it.", Feed::Nothing, |c| { c.lid_alert = true; c.grace_secs = 0; c.profile = Profile::Custom; c.custom = only(false, false); }, true, 120,
        &[(Detected("lid_closed"), "Closing the lid is detected")]),
    case!("act-charger", "You unplug the charger", Act, "Plug the charger in before Start, then unplug it.", Feed::Nothing, |c| { c.power_alert = true; c.profile = Profile::Custom; c.custom = only(false, false); }, true, 120,
        &[(Detected("charger_unplugged"), "Unplugging is detected")]),
    case!("act-usb-in", "You plug in a USB device", Act, "Have it out before Start, wait two seconds, then plug it in.", Feed::Nothing, |c| { c.usb_alert = true; c.usb_trigger = PortTrigger::PluggedIn; c.profile = Profile::Custom; c.custom = nothing(); }, true, 120,
        &[(Detected("usb_plugged"), "Plugging in is detected")]),
    case!("act-usb-out", "You unplug a USB device", Act, "Plug it in before Start, wait two seconds, then unplug it.", Feed::Nothing, |c| { c.usb_alert = true; c.usb_trigger = PortTrigger::Unplugged; c.profile = Profile::Custom; c.custom = nothing(); }, true, 120,
        &[(Detected("usb_unplugged"), "Unplugging is detected")]),
    case!("act-display-in", "You plug in a screen cable", Act, "Have it out before Start, wait two seconds, then plug it in.", Feed::Nothing, |c| { c.display_alert = true; c.display_trigger = PortTrigger::PluggedIn; c.profile = Profile::Custom; c.custom = nothing(); }, true, 120,
        &[(Detected("display_plugged"), "Plugging in is detected")]),
    case!("act-display-out", "You unplug a screen cable", Act, "Plug it in before Start, wait two seconds, then unplug it.", Feed::Nothing, |c| { c.display_alert = true; c.display_trigger = PortTrigger::Unplugged; c.profile = Profile::Custom; c.custom = nothing(); }, true, 120,
        &[(Detected("display_unplugged"), "Unplugging is detected")]),
    case!("act-headphones-in", "You plug in headphones", Act, "Have it out before Start, wait two seconds, then plug it in.", Feed::Nothing, |c| { c.headphone_alert = true; c.headphone_trigger = PortTrigger::PluggedIn; c.profile = Profile::Custom; c.custom = nothing(); }, true, 120,
        &[(Detected("headphones_plugged"), "Plugging in is detected")]),
    case!("act-headphones-out", "You unplug headphones", Act, "Plug it in before Start, wait two seconds, then unplug it.", Feed::Nothing, |c| { c.headphone_alert = true; c.headphone_trigger = PortTrigger::Unplugged; c.profile = Profile::Custom; c.custom = nothing(); }, true, 120,
        &[(Detected("headphones_unplugged"), "Unplugging is detected")]),
    case!("act-cable-in", "You plug in a network cable", Act, "Have it out before Start, wait two seconds, then plug it in.", Feed::Nothing, |c| { c.cable_alert = true; c.cable_trigger = PortTrigger::PluggedIn; c.profile = Profile::Custom; c.custom = nothing(); }, true, 120,
        &[(Detected("cable_plugged"), "Plugging in is detected")]),
    case!("act-cable-out", "You unplug a network cable", Act, "Plug it in before Start, wait two seconds, then unplug it.", Feed::Nothing, |c| { c.cable_alert = true; c.cable_trigger = PortTrigger::Unplugged; c.profile = Profile::Custom; c.custom = nothing(); }, true, 120,
        &[(Detected("cable_unplugged"), "Unplugging is detected")]),
    case!("act-sdcard-in", "You plug in an SD card", Act, "Have it out before Start, wait two seconds, then plug it in.", Feed::Nothing, |c| { c.sdcard_alert = true; c.sdcard_trigger = PortTrigger::PluggedIn; c.profile = Profile::Custom; c.custom = nothing(); }, true, 120,
        &[(Detected("sd_card_plugged"), "Plugging in is detected")]),
    case!("act-sdcard-out", "You unplug an SD card", Act, "Plug it in before Start, wait two seconds, then unplug it.", Feed::Nothing, |c| { c.sdcard_alert = true; c.sdcard_trigger = PortTrigger::Unplugged; c.profile = Profile::Custom; c.custom = nothing(); }, true, 120,
        &[(Detected("sd_card_unplugged"), "Unplugging is detected")]),
    case!("act-typec-in", "You plug in a Type-C device", Act, "Have it out before Start, wait two seconds, then plug it in.", Feed::Nothing, |c| { c.typec_alert = true; c.typec_trigger = PortTrigger::PluggedIn; c.profile = Profile::Custom; c.custom = nothing(); }, true, 120,
        &[(Detected("type_c_plugged"), "Plugging in is detected")]),
    case!("act-typec-out", "You unplug a Type-C device", Act, "Plug it in before Start, wait two seconds, then unplug it.", Feed::Nothing, |c| { c.typec_alert = true; c.typec_trigger = PortTrigger::Unplugged; c.profile = Profile::Custom; c.custom = nothing(); }, true, 120,
        &[(Detected("type_c_unplugged"), "Unplugging is detected")]),
    case!("act-camera-blocked", "You cover the camera", Act, "After Start, wait a few seconds, then cover the lens and keep it covered.", Feed::Nothing, |c| { c.photo_enabled = true; c.block_alert = true; c.profile = Profile::Custom; c.custom = nothing(); }, true, 120,
        &[(Detected("camera_blocked"), "The covered lens is detected")]),
    case!("act-network", "You turn Wi-Fi off", Act, "Turn Wi-Fi off, wait for the result, then turn it on again.", Feed::Nothing, |c| { c.network_alert = true; c.profile = Profile::Custom; c.custom = only(false, false); }, true, 120,
        &[(Detected("connection_lost"), "The lost connection is detected")]),
    case!("act-mute", "You press the mute key", Act, "When the siren starts, press your mute key.", Feed::Input(EventKind::Key, 0), |c| c.pc_alarm = true, true, 90,
        &[(Alarm, "The alarm starts"), (Unmuted, "Your mute is undone")]),
    case!("act-locked", "Protection arms when you lock the screen", Act, "Press Super+L, wait five seconds, then unlock.", Feed::Nothing, |c| { c.arm_on_lock = true; c.arm_on_idle_lock = true; }, false, 120,
        &[(ArmedByLock, "Locking the screen turned protection on")]),
    case!("act-phone", "You arm and disarm from your phone", Act, "In the phone app, arm protection, then disarm it.", Feed::Nothing, plain, false, 180,
        &[(PhoneArmed, "The phone turned protection on"), (PhoneDisarmed, "The phone turned protection off")]),
    case!("act-full", "Full walk-through: be the intruder", Act, "Step away for ten seconds, then come back and touch the computer. Alarm, picture and phone alert all run.", Feed::Nothing, |c| { c.grace_secs = 10; c.pc_alarm = true; c.photo_enabled = true; c.photo_count = 1; c.remote_notify = true; }, true, 120,
        &[(Detected(""), "You are detected"), (Pictures(1), "Your picture is taken"), (Alarm, "The alarm sounds")]),
];

/// Counts things that leave no trace in the incident.
#[derive(Default, Clone, Copy)]
pub struct Seen {
    pub unmuted: u32,
    pub locked: u32,
    pub armed_by_lock: u32,
    pub phone_armed: u32,
    pub phone_disarmed: u32,
}

pub struct Drill {
    case: &'static Case,
    pub started: i64,
    /// The owner's own settings, restored afterwards.
    pub own: Config,
    pub seen: Seen,
    passed: Vec<Option<bool>>,
}

impl Drill {
    pub fn id(&self) -> &'static str {
        self.case.id
    }

    /// The service supplies the input, so the real devices are not listened to.
    pub fn feeds(&self) -> bool {
        !matches!(self.case.feed, Feed::Nothing)
    }

    pub fn tells_phones(&self) -> bool {
        matches!(self.case.id, "sim-phone" | "act-phone" | "act-full")
    }
}

pub fn list(engine: &Engine) -> Value {
    let results: BTreeMap<String, Value> = engine.lock().store.get("drill_results").ok().flatten().unwrap_or_default();
    json!(CASES
        .iter()
        .map(|c| json!({
            "id": c.id, "title": c.title, "how": if c.how == How::Act { "act" } else { "simulated" },
            "steps": c.steps, "last": results.get(c.id),
        }))
        .collect::<Vec<_>>())
}

/// Test settings are built from the defaults, never from the owner's choices.
fn settings(case: &Case, own: &Config) -> Config {
    let mut c = Config {
        // Where things are and how to reach them stay the owner's.
        device_name: own.device_name.clone(),
        camera_path: own.camera_path.clone(),
        lan_enabled: own.lan_enabled,
        lan_port: own.lan_port,
        relay_url: own.relay_url.clone(),
        relay_secret: own.relay_secret.clone(),
        start_on_login: own.start_on_login,
        open_shortcut: own.open_shortcut.clone(),
        arm_shortcut: own.arm_shortcut.clone(),
        grace_secs: 0,
        ready_sound: false,
        auto_lock: false,
        arm_notice: false,
        photo_enabled: false,
        remote_notify: false,
        lid_alert: false,
        power_alert: false,
        battery_alert: false,
        ..Config::default()
    };
    if case.id == "sim-battery" {
        c.battery_alert = true;
    }
    (case.set)(&mut c);
    c
}

/// Starts, or starts again, one test.
pub fn start(engine: &Arc<Engine>, id: &str) -> Result<(), String> {
    let case = CASES.iter().find(|c| c.id == id).ok_or("No such test.")?;
    stop(engine);
    {
        let mut g = engine.lock();
        if g.machine.state() != ProtectionState::Disarmed {
            return Err("Disarm protection before running a test.".into());
        }
        if matches!(id, "sim-phone" | "act-phone") && g.store.devices().map_err(|e| e.to_string())?.iter().all(|d| !d.notify) {
            return Err("Pair a phone and allow it to receive incidents first.".into());
        }
        if id == "act-charger" && watch::plugged() != Some(true) {
            return Err("Plug in the charger first.".into());
        }
        if case.how == How::Act {
            let mut wanted = Config::default();
            (case.set)(&mut wanted);
            for port in Port::ALL {
                let Some(trigger) = wanted.port(port) else { continue };
                let Some(found) = watch::port(port) else { return Err(format!("{} cannot be detected on this computer.", port.name())) };
                if trigger == PortTrigger::Unplugged && found.is_empty() {
                    return Err("Plug it in first.".into());
                }
            }
        }
        if id == "act-lid" && watch::lid_closed().is_none() {
            return Err("No lid sensor was found on this computer.".into());
        }
        let own = g.cfg.clone();
        g.cfg = settings(case, &own);
        g.drill = Some(Drill { case, started: now_ms(), own, seen: Seen::default(), passed: vec![None; case.wants.len()] });
    }
    if case.arm {
        if let Err(e) = engine.arm() {
            stop(engine);
            return Err(e);
        }
    }
    let engine = engine.clone();
    let started = engine.lock().drill.as_ref().map(|d| d.started);
    std::thread::spawn(move || {
        // Long enough for the sensors to take their first reading.
        std::thread::sleep(Duration::from_millis(1500));
        let generation = {
            let g = engine.lock();
            if g.drill.as_ref().map(|d| d.started) != started {
                return;
            }
            g.generation
        };
        match case.feed {
            Feed::Nothing => {}
            Feed::Input(kind, magnitude) => engine.on_input(generation, InputEvent { kind, device: "Simulated input".into(), synthetic: false, magnitude, source: Default::default() }),
            Feed::Sensor(kind) => engine.on_sensor(generation, kind),
            Feed::Battery => engine.battery_warning(generation, 10),
        }
        if case.id == "sim-unmute" {
            std::thread::sleep(Duration::from_secs(3));
            if engine.lock().drill.as_ref().map(|d| d.started) == started && !sound::mute() {
                engine.lock().log("test: the output could not be muted");
            }
        }
    });
    Ok(())
}

/// Brings the results up to date. Once a step has passed or failed it stays so.
pub fn status(engine: &Engine) -> Value {
    let mut g = engine.lock();
    let Some(mut drill) = g.drill.take() else { return Value::Null };
    let now = now_ms();
    let mine: Vec<Incident> = g.store.incidents(50).unwrap_or_default().into_iter().filter(|i| i.test && i.at_ms >= drill.started).collect();
    let age = (now - drill.started) / 1000;
    for (n, (want, _)) in drill.case.wants.iter().enumerate() {
        if drill.passed[n].is_some() {
            continue;
        }
        let main = mine.iter().find(|i| i.kind == IncidentKind::Interaction);
        let yes = match *want {
            Detected(t) => mine.iter().any(|i| if t.is_empty() { i.kind == IncidentKind::Interaction } else { i.trigger == t }),
            Quiet(secs) => {
                if !mine.is_empty() {
                    drill.passed[n] = Some(false);
                    continue;
                }
                age >= secs
            }
            Pictures(count) => main.is_some_and(|i| i.media == "photo" && i.files.len() >= count),
            Video => main.is_some_and(|i| i.media == "video" && !i.files.is_empty()),
            TextOnly => main.is_some_and(|i| i.capture == CaptureStatus::Disabled),
            Alarm => main.is_some_and(|i| i.alarm == AlarmStatus::Sounded),
            Unmuted => drill.seen.unmuted > 0,
            Locked => drill.seen.locked > 0,
            Phone => mine.iter().any(|i| g.store.deliveries_for_incident(&i.id).unwrap_or_default().iter().any(|d| d.status == "acked")),
            ArmedByLock => drill.seen.armed_by_lock > 0,
            PhoneArmed => drill.seen.phone_armed > 0,
            PhoneDisarmed => drill.seen.phone_disarmed > 0,
            Ask => false,
        };
        let failed = main.is_some_and(|i| match want {
            Alarm => i.alarm == AlarmStatus::Failed,
            Pictures(_) | Video => matches!(i.capture, CaptureStatus::Failed { .. }),
            _ => false,
        });
        if yes {
            drill.passed[n] = Some(true);
        } else if failed || age >= drill.case.limit && !matches!(want, Ask) {
            drill.passed[n] = Some(false);
        }
    }
    let result = if drill.passed.contains(&Some(false)) {
        Some(false)
    } else {
        drill.passed.iter().all(|p| *p == Some(true)).then_some(true)
    };
    if let Some(passed) = result {
        let mut all: BTreeMap<String, Value> = g.store.get("drill_results").ok().flatten().unwrap_or_default();
        all.insert(drill.case.id.into(), json!({ "passed": passed, "at": now }));
        let _ = g.store.put("drill_results", &all);
    }
    let problems: Vec<String> = mine.iter().flat_map(|i| i.problems.clone()).collect();
    let checks: Vec<Value> = drill
        .case
        .wants
        .iter()
        .zip(&drill.passed)
        .map(|((w, label), p)| json!({ "label": label, "passed": p, "ask": matches!(w, Ask) }))
        .collect();
    let out = json!({ "id": drill.case.id, "checks": checks, "passed": result, "problems": problems });
    g.drill = Some(drill);
    out
}

/// The owner's answer to a question step.
pub fn answer(engine: &Engine, yes: bool) -> Result<(), String> {
    {
        let mut g = engine.lock();
        let drill = g.drill.as_mut().ok_or("No test is running.")?;
        for (n, (want, _)) in drill.case.wants.iter().enumerate() {
            if matches!(want, Ask) {
                drill.passed[n] = Some(yes);
            }
        }
    }
    status(engine);
    Ok(())
}

/// Ends the test: protection off, settings restored, everything it made removed.
pub fn stop(engine: &Engine) {
    if engine.lock().drill.is_none() {
        return;
    }
    status(engine);
    engine.disarm();
    // Let a recording close its file before it is removed.
    engine.finish_recordings();
    let mut g = engine.lock();
    if let Some(drill) = g.drill.take() {
        g.cfg = drill.own;
    }
    remove_leftovers(&g.store);
    g.log("test completed");
}

/// Deletes test incidents and their files, also after a crash.
pub fn remove_leftovers(store: &nosysnooper_storage::Store) {
    for i in store.incidents(u32::MAX).unwrap_or_default().into_iter().filter(|i| i.test) {
        for f in &i.files {
            let _ = std::fs::remove_file(f);
        }
        media::tidy(&i.folder);
        let _ = store.delete_incident(&i.id);
    }
}

pub fn expire(engine: &Engine) {
    let old = engine.lock().drill.as_ref().is_some_and(|d| now_ms() - d.started > EXPIRES_MS);
    if old {
        stop(engine);
    }
}
