//! Decides which input events become incidents. Time is passed in, so every
//! rule is testable without sleeping.

use crate::{Config, EventKind, InputEvent, Profile};

const MOTION_WINDOW_MS: i64 = 1000;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Decision {
    /// Not a trigger under the current rules.
    Ignore,
    /// Inside the activation grace period.
    Grace,
    /// Open a new incident.
    Trigger,
    /// Protection already has its incident: count it against that one.
    Repeat,
}

#[derive(Debug)]
pub struct Detector {
    armed_at: i64,
    /// Fixed when arming, so changing the setting cannot restart a countdown.
    grace_ms: i64,
    triggered: bool,
    motion_total: u32,
    motion_start: i64,
}

impl Detector {
    pub fn new(armed_at: i64, grace_secs: u32) -> Self {
        Self { armed_at, grace_ms: i64::from(grace_secs) * 1000, triggered: false, motion_total: 0, motion_start: 0 }
    }

    pub fn grace_remaining_ms(&self, now: i64) -> i64 {
        (self.armed_at + self.grace_ms - now).max(0)
    }

    /// How long protection has been active. `None` during the grace period.
    pub fn active_for_ms(&self, now: i64) -> Option<i64> {
        Some(now - self.armed_at - self.grace_ms).filter(|ms| *ms >= 0)
    }

    pub fn feed(&mut self, ev: &InputEvent, cfg: &Config, now: i64) -> Decision {
        if ev.synthetic && cfg.ignore_synthetic {
            return Decision::Ignore;
        }
        if !self.qualifies(ev, cfg, now) {
            return Decision::Ignore;
        }
        if self.grace_remaining_ms(now) > 0 {
            return Decision::Grace;
        }
        if self.triggered {
            return Decision::Repeat;
        }
        self.triggered = true;
        Decision::Trigger
    }

    fn qualifies(&mut self, ev: &InputEvent, cfg: &Config, now: i64) -> bool {
        use EventKind::*;
        // Each of these has its own switch, so the input profile does not apply.
        if ev.kind.port().is_some() || matches!(ev.kind, LidClosed | ChargerUnplugged | ConnectionLost | CameraBlocked) {
            return true;
        }
        match cfg.profile {
            Profile::Sensitive => true,
            Profile::Standard => match ev.kind {
                Key | Click | Touch => true,
                Motion => self.accumulate(ev.magnitude, cfg.motion_threshold, now),
                _ => false,
            },
            Profile::Custom => match ev.kind {
                Key => cfg.custom.keys,
                Click => cfg.custom.clicks,
                Scroll => cfg.custom.scroll,
                Touch => cfg.custom.touch,
                DeviceAdded | DeviceRemoved => cfg.custom.device_changes,
                Motion => cfg.custom.motion && self.accumulate(ev.magnitude, cfg.motion_threshold, now),
                _ => true,
            },
        }
    }

    /// Small bumps of the desk should not count: movement has to add up to the
    /// threshold within one second.
    fn accumulate(&mut self, magnitude: u32, threshold: u32, now: i64) -> bool {
        if now - self.motion_start > MOTION_WINDOW_MS {
            self.motion_start = now;
            self.motion_total = 0;
        }
        self.motion_total = self.motion_total.saturating_add(magnitude);
        self.motion_total >= threshold
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(kind: EventKind, magnitude: u32) -> InputEvent {
        InputEvent { kind, device: "test".into(), synthetic: false, magnitude, source: Default::default() }
    }
    fn cfg() -> Config {
        Config { grace_secs: 5, ..Config::default() }
    }

    #[test]
    fn grace_period_suppresses_then_triggers() {
        let mut d = Detector::new(0, 5);
        assert_eq!(d.feed(&ev(EventKind::Key, 0), &cfg(), 4_999), Decision::Grace);
        assert_eq!(d.feed(&ev(EventKind::Key, 0), &cfg(), 5_000), Decision::Trigger);
    }

    #[test]
    fn one_incident_for_the_whole_session() {
        let mut d = Detector::new(0, 5);
        assert_eq!(d.feed(&ev(EventKind::Click, 0), &cfg(), 6_000), Decision::Trigger);
        assert_eq!(d.feed(&ev(EventKind::Key, 0), &cfg(), 3_600_000), Decision::Repeat);
    }

    #[test]
    fn standard_needs_real_mouse_movement() {
        let mut d = Detector::new(0, 5);
        assert_eq!(d.feed(&ev(EventKind::Motion, 5), &cfg(), 6_000), Decision::Ignore);
        assert_eq!(d.feed(&ev(EventKind::Motion, 5), &cfg(), 9_000), Decision::Ignore);
        assert_eq!(d.feed(&ev(EventKind::Motion, 50), &cfg(), 9_100), Decision::Trigger);
    }

    #[test]
    fn sensitive_counts_a_single_tick() {
        let c = Config { profile: Profile::Sensitive, ..cfg() };
        assert_eq!(Detector::new(0, 5).feed(&ev(EventKind::Motion, 1), &c, 6_000), Decision::Trigger);
    }

    #[test]
    fn synthetic_input_is_ignored_unless_enabled() {
        let mut e = ev(EventKind::Key, 0);
        e.synthetic = true;
        assert_eq!(Detector::new(0, 5).feed(&e, &cfg(), 6_000), Decision::Ignore);
        let c = Config { ignore_synthetic: false, ..cfg() };
        assert_eq!(Detector::new(0, 5).feed(&e, &c, 6_000), Decision::Trigger);
    }

    #[test]
    fn custom_profile_respects_toggles() {
        let mut c = Config { profile: Profile::Custom, ..cfg() };
        c.custom.keys = false;
        assert_eq!(Detector::new(0, 5).feed(&ev(EventKind::Key, 0), &c, 6_000), Decision::Ignore);
        assert_eq!(Detector::new(0, 5).feed(&ev(EventKind::Click, 0), &c, 6_000), Decision::Trigger);
    }
}
