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

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use argon2::{Argon2, PasswordVerifier};
use ipnet::IpNet;
use lanroll_adapter_api::{AdapterError, AdminAuthenticator, NasAdapter, ServiceAccount, is_local_network};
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

/// Reads a share config file. Missing means "no shares of this kind";
/// any other error means we can't tell, which is unsafe.
fn read_share_file(path: &Path) -> Result<Option<String>, AdapterError> {
    match fs::read_to_string(path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(AdapterError::CannotVerify(format!("{}: {e}", path.display()))),
    }
}

/// `path = ...` values from an smb.conf.
pub fn parse_smb_paths(conf: &str) -> Vec<PathBuf> {
    conf.lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#') && !l.starts_with(';'))
        .filter_map(|l| l.split_once('='))
        .filter(|(k, _)| k.trim().eq_ignore_ascii_case("path"))
        .map(|(_, v)| PathBuf::from(v.trim().trim_matches('"')))
        .filter(|p| !p.as_os_str().is_empty())
        .collect()
}

/// Exported paths from an `/etc/exports` file.
pub fn parse_nfs_exports(exports: &str) -> Vec<PathBuf> {
    exports
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            if let Some(rest) = l.strip_prefix('"') {
                rest.split_once('"').map(|(p, _)| p.to_string())
            } else {
                l.split_whitespace().next().map(str::to_string)
            }
        })
        .map(PathBuf::from)
        .collect()
}

fn canonical(p: &Path) -> PathBuf {
    fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// True if `a` and `b` overlap (either contains the other).
fn overlaps(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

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

    fn ensure_service_account(&self) -> Result<ServiceAccount, AdapterError> {
        Ok(ServiceAccount {
            name: self.config.account_name.clone(),
            uid: rustix::process::getuid().as_raw(),
            gid: rustix::process::getgid().as_raw(),
        })
    }

    fn secure_store(&self, path: &Path, account: &ServiceAccount) -> Result<(), AdapterError> {
        fs::create_dir_all(path)?;
        let meta = fs::metadata(path)?;
        if meta.uid() != account.uid || meta.gid() != account.gid {
            std::os::unix::fs::chown(path, Some(account.uid), Some(account.gid))
                .map_err(|e| AdapterError::Permissions(format!("cannot give the store to {}: {e}", account.name)))?;
        }
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
        let meta = fs::metadata(path)?;
        if meta.permissions().mode() & 0o777 != 0o700 {
            return Err(AdapterError::Permissions("store mode is not 0700".into()));
        }
        Ok(())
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

        for (kind, share) in shared {
            if overlaps(&store, &canonical(&share)) {
                return Err(AdapterError::Shared { share: format!("{kind}:{}", share.display()) });
            }
        }
        Ok(())
    }

    fn admin_auth(&self) -> Box<dyn AdminAuthenticator> {
        Box::new(PasswordAuth { user: self.config.admin_user.clone(), phc: self.config.admin_password_hash.clone() })
    }

    fn lan_subnets(&self) -> Result<Vec<IpNet>, AdapterError> {
        if self.config.lan_subnets.is_empty() {
            return Err(AdapterError::Config("lan_subnets must list your home network".into()));
        }
        if let Some(bad) = self.config.lan_subnets.iter().find(|n| !is_local_network(n)) {
            return Err(AdapterError::Config(format!("{bad} is not a home network")));
        }
        Ok(self.config.lan_subnets.clone())
    }
}

struct PasswordAuth {
    user: String,
    phc: String,
}

impl AdminAuthenticator for PasswordAuth {
    fn verify(&self, username: &str, password: &str) -> Result<bool, AdapterError> {
        // Always run the hash so a wrong username takes as long as a wrong password.
        let password_ok = Argon2::default().verify_password(password.as_bytes(), self.phc.as_str()).is_ok();
        let user_ok = subtle_eq(username.as_bytes(), self.user.as_bytes());
        Ok(password_ok && user_ok)
    }
}

fn subtle_eq(a: &[u8], b: &[u8]) -> bool {
    use subtle::ConstantTimeEq;
    a.len() == b.len() && bool::from(a.ct_eq(b))
}

#[cfg(test)]
mod tests;
