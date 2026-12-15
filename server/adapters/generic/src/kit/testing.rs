//! Helpers for adapter tests: a fixture config and a conformance harness that
//! "creates shares" by writing an smb.conf-style file. Only built for tests.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

use argon2::{Argon2, PasswordHasher};
use lanroll_adapter_api::AdapterError;
use lanroll_adapter_api::conformance::Harness;

use super::{CommonConfig, canonical};

/// The admin password every fixture config accepts.
pub const PASSWORD: &str = "correct horse battery";

/// A config whose NAS files live under `root`.
pub fn config(root: &Path) -> CommonConfig {
    let phc = Argon2::default()
        .hash_password_with_salt(PASSWORD.as_bytes(), b"0123456789abcdef")
        .map(|h| h.to_string())
        .unwrap_or_default();
    CommonConfig {
        lan_subnets: vec!["192.168.1.0/24".parse().unwrap_or_else(|_| unreachable!())],
        admin_user: "admin".into(),
        admin_password_hash: phc,
        account_name: "lanroll".into(),
        root: root.to_path_buf(),
        path_map: None,
    }
}

/// Writes `text` to `path` under `root`, creating folders.
pub fn put(root: &Path, path: &str, text: &str) -> std::io::Result<()> {
    let full = root.join(path.trim_start_matches('/'));
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(full, text)
}

/// A harness that lists shares in an smb.conf-style file, using NAS paths.
pub struct SmbFileHarness {
    file: PathBuf,
    root: PathBuf,
    shares: RefCell<Vec<PathBuf>>,
}

impl SmbFileHarness {
    /// Shares go into `file` (a real path); paths are written relative to `root`.
    pub fn new(file: PathBuf, root: &Path) -> Self {
        Self { file, root: canonical(root), shares: RefCell::new(vec![]) }
    }

    fn write(&self) -> Result<(), AdapterError> {
        let body: String = self
            .shares
            .borrow()
            .iter()
            .enumerate()
            .map(|(i, p)| format!("[s{i}]\n  path = {}\n", p.display()))
            .collect();
        if let Some(parent) = self.file.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&self.file, body)?;
        Ok(())
    }
}

impl Harness for SmbFileHarness {
    fn create_share(&self, path: &Path) -> Result<(), AdapterError> {
        let real = canonical(path);
        let nas = real.strip_prefix(&self.root).map(|p| Path::new("/").join(p)).unwrap_or(real);
        self.shares.borrow_mut().push(nas);
        self.write()
    }
    fn remove_shares(&self) -> Result<(), AdapterError> {
        self.shares.borrow_mut().clear();
        self.write()
    }
    fn admin_credentials(&self) -> (String, String) {
        ("admin".into(), PASSWORD.into())
    }
    fn non_admin_credentials(&self) -> Option<(String, String)> {
        Some(("guest".into(), PASSWORD.into()))
    }
}
