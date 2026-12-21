//! Adding phones without the admin page: approval from a phone you already
//! have, and recovery with the recovery sheet when every phone is lost.

use rusqlite::{OptionalExtension, params};

use crate::{
    AuditEntry, Core, CoreError, Device, PairRequest, RecoverySheet, User, check_name, secret, validate_p256_spki,
};

/// How long a "new phone wants access" request waits for approval.
pub const PAIR_REQUEST_TTL_SECS: i64 = 5 * 60;
/// Most requests that may wait at once, NAS-wide.
pub const MAX_PENDING_REQUESTS: i64 = 20;
/// Recovery attempts allowed per address per hour before a lockout.
pub const RECOVERY_ATTEMPTS_PER_HOUR: i64 = 5;

/// A request from a new phone, as shown on a paired phone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingRequest {
    /// Request id.
    pub id: String,
    /// What the new phone calls itself.
    pub device_name: String,
    /// The 6-digit code both screens show.
    pub code: String,
    /// Unix seconds.
    pub created_at: i64,
}

/// Where a request stands, as seen by the new phone.
#[derive(Debug, PartialEq, Eq)]
pub enum RequestStatus {
    /// Nobody has answered yet.
    Waiting,
    /// Approved: here is the certificate.
    Approved {
        /// The new phone's id.
        device_id: String,
        /// Whose phone it now is.
        user_id: String,
        /// DER client certificate.
        client_cert_der: Vec<u8>,
    },
    /// Someone said no.
    Denied,
    /// Nobody answered in time.
    Expired,
}

/// What a successful recovery returns.
#[derive(Debug)]
pub struct RecoverOutcome {
    /// The person recovered.
    pub user: User,
    /// The new phone.
    pub device: Device,
    /// DER client certificate for it.
    pub client_cert_der: Vec<u8>,
    /// The new recovery sheet; the old one no longer works.
    pub new_sheet: RecoverySheet,
    /// How many of the person's other phones were revoked.
    pub revoked: usize,
}

/// Audit events a person's phones are told about.
const ACTIVITY_EVENTS: &[&str] =
    &["device_paired", "device_approved", "device_revoked", "recovered", "approval_rejected", "user_removed"];

/// A waiting request row: code, device name, connection SPKI, approval SPKI, expiry.
type WaitingRequest = (String, String, Vec<u8>, Vec<u8>, i64);

impl Core {
    /// A new phone asks to join. Returns `(request_id, six-digit code)`.
    pub fn create_pair_request(&self, request: PairRequest) -> Result<(String, String), CoreError> {
        let name = check_name(&request.device_name)?;
        validate_p256_spki(&request.connection_spki)?;
        validate_p256_spki(&request.approval_spki)?;
        let now = self.clock.now();
        let db = self.db()?;
        db.execute("DELETE FROM pair_requests WHERE expires_at <= ?1 AND state = 'waiting'", [now])?;
        let pending: i64 =
            db.query_row("SELECT COUNT(*) FROM pair_requests WHERE state = 'waiting'", [], |r| r.get(0))?;
        if pending >= MAX_PENDING_REQUESTS {
            return Err(CoreError::RateLimited);
        }
        let id = secret::new_id("r")?;
        let n = u32::from_be_bytes(secret::random_bytes::<4>()?) % 1_000_000;
        let code = format!("{n:06}");
        db.execute(
            "INSERT INTO pair_requests (id, code, device_name, conn_spki, approval_spki, created_at, expires_at, state)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'waiting')",
            params![id, code, name, request.connection_spki, request.approval_spki, now, now + PAIR_REQUEST_TTL_SECS],
        )?;
        Ok((id, code))
    }

