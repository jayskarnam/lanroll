//! Approval signatures (ADR-0005, docs/PROTOCOL.md "Approval signatures").
//!
//! Dangerous actions (delete, purge, approving and revoking phones) need a
//! signature from the phone's approval key, which only works after Face ID /
//! fingerprint / passcode. Each signature covers one request and uses a fresh
//! single-use nonce that expires after 60 seconds.

use data_encoding::BASE64;
use rusqlite::{OptionalExtension, params};

use crate::{Core, CoreError, Device, secret};

/// How long an approval nonce stays valid.
pub const NONCE_TTL_SECS: i64 = 60;

/// The exact bytes a phone signs for one request.
pub fn approval_message(method: &str, path: &str, body: &[u8], nonce: &str) -> Vec<u8> {
    format!("lanroll-approval-v1\n{method}\n{path}\n{}\n{nonce}", hex::encode(secret::sha256(body))).into_bytes()
}

impl Core {
    /// A fresh nonce for `device` to sign (base64 of 32 random bytes).
    pub fn create_approval_nonce(&self, device: &Device) -> Result<String, CoreError> {
        let nonce = BASE64.encode(&secret::random_bytes::<32>()?);
        let now = self.clock.now();
        let db = self.db()?;
        // Old nonces are useless; drop them as we go.
        db.execute("DELETE FROM approval_nonces WHERE expires_at < ?1", [now - NONCE_TTL_SECS])?;
        db.execute(
            "INSERT INTO approval_nonces (nonce, device_id, expires_at) VALUES (?1, ?2, ?3)",
            params![nonce, device.id, now + NONCE_TTL_SECS],
        )?;
        Ok(nonce)
    }

    /// Checks an approval for one request. The nonce is used up whether or not
    /// the signature is right, so it can never be tried twice.
    pub fn check_approval(
        &self,
        device: &Device,
        method: &str,
        path: &str,
        body: &[u8],
        nonce: &str,
        signature_b64: &str,
    ) -> Result<(), CoreError> {
        let now = self.clock.now();
        let row: Option<i64> = {
            let db = self.db()?;
            let row = db
                .query_row(
                    "SELECT expires_at FROM approval_nonces WHERE nonce = ?1 AND device_id = ?2 AND used_at IS NULL",
                    params![nonce, device.id],
                    |r| r.get(0),
                )
                .optional()?;
            if row.is_some() {
                db.execute("UPDATE approval_nonces SET used_at = ?2 WHERE nonce = ?1", params![nonce, now])?;
            }
            row
        };
        let expires_at = row.ok_or(CoreError::ApprovalInvalid)?;
        if now >= expires_at {
            return Err(CoreError::NonceExpired);
        }
        let signature = BASE64.decode(signature_b64.as_bytes()).map_err(|_| CoreError::ApprovalInvalid)?;
        let message = approval_message(method, path, body, nonce);
        if lanroll_tls::verify_p256_signature(&device.approval_spki, &message, &signature) {
            Ok(())
        } else {
            Self::audit(&*self.db()?, now, Some(&device.user_id), "approval_rejected", &device.id)?;
            Err(CoreError::ApprovalInvalid)
        }
    }
}

#[cfg(test)]
mod tests;
