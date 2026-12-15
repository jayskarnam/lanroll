//! Database schema and migrations.

use rusqlite::Connection;

use crate::CoreError;

const V1: &str = "
CREATE TABLE users (
    id            TEXT PRIMARY KEY,
    name          TEXT NOT NULL,
    created_at    INTEGER NOT NULL,
    removed_at    INTEGER,
    recovery_hash TEXT
);
CREATE TABLE devices (
    id            TEXT PRIMARY KEY,
    user_id       TEXT NOT NULL REFERENCES users(id),
    name          TEXT NOT NULL,
    created_at    INTEGER NOT NULL,
    last_seen     INTEGER,
    revoked_at    INTEGER,
    conn_fpr      BLOB NOT NULL UNIQUE,
    conn_spki     BLOB NOT NULL,
    approval_spki BLOB NOT NULL,
    cert_der      BLOB NOT NULL
);
CREATE INDEX devices_user ON devices(user_id);
CREATE TABLE pairing_codes (
    hash       BLOB PRIMARY KEY,
    user_id    TEXT NOT NULL REFERENCES users(id),
    expires_at INTEGER NOT NULL,
    used_at    INTEGER
);
CREATE TABLE audit (
    id      INTEGER PRIMARY KEY AUTOINCREMENT,
    at      INTEGER NOT NULL,
    user_id TEXT,
    event   TEXT NOT NULL,
    detail  TEXT NOT NULL
);
";

const V2: &str = "
CREATE TABLE assets (
    id         TEXT PRIMARY KEY,
    user_id    TEXT NOT NULL REFERENCES users(id),
    sha256     BLOB NOT NULL,
    size       INTEGER NOT NULL,
    kind       TEXT NOT NULL,
    filename   TEXT NOT NULL,
    taken_at   INTEGER,
    created_at INTEGER NOT NULL,
    trashed_at INTEGER,
    UNIQUE (user_id, sha256)
);
CREATE INDEX assets_user_taken ON assets(user_id, taken_at);
CREATE TABLE uploads (
    id         TEXT PRIMARY KEY,
    user_id    TEXT NOT NULL REFERENCES users(id),
    sha256     BLOB NOT NULL,
    size       INTEGER NOT NULL,
    kind       TEXT NOT NULL,
    filename   TEXT NOT NULL,
    taken_at   INTEGER,
    created_at INTEGER NOT NULL,
    UNIQUE (user_id, sha256)
);
";

const V3: &str = "
CREATE TABLE approval_nonces (
    nonce      TEXT PRIMARY KEY,
    device_id  TEXT NOT NULL REFERENCES devices(id),
    expires_at INTEGER NOT NULL,
    used_at    INTEGER
);
CREATE TABLE purged (
    user_id   TEXT NOT NULL REFERENCES users(id),
    sha256    BLOB NOT NULL,
    purged_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, sha256)
);
CREATE INDEX assets_trash ON assets(user_id, trashed_at);
";

const V4: &str = "
CREATE TABLE pair_requests (
    id            TEXT PRIMARY KEY,
    code          TEXT NOT NULL,
    device_name   TEXT NOT NULL,
    conn_spki     BLOB NOT NULL,
    approval_spki BLOB NOT NULL,
    created_at    INTEGER NOT NULL,
    expires_at    INTEGER NOT NULL,
    state         TEXT NOT NULL,
    device_id     TEXT,
    user_id       TEXT,
    cert_der      BLOB
);
CREATE TABLE recovery_attempts (
    ip TEXT NOT NULL,
    at INTEGER NOT NULL
);
CREATE INDEX recovery_attempts_ip ON recovery_attempts(ip, at);
CREATE TABLE recovery_lockouts (
    ip        TEXT PRIMARY KEY,
    locked_at INTEGER NOT NULL
);
";

/// Brings the database up to the latest schema version.
pub fn migrate(conn: &Connection) -> Result<(), CoreError> {
    conn.pragma_update(None, "foreign_keys", true)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version < 1 {
        conn.execute_batch(V1)?;
        conn.pragma_update(None, "user_version", 1)?;
    }
    if version < 2 {
        conn.execute_batch(V2)?;
        conn.pragma_update(None, "user_version", 2)?;
    }
    if version < 3 {
        conn.execute_batch(V3)?;
        conn.pragma_update(None, "user_version", 3)?;
    }
    if version < 4 {
        conn.execute_batch(V4)?;
        conn.pragma_update(None, "user_version", 4)?;
    }
    Ok(())
}
