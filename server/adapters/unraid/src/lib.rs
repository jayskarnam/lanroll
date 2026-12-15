//! The Unraid adapter: Unraid 6.12 and later, running Lanroll as a Docker container
//! from Community Applications.
//!
//! On Unraid every top-level folder of the array or a pool is a *user share*
//! (`/mnt/user/<share>`, also visible as `/mnt/disk1/<share>`, `/mnt/cache/<share>`).
//! Whether a share is exported is stored in `/boot/config/shares/<share>.cfg`
//! (`shareExport` for SMB, `shareExportNFS` for NFS; `-` means not exported).
//! The adapter needs `/boot/config` mounted read-only into the container, and a
//! `path_map` saying where the container's store folder is on the server.
//! It refuses the store if its share is exported in any way, if the share has no
//! settings file, or if `smb-extra.conf` exposes it. Unassigned and remote disks
//! (`/mnt/disks`, `/mnt/remotes`) are refused because they can't be checked.
//!
//! Admin sign-in uses Lanroll's own admin password for now (see the README).
#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use ipnet::IpNet;
use lanroll_adapter_api::{AdapterError, AdminAuthenticator, NasAdapter, ServiceAccount};
use lanroll_adapter_generic::kit::{self, CommonConfig, PasswordAuth};

/// Settings for the Unraid adapter (the `[unraid]` table).
pub type UnraidConfig = CommonConfig;

/// The Unraid adapter.
#[derive(Debug, Clone)]
pub struct UnraidAdapter {
    config: UnraidConfig,
}

impl UnraidAdapter {
    /// Creates the adapter from its config.
    pub fn new(config: UnraidConfig) -> Self {
        Self { config }
    }
}

/// Folders under `/mnt` that are not array or pool disks.
const NOT_SHARES: [&str; 4] = ["disks", "remotes", "addons", "rootshare"];

/// The user share that holds `nas_path`.
pub fn share_of(nas_path: &Path) -> Result<String, AdapterError> {
    let parts = kit::parts_below(nas_path, Path::new("/mnt"))
        .ok_or_else(|| AdapterError::CannotVerify("the store must be in a user share under /mnt".into()))?;
    match parts.as_slice() {
        [disk, share, ..] if !NOT_SHARES.contains(&disk.as_str()) => Ok(share.clone()),
        [disk] if !NOT_SHARES.contains(&disk.as_str()) => {
            Err(AdapterError::Shared { share: format!("unraid-disk:/mnt/{disk}") })
        }
        _ => Err(AdapterError::CannotVerify("the store must be in a user share under /mnt".into())),
    }
}

/// `key="value"` from an Unraid `.cfg` file.
pub fn cfg_value(text: &str, key: &str) -> Option<String> {
    text.lines()
        .filter_map(|l| l.trim().split_once('='))
        .find(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim().trim_matches('"').to_string())
}

impl NasAdapter for UnraidAdapter {
    fn id(&self) -> &'static str {
        "unraid"
    }

    fn detect(&self) -> Result<bool, AdapterError> {
        Ok(self.config.at("/boot/config/ident.cfg").is_file() && self.config.at("/boot/config/shares").is_dir())
    }

    fn storage_candidates(&self) -> Result<Vec<PathBuf>, AdapterError> {
        // The folder is chosen in the container template; this is the usual choice.
        Ok(vec![PathBuf::from("/mnt/user/appdata/lanroll")])
    }

    fn ensure_service_account(&self) -> Result<ServiceAccount, AdapterError> {
        Ok(kit::current_account(&self.config.account_name))
    }

    fn secure_store(&self, path: &Path, account: &ServiceAccount) -> Result<(), AdapterError> {
        kit::secure_dir(path, account)
    }

    fn verify_not_shared(&self, path: &Path) -> Result<(), AdapterError> {
        let c = &self.config;
        let store = c.nas_path(path)?;
        let share = share_of(&store)?;
        let cfg_file = c.at(&format!("/boot/config/shares/{share}.cfg"));
        let text = kit::read_share_file(&cfg_file)?
            .ok_or_else(|| AdapterError::CannotVerify(format!("share `{share}` has no settings file")))?;
        for (key, kind) in [("shareExport", "smb"), ("shareExportNFS", "nfs")] {
            match cfg_value(&text, key).as_deref() {
                Some("-") => {}
                Some(_) => return Err(AdapterError::Shared { share: format!("{kind}:{share}") }),
                None => return Err(AdapterError::CannotVerify(format!("share `{share}` has no {key} setting"))),
            }
        }
        let extra = kit::shares_from_files(&[c.at("/boot/config/smb-extra.conf")], &[])?;
        // In a container the host's other /mnt folders aren't visible, so compare
        // paths as written; a share path under any disk also matches /mnt/user.
        let normalised: Vec<(String, PathBuf)> = extra
            .into_iter()
            .map(|(k, p)| match share_of(&p) {
                Ok(s) => (
                    k,
                    kit::parts_below(&p, Path::new("/mnt")).map_or(p.clone(), |parts| {
                        parts.iter().skip(2).fold(PathBuf::from("/mnt/user").join(&s), |a, c| a.join(c))
                    }),
                ),
                Err(_) => (k, p),
            })
            .collect();
        let store_user = kit::parts_below(&store, Path::new("/mnt"))
            .map(|parts| parts.iter().skip(1).fold(PathBuf::from("/mnt/user"), |a, c| a.join(c)))
            .unwrap_or(store);
        c.check_overlaps(&store_user, &normalised)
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
