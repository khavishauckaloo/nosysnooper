//! Application PIN with lockout and two ways back in: the recovery code, or a
//! reset file that only root can create.

use nosysnooper_core::now_ms;
use nosysnooper_security::{hash_secret, recovery_code, verify_secret};
use nosysnooper_storage::Store;
use serde::{Deserialize, Serialize};

const MAX_FAILS: u32 = 5;
const LOCK_MS: i64 = 60_000;

#[derive(Serialize, Deserialize)]
struct Pin {
    hash: String,
    recovery: String,
    set_ms: i64,
}

#[derive(Serialize, Deserialize, Default)]
struct Lockout {
    fails: u32,
    until_ms: i64,
}

#[derive(Debug)]
pub struct Denied {
    pub code: &'static str,
    pub message: String,
}

fn denied(code: &'static str, message: impl Into<String>) -> Denied {
    Denied { code, message: message.into() }
}

fn internal(e: anyhow::Error) -> Denied {
    denied("error", e.to_string())
}

pub fn is_set(store: &Store) -> bool {
    // An unreadable record counts as set, so damage cannot remove the lock.
    !matches!(store.get::<Pin>("pin"), Ok(None))
}

fn attempt(store: &Store, ok: impl FnOnce() -> bool) -> Result<(), Denied> {
    let mut l: Lockout = store.get("lockout").map_err(internal)?.unwrap_or_default();
    let wait = l.until_ms - now_ms();
    if wait > 0 {
        return Err(denied("locked", format!("Too many wrong attempts. Try again in {} seconds.", wait / 1000 + 1)));
    }
    if ok() {
        store.remove("lockout").map_err(internal)?;
        return Ok(());
    }
    l.fails += 1;
    if l.fails >= MAX_FAILS {
        l = Lockout { fails: 0, until_ms: now_ms() + LOCK_MS };
    }
    store.put("lockout", &l).map_err(internal)?;
    Err(denied("pin_wrong", "That is not correct."))
}

pub fn check(store: &Store, pin: Option<&str>) -> Result<(), Denied> {
    if !is_set(store) {
        return Ok(());
    }
    let p: Pin = store.get("pin").map_err(internal)?.ok_or_else(|| denied("error", "PIN record is missing"))?;
    let Some(entered) = pin.filter(|s| !s.is_empty()) else { return Err(denied("pin_required", "Enter your PIN.")) };
    attempt(store, || verify_secret(entered, &p.hash))
}

/// Sets or changes the PIN, which cannot be removed. Returns the new recovery
/// code.
pub fn set(store: &Store, new: &str, current: Option<&str>, recovery: Option<&str>) -> Result<String, Denied> {
    match recovery.filter(|r| !r.is_empty()) {
        Some(r) => {
            let p: Pin = store.get("pin").map_err(internal)?.ok_or_else(|| denied("error", "No PIN is set."))?;
            let r = r.trim().to_ascii_uppercase();
            attempt(store, || verify_secret(&r, &p.recovery))?;
        }
        None => check(store, current)?,
    }
    if !(4..=64).contains(&new.chars().count()) {
        return Err(denied("error", "Use 4 to 64 characters."));
    }
    let code = recovery_code();
    let p = Pin { hash: hash_secret(new).map_err(internal)?, recovery: hash_secret(&code).map_err(internal)?, set_ms: now_ms() };
    store.put("pin", &p).map_err(internal)?;
    Ok(code)
}

/// `sudo nosysnooper-reset-pin` leaves a root-owned file. It is honoured once, and
/// only if newer than the PIN.
pub fn apply_root_reset(store: &Store) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Ok(Some(p)) = store.get::<Pin>("pin") else { return false };
    // SAFETY: getuid cannot fail.
    let path = format!("/var/lib/nosysnooper/reset/{}", unsafe { libc::getuid() });
    let Ok(m) = std::fs::metadata(path) else { return false };
    let newer = m.mtime() * 1000 + m.mtime_nsec() / 1_000_000 > p.set_ms;
    m.uid() == 0 && newer && store.remove("pin").is_ok() && store.remove("lockout").is_ok()
}
