//! Playback on the speakers, or the default output when none is found by name. MP3, WAV, OGG and FLAC are decoded here, as
//! Windows has no command line player.

use rodio::cpal::traits::{DeviceTrait, HostTrait};
use rodio::{cpal, Decoder, OutputStream, OutputStreamHandle, Sink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

/// A sound that is playing, on a thread of its own.
pub struct Player {
    stop: Arc<AtomicBool>,
    done: mpsc::Receiver<bool>,
    result: Option<bool>,
}

impl Player {
    /// `None` while it plays, then whether it played without an error.
    pub fn finished(&mut self) -> Option<bool> {
        if self.result.is_none() {
            self.result = match self.done.try_recv() {
                Ok(clean) => Some(clean),
                Err(mpsc::TryRecvError::Disconnected) => Some(false),
                Err(mpsc::TryRecvError::Empty) => None,
            };
        }
        self.result
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.done.recv_timeout(Duration::from_secs(1));
    }
}

/// Headphones are often the default, and an alarm there is not heard.
fn output() -> Result<(OutputStream, OutputStreamHandle), String> {
    let speakers = cpal::default_host().output_devices().ok().and_then(|mut all| {
        all.find(|d| d.name().is_ok_and(|n| n.to_lowercase().contains("speaker")))
    });
    speakers
        .and_then(|d| OutputStream::try_from_device(&d).ok())
        .map_or_else(|| OutputStream::try_default().map_err(|e| e.to_string()), Ok)
}

fn play(file: PathBuf, volume: f32) -> std::io::Result<Player> {
    let stop = Arc::new(AtomicBool::new(false));
    let (started, starting) = mpsc::channel();
    let (finished, done) = mpsc::channel();
    let stopping = stop.clone();
    std::thread::spawn(move || {
        let open = || -> Result<(OutputStream, Sink), String> {
            let (stream, handle) = output()?;
            let sink = Sink::try_new(&handle).map_err(|e| e.to_string())?;
            let data = std::io::BufReader::new(std::fs::File::open(&file).map_err(|e| e.to_string())?);
            sink.set_volume(volume);
            sink.append(Decoder::new(data).map_err(|e| e.to_string())?);
            Ok((stream, sink))
        };
        match open() {
            Ok((_stream, sink)) => {
                let _ = started.send(Ok(()));
                while !sink.empty() && !stopping.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(30));
                }
                sink.stop();
                let _ = finished.send(true);
            }
            Err(e) => {
                let _ = started.send(Err(e));
            }
        }
    });
    match starting.recv() {
        Ok(Ok(())) => Ok(Player { stop, done, result: None }),
        Ok(Err(e)) => Err(std::io::Error::other(e)),
        Err(_) => Err(std::io::Error::other("the sound could not be started")),
    }
}

/// A sound NosySnooper made, whose volume is already set in the file.
pub fn spawn_player(file: &Path) -> std::io::Result<Player> {
    play(file.into(), 1.0)
}

/// A file the owner added.
pub fn spawn_custom(file: &Path, volume: u8) -> std::io::Result<Player> {
    play(file.into(), f32::from(volume.min(100)) / 100.0)
}
