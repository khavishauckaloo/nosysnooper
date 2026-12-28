//! `NosySnooper/Photos` and `NosySnooper/Videos` in the home folder. These copies are
//! ordinary files, so they can be opened and shared like any other.

use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

pub const APP_FOLDER: &str = "NosySnooper";
pub const PHOTOS: &str = "Photos";
pub const VIDEOS: &str = "Videos";
/// The owner's own alarm sounds. The built-in ones are generated, never stored here.
pub const SOUNDS: &str = "Custom Alarms";
pub const SOUND_TYPES: [&str; 4] = ["mp3", "wav", "ogg", "flac"];
pub const SOUND_MAX_BYTES: u64 = 20 * 1024 * 1024;

#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Photo,
    Video,
}

impl Kind {
    fn folder(self) -> &'static str {
        match self {
            Kind::Photo => PHOTOS,
            Kind::Video => VIDEOS,
        }
    }
}

pub fn root() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/tmp".into()).join(APP_FOLDER)
}

/// Creates the folder and its subfolders, and checks they can be written to.
pub fn prepare() -> Result<PathBuf, String> {
    let root = root();
    for sub in [PHOTOS, VIDEOS, SOUNDS] {
        let dir = root.join(sub);
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
        let test = dir.join(".write-test");
        std::fs::write(&test, b"").map_err(|e| format!("Cannot write to {}: {e}", dir.display()))?;
        let _ = std::fs::remove_file(test);
    }
    Ok(root)
}

pub fn stamp(ms: i64) -> String {
    let secs = (ms / 1000) as libc::time_t;
    // SAFETY: both pointers are valid for the duration of the call.
    let t = unsafe {
        let mut t: libc::tm = std::mem::zeroed();
        libc::localtime_r(&secs, &mut t);
        t
    };
    format!("{:04}-{:02}-{:02}_{:02}-{:02}-{:02}", t.tm_year + 1900, t.tm_mon + 1, t.tm_mday, t.tm_hour, t.tm_min, t.tm_sec)
}

/// `name`, or `name_2` and so on if it is taken.
fn unused(dir: &Path, stem: &str, ext: &str) -> Result<PathBuf, String> {
    (1..100_000)
        .map(|n| if n == 1 { format!("{stem}{ext}") } else { format!("{stem}_{n}{ext}") })
        .map(|name| dir.join(name))
        .find(|p| !p.exists())
        .ok_or_else(|| "Too many files with the same name".into())
}

