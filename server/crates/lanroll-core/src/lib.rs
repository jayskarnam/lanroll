//! Lanroll's core logic: users, paired phones, pairing codes, recovery sheets
//! and the audit log, stored in SQLite.
//!
//! Every function that acts for a phone takes the caller's user id, so one
//! user can never reach another user's data (AGENTS.md rule 14).
#![forbid(unsafe_code)]

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use lanroll_tls::{Fingerprint, PhoneCa, PhoneRegistry, TlsError, validate_p256_spki};
use rusqlite::{Connection, OptionalExtension, params};

pub mod approvals;
pub mod clock;
pub mod library;
pub mod phones;
mod schema;
pub mod secret;

pub use clock::{Clock, SystemClock};
pub use library::{Asset, AssetKind, AssetPage, BeginUpload, PurgeTarget, ThumbSize, UploadRequest, UploadState};
pub use secret::Secret;

/// How long a pairing code stays valid.
pub const PAIRING_CODE_TTL_SECS: i64 = 5 * 60;
/// Longest allowed person or phone name.
pub const MAX_NAME_LEN: usize = 64;

/// Errors from the core.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    /// The thing does not exist, or belongs to another user (deliberately the same error).
    #[error("not found")]
    NotFound,
    /// A pairing or recovery secret was wrong, used or expired (deliberately one error).
    #[error("the code is not valid")]
    SecretInvalid,
    /// A public key from the phone is not a valid P-256 key.
    #[error("invalid public key")]
    InvalidKey,
    /// A name was empty, too long or had control characters.
    #[error("invalid name")]
    InvalidName,
    /// The same connection key is already paired.
    #[error("this key is already paired")]
    AlreadyPaired,
    /// A field from the phone is malformed (bad hash, file name or kind).
    #[error("invalid input: {0}")]
    InvalidInput(&'static str),
    /// Over a size limit.
    #[error("too large")]
    TooLarge,
    /// The uploaded bytes don't match the declared SHA-256. Nothing was stored.
    #[error("the uploaded bytes do not match their SHA-256")]
    HashMismatch,
    /// `complete` was called before every byte arrived.
    #[error("the upload is not complete")]
    Incomplete,
    /// A thumbnail that isn't a JPEG.
    #[error("thumbnails must be JPEG")]
    BadThumbnail,
    /// An approval signature is missing parts, wrong, or its nonce was already used.
    #[error("the approval is not valid")]
    ApprovalInvalid,
    /// The approval nonce is older than 60 seconds.
    #[error("the approval nonce has expired")]
    NonceExpired,
    /// Too many attempts; try again later.
    #[error("too many attempts")]
    RateLimited,
    /// Recovery is locked for this address until the admin clears it.
    #[error("recovery is locked; ask the NAS admin to clear it")]
    LockedOut,
    /// Photo storage isn't configured (a programming error in the server set-up).
    #[error("photo storage is not configured")]
    NoStorage,
    /// File system error.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// Database failure.
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    /// Certificate issuing failed.
    #[error("certificate error: {0}")]
    Tls(String),
    /// Anything else that should never happen.
    #[error("internal error: {0}")]
    Internal(String),
}

impl From<TlsError> for CoreError {
    fn from(e: TlsError) -> Self {
        match e {
            TlsError::InvalidPublicKey => Self::InvalidKey,
            other => Self::Tls(other.to_string()),
        }
    }
}

/// A person who uses the NAS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct User {
    /// Stable id, for example `u_...`.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Unix seconds.
    pub created_at: i64,
    /// Removed people keep their library until the admin deletes it.
    pub removed: bool,
}

/// A paired phone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// Stable id, for example `d_...`.
    pub id: String,
    /// Owner.
    pub user_id: String,
    /// Name the phone gave itself.
    pub name: String,
    /// Unix seconds.
    pub created_at: i64,
    /// Unix seconds of the last authenticated request.
    pub last_seen: Option<i64>,
    /// Revoked phones fail the TLS handshake.
    pub revoked: bool,
    /// Fingerprint of the connection key.
    pub connection_fingerprint: Fingerprint,
    /// DER SubjectPublicKeyInfo of the approval key.
    pub approval_spki: Vec<u8>,
}

/// A one-time code that lets one phone pair for one person.
#[derive(Debug)]
pub struct PairingCode {
    /// The code to put in the QR code. Shown once, stored only as a hash.
    pub secret: Secret,
    /// The person the phone will belong to.
    pub user_id: String,
    /// Unix seconds.
    pub expires_at: i64,
}

/// The printable recovery sheet for one person.
#[derive(Debug)]
pub struct RecoverySheet {
    /// Hex fingerprint of the NAS key, so a new phone trusts the right NAS.
    pub nas_fingerprint: String,
    /// The recovery code, eight groups of four characters. Shown once.
    pub code: Secret,
}

