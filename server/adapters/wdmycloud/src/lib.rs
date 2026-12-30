//! The WD My Cloud adapter: My Cloud OS 5, installed as an app from the dashboard.
//!
//! On My Cloud every top-level folder of a data volume (`/mnt/HD/HD_a2/Public`, ...)
//! can be a share that SMB, NFS, AFP, FTP and WD's own apps expose. Share names can't
//! start with a dot, so the store goes in `/mnt/HD/<volume>/.lanroll`, outside every
//! share. As a second check the adapter reads the Samba and NFS config. My Cloud
//! always has a Samba config, so a missing one means "can't tell", not "no shares".
//!
//! Admin sign-in uses Lanroll's own admin password (see the README).
#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use ipnet::IpNet;
use lanroll_adapter_api::{AdapterError, AdminAuthenticator, NasAdapter, ServiceAccount};
use lanroll_adapter_generic::kit::{self, CommonConfig, PasswordAuth};

/// Settings for the WD My Cloud adapter (the `[wdmycloud]` table).
pub type WdMyCloudConfig = CommonConfig;

const SMB_CONF: &str = "/etc/samba/smb.conf";
/// How deep `include = ...` lines are followed before giving up.
const MAX_INCLUDES: usize = 32;

/// The WD My Cloud adapter.
#[derive(Debug, Clone)]
pub struct WdMyCloudAdapter {
    config: WdMyCloudConfig,
}

impl WdMyCloudAdapter {
    /// Creates the adapter from its config.
    pub fn new(config: WdMyCloudConfig) -> Self {
        Self { config }
    }

    /// Every Samba share, following `include` lines. Anything unreadable is an error.
    fn smb_shares(&self) -> Result<Vec<(String, PathBuf)>, AdapterError> {
        let mut files = vec![PathBuf::from(SMB_CONF)];
        let mut shares = Vec::new();
        let mut next = 0;
        while let Some(file) = files.get(next).cloned() {
            next += 1;
            if files.len() > MAX_INCLUDES {
                return Err(AdapterError::CannotVerify("too many Samba include files".into()));
            }
            let real = self.config.at(&file.to_string_lossy());
            let text = kit::read_share_file(&real)?
                .ok_or_else(|| AdapterError::CannotVerify(format!("{} is missing", file.display())))?;
            shares.extend(kit::parse_smb_paths(&text).into_iter().map(|p| ("smb".to_string(), p)));
            for include in smb_includes(&text)? {
                if !files.contains(&include) {
                    files.push(include);
                }
            }
        }
        Ok(shares)
    }
}

/// Files named by `include = ...`. Relative names and names with `%` variables
/// can't be resolved here, so they are refused.
pub fn smb_includes(conf: &str) -> Result<Vec<PathBuf>, AdapterError> {
    conf.lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#') && !l.starts_with(';'))
        .filter_map(|l| l.split_once('='))
        .filter(|(k, _)| k.trim().eq_ignore_ascii_case("include"))
        .map(|(_, v)| {
            let v = v.trim().trim_matches('"');
            if v.starts_with('/') && !v.contains('%') {
                Ok(PathBuf::from(v))
            } else {
                Err(AdapterError::CannotVerify(format!("can't follow the Samba include `{v}`")))
            }
        })
        .collect()
}

/// True for data volume folders such as `HD_a2` and `HD_b2`.
fn is_data_volume(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("HD_") else { return false };
    let mut chars = rest.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase()) && chars.as_str().parse::<u8>().is_ok()
}

/// My Cloud's rule: inside a data volume, only `.`-folders are never shares.
pub fn check_mycloud_location(nas_path: &Path) -> Result<(), AdapterError> {
    let wrong = || AdapterError::CannotVerify("the store must be in /mnt/HD/<volume>/.lanroll".into());
    let parts = kit::parts_below(nas_path, Path::new("/mnt/HD")).ok_or_else(wrong)?;
    match parts.as_slice() {
        [vol, top, ..] if is_data_volume(vol) && top.starts_with('.') => Ok(()),
        [vol, top, ..] if is_data_volume(vol) => {
            Err(AdapterError::Shared { share: format!("mycloud-shared-folder:{top}") })
        }
        [vol] if is_data_volume(vol) => Err(AdapterError::Shared { share: format!("mycloud-volume:{vol}") }),
        _ => Err(wrong()),
    }
}

impl NasAdapter for WdMyCloudAdapter {
    fn id(&self) -> &'static str {
        "wdmycloud"
    }

    fn detect(&self) -> Result<bool, AdapterError> {
        Ok(self.config.at("/etc/NAS_CFG").is_dir() && self.config.at("/mnt/HD").is_dir())
    }

    fn storage_candidates(&self) -> Result<Vec<PathBuf>, AdapterError> {
        let Ok(entries) = fs::read_dir(self.config.at("/mnt/HD")) else { return Ok(vec![]) };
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
        check_mycloud_location(&store)?;
        let mut shares = self.smb_shares()?;
        shares.extend(kit::shares_from_files(&[], &[self.config.at("/etc/exports")])?);
        self.config.check_overlaps(&store, &shares)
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
