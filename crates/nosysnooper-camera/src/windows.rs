//! Cameras through Media Foundation. A camera is named by its device link.

use super::{size, CameraError};
use nosysnooper_core::Quality;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::core::{GUID, HRESULT, PWSTR};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED};

/// Frames thrown away so exposure can settle.
const WARMUP: usize = 8;
const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

// Results Windows gives when a camera cannot be had.
const ACCESS_DENIED: HRESULT = HRESULT(0x8007_0005_u32 as i32);
const PREEMPTED: HRESULT = HRESULT(0xC00D_3EA3_u32 as i32);
const LOCKED_DOWN: HRESULT = HRESULT(0xC00D_3704_u32 as i32);
const IN_USE: HRESULT = HRESULT(0x8007_0020_u32 as i32);

impl From<windows::core::Error> for CameraError {
    fn from(e: windows::core::Error) -> Self {
        match e.code() {
            ACCESS_DENIED => Self::Denied,
            PREEMPTED | LOCKED_DOWN | IN_USE => Self::Busy,
            code if code == MF_E_NOT_FOUND => Self::Missing,
            _ => Self::Other(e.message()),
        }
    }
}

/// COM and Media Foundation, ready on this thread.
fn start() -> Result<(), CameraError> {
    // SAFETY: both may be called again on a thread that already did.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
    }
    Ok(())
}

fn text(device: &IMFActivate, key: &GUID) -> Option<String> {
    let (mut value, mut length) = (PWSTR::null(), 0u32);
    // SAFETY: the string is copied and then freed with the allocator that made it.
    unsafe {
        device.GetAllocatedString(key, &mut value, &mut length).ok()?;
        let text = value.to_string().ok();
        CoTaskMemFree(Some(value.0 as *const _));
        text
    }
}

fn devices() -> Result<Vec<(String, String, IMFActivate)>, CameraError> {
    start()?;
    // SAFETY: the array returned is read once, its entries taken, then freed.
    unsafe {
        let mut attributes = None;
        MFCreateAttributes(&mut attributes, 1)?;
        let attributes = attributes.ok_or(CameraError::Missing)?;
        attributes.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID)?;
        let mut list: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        MFEnumDeviceSources(&attributes, &mut list, &mut count)?;
        let mut found = Vec::new();
        for i in 0..count as usize {
            if let Some(device) = std::ptr::read(list.add(i)) {
                let link = text(&device, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK);
                let name = text(&device, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME).unwrap_or_else(|| "Camera".into());
                if let Some(link) = link {
                    found.push((link, name, device));
                }
            }
        }
        CoTaskMemFree(Some(list as *const _));
        Ok(found)
    }
}

/// (identity, name) of every camera.
pub fn list() -> Vec<(String, String)> {
    devices().map(|d| d.into_iter().map(|(link, name, _)| (link, name)).collect()).unwrap_or_default()
}

/// The configured camera, or the first one Windows lists.
pub fn find(configured: Option<&str>) -> Result<String, CameraError> {
    let all = list();
    match configured {
        Some(wanted) => all.into_iter().find(|c| c.0.eq_ignore_ascii_case(wanted)),
        None => all.into_iter().next(),
    }
    .map(|c| c.0)
    .ok_or(CameraError::Missing)
}

/// An open camera that hands out pictures as blue, green, red, unused.
struct Open {
    source: IMFMediaSource,
    reader: IMFSourceReader,
    width: u32,
    height: u32,
}