/// What a phone sends to pair.
#[derive(Debug)]
pub struct PairRequest {
    /// The phone's name, for example "Ana's iPhone".
    pub device_name: String,
    /// DER SubjectPublicKeyInfo of the connection key (P-256).
    pub connection_spki: Vec<u8>,
    /// DER SubjectPublicKeyInfo of the approval key (P-256).
    pub approval_spki: Vec<u8>,
}

/// Result of a successful pairing.
#[derive(Debug)]
pub struct PairOutcome {
    /// The new phone.
    pub device: Device,
    /// DER client certificate for the connection key.
    pub client_cert_der: Vec<u8>,
    /// Present only for the person's first phone.
    pub recovery_sheet: Option<RecoverySheet>,
}

/// One audit log entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditEntry {
    /// Unix seconds.
    pub at: i64,
    /// The person concerned, if any.
    pub user_id: Option<String>,
    /// What happened, for example `device_paired`.
    pub event: String,
    /// Extra non-secret detail (ids only, never names of files or secrets).
    pub detail: String,
}

/// The core service. Cheap to share behind an `Arc`.
pub struct Core {
    db: Mutex<Connection>,
    ca: PhoneCa,
    nas_fingerprint: Fingerprint,
    clock: Arc<dyn Clock>,
    storage: Option<std::path::PathBuf>,
}

impl std::fmt::Debug for Core {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Core").field("nas_fingerprint", &self.nas_fingerprint).finish_non_exhaustive()
    }
}

fn check_name(name: &str) -> Result<String, CoreError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_LEN || name.chars().any(char::is_control) {
        return Err(CoreError::InvalidName);
    }
    Ok(name.to_string())
}

fn fingerprint_from_blob(blob: Vec<u8>) -> Result<Fingerprint, rusqlite::Error> {
    let arr: [u8; 32] = blob.try_into().map_err(|_| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Blob, "bad fingerprint".into())
    })?;
    Ok(Fingerprint(arr))
}

const DEVICE_COLS: &str = "id, user_id, name, created_at, last_seen, revoked_at IS NOT NULL, conn_fpr, approval_spki";

fn device_from_row(row: &rusqlite::Row<'_>) -> Result<Device, rusqlite::Error> {
    Ok(Device {
        id: row.get(0)?,
        user_id: row.get(1)?,
        name: row.get(2)?,
        created_at: row.get(3)?,
        last_seen: row.get(4)?,
        revoked: row.get(5)?,
        connection_fingerprint: fingerprint_from_blob(row.get(6)?)?,
        approval_spki: row.get(7)?,
    })
}

fn user_from_row(row: &rusqlite::Row<'_>) -> Result<User, rusqlite::Error> {
    Ok(User { id: row.get(0)?, name: row.get(1)?, created_at: row.get(2)?, removed: row.get(3)? })
}

