//! Playback through the desktop's own player, so it follows the current
//! output device.

use std::path::Path;
use std::process::{Child, Command, Stdio};

/// A sound that is playing.
pub struct Player(Child);

impl Player {
    /// `None` while it plays, then whether it played without an error.
    pub fn finished(&mut self) -> Option<bool> {
        self.0.try_wait().ok().flatten().map(|status| status.success())
    }

    pub fn stop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub fn spawn_player(file: &Path) -> std::io::Result<Player> {
    let mut last = std::io::Error::other("no audio player found");
    for player in ["pw-play", "paplay", "aplay"] {
        match Command::new(player).arg(file).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
            Ok(c) => return Ok(Player(c)),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// A file the owner added. aplay is left out: it plays anything but WAV as noise.
pub fn spawn_custom(file: &Path, volume: u8) -> std::io::Result<Player> {
    let volume = u32::from(volume.min(100));
    let players = [("pw-play", format!("--volume={:.2}", volume as f32 / 100.0)), ("paplay", format!("--volume={}", volume * 65536 / 100))];
    let mut last = std::io::Error::other("no audio player found");
    for (player, level) in players {
        match Command::new(player).arg(level).arg(file).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
            Ok(c) => return Ok(Player(c)),
            Err(e) => last = e,
        }
    }
    Err(last)
}
