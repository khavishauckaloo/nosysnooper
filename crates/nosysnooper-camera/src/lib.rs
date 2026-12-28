//! Still photographs and video through V4L2. The device is open only while a
//! picture is taken or a video is being recorded. No sound is recorded.

pub mod avi;
pub mod view;

use nosysnooper_core::Quality;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use v4l::buffer::Type;
use v4l::io::{mmap::Stream, traits::CaptureStream};
use v4l::video::Capture;
use v4l::{Device, FourCC};

/// Frames thrown away so exposure can settle.
const WARMUP: usize = 8;

#[derive(Debug, Clone, PartialEq)]
pub enum CameraError {
    Missing,
    Busy,
    Denied,
    Other(String),
}

impl std::fmt::Display for CameraError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing => f.write_str("No camera found"),
            Self::Busy => f.write_str("Camera is in use by another application"),
            Self::Denied => f.write_str("No permission to use the camera"),
            Self::Other(e) => write!(f, "Camera error: {e}"),
        }
    }
}

impl From<std::io::Error> for CameraError {
    fn from(e: std::io::Error) -> Self {
        match e.raw_os_error() {
            Some(libc::EBUSY) => Self::Busy,
            Some(libc::EACCES | libc::EPERM) => Self::Denied,
            Some(libc::ENOENT | libc::ENODEV | libc::ENXIO) => Self::Missing,
            _ => Self::Other(e.to_string()),
        }
    }
}

/// The configured camera, or the lowest numbered node that can capture video.
pub fn find(configured: Option<&str>) -> Result<String, CameraError> {
    if let Some(p) = configured {
        return if std::path::Path::new(p).exists() { Ok(p.into()) } else { Err(CameraError::Missing) };
    }
    list().into_iter().next().map(|c| c.0).ok_or(CameraError::Missing)
}

/// (path, name) of every capture device.
pub fn list() -> Vec<(String, String)> {
    let mut found: Vec<(usize, String, String)> = v4l::context::enum_devices()
        .into_iter()
        .filter_map(|n| {
            let path = n.path().to_string_lossy().into_owned();
            let caps = Device::with_path(&path).ok()?.query_caps().ok()?;
            caps.capabilities
                .contains(v4l::capability::Flags::VIDEO_CAPTURE)
                .then(|| (n.index(), path, tidy_name(&caps.card)))
        })
        .collect();
    // Metadata nodes advertise capture too; they offer no formats.
    found.retain(|(_, p, _)| Device::with_path(p).and_then(|d| d.enum_formats()).is_ok_and(|f| !f.is_empty()));
    found.sort();
    found.into_iter().map(|(_, p, n)| (p, n)).collect()
}

/// The kernel cuts long names at 31 bytes, and webcams often repeat theirs:
/// "HP True Vision HD Camera: HP Tr".
fn tidy_name(name: &str) -> String {
    match name.split_once(": ") {
        Some((first, again)) if first.starts_with(again) => first.to_string(),
        _ => name.to_string(),
    }
}

/// Whether another program holds the camera. Nothing is streamed or captured.
pub fn is_busy(path: &str) -> bool {
    let Ok(dev) = Device::with_path(path) else { return false };
    let result = Stream::with_buffers(&dev, Type::VideoCapture, 1).map(drop);
    matches!(result.map_err(CameraError::from), Err(CameraError::Busy))
}

fn size(quality: Quality) -> (u32, u32, u8) {
    match quality {
        Quality::Low => (640, 480, 70),
        Quality::Medium => (1280, 720, 82),
        Quality::High => (1920, 1080, 92),
    }
}

/// Opens the camera and asks for the wanted size, preferring its own JPEG.
fn open(path: &str, quality: Quality) -> Result<(Device, v4l::Format), CameraError> {
    let (w, h, _) = size(quality);
    let dev = Device::with_path(path)?;
    let mjpg = FourCC::new(b"MJPG");
    let yuyv = FourCC::new(b"YUYV");
    let offered = dev.enum_formats()?;
    let want = if offered.iter().any(|f| f.fourcc == mjpg) { mjpg } else { yuyv };
    let mut fmt = dev.format()?;
    fmt.width = w;
    fmt.height = h;
    fmt.fourcc = want;
    let fmt = dev.set_format(&fmt)?;
    Ok((dev, fmt))
}

fn jpeg_frame(data: &[u8], fmt: &v4l::Format, quality: u8) -> Result<Vec<u8>, CameraError> {
    if fmt.fourcc == FourCC::new(b"MJPG") {
        if data.starts_with(&[0xFF, 0xD8]) {
            Ok(data.to_vec())
        } else {
            Err(CameraError::Other("camera returned a damaged frame".into()))
        }
    } else if fmt.fourcc == FourCC::new(b"YUYV") {
        yuyv_to_jpeg(data, fmt.width, fmt.height, quality)
    } else {
        Err(CameraError::Other(format!("unsupported pixel format {}", fmt.fourcc)))
    }
}