    /// Requests still waiting for an answer.
    pub fn pending_pair_requests(&self) -> Result<Vec<PendingRequest>, CoreError> {
        let now = self.clock.now();
        let db = self.db()?;
        let mut stmt = db.prepare(
            "SELECT id, device_name, code, created_at FROM pair_requests
             WHERE state = 'waiting' AND expires_at > ?1 ORDER BY created_at",
        )?;
        let rows = stmt.query_map([now], |r| {
            Ok(PendingRequest { id: r.get(0)?, device_name: r.get(1)?, code: r.get(2)?, created_at: r.get(3)? })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// A paired phone approves a request: the new phone joins the approver's person.
    /// The code must match what the new phone shows. Callers must have checked
    /// an approval signature from `approver`.
    pub fn approve_pair_request(&self, approver: &Device, request_id: &str, code: &str) -> Result<Device, CoreError> {
        let now = self.clock.now();
        let mut db = self.db()?;
        let tx = db.transaction()?;
        let row: Option<WaitingRequest> = tx
            .query_row(
                "SELECT code, device_name, conn_spki, approval_spki, expires_at FROM pair_requests
                 WHERE id = ?1 AND state = 'waiting'",
                [request_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let Some((expected, name, conn, appr, expires_at)) = row else {
            return Err(CoreError::NotFound);
        };
        if now >= expires_at {
            return Err(CoreError::NotFound);
        }
        if !secret::ct_eq(expected.as_bytes(), code.as_bytes()) {
            return Err(CoreError::SecretInvalid);
        }
        let request = PairRequest { device_name: name.clone(), connection_spki: conn, approval_spki: appr };
        let (device, cert) = self.insert_device(&tx, &approver.user_id, name, request, now)?;
        tx.execute(
            "UPDATE pair_requests SET state = 'approved', device_id = ?2, user_id = ?3, cert_der = ?4 WHERE id = ?1",
            params![request_id, device.id, approver.user_id, cert],
        )?;
        Self::audit(&tx, now, Some(&approver.user_id), "device_approved", &device.id)?;
        tx.commit()?;
        Ok(device)
    }

    /// Says no to a request.
    pub fn deny_pair_request(&self, request_id: &str) -> Result<(), CoreError> {
        let changed = self
            .db()?
            .execute("UPDATE pair_requests SET state = 'denied' WHERE id = ?1 AND state = 'waiting'", [request_id])?;
        if changed == 0 {
            return Err(CoreError::NotFound);
        }
        Ok(())
    }

    /// What the new phone sees when it asks how its request is going.
    pub fn pair_request_status(&self, request_id: &str) -> Result<RequestStatus, CoreError> {
        let now = self.clock.now();
        type Row = (String, i64, Option<String>, Option<String>, Option<Vec<u8>>);
        let row: Option<Row> = self
            .db()?
            .query_row(
                "SELECT state, expires_at, device_id, user_id, cert_der FROM pair_requests WHERE id = ?1",
                [request_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        match row.ok_or(CoreError::NotFound)? {
            (state, _, Some(device_id), Some(user_id), Some(client_cert_der)) if state == "approved" => {
                Ok(RequestStatus::Approved { device_id, user_id, client_cert_der })
            }
            (state, _, _, _, _) if state == "denied" => Ok(RequestStatus::Denied),
            (_, expires_at, _, _, _) if now >= expires_at => Ok(RequestStatus::Expired),
            _ => Ok(RequestStatus::Waiting),
        }
    }

    // ----- recovery ------------------------------------------------------------

    /// Counts one recovery attempt from `ip` and refuses if the address is locked
    /// or has used up its attempts for the hour (which locks it).
    fn recovery_gate(&self, ip: &str) -> Result<(), CoreError> {
        let now = self.clock.now();
        let db = self.db()?;
        let locked: bool =
            db.query_row("SELECT EXISTS(SELECT 1 FROM recovery_lockouts WHERE ip = ?1)", [ip], |r| r.get(0))?;
        if locked {
            return Err(CoreError::LockedOut);
        }
        let recent: i64 = db.query_row(
            "SELECT COUNT(*) FROM recovery_attempts WHERE ip = ?1 AND at > ?2",
            params![ip, now - 3600],
            |r| r.get(0),
        )?;
        if recent >= RECOVERY_ATTEMPTS_PER_HOUR {
            db.execute("INSERT OR IGNORE INTO recovery_lockouts (ip, locked_at) VALUES (?1, ?2)", params![ip, now])?;
            Self::audit(&db, now, None, "recovery_locked", ip)?;
            return Err(CoreError::LockedOut);
        }
        db.execute("INSERT INTO recovery_attempts (ip, at) VALUES (?1, ?2)", params![ip, now])?;
        Ok(())
    }

    /// Finds whose recovery code this is. Every person's hash is checked every
    /// time, so the time taken doesn't reveal anything.
    fn user_for_recovery_code(&self, code: &str) -> Result<Option<User>, CoreError> {
        let normalised = secret::normalise_code(code);
        let candidates: Vec<(String, String)> = {
            let db = self.db()?;
            let mut stmt = db.prepare(
                "SELECT id, recovery_hash FROM users WHERE recovery_hash IS NOT NULL AND removed_at IS NULL",
            )?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<Result<_, _>>()?
        };
        let mut found = None;
        for (id, phc) in candidates {
            if secret::argon2_verify(&normalised, &phc) && found.is_none() {
                found = Some(id);
            }
        }
        found.map(|id| self.get_user(&id)).transpose()
    }

    /// Step 1 of recovery: checks the code and shows whose it is and their
    /// phones, so the person can choose which to keep. Changes nothing.
    pub fn recovery_check(&self, ip: &str, code: &str) -> Result<(User, Vec<Device>), CoreError> {
        self.recovery_gate(ip)?;
        let Some(user) = self.user_for_recovery_code(code)? else {
            Self::audit(&*self.db()?, self.clock.now(), None, "recovery_failed", ip)?;
            return Err(CoreError::SecretInvalid);
        };
        let devices = self.list_devices(&user.id)?;
        Ok((user, devices))
    }

    /// Step 2 of recovery: pairs the new phone, revokes every other phone of the
    /// person except those in `keep_device_ids` (by default, all of them), and
    /// replaces the recovery code so the old sheet stops working.
    pub fn recover(
        &self,
        ip: &str,
        code: &str,
        request: PairRequest,
        keep_device_ids: &[String],
    ) -> Result<RecoverOutcome, CoreError> {
        let name = check_name(&request.device_name)?;
        validate_p256_spki(&request.connection_spki)?;
        validate_p256_spki(&request.approval_spki)?;
        self.recovery_gate(ip)?;
        let Some(user) = self.user_for_recovery_code(code)? else {
            Self::audit(&*self.db()?, self.clock.now(), None, "recovery_failed", ip)?;
            return Err(CoreError::SecretInvalid);
        };
        let now = self.clock.now();
        let mut db = self.db()?;
        let tx = db.transaction()?;
        let others: Vec<String> = {
            let mut stmt = tx.prepare("SELECT id FROM devices WHERE user_id = ?1 AND revoked_at IS NULL")?;
            let rows = stmt.query_map([&user.id], |r| r.get(0))?;
            rows.collect::<Result<_, _>>()?
        };
        let mut revoked = 0;
        for id in others.iter().filter(|id| !keep_device_ids.contains(id)) {
            tx.execute("UPDATE devices SET revoked_at = ?2 WHERE id = ?1", params![id, now])?;
            Self::audit(&tx, now, Some(&user.id), "device_revoked", id)?;
            revoked += 1;
        }
        let (device, cert) = self.insert_device(&tx, &user.id, name, request, now)?;
        let new_sheet = self.new_recovery_sheet(&tx, &user.id)?;
        tx.execute("DELETE FROM recovery_attempts WHERE ip = ?1", [ip])?;
        Self::audit(&tx, now, Some(&user.id), "recovered", &device.id)?;
        tx.commit()?;
        Ok(RecoverOutcome { user, device, client_cert_der: cert, new_sheet, revoked })
    }

    /// Addresses locked out of recovery (admin view).
    pub fn recovery_lockouts(&self) -> Result<Vec<(String, i64)>, CoreError> {
        let db = self.db()?;
        let mut stmt = db.prepare("SELECT ip, locked_at FROM recovery_lockouts ORDER BY locked_at")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Clears every recovery lockout and attempt count (admin action).
    pub fn clear_recovery_lockouts(&self) -> Result<usize, CoreError> {
        let now = self.clock.now();
        let db = self.db()?;
        let n = db.execute("DELETE FROM recovery_lockouts", [])?;
        db.execute("DELETE FROM recovery_attempts", [])?;
        Self::audit(&db, now, None, "recovery_lockouts_cleared", &n.to_string())?;
        Ok(n)
    }

    /// Recent security events for `user_id`'s phones to show as notifications.
    pub fn activity(&self, user_id: &str, since: i64) -> Result<Vec<AuditEntry>, CoreError> {
        let db = self.db()?;
        let marks = vec!["?"; ACTIVITY_EVENTS.len()].join(",");
        let mut stmt = db.prepare(&format!(
            "SELECT at, user_id, event, detail FROM audit WHERE user_id = ? AND at > ? AND event IN ({marks}) ORDER BY id"
        ))?;
        let mut args: Vec<&dyn rusqlite::ToSql> = vec![&user_id, &since];
        args.extend(ACTIVITY_EVENTS.iter().map(|e| e as &dyn rusqlite::ToSql));
        let rows = stmt.query_map(args.as_slice(), |r| {
            Ok(AuditEntry { at: r.get(0)?, user_id: r.get(1)?, event: r.get(2)?, detail: r.get(3)? })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

#[cfg(test)]
mod tests;
