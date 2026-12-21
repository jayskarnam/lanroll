//! Random values, secrets that never print, and hashing helpers.

use std::fmt;

use argon2::{Argon2, PasswordHasher, PasswordVerifier};
use data_encoding::BASE32_NOPAD;
use zeroize::Zeroizing;

use crate::CoreError;

/// A secret string (pairing code, recovery code, password). Wiped from memory
/// when dropped and never shown by `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    /// Wraps a string as a secret.
    pub fn new(value: impl Into<String>) -> Self {
        Self(Zeroizing::new(value.into()))
    }

    /// The secret text. Only call this where the value must leave the server
    /// (for example, in the response that shows a pairing code to the admin).
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret([redacted])")
    }
}

/// Fills `N` bytes from the operating system's secure random generator.
pub fn random_bytes<const N: usize>() -> Result<[u8; N], CoreError> {
    let mut buf = [0u8; N];
    aws_lc_rs::rand::fill(&mut buf).map_err(|_| CoreError::Internal("random generator failed".into()))?;
    Ok(buf)
}

/// A new random identifier with a readable prefix, for example `u_k3...`.
pub fn new_id(prefix: &str) -> Result<String, CoreError> {
    let bytes: [u8; 16] = random_bytes()?;
    Ok(format!("{prefix}_{}", BASE32_NOPAD.encode(&bytes).to_ascii_lowercase()))
}

/// SHA-256 of `data`.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let digest = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, data);
    let mut out = [0u8; 32];
    out.copy_from_slice(digest.as_ref());
    out
}

/// Normalises a code typed by a person: removes spaces and dashes, upper-cases.
pub fn normalise_code(input: &str) -> String {
    input.chars().filter(|c| !c.is_whitespace() && *c != '-').collect::<String>().to_ascii_uppercase()
}

/// A new pairing code: 128 random bits as 26 Base32 characters.
pub fn new_pairing_code() -> Result<Secret, CoreError> {
    let bytes: Zeroizing<[u8; 16]> = Zeroizing::new(random_bytes()?);
    Ok(Secret::new(BASE32_NOPAD.encode(bytes.as_ref())))
}

/// A new recovery code: 160 random bits as 32 Base32 characters, shown as
/// eight groups of four (`ABCD-EFGH-...`).
pub fn new_recovery_code() -> Result<Secret, CoreError> {
    let bytes: Zeroizing<[u8; 20]> = Zeroizing::new(random_bytes()?);
    let raw = Zeroizing::new(BASE32_NOPAD.encode(bytes.as_ref()));
    let grouped: Vec<&str> = raw.as_bytes().chunks(4).filter_map(|c| std::str::from_utf8(c).ok()).collect();
    Ok(Secret::new(grouped.join("-")))
}

/// Argon2id hash (PHC string) of a secret, with a fresh random salt.
pub fn argon2_hash(secret: &str) -> Result<String, CoreError> {
    let salt: [u8; 16] = random_bytes()?;
    Argon2::default()
        .hash_password_with_salt(secret.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| CoreError::Internal(format!("argon2: {e}")))
}

/// Checks a secret against an Argon2id PHC string. The comparison inside
/// argon2 is constant-time.
pub fn argon2_verify(secret: &str, phc: &str) -> bool {
    Argon2::default().verify_password(secret.as_bytes(), phc).is_ok()
}

/// Constant-time equality for byte strings.
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    use subtle::ConstantTimeEq;
    a.len() == b.len() && bool::from(a.ct_eq(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_never_print() {
        let s = Secret::new("hunter2");
        assert_eq!(format!("{s:?}"), "Secret([redacted])");
        assert_eq!(s.expose(), "hunter2");
    }

    #[test]
    fn ids_and_codes_have_expected_shape() -> Result<(), CoreError> {
        let id = new_id("u")?;
        assert!(id.starts_with("u_") && id.len() == 2 + 26);
        assert_ne!(new_id("u")?, id);

        let pairing = new_pairing_code()?;
        assert_eq!(pairing.expose().len(), 26);
        assert!(pairing.expose().chars().all(|c| c.is_ascii_uppercase() || ('2'..='7').contains(&c)));

        let recovery = new_recovery_code()?;
        let groups: Vec<&str> = recovery.expose().split('-').collect();
        assert_eq!(groups.len(), 8);
        assert!(groups.iter().all(|g| g.len() == 4));
        Ok(())
    }

    #[test]
    fn normalisation_ignores_case_spaces_and_dashes() {
        assert_eq!(normalise_code(" abcd-efgh ijkl "), "ABCDEFGHIJKL");
    }

    #[test]
    fn argon2_round_trip() -> Result<(), CoreError> {
        let phc = argon2_hash("CORRECT")?;
        assert!(phc.starts_with("$argon2id$"));
        assert!(argon2_verify("CORRECT", &phc));
        assert!(!argon2_verify("WRONG", &phc));
        assert!(!argon2_verify("CORRECT", "not-a-phc-string"));
        Ok(())
    }

    #[test]
    fn constant_time_compare() {
        assert!(ct_eq(b"abc", b"abc"));
        assert!(!ct_eq(b"abc", b"abd"));
        assert!(!ct_eq(b"abc", b"ab"));
        assert_eq!(sha256(b"").len(), 32);
    }
}
