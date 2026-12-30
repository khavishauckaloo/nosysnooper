use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum CaptureStatus {
    Pending,
    Captured,
    /// A video is still being written.
    Recording,
    Disabled,
    Failed { reason: String },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AlarmStatus {
    Disabled,
    Pending,
    Sounded,
    Cancelled,
    Failed,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum IncidentKind {
    /// Physical interaction while armed.
    Interaction,
    /// Protection was interrupted or degraded. No photo is taken.
    Diagnostic,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Incident {
    pub id: String,
    pub kind: IncidentKind,
    pub at_ms: i64,
    pub device_name: String,
    pub trigger: String,
    /// keyboard, mouse, touchpad, touchscreen, tablet or other.
    #[serde(default)]
    pub source: String,
    pub detail: String,
    pub capture: CaptureStatus,
    /// "photo", "video" or empty when the camera recorded nothing.
    #[serde(default)]
    pub media: String,
    /// Copies in the save folder.
    #[serde(default)]
    pub files: Vec<String>,
    pub alarm: AlarmStatus,
    pub phone_alarm: bool,
    pub repeats: u32,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub acknowledged: bool,
    /// Where `files` are kept.
    #[serde(default)]
    pub folder: String,
    /// How many of `files` are complete and safe to copy.
    #[serde(default)]
    pub done_files: u32,
    /// Seconds from the first picture to the last, or the length of the video.
    #[serde(default)]
    pub media_secs: u32,
    /// When the alarm on this computer started. 0 if it never did.
    #[serde(default)]
    pub alarm_at_ms: i64,
    /// When protection was turned off afterwards. 0 while it is still on.
    #[serde(default)]
    pub disarmed_at_ms: i64,
    /// What went wrong while collecting evidence, in words for the owner.
    #[serde(default)]
    pub problems: Vec<String>,
    /// The owner has not yet dismissed the summary of this session.
    #[serde(default)]
    pub report: bool,
    /// The paired phone this happened to, by device ID. Empty for this computer.
    #[serde(default)]
    pub phone: String,
    /// How many files the phone has of it. `done_files` of them are here.
    #[serde(default)]
    pub expected_files: u32,
    /// Counts the phone's changes, so that a late message cannot undo a newer one.
    #[serde(default)]
    pub revision: u32,
    /// Made by a "Simulate Intruder" test and removed when it ends.
    #[serde(default)]
    pub test: bool,
}