/// A new folder for one incident's pictures or video parts, named after when it began.
pub fn new_folder(kind: Kind, at_ms: i64) -> Result<PathBuf, String> {
    let dir = unused(&prepare()?.join(kind.folder()), &stamp(at_ms), "")?;
    std::fs::DirBuilder::new().mode(0o700).create(&dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    Ok(dir)
}

pub fn new_file_in(dir: &Path, ext: &str, at_ms: i64) -> Result<PathBuf, String> {
    unused(dir, &stamp(at_ms), &format!(".{ext}"))
}

pub fn write_photo(dir: &Path, at_ms: i64, jpeg: &[u8]) -> Result<PathBuf, String> {
    let path = new_file_in(dir, "jpg", at_ms)?;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .and_then(|mut f| f.write_all(jpeg))
        .map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    Ok(path)
}

fn size_of(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => size_of(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
}

/// What photos and videos take up.
pub fn used_bytes() -> u64 {
    size_of(&root().join(PHOTOS)) + size_of(&root().join(VIDEOS))
}

/// Removes an incident's own folder once nothing is left in it.
pub fn tidy(folder: &str) {
    let dir = Path::new(folder);
    if dir.parent().is_some_and(|p| p == root().join(PHOTOS) || p == root().join(VIDEOS)) {
        // Fails, as it should, if anything is still inside.
        let _ = std::fs::remove_dir(dir);
    }
}

// ---- alarm sounds ----

pub fn sounds_dir() -> Result<PathBuf, String> {
    Ok(prepare()?.join(SOUNDS))
}

/// The extension, if it is a kind of sound that can be played.
fn sound_type(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    SOUND_TYPES.into_iter().find(|t| *t == ext)
}

/// A sound in the folder by its file name.
pub fn sound_path(name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.contains('/') || name.starts_with('.') {
        return None;
    }
    let path = root().join(SOUNDS).join(name);
    (sound_type(&path).is_some() && path.metadata().is_ok_and(|m| m.is_file() && m.len() <= SOUND_MAX_BYTES)).then_some(path)
}

pub fn sounds() -> Vec<String> {
    let mut list: Vec<String> = std::fs::read_dir(root().join(SOUNDS))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| sound_path(n).is_some())
        .collect();
    list.sort_by_key(|n| n.to_lowercase());
    list
}

/// Whether the file starts like the kind of sound its name says it is.
fn looks_right(kind: &str, head: &[u8]) -> bool {
    match kind {
        "wav" => head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WAVE",
        "ogg" => head.starts_with(b"OggS"),
        "flac" => head.starts_with(b"fLaC"),
        "mp3" => head.starts_with(b"ID3") || head.len() >= 2 && head[0] == 0xff && head[1] & 0xe0 == 0xe0,
        _ => false,
    }
}

/// Copies a sound into the folder and returns the name it was given.
pub fn add_sound(from: &Path) -> Result<String, String> {
    let shown = from.file_name().and_then(|n| n.to_str()).ok_or("That file has no usable name.")?;
    let kind = sound_type(from).ok_or_else(|| format!("{shown} was not added: choose an MP3, WAV, OGG or FLAC file."))?;
    let meta = from.metadata().map_err(|e| format!("{shown} could not be read: {e}"))?;
    if !meta.is_file() || meta.len() == 0 {
        return Err(format!("{shown} was not added: it is empty or not a file."));
    }
    if meta.len() > SOUND_MAX_BYTES {
        return Err(format!("{shown} was not added: it is larger than 20 MB."));
    }
    let data = std::fs::read(from).map_err(|e| format!("{shown} could not be read: {e}"))?;
    if !looks_right(kind, &data) {
        return Err(format!("{shown} was not added: it is not a real {} file.", kind.to_uppercase()));
    }
    let stem: String = from.file_stem().and_then(|s| s.to_str()).unwrap_or("alarm").chars().filter(|c| !c.is_control()).take(80).collect();
    let path = unused(&sounds_dir()?, stem.trim_start_matches('.'), &format!(".{kind}"))?;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .and_then(|mut f| f.write_all(&data))
        .map_err(|e| format!("{shown} could not be saved: {e}"))?;
    Ok(path.file_name().and_then(|n| n.to_str()).unwrap_or(shown).to_string())
}

/// Free space where `path` is, in bytes.
pub fn free_bytes(path: &Path) -> Option<u64> {
    let c = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).ok()?;
    // SAFETY: a valid C string and a zeroed struct to fill in.
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        (libc::statvfs(c.as_ptr(), &mut s) == 0).then(|| s.f_bavail as u64 * s.f_frsize as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evidence_folders_and_sounds() {
        let base = std::env::temp_dir().join(format!("media-{}", std::process::id()));
        std::env::set_var("HOME", &base);
        let photos = base.join("NosySnooper/Photos");
        prepare().unwrap();
        let one = write_photo(&photos, 1_700_000_000_000, b"x").unwrap();
        let two = write_photo(&photos, 1_700_000_000_000, b"y").unwrap();
        assert!(two.to_str().unwrap().ends_with("_2.jpg"));
        let series = new_folder(Kind::Photo, 1_700_000_000_000).unwrap();
        assert_eq!(series.parent().unwrap(), photos);
        write_photo(&series, 1_700_000_000_000, b"abc").unwrap();
        assert_eq!(used_bytes(), 5);
        tidy(series.to_str().unwrap());
        assert!(series.exists(), "a folder with pictures in it stays");
        tidy(photos.to_str().unwrap());
        assert!(one.exists());

        let good = base.join("Bell.WAV");
        std::fs::write(&good, b"RIFF0000WAVEfmt ").unwrap();
        assert_eq!(add_sound(&good).unwrap(), "Bell.wav");
        assert_eq!(add_sound(&good).unwrap(), "Bell_2.wav");
        let fake = base.join("notes.mp3");
        std::fs::write(&fake, b"just text").unwrap();
        assert!(add_sound(&fake).is_err());
        std::fs::write(base.join("a.txt"), b"x").unwrap();
        assert!(add_sound(&base.join("a.txt")).is_err());
        assert_eq!(sounds(), ["Bell.wav", "Bell_2.wav"]);
        assert!(sound_path("../a.txt").is_none());
        std::fs::remove_dir_all(base).unwrap();
    }
}