/// Feeds JPEG frames to `sink`, at most `fps` a second, until it returns false
/// or `stop` is set.
pub fn record(
    path: &str,
    quality: Quality,
    fps: u32,
    stop: &AtomicBool,
    mut sink: impl FnMut(&[u8], u32, u32) -> bool,
) -> Result<(), CameraError> {
    let (dev, fmt) = open(path, quality)?;
    let q = size(quality).2;
    let mut stream = Stream::with_buffers(&dev, Type::VideoCapture, 4)?;
    stream.set_timeout(Duration::from_secs(3));
    let step = Duration::from_secs(1) / fps.max(1);
    let mut seen = 0;
    let mut due = Instant::now();
    while !stop.load(Ordering::SeqCst) {
        let (data, meta) = stream.next()?;
        let data = &data[..(meta.bytesused as usize).min(data.len())];
        if data.is_empty() {
            continue;
        }
        seen += 1;
        // Let exposure settle, then keep an even pace.
        if seen <= WARMUP / 2 || Instant::now() < due {
            continue;
        }
        due = (due + step).max(Instant::now());
        // A single damaged frame must not end the recording.
        let Ok(jpg) = jpeg_frame(data, &fmt, q) else { continue };
        if !sink(&jpg, fmt.width, fmt.height) {
            break;
        }
    }
    Ok(())
}

/// Captures one JPEG.
pub fn capture(path: &str, quality: Quality) -> Result<Vec<u8>, CameraError> {
    let q = size(quality).2;
    let (dev, fmt) = open(path, quality)?;
    let mut stream = Stream::with_buffers(&dev, Type::VideoCapture, 4)?;
    stream.set_timeout(Duration::from_secs(3));
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut good = 0;
    loop {
        let (data, meta) = stream.next()?;
        let data = &data[..(meta.bytesused as usize).min(data.len())];
        if !data.is_empty() {
            good += 1;
        }
        if good > WARMUP || (good > 0 && Instant::now() > deadline) {
            return jpeg_frame(data, &fmt, q);
        }
        if Instant::now() > deadline {
            return Err(CameraError::Other("camera produced no picture".into()));
        }
    }
}

fn yuyv_to_jpeg(data: &[u8], width: u32, height: u32, quality: u8) -> Result<Vec<u8>, CameraError> {
    let pixels = width as usize * height as usize;
    if width > u16::MAX.into() || height > u16::MAX.into() || data.len() < pixels * 2 {
        return Err(CameraError::Other("camera returned a short frame".into()));
    }
    let mut ycbcr = Vec::with_capacity(pixels * 3);
    for p in data[..pixels * 2].as_chunks::<4>().0 {
        ycbcr.extend_from_slice(&[p[0], p[1], p[3], p[2], p[1], p[3]]);
    }
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, quality)
        .encode(&ycbcr, width as u16, height as u16, jpeg_encoder::ColorType::Ycbcr)
        .map_err(|e| CameraError::Other(e.to_string()))?;
    Ok(out)
}

/// Briefly starts streaming to learn whether the camera is free. The camera
/// light will blink.
pub fn probe(path: &str) -> Result<(), CameraError> {
    let dev = Device::with_path(path)?;
    let mut stream = Stream::with_buffers(&dev, Type::VideoCapture, 1)?;
    stream.set_timeout(Duration::from_secs(3));
    stream.next()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_and_missing_are_told_apart() {
        assert_eq!(CameraError::from(std::io::Error::from_raw_os_error(libc::EBUSY)), CameraError::Busy);
        assert_eq!(CameraError::from(std::io::Error::from_raw_os_error(libc::ENOENT)), CameraError::Missing);
        assert_eq!(capture("/dev/video250", Quality::Low), Err(CameraError::Missing));
    }

    #[test]
    fn repeated_camera_names_are_shortened() {
        assert_eq!(tidy_name("HP True Vision HD Camera: HP Tr"), "HP True Vision HD Camera");
        assert_eq!(tidy_name("USB Camera: front"), "USB Camera: front");
    }

    #[test]
    fn converts_yuyv() {
        let jpg = yuyv_to_jpeg(&[128u8; 16 * 16 * 2], 16, 16, 80).unwrap();
        assert!(jpg.starts_with(&[0xFF, 0xD8]));
        assert!(yuyv_to_jpeg(&[0; 10], 16, 16, 80).is_err());
    }
}
