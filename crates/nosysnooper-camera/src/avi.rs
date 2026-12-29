//! A Motion JPEG AVI writer: each camera frame is stored as it is, so nothing
//! is re-encoded and common video players open the result.

use std::fs::{File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::{Duration, Instant};

/// Where the frame data list begins.
const MOVI: u64 = 212;
/// How often the header is brought up to date, so a recording cut short by a
/// power loss still plays.
const SYNC: Duration = Duration::from_secs(2);

pub struct AviWriter {
    file: File,
    width: u32,
    height: u32,
    /// (offset from the `movi` tag, length) of every frame.
    index: Vec<(u32, u32)>,
    largest: u32,
    end: u64,
    started: Instant,
    synced: Instant,
    fps: u32,
}

impl AviWriter {
    pub fn create(path: &Path, width: u32, height: u32, fps: u32) -> io::Result<Self> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = options.open(path)?;
        let now = Instant::now();
        let mut w = Self { file, width, height, index: Vec::new(), largest: 0, end: MOVI + 12, started: now, synced: now, fps: fps.max(1) };
        let header = w.header(0, w.fps * 1000);
        w.file.write_all(&header)?;
        Ok(w)
    }

    pub fn bytes(&self) -> u64 {
        self.end
    }

    pub fn frame(&mut self, jpeg: &[u8]) -> io::Result<()> {
        if self.index.is_empty() {
            self.started = Instant::now();
        }
        let len = jpeg.len() as u32;
        self.file.seek(SeekFrom::Start(self.end))?;
        self.file.write_all(b"00dc")?;
        self.file.write_all(&len.to_le_bytes())?;
        self.file.write_all(jpeg)?;
        if len % 2 == 1 {
            self.file.write_all(&[0])?;
        }
        self.index.push(((self.end - MOVI - 8) as u32, len));
        self.largest = self.largest.max(len);
        self.end += 8 + u64::from(len + len % 2);
        if self.synced.elapsed() >= SYNC {
            self.synced = Instant::now();
            self.patch(0)?;
        }
        Ok(())
    }

    /// Frames per thousand seconds as they really arrived, so playback takes as
    /// long as the recording did.
    fn rate(&self) -> u32 {
        let secs = self.started.elapsed().as_secs_f64();
        if self.index.len() < 2 || secs <= 0.0 {
            return self.fps * 1000;
        }
        (((self.index.len() - 1) as f64 / secs) * 1000.0).clamp(100.0, 60_000.0) as u32
    }

    fn patch(&mut self, index_bytes: u64) -> io::Result<()> {
        let header = self.header(index_bytes, self.rate());
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(&header)
    }

    fn header(&self, index_bytes: u64, rate: u32) -> Vec<u8> {
        let frames = self.index.len() as u32;
        let mut h = Vec::with_capacity(MOVI as usize + 12);
        let tag = |h: &mut Vec<u8>, t: &[u8]| h.extend_from_slice(t);
        let num = |h: &mut Vec<u8>, n: u32| h.extend_from_slice(&n.to_le_bytes());
        tag(&mut h, b"RIFF");
        num(&mut h, (self.end + index_bytes - 8) as u32);
        tag(&mut h, b"AVI LIST");
        num(&mut h, 192);
        tag(&mut h, b"hdrlavih");
        num(&mut h, 56);
        // microseconds per frame, max rate, padding, flags (has index), frames,
        // initial frames, streams, buffer, width, height, reserved
        for n in [(1_000_000_000 / u64::from(rate.max(1))) as u32, 0, 0, 0x10, frames, 0, 1, self.largest, self.width, self.height, 0, 0, 0, 0] {
            num(&mut h, n);
        }
        tag(&mut h, b"LIST");
        num(&mut h, 116);
        tag(&mut h, b"strlstrh");
        num(&mut h, 56);
        tag(&mut h, b"vidsMJPG");
        // flags, priority/language, initial frames, scale, rate, start, length,
        // buffer, quality, sample size
        for n in [0, 0, 0, 1000, rate, 0, frames, self.largest, u32::MAX, 0] {
            num(&mut h, n);
        }
        num(&mut h, 0);
        num(&mut h, (self.height << 16) | (self.width & 0xffff));
        tag(&mut h, b"strf");
        num(&mut h, 40);
        num(&mut h, 40);
        num(&mut h, self.width);
        num(&mut h, self.height);
        num(&mut h, 1 | (24 << 16));
        tag(&mut h, b"MJPG");
        for n in [self.width * self.height * 3, 0, 0, 0, 0] {
            num(&mut h, n);
        }
        tag(&mut h, b"LIST");
        num(&mut h, (self.end - MOVI - 8) as u32);
        tag(&mut h, b"movi");
        h
    }

    /// Writes the index and the final header.
    pub fn finish(mut self) -> io::Result<()> {
        let mut idx = Vec::with_capacity(8 + self.index.len() * 16);
        idx.extend_from_slice(b"idx1");
        idx.extend_from_slice(&((self.index.len() * 16) as u32).to_le_bytes());
        for (offset, len) in &self.index {
            idx.extend_from_slice(b"00dc");
            // Every JPEG frame stands alone.
            for n in [0x10, *offset, *len] {
                idx.extend_from_slice(&n.to_le_bytes());
            }
        }
        self.file.seek(SeekFrom::Start(self.end))?;
        self.file.write_all(&idx)?;
        self.patch(idx.len() as u64)?;
        self.file.sync_all()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_index_match_the_frames() {
        let path = std::env::temp_dir().join(format!("avi-{}.avi", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut w = AviWriter::create(&path, 64, 48, 10).unwrap();
        w.frame(&[1; 11]).unwrap();
        w.frame(&[2; 20]).unwrap();
        w.finish().unwrap();
        let d = std::fs::read(&path).unwrap();
        let at = |o: usize| u32::from_le_bytes(d[o..o + 4].try_into().unwrap());
        assert_eq!(&d[0..4], b"RIFF");
        assert_eq!(at(4) as usize, d.len() - 8);
        assert_eq!(&d[212..216], b"LIST");
        assert_eq!(&d[220..228], b"movi00dc");
        assert_eq!(at(228), 11);
        let idx = d.len() - 8 - 32;
        assert_eq!(&d[idx..idx + 4], b"idx1");
        // Each index entry points at its chunk, counted from the `movi` tag.
        assert_eq!(&d[220 + at(idx + 16) as usize..][..4], b"00dc");
        assert_eq!(&d[220 + at(idx + 32) as usize..][..4], b"00dc");
        std::fs::remove_file(path).unwrap();
    }
}
