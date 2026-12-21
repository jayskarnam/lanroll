//! The generic adapter: any Linux host running Lanroll in Docker or under systemd.
//!
//! It is the fallback, so `detect()` is always true and it must be tried last.
//! Because it can't know every NAS's admin system, the admin signs in with a
//! username and an Argon2id password hash from the server config.
//!
//! Share detection reads Samba (`smb.conf`) and NFS (`/etc/exports`) config, plus
//! any extra shared folders the admin lists (for WebDAV, FTP, or a NAS web UI).
//! If a share file exists but can't be read, the folder is treated as unsafe.
#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use ipnet::IpNet;
use lanroll_adapter_api::{AdapterError, AdminAuthenticator, NasAdapter, ServiceAccount};
use serde::Deserialize;

/// Settings for the generic adapter (the `[generic]` table in the server config).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GenericConfig {
    /// Folders the user may put the photo store in.
    #[serde(default)]
    pub storage_roots: Vec<PathBuf>,
    /// The home network(s). Required.
    pub lan_subnets: Vec<IpNet>,
    /// Samba config to check.
    #[serde(default = "default_smb_conf")]
    pub smb_conf: PathBuf,
    /// NFS exports file to check.
    #[serde(default = "default_nfs_exports")]
    pub nfs_exports: PathBuf,
    /// Other folders exposed by any service (WebDAV, FTP, the NAS's web file manager).
    #[serde(default)]
    pub extra_shared_paths: Vec<PathBuf>,
    /// Admin page username.
    pub admin_user: String,
    /// Argon2id PHC hash of the admin password (`lanroll-server hash-password`).
    pub admin_password_hash: String,
    /// Name to report for the service account.
    #[serde(default = "default_account_name")]
    pub account_name: String,
}

fn default_smb_conf() -> PathBuf {
    PathBuf::from("/etc/samba/smb.conf")
}
fn default_nfs_exports() -> PathBuf {
    PathBuf::from("/etc/exports")
}
fn default_account_name() -> String {
    "lanroll".into()
}

/// The generic adapter.
#[derive(Debug, Clone)]
pub struct GenericAdapter {
    config: GenericConfig,
}

impl GenericAdapter {
    /// Creates the adapter from its config.
    pub fn new(config: GenericConfig) -> Self {
        Self { config }
    }
}

pub mod kit;
use kit::{PasswordAuth, canonical, check_shares, read_share_file};
pub use kit::{parse_nfs_exports, parse_smb_paths};

impl NasAdapter for GenericAdapter {
    fn id(&self) -> &'static str {
        "generic"
    }

    fn detect(&self) -> Result<bool, AdapterError> {
        Ok(true)
    }

    fn storage_candidates(&self) -> Result<Vec<PathBuf>, AdapterError> {
        Ok(self.config.storage_roots.iter().filter(|p| p.is_dir()).cloned().collect())
    }

    fn secure_store(&self, path: &Path, account: &ServiceAccount) -> Result<(), AdapterError> {
        kit::secure_dir(path, account)
    }

    fn verify_not_shared(&self, path: &Path) -> Result<(), AdapterError> {
        let store = canonical(path);
        let mut shared: Vec<(String, PathBuf)> = Vec::new();
        if let Some(conf) = read_share_file(&self.config.smb_conf)? {
            shared.extend(parse_smb_paths(&conf).into_iter().map(|p| ("smb".to_string(), p)));
        }
        if let Some(exports) = read_share_file(&self.config.nfs_exports)? {
            shared.extend(parse_nfs_exports(&exports).into_iter().map(|p| ("nfs".to_string(), p)));
        }
        shared.extend(self.config.extra_shared_paths.iter().map(|p| ("configured".to_string(), p.clone())));

        check_shares(&store, &shared)
    }

    fn admin_auth(&self) -> Box<dyn AdminAuthenticator> {
        Box::new(PasswordAuth::new(&self.config.admin_user, &self.config.admin_password_hash))
    }

    fn lan_subnets(&self) -> Result<Vec<IpNet>, AdapterError> {
        kit::checked_subnets(&self.config.lan_subnets)
    }

    fn ensure_service_account(&self) -> Result<ServiceAccount, AdapterError> {
        Ok(kit::current_account(&self.config.account_name))
    }
}

#[cfg(test)]
mod tests;