impl Core {
    /// Opens (or creates) the database at `path`.
    pub fn open(
        path: &Path,
        ca: PhoneCa,
        nas_fingerprint: Fingerprint,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, CoreError> {
        let conn = Connection::open(path)?;
        Self::with_connection(conn, ca, nas_fingerprint, clock)
    }

    /// An in-memory database, for tests.
    pub fn open_in_memory(ca: PhoneCa, nas_fingerprint: Fingerprint, clock: Arc<dyn Clock>) -> Result<Self, CoreError> {
        Self::with_connection(Connection::open_in_memory()?, ca, nas_fingerprint, clock)
    }

    fn with_connection(
        conn: Connection,
        ca: PhoneCa,
        nas_fingerprint: Fingerprint,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, CoreError> {
        schema::migrate(&conn)?;
        Ok(Self { db: Mutex::new(conn), ca, nas_fingerprint, clock, storage: None })
    }

    /// Sets the photo store folder (`<store>`); files go under `<store>/users/`.
    pub fn with_storage(mut self, store: std::path::PathBuf) -> Self {
        self.storage = Some(store);
        self
    }

    fn db(&self) -> Result<MutexGuard<'_, Connection>, CoreError> {
        self.db.lock().map_err(|_| CoreError::Internal("database lock poisoned".into()))
    }

    /// The NAS key fingerprint phones pin.
    pub fn nas_fingerprint(&self) -> Fingerprint {
        self.nas_fingerprint
    }

    fn audit(conn: &Connection, at: i64, user_id: Option<&str>, event: &str, detail: &str) -> Result<(), CoreError> {
        conn.execute(
            "INSERT INTO audit (at, user_id, event, detail) VALUES (?1, ?2, ?3, ?4)",
            params![at, user_id, event, detail],
        )?;
        tracing::info!(event, user = user_id.unwrap_or("-"), detail, "audit");
        Ok(())
    }

    // ----- users ---------------------------------------------------------------

    /// Adds a person (admin action).
    pub fn create_user(&self, name: &str) -> Result<User, CoreError> {
        let name = check_name(name)?;
        let user = User { id: secret::new_id("u")?, name, created_at: self.clock.now(), removed: false };
        let db = self.db()?;
        db.execute(
            "INSERT INTO users (id, name, created_at) VALUES (?1, ?2, ?3)",
            params![user.id, user.name, user.created_at],
        )?;
        Self::audit(&db, user.created_at, Some(&user.id), "user_created", "")?;
        Ok(user)
    }

    /// All people, including removed ones (admin view).
    pub fn list_users(&self) -> Result<Vec<User>, CoreError> {
        let db = self.db()?;
        let mut stmt =
            db.prepare("SELECT id, name, created_at, removed_at IS NOT NULL FROM users ORDER BY created_at, id")?;
        let rows = stmt.query_map([], user_from_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// One person.
    pub fn get_user(&self, user_id: &str) -> Result<User, CoreError> {
        self.db()?
            .query_row(
                "SELECT id, name, created_at, removed_at IS NOT NULL FROM users WHERE id = ?1",
                [user_id],
                user_from_row,
            )
            .optional()?
            .ok_or(CoreError::NotFound)
    }

    /// Removes a person: revokes all their phones and cancels their codes.
    /// Their library is kept until deleted separately.
    pub fn remove_user(&self, user_id: &str) -> Result<(), CoreError> {
        let now = self.clock.now();
        let mut db = self.db()?;
        let tx = db.transaction()?;
        let changed =
            tx.execute("UPDATE users SET removed_at = ?2 WHERE id = ?1 AND removed_at IS NULL", params![user_id, now])?;
        if changed == 0 {
            return Err(CoreError::NotFound);
        }
        tx.execute(
            "UPDATE devices SET revoked_at = ?2 WHERE user_id = ?1 AND revoked_at IS NULL",
            params![user_id, now],
        )?;
        tx.execute("DELETE FROM pairing_codes WHERE user_id = ?1", [user_id])?;
        Self::audit(&tx, now, Some(user_id), "user_removed", "")?;
        tx.commit()?;
        Ok(())
    }

    // ----- pairing -------------------------------------------------------------

    /// Creates a one-time pairing code for a person (admin action). Valid for 5 minutes.
    pub fn create_pairing_code(&self, user_id: &str) -> Result<PairingCode, CoreError> {
        let user = self.get_user(user_id)?;
        if user.removed {
            return Err(CoreError::NotFound);
        }
        let secret = secret::new_pairing_code()?;
        let now = self.clock.now();
        let expires_at = now + PAIRING_CODE_TTL_SECS;
        let db = self.db()?;
        db.execute(
            "INSERT INTO pairing_codes (hash, user_id, expires_at) VALUES (?1, ?2, ?3)",
            params![secret::sha256(secret.expose().as_bytes()).to_vec(), user_id, expires_at],
        )?;
        Self::audit(&db, now, Some(user_id), "pairing_code_created", "")?;
        Ok(PairingCode { secret, user_id: user.id, expires_at })
    }

    /// Pairs a phone using a pairing code. Wrong, used and expired codes all
    /// fail with [`CoreError::SecretInvalid`].
    pub fn pair(&self, code: &str, request: PairRequest) -> Result<PairOutcome, CoreError> {
        let name = check_name(&request.device_name)?;
        validate_p256_spki(&request.connection_spki)?;
        validate_p256_spki(&request.approval_spki)?;
        let hash = secret::sha256(secret::normalise_code(code).as_bytes()).to_vec();
        let now = self.clock.now();
        let mut db = self.db()?;
        let tx = db.transaction()?;
        let row: Option<(String, i64, Option<i64>)> = tx
            .query_row("SELECT user_id, expires_at, used_at FROM pairing_codes WHERE hash = ?1", [&hash], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?;
        let user_id = match row {
            Some((user_id, expires_at, None)) if now < expires_at => user_id,
            _ => {
                drop(tx);
                Self::audit(&db, now, None, "pairing_failed", "")?;
                return Err(CoreError::SecretInvalid);
            }
        };
        tx.execute("UPDATE pairing_codes SET used_at = ?2 WHERE hash = ?1", params![hash, now])?;

        let (device, cert) = self.insert_device(&tx, &user_id, name, request, now)?;
        let has_recovery: bool =
            tx.query_row("SELECT recovery_hash IS NOT NULL FROM users WHERE id = ?1", [&user_id], |r| r.get(0))?;
        let recovery_sheet = if has_recovery { None } else { Some(self.new_recovery_sheet(&tx, &user_id)?) };
        Self::audit(&tx, now, Some(&user_id), "device_paired", &device.id)?;
        tx.commit()?;
        Ok(PairOutcome { device, client_cert_der: cert, recovery_sheet })
    }

    /// Adds a phone for `user_id` inside a transaction and signs its certificate.
    /// The caller has already validated the name and keys.
    fn insert_device(
        &self,
        tx: &Connection,
        user_id: &str,
        name: String,
        request: PairRequest,
        now: i64,
    ) -> Result<(Device, Vec<u8>), CoreError> {
        let fingerprint = Fingerprint::of_spki(&request.connection_spki);
        let taken: bool =
            tx.query_row("SELECT EXISTS(SELECT 1 FROM devices WHERE conn_fpr = ?1)", [fingerprint.0.to_vec()], |r| {
                r.get(0)
            })?;
        if taken {
            return Err(CoreError::AlreadyPaired);
        }
        let device_id = secret::new_id("d")?;
        let cert = self.ca.issue(&request.connection_spki, &device_id)?.to_vec();
        tx.execute(
            "INSERT INTO devices (id, user_id, name, created_at, conn_fpr, conn_spki, approval_spki, cert_der)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                device_id,
                user_id,
                name,
                now,
                fingerprint.0.to_vec(),
                request.connection_spki,
                request.approval_spki,
                cert
            ],
        )?;
        let device = Device {
            id: device_id,
            user_id: user_id.to_string(),
            name,
            created_at: now,
            last_seen: None,
            revoked: false,
            connection_fingerprint: fingerprint,
            approval_spki: request.approval_spki,
        };
        Ok((device, cert))
    }

    /// Makes a new recovery code for `user_id`, replacing any old one.
    fn new_recovery_sheet(&self, tx: &Connection, user_id: &str) -> Result<RecoverySheet, CoreError> {
        let code = secret::new_recovery_code()?;
        let phc = secret::argon2_hash(&secret::normalise_code(code.expose()))?;
        tx.execute("UPDATE users SET recovery_hash = ?2 WHERE id = ?1", params![user_id, phc])?;
        Ok(RecoverySheet { nas_fingerprint: self.nas_fingerprint.to_hex(), code })
    }

    // ----- devices -------------------------------------------------------------

    /// The person's phones that are still paired.
    pub fn list_devices(&self, user_id: &str) -> Result<Vec<Device>, CoreError> {
        let db = self.db()?;
        let mut stmt = db.prepare(&format!(
            "SELECT {DEVICE_COLS} FROM devices WHERE user_id = ?1 AND revoked_at IS NULL ORDER BY created_at, id"
        ))?;
        let rows = stmt.query_map([user_id], device_from_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Revokes one of `user_id`'s phones. Another user's phone looks like a missing one.
    pub fn revoke_device(&self, user_id: &str, device_id: &str) -> Result<(), CoreError> {
        let now = self.clock.now();
        let db = self.db()?;
        let changed = db.execute(
            "UPDATE devices SET revoked_at = ?3 WHERE id = ?1 AND user_id = ?2 AND revoked_at IS NULL",
            params![device_id, user_id, now],
        )?;
        if changed == 0 {
            return Err(CoreError::NotFound);
        }
        Self::audit(&db, now, Some(user_id), "device_revoked", device_id)?;
        Ok(())
    }

    /// The active phone holding this connection key, recording that it was seen now.
    pub fn authenticate(&self, fingerprint: &Fingerprint) -> Result<Option<Device>, CoreError> {
        let now = self.clock.now();
        let db = self.db()?;
        let device = db
            .query_row(
                &format!(
                    "SELECT {DEVICE_COLS} FROM devices d WHERE conn_fpr = ?1 AND revoked_at IS NULL
                     AND EXISTS (SELECT 1 FROM users u WHERE u.id = d.user_id AND u.removed_at IS NULL)"
                ),
                [fingerprint.0.to_vec()],
                device_from_row,
            )
            .optional()?;
        if let Some(d) = &device {
            db.execute("UPDATE devices SET last_seen = ?2 WHERE id = ?1", params![d.id, now])?;
        }
        Ok(device.map(|d| Device { last_seen: Some(now), ..d }))
    }

    // ----- audit ---------------------------------------------------------------

    /// The most recent audit entries, newest first.
    pub fn audit_log(&self, limit: u32) -> Result<Vec<AuditEntry>, CoreError> {
        let db = self.db()?;
        let mut stmt = db.prepare("SELECT at, user_id, event, detail FROM audit ORDER BY id DESC LIMIT ?1")?;
        let rows = stmt.query_map([limit], |r| {
            Ok(AuditEntry { at: r.get(0)?, user_id: r.get(1)?, event: r.get(2)?, detail: r.get(3)? })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

impl PhoneRegistry for Core {
    fn is_active(&self, fingerprint: &Fingerprint) -> bool {
        matches!(self.authenticate(fingerprint), Ok(Some(_)))
    }
}

#[cfg(test)]
mod tests;
