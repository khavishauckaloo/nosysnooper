//! Local audible alarm. Runs in the daemon, so it keeps sounding when the
//! window is closed. Tones are synthesised; playback uses the desktop's own
//! player so it follows the current output device.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const RATE: u32 = 22_050;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Siren,
    Beep,
    Chime,
}

/// Two seconds of 16-bit mono WAV.
pub fn wav(tone: Tone, volume: u8) -> Vec<u8> {
    let n = RATE * 2;
    let amp = f32::from(volume.min(100)) / 100.0 * 30_000.0;
    let mut phase = 0.0f32;
    let mut out = Vec::with_capacity(44 + n as usize * 2);
    out.extend(b"RIFF");
    out.extend((36 + n * 2).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(RATE.to_le_bytes());
    out.extend((RATE * 2).to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend((n * 2).to_le_bytes());
    for i in 0..n {
        let t = i as f32 / RATE as f32;
        let (freq, gate) = match tone {
            Tone::Siren => (900.0 + 500.0 * (t * std::f32::consts::TAU).sin(), 1.0),
            Tone::Beep => (1500.0, if (t * 4.0).fract() < 0.5 { 1.0 } else { 0.0 }),
            Tone::Chime => (if t.fract() < 0.5 { 880.0 } else { 660.0 }, 1.0 - (t * 2.0).fract()),
        };
        phase += std::f32::consts::TAU * freq / RATE as f32;
        out.extend(((phase.sin() * amp * gate) as i16).to_le_bytes());
    }
    out
}

/// "Protection is active": three short, loud, rising blasts, about a second and
/// a half. Unlike any of the alarm sounds, so the two are never confused.
fn ready_wav() -> Vec<u8> {
    let n = RATE * 3 / 2;
    let mut phase = 0.0f32;
    let mut out = wav(Tone::Beep, 0)[..44].to_vec();
    out[4..8].copy_from_slice(&(36 + n * 2).to_le_bytes());
    out[40..44].copy_from_slice(&(n * 2).to_le_bytes());
    for i in 0..n {
        let at = i as f32 / RATE as f32 * 2.0;
        let (blast, into) = (at as u32, at.fract());
        let freq = [700.0, 950.0, 1250.0][blast.min(2) as usize];
        phase += std::f32::consts::TAU * freq / RATE as f32;
        // A square-edged tone carries further than a pure one; faded so it does not click.
        let tone = (phase.sin() * 3.0).clamp(-1.0, 1.0);
        let fade = (into * 40.0).min((0.8 - into) * 40.0).clamp(0.0, 1.0);
        out.extend(((tone * fade * 30_000.0) as i16).to_le_bytes());
    }
    out
}

fn spawn_player(file: &Path) -> std::io::Result<Child> {
    let mut last = std::io::Error::other("no audio player found");
    for player in ["pw-play", "paplay", "aplay"] {
        match Command::new(player).arg(file).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
            Ok(c) => return Ok(c),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// A file the owner added. aplay is left out: it plays anything but WAV as noise.
fn spawn_custom(file: &Path, volume: u8) -> std::io::Result<Child> {
    let volume = u32::from(volume.min(100));
    let players = [("pw-play", format!("--volume={:.2}", volume as f32 / 100.0)), ("paplay", format!("--volume={}", volume * 65536 / 100))];
    let mut last = std::io::Error::other("no audio player found");
    for (player, level) in players {
        match Command::new(player).arg(level).arg(file).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
            Ok(c) => return Ok(c),
            Err(e) => last = e,
        }
    }
    Err(last)
}

pub struct Alarm {
    stop: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
}

impl Alarm {
    /// Plays the "protection is active" sound once.
    pub fn ready(dir: &Path) -> anyhow::Result<Self> {
        let file = dir.join("active.wav");
        std::fs::write(&file, ready_wav())?;
        let mut child = spawn_player(&file)?;
        let stop = Arc::new(AtomicBool::new(false));
        let active = Arc::new(AtomicBool::new(true));
        let (s, a) = (stop.clone(), active.clone());
        std::thread::spawn(move || {
            while !matches!(child.try_wait(), Ok(Some(_))) {
                if s.load(Ordering::SeqCst) {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            a.store(false, Ordering::SeqCst);
        });
        Ok(Self { stop, active })
    }

    /// Sounds without end until stopped. `delay` gives the owner time to
    /// disarm. `custom` is played instead of the tone, which takes over if the
    /// file will not play. `on_result` gets (sound started, tone took over).
    pub fn start(
        dir: &Path,
        tone: Tone,
        volume: u8,
        mut custom: Option<PathBuf>,
        delay: Duration,
        on_result: impl FnOnce(bool, bool) + Send + 'static,
    ) -> anyhow::Result<Self> {
        let file: PathBuf = dir.join("alarm.wav");
        std::fs::write(&file, wav(tone, volume))?;
        let stop = Arc::new(AtomicBool::new(false));
        let active = Arc::new(AtomicBool::new(true));
        let (s, a) = (stop.clone(), active.clone());
        std::thread::spawn(move || {
            let stopped = || s.load(Ordering::SeqCst);
            let sleep = |d: Duration| {
                let end = Instant::now() + d;
                while Instant::now() < end && !stopped() {
                    std::thread::sleep(Duration::from_millis(50));
                }
                !stopped()
            };
            let mut report = Some(on_result);
            let mut fell_back = false;
            if sleep(delay) {
                while !stopped() {
                    let started = Instant::now();
                    let playing = match &custom {
                        Some(f) => spawn_custom(f, volume),
                        None => spawn_player(&file),
                    };
                    let ok = match playing {
                        Ok(mut child) => loop {
                            if stopped() {
                                let _ = child.kill();
                                let _ = child.wait();
                                break true;
                            }
                            match child.try_wait() {
                                // A player that exits at once with an error made no sound.
                                Ok(Some(st)) => break st.success() || started.elapsed() >= Duration::from_millis(500),
                                // Still playing after a moment counts as sounding.
                                _ => {
                                    if started.elapsed() >= Duration::from_millis(500) {
                                        if let Some(r) = report.take() {
                                            r(true, fell_back);
                                        }
                                    }
                                    std::thread::sleep(Duration::from_millis(50));
                                }
                            }
                        },
                        Err(_) => false,
                    };
                    if stopped() {
                        break;
                    }
                    if !ok && custom.take().is_some() {
                        fell_back = true;
                        continue;
                    }
                    if let Some(r) = report.take() {
                        r(ok, fell_back);
                    }
                    // The output may come back (headphones unplugged, say).
                    if !ok {
                        sleep(Duration::from_secs(2));
                    }
                }
            }
            a.store(false, Ordering::SeqCst);
        });
        Ok(Self { stop, active })
    }

    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::SeqCst)
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.active.store(false, Ordering::SeqCst);
    }
}

impl Drop for Alarm {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_has_correct_length_and_volume() {
        let w = wav(Tone::Siren, 0);
        assert_eq!(w.len(), 44 + RATE as usize * 4);
        assert!(w[44..].iter().all(|b| *b == 0));
        assert!(wav(Tone::Beep, 100)[44..].iter().any(|b| *b != 0));
    }

    #[test]
    fn ready_sound_is_short_and_loud() {
        let w = ready_wav();
        assert_eq!(w.len(), 44 + (RATE as usize * 3 / 2) * 2);
        assert!(w[44..].chunks(2).any(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs() > 25_000));
    }

    #[test]
    fn stopping_during_the_delay_never_plays() {
        let dir = std::env::temp_dir().join(format!("nosysnooper-alarm-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let a = Alarm::start(&dir, Tone::Beep, 1, None, Duration::from_secs(30), move |ok, _| {
            let _ = tx.send(ok);
        })
        .unwrap();
        a.stop();
        assert!(!a.is_active());
        assert!(rx.recv_timeout(Duration::from_millis(500)).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
