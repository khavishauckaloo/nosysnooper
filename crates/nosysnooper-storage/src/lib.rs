//! SQLite metadata with encrypted photo files kept beside it.

use anyhow::{bail, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use nosysnooper_core::{now_ms, AlarmStatus, CaptureStatus, Config, Incident};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

const SCHEMA: &str = include_str!("schema.sql");

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub added_ms: i64,
    pub last_seen_ms: i64,
    pub notify: bool,
    /// Made up by the phone app once, to tell phones apart. Never shown.
    #[serde(skip_serializing)]
    pub app_id: String,
    /// As last seen on the local network. Empty when not known.
    pub ip: String,
    pub mac: String,
}

/// Secrets for a device, never sent to the UI.
pub struct DeviceSecrets {
    pub token_hash: String,
    pub relay_key: [u8; 32],
    pub relay_write: String,
    pub relay_read: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct Delivery {
    pub seq: i64,
    pub device_id: String,
    pub incident_id: String,
    pub status: String,
    pub attempts: u32,
    pub last_error: Option<String>,
}

pub struct Store {
    db: Connection,
    dir: PathBuf,
    key: [u8; 32],
}

fn private_dir(p: &Path) -> Result<()> {
    let mut folder = std::fs::DirBuilder::new();
    folder.recursive(true);
    // On Windows the user's profile folders are already private to the user.
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
    folder.create(p)?;
    Ok(())
}

/// Options for a file only this user can read.
fn private_file() -> std::fs::OpenOptions {
    #[allow(unused_mut)]
    let mut options = std::fs::OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

/// Write to a temporary file, sync, then rename, so a crash leaves either the
/// old file or the new one.
pub fn write_private(path: &Path, data: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut f = private_file().write(true).create_new(true).open(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

impl Store {
    pub fn open(dir: &Path) -> Result<Self> {
        private_dir(dir)?;
        private_dir(&dir.join("evidence"))?;
        let key_path = dir.join("evidence.key");
        let key: [u8; 32] = match std::fs::read(&key_path) {
            Ok(k) => k.try_into().ok().context("evidence.key is damaged")?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let k = nosysnooper_security::random_bytes::<32>();
                write_private(&key_path, &k)?;
                k
            }
            Err(e) => return Err(e.into()),
        };
        let db_path = dir.join("nosysnooper.db");
        private_file().write(true).create(true).truncate(false).open(&db_path)?;
        let db = Connection::open(db_path)?;
        db.execute_batch(SCHEMA)?;
        // Added after the first release. Failing means the column is there.
        for column in ["app_id", "ip", "mac"] {
            let _ = db.execute(&format!("ALTER TABLE devices ADD COLUMN {column} TEXT NOT NULL DEFAULT ''"), []);
        }
        Ok(Self { db, dir: dir.into(), key })
    }

    pub fn get<T: for<'a> Deserialize<'a>>(&self, key: &str) -> Result<Option<T>> {
        let v: Option<String> = self.db.query_row("SELECT value FROM app_config WHERE key=?1", [key], |r| r.get(0)).optional()?;
        v.map(|v| serde_json::from_str(&v).context("stored setting is damaged")).transpose()
    }

    pub fn put<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        self.db.execute(
            "INSERT INTO app_config(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=?2",
            params![key, serde_json::to_string(value)?],
        )?;
        Ok(())
    }

    pub fn remove(&self, key: &str) -> Result<()> {
        self.db.execute("DELETE FROM app_config WHERE key=?1", [key])?;
        Ok(())
    }

    pub fn config(&self) -> Result<Config> {
        Ok(self.get("config")?.unwrap_or_default())
    }

    // ---- sessions ----

    pub fn start_session(&self) -> Result<i64> {
        let now = now_ms();
        self.db.execute("INSERT INTO protection_sessions(armed_ms,heartbeat_ms) VALUES(?1,?1)", [now])?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn heartbeat(&self, id: i64) -> Result<()> {
        self.db.execute("UPDATE protection_sessions SET heartbeat_ms=?2 WHERE id=?1", params![id, now_ms()])?;
        Ok(())
    }

    pub fn end_session(&self, id: i64, reason: &str) -> Result<()> {
        self.db.execute("UPDATE protection_sessions SET ended_ms=?2,end_reason=?3 WHERE id=?1", params![id, now_ms(), reason])?;
        Ok(())
    }

    /// Session that was never ended because the daemon or machine stopped:
    /// (id, last time it was known to be alive).
    pub fn interrupted_session(&self) -> Result<Option<(i64, i64)>> {
        Ok(self
            .db
            .query_row("SELECT id,heartbeat_ms FROM protection_sessions WHERE ended_ms IS NULL ORDER BY id DESC LIMIT 1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?)
    }

    // ---- incidents and evidence ----

    pub fn save_incident(&self, i: &Incident) -> Result<()> {
        self.db.execute(
            "INSERT INTO incidents(id,at_ms,data) VALUES(?1,?2,?3) ON CONFLICT(id) DO UPDATE SET data=?3",
            params![i.id, i.at_ms, serde_json::to_string(i)?],
        )?;
        Ok(())
    }

    pub fn incident(&self, id: &str) -> Result<Option<Incident>> {
        let v: Option<String> = self.db.query_row("SELECT data FROM incidents WHERE id=?1", [id], |r| r.get(0)).optional()?;
        Ok(v.map(|v| serde_json::from_str(&v)).transpose()?)
    }

    pub fn incidents(&self, limit: u32) -> Result<Vec<Incident>> {
        let mut q = self.db.prepare("SELECT data FROM incidents ORDER BY at_ms DESC LIMIT ?1")?;
        let rows = q.query_map([limit], |r| r.get::<_, String>(0))?;
        Ok(rows.flatten().filter_map(|v| serde_json::from_str(&v).ok()).collect())
    }

    /// Read-modify-write of one incident. Missing incidents are left missing.
    pub fn update_incident(&self, id: &str, f: impl FnOnce(&mut Incident)) -> Result<()> {
        if let Some(mut i) = self.incident(id)? {
            f(&mut i);
            self.save_incident(&i)?;
        }
        Ok(())
    }

    pub fn set_alarm(&self, id: &str, status: AlarmStatus) -> Result<()> {
        self.db.execute(
            "INSERT INTO alarm_events(incident_id,at_ms,status) VALUES(?1,?2,?3)",
            params![id, now_ms(), serde_json::to_string(&status)?],
        )?;
        self.update_incident(id, |i| i.alarm = status)
    }

    fn photo_path(&self, id: &str) -> Result<PathBuf> {
        // Ids are generated here, but they also arrive over IPC and the network.
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
            bail!("invalid incident id");
        }
        Ok(self.dir.join("evidence").join(format!("{id}.enc")))
    }

    pub fn save_photo(&self, id: &str, jpeg: &[u8]) -> Result<()> {
        if self.incident(id)?.is_none() {
            return Ok(());
        }
        write_private(&self.photo_path(id)?, &nosysnooper_security::seal(&self.key, id, jpeg)?)?;
        self.db.execute(
            "INSERT OR REPLACE INTO captured_evidence(incident_id,bytes,sha256,at_ms) VALUES(?1,?2,?3,?4)",
            params![id, jpeg.len() as i64, nosysnooper_security::sha256_hex(jpeg), now_ms()],
        )?;
        self.update_incident(id, |i| {
            if i.capture != CaptureStatus::Recording {
                i.capture = CaptureStatus::Captured;
            }
        })
    }

    pub fn photo(&self, id: &str) -> Result<Option<Vec<u8>>> {
        match std::fs::read(self.photo_path(id)?) {
            Ok(b) => Ok(Some(nosysnooper_security::open(&self.key, id, &b)?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn delete_incident(&self, id: &str) -> Result<()> {
        match std::fs::remove_file(self.photo_path(id)?) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
        for t in ["incidents WHERE id", "captured_evidence WHERE incident_id", "notification_attempts WHERE incident_id", "alarm_events WHERE incident_id"] {
            self.db.execute(&format!("DELETE FROM {t}=?1"), [id])?;
        }
        Ok(())
    }

    /// 0 days means keep forever.
    pub fn purge_older_than(&self, days: u32) -> Result<usize> {
        if days == 0 {
            return Ok(0);
        }
        let cutoff = now_ms() - i64::from(days) * 86_400_000;
        let mut q = self.db.prepare("SELECT id FROM incidents WHERE at_ms < ?1")?;
        let mut ids: Vec<String> = q.query_map([cutoff], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?;
        // A summary the owner has not dismissed keeps its incident.
        ids.retain(|id| !matches!(self.incident(id), Ok(Some(i)) if i.report));
        for id in &ids {
            self.delete_incident(id)?;
        }
        Ok(ids.len())
    }

    // ---- devices and delivery ----

    pub fn add_device(&self, d: &Device, s: &DeviceSecrets) -> Result<()> {
        self.db.execute(
            "INSERT INTO devices(id,name,added_ms,last_seen_ms,notify,token_hash,relay_key,relay_write,relay_read,app_id,ip,mac) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
            params![d.id, d.name, d.added_ms, d.last_seen_ms, d.notify, s.token_hash, s.relay_key.to_vec(), s.relay_write, s.relay_read, d.app_id, d.ip, d.mac],
        )?;
        Ok(())
    }

    pub fn devices(&self) -> Result<Vec<Device>> {
        let mut q = self.db.prepare("SELECT id,name,added_ms,last_seen_ms,notify,app_id,ip,mac FROM devices ORDER BY added_ms")?;
        let rows = q.query_map([], |r| {
            Ok(Device { id: r.get(0)?, name: r.get(1)?, added_ms: r.get(2)?, last_seen_ms: r.get(3)?, notify: r.get(4)?, app_id: r.get(5)?, ip: r.get(6)?, mac: r.get(7)? })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn secrets(&self, device_id: &str) -> Result<Option<DeviceSecrets>> {
        Ok(self
            .db
            .query_row("SELECT token_hash,relay_key,relay_write,relay_read FROM devices WHERE id=?1", [device_id], |r| {
                let k: Vec<u8> = r.get(1)?;
                Ok(DeviceSecrets { token_hash: r.get(0)?, relay_key: k.try_into().unwrap_or([0; 32]), relay_write: r.get(2)?, relay_read: r.get(3)? })
            })
            .optional()?)
    }

    pub fn device_by_token(&self, token_hash: &str) -> Result<Option<String>> {
        Ok(self.db.query_row("SELECT id FROM devices WHERE token_hash=?1", [token_hash], |r| r.get(0)).optional()?)
    }

    /// Notes that a phone was heard from. Empty values leave what is stored,
    /// and an app ID is only ever filled in, never replaced.
    pub fn touch_device(&self, id: &str, ip: &str, mac: &str, app_id: &str) -> Result<()> {
        self.db.execute(
            "UPDATE devices SET last_seen_ms=?2, mac=CASE WHEN ?4!='' THEN ?4 WHEN ?3!='' AND ?3!=ip THEN '' ELSE mac END,
             ip=CASE WHEN ?3!='' THEN ?3 ELSE ip END, app_id=CASE WHEN app_id='' THEN ?5 ELSE app_id END WHERE id=?1",
            params![id, now_ms(), ip, mac, app_id],
        )?;
        Ok(())
    }

    pub fn set_device_notify(&self, id: &str, notify: bool) -> Result<()> {
        self.db.execute("UPDATE devices SET notify=?2 WHERE id=?1", params![id, notify])?;
        Ok(())
    }

    pub fn remove_device(&self, id: &str) -> Result<()> {
        self.db.execute("DELETE FROM notification_attempts WHERE device_id=?1", [id])?;
        self.db.execute("DELETE FROM devices WHERE id=?1", [id])?;
        Ok(())
    }

    /// Queue an incident for every device that wants notifications. The unique
    /// index makes repeated calls harmless.
    pub fn enqueue(&self, incident_id: &str) -> Result<usize> {
        Ok(self.db.execute(
            "INSERT OR IGNORE INTO notification_attempts(device_id,incident_id,status,created_ms) SELECT id,?1,'pending',?2 FROM devices WHERE notify=1",
            params![incident_id, now_ms()],
        )?)
    }

    fn deliveries(&self, filter: &str, p: impl rusqlite::Params) -> Result<Vec<Delivery>> {
        let mut q = self
            .db
            .prepare(&format!("SELECT seq,device_id,incident_id,status,attempts,last_error FROM notification_attempts WHERE {filter} ORDER BY seq LIMIT 50"))?;
        let rows = q.query_map(p, |r| {
            Ok(Delivery { seq: r.get(0)?, device_id: r.get(1)?, incident_id: r.get(2)?, status: r.get(3)?, attempts: r.get(4)?, last_error: r.get(5)? })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn deliveries_for_incident(&self, id: &str) -> Result<Vec<Delivery>> {
        self.deliveries("incident_id=?1", [id])
    }

    pub fn unacked(&self, device_id: &str, after: i64) -> Result<Vec<Delivery>> {
        self.deliveries("device_id=?1 AND seq>?2 AND status!='acked'", params![device_id, after])
    }

    /// Pending deliveries whose retry time has come, and relayed ones that were
    /// never acknowledged (the relay may have restarted).
    pub fn due_for_relay(&self) -> Result<Vec<Delivery>> {
        self.deliveries("(status='pending' OR (status='relayed' AND attempts<6)) AND next_try_ms<=?1", [now_ms()])
    }

    pub fn awaiting_ack(&self) -> Result<Vec<String>> {
        let mut q = self
            .db
            .prepare("SELECT DISTINCT device_id FROM notification_attempts WHERE status='relayed' AND created_ms>?1")?;
        let rows = q.query_map([now_ms() - 3_600_000], |r| r.get(0))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn mark_relayed(&self, seq: i64) -> Result<()> {
        self.db.execute("UPDATE notification_attempts SET status='relayed',last_error=NULL,attempts=attempts+1,next_try_ms=?2 WHERE seq=?1 AND status!='acked'", params![seq, now_ms() + 600_000])?;
        Ok(())
    }

    pub fn mark_failed(&self, seq: i64, error: &str) -> Result<()> {
        // 5 s, 10 s, 20 s ... capped at 10 minutes.
        self.db.execute(
            "UPDATE notification_attempts SET attempts=attempts+1,last_error=?2,next_try_ms=?3+MIN(5000*(1<<MIN(attempts,7)),600000) WHERE seq=?1",
            params![seq, error, now_ms()],
        )?;
        Ok(())
    }

    /// Only the device itself can acknowledge its delivery.
    pub fn ack(&self, device_id: &str, incident_id: &str) -> Result<()> {
        self.db.execute(
            "UPDATE notification_attempts SET status='acked',last_error=NULL WHERE device_id=?1 AND incident_id=?2",
            params![device_id, incident_id],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nosysnooper_core::IncidentKind;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("nosysnooper-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        p
    }

    fn incident(id: &str, at_ms: i64) -> Incident {
        Incident {
            id: id.into(), kind: IncidentKind::Interaction, at_ms, device_name: "pc".into(), trigger: "key".into(),
            source: String::new(), detail: String::new(), capture: CaptureStatus::Pending, alarm: AlarmStatus::Disabled,
            media: String::new(), files: Vec::new(), phone_alarm: false, repeats: 0, notes: String::new(), acknowledged: false,
            folder: String::new(), done_files: 0, media_secs: 0, alarm_at_ms: 0, disarmed_at_ms: 0, problems: Vec::new(), report: false, phone: String::new(), expected_files: 0, revision: 0, test: false,
        }
    }

    #[test]
    fn photos_are_encrypted_and_deleted_with_the_incident() {
        let dir = tmp("photo");
        let s = Store::open(&dir).unwrap();
        s.save_incident(&incident("a1", now_ms())).unwrap();
        s.save_photo("a1", b"JPEGDATA").unwrap();
        let file = dir.join("evidence/a1.enc");
        assert!(!std::fs::read(&file).unwrap().windows(8).any(|w| w == b"JPEGDATA"));
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&file).unwrap().permissions()) & 0o777, 0o600);
        assert_eq!(s.photo("a1").unwrap().unwrap(), b"JPEGDATA");
        assert_eq!(s.incident("a1").unwrap().unwrap().capture, CaptureStatus::Captured);
        assert!(s.photo("../evidence.key").is_err());
        s.delete_incident("a1").unwrap();
        assert!(!file.exists());
        drop(s);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn retention_and_persistence_across_reopen() {
        let dir = tmp("retention");
        let s = Store::open(&dir).unwrap();
        s.save_incident(&incident("old", now_ms() - 40 * 86_400_000)).unwrap();
        s.save_incident(&incident("new", now_ms())).unwrap();
        s.start_session().unwrap();
        drop(s);
        let s = Store::open(&dir).unwrap();
        assert!(s.interrupted_session().unwrap().is_some());
        assert_eq!(s.purge_older_than(0).unwrap(), 0);
        assert_eq!(s.purge_older_than(30).unwrap(), 1);
        assert_eq!(s.incidents(10).unwrap()[0].id, "new");
        // Kept past its time while the summary is unread, removed once dismissed.
        let mut unread = incident("unread", now_ms() - 40 * 86_400_000);
        unread.report = true;
        s.save_incident(&unread).unwrap();
        assert_eq!(s.purge_older_than(30).unwrap(), 0);
        s.update_incident("unread", |i| i.report = false).unwrap();
        assert_eq!(s.purge_older_than(30).unwrap(), 1);
        drop(s);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn queue_is_deduplicated_retried_and_acked_per_device() {
        let dir = tmp("queue");
        let s = Store::open(&dir).unwrap();
        let d = Device { id: "d1".into(), name: "phone".into(), added_ms: 1, last_seen_ms: 0, notify: true, app_id: String::new(), ip: String::new(), mac: String::new() };
        s.add_device(&d, &DeviceSecrets { token_hash: "h".into(), relay_key: [1; 32], relay_write: "w".into(), relay_read: "r".into() }).unwrap();
        assert_eq!(s.enqueue("a1").unwrap(), 1);
        assert_eq!(s.enqueue("a1").unwrap(), 0);
        let seq = s.due_for_relay().unwrap()[0].seq;
        s.mark_failed(seq, "offline").unwrap();
        assert!(s.due_for_relay().unwrap().is_empty());
        assert_eq!(s.unacked("d1", 0).unwrap().len(), 1);
        s.ack("someone-else", "a1").unwrap();
        assert_eq!(s.unacked("d1", 0).unwrap().len(), 1);
        s.ack("d1", "a1").unwrap();
        assert!(s.unacked("d1", 0).unwrap().is_empty());
        drop(s);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
