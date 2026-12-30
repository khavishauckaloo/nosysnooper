use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    #[default]
    Standard,
    Sensitive,
    Custom,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct CustomEvents {
    pub keys: bool,
    pub clicks: bool,
    pub motion: bool,
    pub scroll: bool,
    pub touch: bool,
    pub device_changes: bool,
}

impl Default for CustomEvents {
    fn default() -> Self {
        Self { keys: true, clicks: true, motion: true, scroll: true, touch: true, device_changes: false }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    Low,
    #[default]
    Medium,
    High,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Sound {
    #[default]
    Siren,
    Beep,
    Chime,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum CaptureMode {
    /// Still pictures at regular intervals.
    #[default]
    Photo,
    /// Video from the first activity until protection is turned off.
    Video,
}

/// Which of the two is watched on a port. Never both.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum PortTrigger {
    #[default]
    PluggedIn,
    Unplugged,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    pub device_name: String,
    // Detection
    pub profile: Profile,
    pub custom: CustomEvents,
    pub grace_secs: u32,
    /// A short sound on this computer when protection becomes active.
    pub ready_sound: bool,
    pub motion_threshold: u32,
    pub ignore_synthetic: bool,
    pub count_wake_input: bool,
    pub auto_lock: bool,
    /// With `auto_lock`: lock when the grace period ends instead of at once.
    pub lock_after_grace: bool,
    /// Closing the lid is activity, and the computer stays awake while armed.
    pub lid_alert: bool,
    /// Minutes to stay awake with the lid closed. 0 stays awake until disarmed.
    pub lid_awake_mins: u32,
    /// Unplugging the charger is activity.
    pub power_alert: bool,
    // Ports and cables: plugging in or pulling out is activity, as `_trigger` says.
    pub usb_alert: bool,
    pub usb_trigger: PortTrigger,
    pub display_alert: bool,
    pub display_trigger: PortTrigger,
    pub headphone_alert: bool,
    pub headphone_trigger: PortTrigger,
    pub cable_alert: bool,
    pub cable_trigger: PortTrigger,
    pub sdcard_alert: bool,
    pub sdcard_trigger: PortTrigger,
    pub typec_alert: bool,
    pub typec_trigger: PortTrigger,
    /// Losing the network or the internet is activity.
    pub network_alert: bool,
    /// Lock the screen once activity is detected, after `lock_delay_secs`.
    pub lock_after_detect: bool,
    pub lock_delay_secs: u32,
    /// Turn protection on when the owner locks the screen.
    pub arm_on_lock: bool,
    /// Also when the screen locks by itself after being idle.
    pub arm_on_idle_lock: bool,
    /// Warn phones when the battery runs low while armed.
    pub battery_alert: bool,
    // Evidence
    /// Whether the camera is used at all.
    pub photo_enabled: bool,
    /// Treat a covered or darkened camera as activity. Needs the camera.
    pub block_alert: bool,
    pub capture_mode: CaptureMode,
    /// Seconds between pictures while activity is being recorded.
    pub photo_interval_secs: u32,
    /// How many pictures to take. 0 keeps going until protection is turned off.
    pub photo_count: u32,
    /// Copy pictures and video to paired phones on the local network as they are saved.
    pub live_media: bool,
    /// Capture stops once photos and videos take up this much. 0 is no limit.
    pub storage_limit_mb: u32,
    pub camera_path: Option<String>,
    pub quality: Quality,
    pub retention_days: u32,
    // Responses. Each is independent of detection, evidence and notification.
    pub pc_alarm: bool,
    pub phone_alarm: bool,
    pub remote_notify: bool,
    /// Say so on this computer when something happens to a protected phone.
    pub phone_watch: bool,
    pub sound: Sound,
    /// A file in the Custom Alarms folder to play instead of `sound`, or empty.
    pub custom_sound: String,
    pub volume: u8,
    /// Undo muting and volume changes while the alarm sounds.
    pub keep_unmuted: bool,
    /// Time to disarm before the local alarm starts, immediate by default.
    /// Evidence is not delayed. The alarm then sounds until it is stopped.
    pub alarm_start_delay_secs: u32,
    // System
    /// Keyboard shortcuts that open the app and that arm it.
    pub open_shortcut: String,
    pub arm_shortcut: String,
    /// Say "Done" briefly once protection is on.
    pub arm_notice: bool,
    pub start_on_login: bool,
    pub lan_enabled: bool,
    pub lan_port: u16,
    pub relay_url: Option<String>,
    pub relay_secret: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            device_name: "My computer".into(),
            profile: Profile::Standard,
            custom: CustomEvents::default(),
            grace_secs: 10,
            ready_sound: false,
            motion_threshold: 40,
            ignore_synthetic: true,
            count_wake_input: true,
            auto_lock: true,
            lock_after_grace: false,
            lid_alert: true,
            lid_awake_mins: 0,
            power_alert: true,
            usb_alert: false,
            usb_trigger: PortTrigger::PluggedIn,
            display_alert: false,
            display_trigger: PortTrigger::PluggedIn,
            headphone_alert: false,
            headphone_trigger: PortTrigger::PluggedIn,
            cable_alert: false,
            cable_trigger: PortTrigger::PluggedIn,
            sdcard_alert: false,
            sdcard_trigger: PortTrigger::PluggedIn,
            typec_alert: false,
            typec_trigger: PortTrigger::PluggedIn,
            network_alert: false,
            lock_after_detect: false,
            lock_delay_secs: 0,
            arm_on_lock: false,
            arm_on_idle_lock: false,
            battery_alert: true,
            photo_enabled: true,
            block_alert: false,
            capture_mode: CaptureMode::Photo,
            photo_interval_secs: 10,
            photo_count: 0,
            live_media: false,
            storage_limit_mb: 0,
            camera_path: None,
            quality: Quality::Medium,
            retention_days: 30,
            pc_alarm: false,
            phone_alarm: false,
            remote_notify: true,
            phone_watch: true,
            sound: Sound::Siren,
            custom_sound: String::new(),
            volume: 100,
            keep_unmuted: true,
            alarm_start_delay_secs: 0,
            open_shortcut: "<Control><Alt>v".into(),
            arm_shortcut: "<Control><Alt>a".into(),
            arm_notice: true,
            start_on_login: false,
            lan_enabled: true,
            lan_port: 47600,
            relay_url: None,
            relay_secret: None,
        }
    }
}

