PRAGMA journal_mode=WAL;
PRAGMA synchronous=FULL;

CREATE TABLE IF NOT EXISTS app_config(key TEXT PRIMARY KEY, value TEXT NOT NULL);

CREATE TABLE IF NOT EXISTS devices(
  id TEXT PRIMARY KEY, name TEXT NOT NULL, added_ms INTEGER NOT NULL,
  last_seen_ms INTEGER NOT NULL, notify INTEGER NOT NULL,
  token_hash TEXT NOT NULL UNIQUE, relay_key BLOB NOT NULL,
  relay_write TEXT NOT NULL, relay_read TEXT NOT NULL);

CREATE TABLE IF NOT EXISTS protection_sessions(
  id INTEGER PRIMARY KEY, armed_ms INTEGER NOT NULL, heartbeat_ms INTEGER NOT NULL,
  ended_ms INTEGER, end_reason TEXT);

CREATE TABLE IF NOT EXISTS incidents(id TEXT PRIMARY KEY, at_ms INTEGER NOT NULL, data TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS incidents_at ON incidents(at_ms);

CREATE TABLE IF NOT EXISTS captured_evidence(
  incident_id TEXT PRIMARY KEY, bytes INTEGER NOT NULL, sha256 TEXT NOT NULL, at_ms INTEGER NOT NULL);

CREATE TABLE IF NOT EXISTS notification_attempts(
  seq INTEGER PRIMARY KEY AUTOINCREMENT, device_id TEXT NOT NULL, incident_id TEXT NOT NULL,
  status TEXT NOT NULL, attempts INTEGER NOT NULL DEFAULT 0, next_try_ms INTEGER NOT NULL DEFAULT 0,
  created_ms INTEGER NOT NULL, last_error TEXT, UNIQUE(device_id, incident_id));

CREATE TABLE IF NOT EXISTS alarm_events(
  id INTEGER PRIMARY KEY, incident_id TEXT NOT NULL, at_ms INTEGER NOT NULL, status TEXT NOT NULL);