impl Open {
    fn new(path: &str, quality: Quality) -> Result<Self, CameraError> {
        let device = devices()?.into_iter().find(|d| d.0.eq_ignore_ascii_case(path)).ok_or(CameraError::Missing)?.2;
        let (want_w, want_h, _) = size(quality);
        // SAFETY: COM calls on objects owned here.
        unsafe {
            let source: IMFMediaSource = device.ActivateObject()?;
            let mut attributes = None;
            MFCreateAttributes(&mut attributes, 1)?;
            let attributes = attributes.ok_or(CameraError::Missing)?;
            attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
            let reader = MFCreateSourceReaderFromMediaSource(&source, &attributes)?;

            // The camera's own size closest to the one wanted.
            let mut best: Option<(u64, IMFMediaType)> = None;
            for i in 0.. {
                let Ok(kind) = reader.GetNativeMediaType(VIDEO, i) else { break };
                let Ok(dims) = kind.GetUINT64(&MF_MT_FRAME_SIZE) else { continue };
                let off = |a: u64, b: u32| a.abs_diff(u64::from(b));
                let distance = off(dims >> 32, want_w) + off(dims & 0xFFFF_FFFF, want_h);
                if best.as_ref().is_none_or(|(d, _)| distance < *d) {
                    best = Some((distance, kind));
                }
            }
            let native = best.ok_or(CameraError::Missing)?.1;
            reader.SetCurrentMediaType(VIDEO, None, &native)?;
            let out = MFCreateMediaType()?;
            out.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            out.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            reader.SetCurrentMediaType(VIDEO, None, &out)?;
            let dims = reader.GetCurrentMediaType(VIDEO)?.GetUINT64(&MF_MT_FRAME_SIZE)?;
            Ok(Self { source, reader, width: (dims >> 32) as u32, height: dims as u32 })
        }
    }

    /// The next picture, or nothing if the camera had none this time.
    fn frame(&self) -> Result<Option<Vec<u8>>, CameraError> {
        // SAFETY: the buffer is only read between Lock and Unlock.
        unsafe {
            let (mut flags, mut sample) = (0u32, None);
            self.reader.ReadSample(VIDEO, 0, None, Some(&mut flags), None, Some(&mut sample))?;
            if flags & (MF_SOURCE_READERF_ERROR.0 as u32 | MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                return Err(CameraError::Other("the camera stopped".into()));
            }
            let Some(sample) = sample else { return Ok(None) };
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut data, mut length) = (std::ptr::null_mut(), 0u32);
            buffer.Lock(&mut data, None, Some(&mut length))?;
            let bytes = std::slice::from_raw_parts(data, length as usize).to_vec();
            buffer.Unlock()?;
            Ok(Some(bytes))
        }
    }

    fn jpeg(&self, bgra: &[u8], quality: u8) -> Result<Vec<u8>, CameraError> {
        let needed = self.width as usize * self.height as usize * 4;
        if self.width > u16::MAX.into() || self.height > u16::MAX.into() || bgra.len() < needed {
            return Err(CameraError::Other("camera returned a short frame".into()));
        }
        let mut out = Vec::new();
        jpeg_encoder::Encoder::new(&mut out, quality)
            .encode(&bgra[..needed], self.width as u16, self.height as u16, jpeg_encoder::ColorType::Bgra)
            .map_err(|e| CameraError::Other(e.to_string()))?;
        Ok(out)
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: releases the camera, so its light goes out.
        let _ = unsafe { self.source.Shutdown() };
    }
}

/// Whether another program holds the camera. Nothing is kept.
pub fn is_busy(path: &str) -> bool {
    matches!(probe(path), Err(CameraError::Busy))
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
    let camera = Open::new(path, quality)?;
    let q = size(quality).2;
    let step = Duration::from_secs(1) / fps.max(1);
    let mut seen = 0;
    let mut due = Instant::now();
    while !stop.load(Ordering::SeqCst) {
        let Some(data) = camera.frame()? else { continue };
        seen += 1;
        if seen <= WARMUP / 2 || Instant::now() < due {
            continue;
        }
        due = (due + step).max(Instant::now());
        let Ok(jpg) = camera.jpeg(&data, q) else { continue };
        if !sink(&jpg, camera.width, camera.height) {
            break;
        }
    }
    Ok(())
}

/// Captures one JPEG.
pub fn capture(path: &str, quality: Quality) -> Result<Vec<u8>, CameraError> {
    let camera = Open::new(path, quality)?;
    let q = size(quality).2;
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut good = 0;
    loop {
        if let Some(data) = camera.frame()? {
            good += 1;
            if good > WARMUP || Instant::now() > deadline {
                return camera.jpeg(&data, q);
            }
        }
        if Instant::now() > deadline {
            return Err(CameraError::Other("camera produced no picture".into()));
        }
    }
}

/// Briefly starts the camera to learn whether it is free.
pub fn probe(path: &str) -> Result<(), CameraError> {
    let camera = Open::new(path, Quality::Low)?;
    let deadline = Instant::now() + Duration::from_secs(3);
    while camera.frame()?.is_none() {
        if Instant::now() > deadline {
            return Err(CameraError::Other("camera produced no picture".into()));
        }
    }
    Ok(())
}