impl Config {
    /// What is watched on a port, if anything.
    pub fn port(&self, port: crate::Port) -> Option<PortTrigger> {
        use crate::Port;
        let (on, trigger) = match port {
            Port::Usb => (self.usb_alert, self.usb_trigger),
            Port::Display => (self.display_alert, self.display_trigger),
            Port::Headphones => (self.headphone_alert, self.headphone_trigger),
            Port::Cable => (self.cable_alert, self.cable_trigger),
            Port::SdCard => (self.sdcard_alert, self.sdcard_trigger),
            Port::TypeC => (self.typec_alert, self.typec_trigger),
        };
        on.then_some(trigger)
    }

    /// Rejects values that would silently disable or break protection.
    pub fn validate(&self) -> Result<(), String> {
        let check = |ok: bool, msg: &str| if ok { Ok(()) } else { Err(msg.to_string()) };
        check(!self.device_name.trim().is_empty() && self.device_name.len() <= 64, "Device name must be 1 to 64 characters")?;
        let keys = [&self.open_shortcut, &self.arm_shortcut].map(|s| crate::shortcut::canonical(s));
        check(keys.iter().all(Option::is_some), "A shortcut needs Ctrl, Alt or Super with a letter, a digit or F1 to F12")?;
        check(keys[0] != keys[1], "The two shortcuts must be different")?;
        check(self.grace_secs <= 600, "Grace period must be 600 seconds or less")?;
        check(self.lid_awake_mins <= 10_080, "Time awake with the lid closed must be 10080 minutes or less")?;
        check(self.lock_delay_secs <= 3600, "The delay before locking must be 3600 seconds or less")?;
        check((2..=3600).contains(&self.photo_interval_secs), "The time between pictures must be 2 to 3600 seconds")?;
        check(self.photo_count <= 10_000, "The number of pictures must be 10000 or less")?;
        check((1..=2000).contains(&self.motion_threshold), "Motion threshold must be 1 to 2000")?;
        check(self.volume <= 100, "Volume must be 0 to 100")?;
        check(self.storage_limit_mb <= 1_000_000, "The storage limit must be 1000000 MB or less")?;
        check(!self.custom_sound.contains('/') && self.custom_sound.len() <= 255, "That is not an alarm sound name")?;
        check(self.alarm_start_delay_secs <= 60, "Alarm delay must be 60 seconds or less")?;
        check(self.retention_days <= 3650, "Retention must be 3650 days or less (0 keeps everything)")?;
        check(self.lan_port >= 1024, "Port must be 1024 or higher")?;
        if let Some(p) = &self.camera_path {
            let n = p.strip_prefix("/dev/video").unwrap_or("");
            if cfg!(windows) {
                // A Windows camera is named by its device link.
                check(p.starts_with(r"\\?\") && p.len() <= 512, "That is not a camera")?;
            } else {
                check(!n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()), "Camera must be a /dev/videoN device")?;
            }
        }
        if let Some(u) = &self.relay_url {
            check(u.starts_with("https://") || u.starts_with("http://127.0.0.1") || u.starts_with("http://localhost"), "Relay URL must use https")?;
        }
        let c = &self.custom;
        check(
            self.profile != Profile::Custom || c.keys || c.clicks || c.motion || c.scroll || c.touch || c.device_changes,
            "A custom profile needs at least one trigger",
        )
    }
}
