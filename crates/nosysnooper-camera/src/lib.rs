//! Still photographs and video. The device is open only while a picture is
//! taken or a video is being recorded. No sound is recorded.

pub mod avi;
pub mod view;

use nosysnooper_core::Quality;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(not(target_os = "linux"))]
compile_error!("NosySnooper is not yet available for this operating system.");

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

fn size(quality: Quality) -> (u32, u32, u8) {
    match quality {
        Quality::Low => (640, 480, 70),
        Quality::Medium => (1280, 720, 82),
        Quality::High => (1920, 1080, 92),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_yuyv() {
        let jpg = yuyv_to_jpeg(&[128u8; 16 * 16 * 2], 16, 16, 80).unwrap();
        assert!(jpg.starts_with(&[0xFF, 0xD8]));
        assert!(yuyv_to_jpeg(&[0; 10], 16, 16, 80).is_err());
    }
}
