//! Every arming, detection and settings rule, checked directly.

use nosysnooper_core::*;

fn input(kind: EventKind, magnitude: u32) -> InputEvent {
    InputEvent { kind, device: "test".into(), synthetic: false, magnitude, source: Source::default() }
}

fn first(cfg: &Config, kind: EventKind) -> Decision {
    Detector::new(0, 0).feed(&input(kind, 1000), cfg, 10)
}

/// One way of making the settings invalid.
type Break = Box<dyn Fn(&mut Config)>;

#[test]
fn state_changes_only_in_the_allowed_order() {
    let mut m = StateMachine::default();
    m.finish_arming(true);
    m.triggered();
    m.alerting();
    assert!(!m.is_armed());
    m.begin_arming().unwrap();
    assert!(m.begin_arming().is_err());
    m.disarm();
    m.finish_arming(true);
    assert_eq!(m.state(), ProtectionState::Disarmed);
    m.begin_arming().unwrap();
    m.finish_arming(true);
    assert!(m.is_armed());
    assert_eq!(m.state(), ProtectionState::Armed);
}

#[test]
fn every_event_kind_under_every_profile() {
    use EventKind::*;
    let own = [LidClosed, ChargerUnplugged, ConnectionLost, CameraBlocked];
    let off = CustomEvents { keys: false, clicks: false, motion: false, scroll: false, touch: false, device_changes: false };
    let on = CustomEvents { keys: true, clicks: true, motion: true, scroll: true, touch: true, device_changes: true };
    let profile = |profile, custom| Config { profile, custom, ..Config::default() };
    for kind in [Key, Click, Motion, Scroll, Touch, DeviceAdded, DeviceRemoved] {
        assert_eq!(first(&profile(Profile::Sensitive, on), kind), Decision::Trigger, "{kind:?}");
        let standard = matches!(kind, Key | Click | Touch | Motion);
        assert_eq!(first(&profile(Profile::Standard, on), kind) == Decision::Trigger, standard, "{kind:?}");
        assert_eq!(first(&profile(Profile::Custom, on), kind), Decision::Trigger, "{kind:?}");
        assert_eq!(first(&profile(Profile::Custom, off), kind), Decision::Ignore, "{kind:?}");
    }
    // These have switches of their own, so the profile never silences them.
    for kind in own.into_iter().chain(Port::ALL.into_iter().flat_map(|p| [p.event(true), p.event(false)])) {
        assert_eq!(first(&profile(Profile::Custom, off), kind), Decision::Trigger, "{kind:?}");
    }
}

#[test]
fn grace_and_active_time() {
    let d = Detector::new(1_000, 5);
    assert_eq!((d.grace_remaining_ms(1_000), d.grace_remaining_ms(9_000)), (5_000, 0));
    assert_eq!((d.active_for_ms(5_999), d.active_for_ms(6_000), d.active_for_ms(7_500)), (None, Some(0), Some(1_500)));
}

#[test]
fn ports_have_ids_names_and_two_events_each() {
    for port in Port::ALL {
        assert!(!port.id().is_empty() && !port.name().is_empty());
        for plugged in [true, false] {
            assert_eq!(port.event(plugged).port(), Some((port, plugged)));
        }
    }
    assert_eq!(EventKind::Key.port(), None);
}

#[test]
fn the_source_is_guessed_from_the_device_and_what_it_did() {
    for (device, trigger, source) in [
        ("SynPS/2 TouchPad", "motion", Source::Touchpad),
        ("ELAN Touchscreen", "touch", Source::Touchscreen),
        ("AT keyboard", "other", Source::Keyboard),
        ("unnamed", "key", Source::Keyboard),
        ("unnamed", "click", Source::Mouse),
        ("USB Mouse", "other", Source::Mouse),
        ("Lid", "lid_closed", Source::Other),
    ] {
        assert_eq!(Source::guess(device, trigger), source, "{device} {trigger}");
    }
    let names = [Source::Keyboard, Source::Mouse, Source::Touchpad, Source::Touchscreen, Source::Tablet, Source::Other].map(Source::as_str);
    assert_eq!(names, ["keyboard", "mouse", "touchpad", "touchscreen", "tablet", "other"]);
}

#[test]
fn each_port_is_watched_only_when_switched_on() {
    let mut c = Config::default();
    assert!(Port::ALL.into_iter().all(|p| c.port(p).is_none()));
    (c.usb_alert, c.display_alert, c.headphone_alert, c.cable_alert, c.sdcard_alert, c.typec_alert) = (true, true, true, true, true, true);
    c.usb_trigger = PortTrigger::Unplugged;
    assert_eq!(c.port(Port::Usb), Some(PortTrigger::Unplugged));
    assert!(Port::ALL.into_iter().all(|p| c.port(p).is_some()));
}

#[test]
fn settings_that_would_break_protection_are_refused() {
    let ok = Config::default();
    assert_eq!(ok.validate(), Ok(()));
    let off = CustomEvents { keys: false, clicks: false, motion: false, scroll: false, touch: false, device_changes: false };
    let bad: Vec<Break> = vec![
        Box::new(|c| c.device_name = "  ".into()),
        Box::new(|c| c.device_name = "x".repeat(65)),
        Box::new(|c| c.open_shortcut = "v".into()),
        Box::new(|c| c.arm_shortcut = c.open_shortcut.clone()),
        Box::new(|c| c.grace_secs = 601),
        Box::new(|c| c.lid_awake_mins = 10_081),
        Box::new(|c| c.lock_delay_secs = 3601),
        Box::new(|c| c.photo_interval_secs = 1),
        Box::new(|c| c.photo_count = 10_001),
        Box::new(|c| c.motion_threshold = 0),
        Box::new(|c| c.volume = 101),
        Box::new(|c| c.storage_limit_mb = 1_000_001),
        Box::new(|c| c.custom_sound = "../x".into()),
        Box::new(|c| c.alarm_start_delay_secs = 61),
        Box::new(|c| c.retention_days = 3651),
        Box::new(|c| c.lan_port = 80),
        Box::new(|c| c.camera_path = Some("/etc/passwd".into())),
        Box::new(|c| c.camera_path = Some("/dev/video".into())),
        Box::new(|c| c.relay_url = Some("http://example.com".into())),
        Box::new(move |c| (c.profile, c.custom) = (Profile::Custom, off)),
    ];
    for (n, change) in bad.iter().enumerate() {
        let mut c = ok.clone();
        change(&mut c);
        assert!(c.validate().is_err(), "case {n}");
    }
    let mut c = ok.clone();
    // A camera is written the way this system names it.
    let camera = if cfg!(windows) { r"\\?\usb#vid_04f2&pid_b6d9#camera" } else { "/dev/video2" };
    c.camera_path = Some(camera.into());
    for url in ["https://example.com", "http://127.0.0.1:8", "http://localhost:8"] {
        c.relay_url = Some(url.into());
        assert_eq!(c.validate(), Ok(()), "{url}");
    }
}

#[test]
fn settings_saved_by_an_older_copy_get_the_safe_lock_timing() {
    let c: Config = serde_json::from_str(r#"{"auto_lock":true}"#).unwrap();
    assert!(c.auto_lock && !c.lock_after_grace);
}

#[test]
fn the_clock_reads_after_the_epoch() {
    assert!(now_ms() > 1_700_000_000_000);
}
