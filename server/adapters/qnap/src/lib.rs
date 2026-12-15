//! The QNAP adapter: QTS 5 and QuTS hero, installed as a QPKG.
//!
//! On QNAP every top-level folder of a data volume (`/share/CACHEDEV1_DATA/Public`,
//! ...) is a shared folder that File Station, SMB, NFS, AFP, WebDAV, FTP and QuMagie
//! can expose. Folders starting with `.` (such as `.qpkg`) are system folders and
//! never appear as shares, so the store goes in `/share/<VOLUME>_DATA/.lanroll`.
//! As a second check the adapter reads QNAP's Samba and NFS config.
//!
//! Admin sign-in uses Lanroll's own admin password for now (see the README).
#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use ipnet::IpNet;
use lanroll_adapter_api::{AdapterError, AdminAuthenticator, NasAdapter, ServiceAccount};
use lanroll_adapter_generic::kit::{self, CommonConfig, PasswordAuth};

/// Settings for the QNAP adapter (the `[qnap]` table).
pub type QnapConfig = CommonConfig;

/// The QNAP adapter.
#[derive(Debug, Clone)]
pub struct QnapAdapter {
    config: QnapConfig,
}

impl QnapAdapter {
    /// Creates the adapter from its config.
    pub fn new(config: QnapConfig) -> Self {
        Self { config }
    }
}

/// True for data volume folders such as `CACHEDEV1_DATA`, `MD0_DATA`, `HDA_DATA`.
fn is_data_volume(name: &str) -> bool {
    name.len() > "_DATA".len()
        && name.ends_with("_DATA")
        && name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

/// QNAP's rule: inside a data volume, only `.`-folders are private to the system.
pub fn check_qnap_location(nas_path: &Path) -> Result<(), AdapterError> {
    let parts = kit::parts_below(nas_path, Path::new("/share"))
        .ok_or_else(|| AdapterError::CannotVerify("the store must be in /share/<VOLUME>_DATA/.lanroll".into()))?;
    match parts.as_slice() {
        [vol, top, ..] if is_data_volume(vol) && top.starts_with('.') => Ok(()),
        [vol, top, ..] if is_data_volume(vol) => {
            Err(AdapterError::Shared { share: format!("qnap-shared-folder:{top}") })
        }
        [vol] if is_data_volume(vol) => Err(AdapterError::Shared { share: format!("qnap-volume:{vol}") }),
        _ => Err(AdapterError::CannotVerify("the store must be in /share/<VOLUME>_DATA/.lanroll".into())),
    }
}

impl NasAdapter for QnapAdapter {
    fn id(&self) -> &'static str {
        "qnap"
    }

    fn detect(&self) -> Result<bool, AdapterError> {
        Ok(fs::read_to_string(self.config.at("/etc/config/uLinux.conf")).is_ok_and(|t| t.contains("[System]")))
    }

    fn storage_candidates(&self) -> Result<Vec<PathBuf>, AdapterError> {
        let Ok(entries) = fs::read_dir(self.config.at("/share")) else { return Ok(vec![]) };
        let mut out: Vec<PathBuf> = entries
            .flatten()
            .filter(|e| is_data_volume(&e.file_name().to_string_lossy()) && e.path().is_dir())
            .map(|e| e.path().join(".lanroll"))
            .collect();
        out.sort();
        Ok(out)
    }

    fn ensure_service_account(&self) -> Result<ServiceAccount, AdapterError> {
        Ok(kit::current_account(&self.config.account_name))
    }

    fn secure_store(&self, path: &Path, account: &ServiceAccount) -> Result<(), AdapterError> {
        kit::secure_dir(path, account)
    }

    fn verify_not_shared(&self, path: &Path) -> Result<(), AdapterError> {
        let store = self.config.nas_path(path)?;
        check_qnap_location(&store)?;
        let c = &self.config;
        let shares = kit::shares_from_files(&[c.at("/etc/config/smb.conf")], &[c.at("/etc/exports")])?;
        c.check_overlaps(&store, &shares)
    }

    fn admin_auth(&self) -> Box<dyn AdminAuthenticator> {
        Box::new(PasswordAuth::new(&self.config.admin_user, &self.config.admin_password_hash))
    }

    fn lan_subnets(&self) -> Result<Vec<IpNet>, AdapterError> {
        kit::checked_subnets(&self.config.lan_subnets)
    }
}

#[cfg(test)]
mod tests;
