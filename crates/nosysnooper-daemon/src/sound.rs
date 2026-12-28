//! The computer's own volume while the alarm sounds: raised to the chosen
//! level, unmuted, moved to the built-in speakers, and put back afterwards.
//! Done through `pactl`, which PipeWire and PulseAudio both answer.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::process::{Command, Stdio};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Saved {
    /// What was the default output before.
    default: String,
    /// The output the alarm uses.
    sink: String,
    port: Option<String>,
    volume: u32,
    muted: bool,
}

fn pactl(args: &[&str]) -> Option<String> {
    let o = Command::new("pactl").args(args).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

fn sinks() -> Option<Vec<Value>> {
    serde_json::from_str(&pactl(&["-f", "json", "list", "sinks"])?).ok()
}

fn name(s: &Value) -> &str {
    s["name"].as_str().unwrap_or("")
}

fn speaker_port(s: &Value) -> Option<&str> {
    s["ports"].as_array()?.iter().filter_map(|p| p["name"].as_str()).find(|n| n.to_ascii_lowercase().contains("speaker"))
}

/// The loudest channel, in percent.
fn volume(s: &Value) -> u32 {
    s["volume"]
        .as_object()
        .into_iter()
        .flat_map(|o| o.values())
        .filter_map(|c| c["value_percent"].as_str()?.trim().trim_end_matches('%').parse().ok())
        .max()
        .unwrap_or(0)
}

/// Remembers how things are. `None` when the sound system cannot be asked.
pub fn read() -> Option<Saved> {
    let all = sinks()?;
    let default = pactl(&["get-default-sink"])?;
    let current = all.iter().find(|s| name(s) == default)?;
    // Built-in speakers, even if something else is the default output.
    let target = speaker_port(current).map(|_| current).or_else(|| all.iter().find(|s| speaker_port(s).is_some())).unwrap_or(current);
    Some(Saved {
        sink: name(target).to_string(),
        port: target["active_port"].as_str().map(String::from),
        volume: volume(target),
        muted: target["mute"].as_bool().unwrap_or(false),
        default,
    })
}

/// Makes the alarm audible. True if something had to be changed.
pub fn enforce(saved: &Saved, level: u8) -> bool {
    let Some(all) = sinks() else { return false };
    let Some(sink) = all.iter().find(|s| name(s) == saved.sink) else { return false };
    let mut changed = false;
    if pactl(&["get-default-sink"]).is_some_and(|d| d != saved.sink) {
        changed |= pactl(&["set-default-sink", &saved.sink]).is_some();
    }
    if let Some(port) = speaker_port(sink) {
        if sink["active_port"].as_str() != Some(port) {
            changed |= pactl(&["set-sink-port", &saved.sink, port]).is_some();
        }
    }
    if sink["mute"].as_bool() == Some(true) {
        changed |= pactl(&["set-sink-mute", &saved.sink, "0"]).is_some();
    }
    if volume(sink) != u32::from(level) {
        changed |= pactl(&["set-sink-volume", &saved.sink, &format!("{level}%")]).is_some();
    }
    changed
}

/// Mutes the output, for the test that proves the alarm gets through.
pub fn mute() -> bool {
    read().is_some_and(|s| pactl(&["set-sink-mute", &s.sink, "1"]).is_some())
}

pub fn restore(saved: &Saved) {
    if let Some(port) = &saved.port {
        pactl(&["set-sink-port", &saved.sink, port]);
    }
    pactl(&["set-sink-volume", &saved.sink, &format!("{}%", saved.volume)]);
    pactl(&["set-sink-mute", &saved.sink, if saved.muted { "1" } else { "0" }]);
    pactl(&["set-default-sink", &saved.default]);
}
