//! The Synology adapter: DSM 7 and later, installed as a DSM package.
//!
//! On DSM every top-level folder of a volume (`/volume1/photo`, ...) is a
//! *shared folder*, which File Station, SMB, AFP, NFS, WebDAV, FTP and Synology
//! Photos can all expose depending on its permissions. So the store must live in a
//! system folder whose name starts with `@` (DSM 7 packages use
//! `/volumeN/@appdata/<package>`). Those never appear as shares. As a second
//! check the adapter also reads DSM's Samba and NFS config.
//!
//! Admin sign-in uses Lanroll's own admin password for now (see the README).
#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use ipnet::IpNet;
use lanroll_adapter_api::{AdapterError, AdminAuthenticator, NasAdapter, ServiceAccount};
use lanroll_adapter_generic::kit::{self, CommonConfig, PasswordAuth};

/// Settings for the Synology adapter (the `[synology]` table).
pub type SynologyConfig = CommonConfig;

/// The Synology adapter.
#[derive(Debug, Clone)]
pub struct SynologyAdapter {
    config: SynologyConfig,
}

impl SynologyAdapter {
    /// Creates the adapter from its config.
    pub fn new(config: SynologyConfig) -> Self {
        Self { config }
    }

    /// The DSM major version from `/etc.defaults/VERSION`, if this is DSM.
    fn dsm_major(&self) -> Option<u32> {
        let text = fs::read_to_string(self.config.at("/etc.defaults/VERSION")).ok()?;
        dsm_major_version(&text)
    }
}

/// `majorversion="7"` from DSM's VERSION file.
pub fn dsm_major_version(text: &str) -> Option<u32> {
    text.lines()
        .filter_map(|l| l.trim().split_once('='))
        .find(|(k, _)| k.trim() == "majorversion")
        .and_then(|(_, v)| v.trim().trim_matches('"').parse().ok())
}

/// True for `volume1`, `volume12`, `volumeUSB1`, ...
fn is_volume(name: &str) -> bool {
    let digits = name.strip_prefix("volumeUSB").or_else(|| name.strip_prefix("volume"));
    digits.is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
}

/// DSM's rule: inside a volume, only `@`-folders are private to the system.
pub fn check_dsm_location(nas_path: &Path) -> Result<(), AdapterError> {
    let parts = kit::parts_below(nas_path, Path::new("/"))
        .ok_or_else(|| AdapterError::CannotVerify(format!("{} is not an absolute path", nas_path.display())))?;
    match parts.as_slice() {
        [vol, top, ..] if is_volume(vol) && top.starts_with('@') => Ok(()),
        [vol, top, ..] if is_volume(vol) => {
            Err(AdapterError::Shared { share: format!("dsm-shared-folder:/{vol}/{top}") })
        }
        [vol] if is_volume(vol) => Err(AdapterError::Shared { share: format!("dsm-volume:/{vol}") }),
        _ => Err(AdapterError::CannotVerify("the store must be on a DSM volume, in /volumeN/@appdata".into())),
    }
}

impl NasAdapter for SynologyAdapter {
    fn id(&self) -> &'static str {
        "synology"
    }

    fn detect(&self) -> Result<bool, AdapterError> {
        Ok(self.dsm_major().is_some_and(|v| v >= 7))
    }

    fn storage_candidates(&self) -> Result<Vec<PathBuf>, AdapterError> {
        let mut out = Vec::new();
        let Ok(entries) = fs::read_dir(&self.config.root) else { return Ok(out) };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let appdata = e.path().join("@appdata");
            if is_volume(&name) && appdata.is_dir() {
                out.push(appdata.join("lanroll"));
            }
        }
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
        check_dsm_location(&store)?;
        let c = &self.config;
        let shares = kit::shares_from_files(
            &[c.at("/etc/samba/smb.share.conf"), c.at("/etc/samba/smb.conf")],
            &[c.at("/etc/exports")],
        )?;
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
