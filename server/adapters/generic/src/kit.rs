//! Building blocks shared by all adapters. Nothing here is brand-specific:
//! brand adapters combine these with what their NAS does differently.

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

use argon2::{Argon2, PasswordVerifier};
use ipnet::IpNet;
use lanroll_adapter_api::{AdapterError, AdminAuthenticator, ServiceAccount, is_local_network};
use serde::Deserialize;

/// Reads a share config file. Missing means "no shares of this kind";
/// any other error means we can't tell, which is unsafe.
pub fn read_share_file(path: &Path) -> Result<Option<String>, AdapterError> {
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

/// Shares listed in smb.conf-style files and exports files, labelled `smb` and `nfs`.
pub fn shares_from_files(smb: &[PathBuf], nfs: &[PathBuf]) -> Result<Vec<(String, PathBuf)>, AdapterError> {
    let mut out = Vec::new();
    for f in smb {
        if let Some(conf) = read_share_file(f)? {
            out.extend(parse_smb_paths(&conf).into_iter().map(|p| ("smb".to_string(), p)));
        }
    }
    for f in nfs {
        if let Some(exports) = read_share_file(f)? {
            out.extend(parse_nfs_exports(&exports).into_iter().map(|p| ("nfs".to_string(), p)));
        }
    }
    Ok(out)
}

/// The real path, following symlinks, or the path itself if it doesn't exist yet.
pub fn canonical(p: &Path) -> PathBuf {
    fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// True if `a` and `b` overlap (either contains the other).
pub fn overlaps(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

/// Fails if `store` overlaps any of `shares`.
pub fn check_shares(store: &Path, shares: &[(String, PathBuf)]) -> Result<(), AdapterError> {
    for (kind, share) in shares {
        if overlaps(store, &canonical(share)) {
            return Err(AdapterError::Shared { share: format!("{kind}:{}", share.display()) });
        }
    }
    Ok(())
}

/// The normal components of `path` below `base`, or `None` if it isn't below it.
/// `..` and other non-normal parts make it `None`, so they can't escape a rule.
pub fn parts_below(path: &Path, base: &Path) -> Option<Vec<String>> {
    let rest = path.strip_prefix(base).ok()?;
    rest.components()
        .map(|c| match c {
            Component::Normal(s) => s.to_str().map(str::to_string),
            _ => None,
        })
        .collect()
}

/// Creates `path` if needed, gives it to `account` and sets mode `0700`.
pub fn secure_dir(path: &Path, account: &ServiceAccount) -> Result<(), AdapterError> {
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

/// The account this process runs as. Installers create the service account and
/// start the server as it, so the running server never needs more rights.
pub fn current_account(name: &str) -> ServiceAccount {
    ServiceAccount {
        name: name.to_string(),
        uid: rustix::process::getuid().as_raw(),
        gid: rustix::process::getgid().as_raw(),
    }
}

/// The configured home networks, refusing an empty list or anything non-local.
pub fn checked_subnets(nets: &[IpNet]) -> Result<Vec<IpNet>, AdapterError> {
    if nets.is_empty() {
        return Err(AdapterError::Config("lan_subnets must list your home network".into()));
    }
    if let Some(bad) = nets.iter().find(|n| !is_local_network(n)) {
        return Err(AdapterError::Config(format!("{bad} is not a home network")));
    }
    Ok(nets.to_vec())
}

/// Admin sign-in with a username and an Argon2id PHC hash from the config.
pub struct PasswordAuth {
    user: String,
    phc: String,
}

impl PasswordAuth {
    /// A checker for one admin account.
    pub fn new(user: &str, phc: &str) -> Self {
        Self { user: user.to_string(), phc: phc.to_string() }
    }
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

/// Maps the store path the server sees to the path on the NAS itself, for
/// adapters that run in a container (`[<adapter>.path_map]` in the config).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PathMap {
    /// Folder as mounted inside the container, for example `/data`.
    pub container: PathBuf,
    /// The same folder on the NAS, for example `/mnt/user/appdata/lanroll`.
    pub host: PathBuf,
}

impl PathMap {
    /// The NAS path for `path`. Paths outside the mapped folder can't be checked.
    pub fn to_host(&self, path: &Path) -> Result<PathBuf, AdapterError> {
        let rest = parts_below(path, &self.container).ok_or_else(|| {
            AdapterError::CannotVerify(format!(
                "{} is outside the mapped folder {}",
                path.display(),
                self.container.display()
            ))
        })?;
        Ok(rest.iter().fold(self.host.clone(), |p, c| p.join(c)))
    }
}

/// Settings every brand adapter shares.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CommonConfig {
    /// The home network(s). Required.
    pub lan_subnets: Vec<IpNet>,
    /// Admin page username.
    pub admin_user: String,
    /// Argon2id PHC hash of the admin password (`lanroll-server hash-password`).
    pub admin_password_hash: String,
    /// Name to report for the service account.
    #[serde(default = "default_account_name")]
    pub account_name: String,
    /// Where the NAS's own files are visible. `/` on the NAS; tests point it at a fixture.
    #[serde(default = "default_root")]
    pub root: PathBuf,
    /// Set when the server runs in a container: how its store folder maps to the NAS.
    #[serde(default)]
    pub path_map: Option<PathMap>,
}

fn default_account_name() -> String {
    "lanroll".into()
}
fn default_root() -> PathBuf {
    PathBuf::from("/")
}

impl CommonConfig {
    /// `path` (absolute, as on the NAS) under the configured root.
    pub fn at(&self, path: &str) -> PathBuf {
        self.root.join(path.trim_start_matches('/'))
    }

    /// `path` with the root removed, as the NAS itself would name it.
    pub fn on_nas(&self, path: &Path) -> Option<PathBuf> {
        let root = canonical(&self.root);
        parts_below(path, &root).map(|p| p.iter().fold(PathBuf::from("/"), |acc, c| acc.join(c)))
    }

    /// The store's path as the NAS names it: through `path_map` in a container,
    /// otherwise the real path with symlinks resolved.
    pub fn nas_path(&self, store: &Path) -> Result<PathBuf, AdapterError> {
        match &self.path_map {
            Some(map) => map.to_host(store),
            None => self.on_nas(&canonical(store)).ok_or_else(|| {
                AdapterError::CannotVerify(format!("{} is outside {}", store.display(), self.root.display()))
            }),
        }
    }

    /// A share path from the NAS's config, with symlinks resolved when the
    /// NAS's files are visible (not in a container).
    pub fn share_path(&self, share: &Path) -> PathBuf {
        if self.path_map.is_some() {
            return share.to_path_buf();
        }
        let real = canonical(&self.at(&share.to_string_lossy()));
        self.on_nas(&real).unwrap_or_else(|| share.to_path_buf())
    }

    /// Fails if the store (a NAS path) overlaps any share.
    pub fn check_overlaps(&self, store: &Path, shares: &[(String, PathBuf)]) -> Result<(), AdapterError> {
        for (kind, share) in shares {
            if overlaps(store, &self.share_path(share)) {
                return Err(AdapterError::Shared { share: format!("{kind}:{}", share.display()) });
            }
        }
        Ok(())
    }
}

#[cfg(any(test, feature = "testing"))]
pub mod testing;

#[cfg(test)]
mod tests;
