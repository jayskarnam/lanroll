//! The TrueNAS adapter: TrueNAS SCALE / Community Edition 24.10 and later,
//! running Lanroll as a custom app (Docker).
//!
//! TrueNAS keeps its shares in its middleware database, not in files an app can
//! read. So a small script (`package/lanroll-shares.sh`) runs on the NAS as a
//! TrueNAS **Cron Job** every 5 minutes. It asks the middleware for every SMB and
//! NFS share (`midclt call sharing.smb.query` / `sharing.nfs.query`) and writes
//! them as JSON into a file the app can read. The adapter refuses the store when:
//! - the snapshot is missing, unreadable, or older than `max_snapshot_age_minutes`
//!   (so a broken cron job fails safe),
//! - any share, enabled or not, overlaps the store,
//! - the store isn't inside a pool dataset (`/mnt/<pool>/<dataset>/...`).
//!
//! Admin sign-in uses Lanroll's own admin password for now (see the README).
#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use ipnet::IpNet;
use lanroll_adapter_api::{AdapterError, AdminAuthenticator, NasAdapter, ServiceAccount};
use lanroll_adapter_generic::kit::{self, CommonConfig, PasswordAuth, PathMap};
use serde::Deserialize;

/// Settings for the TrueNAS adapter (the `[truenas]` table).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TrueNasConfig {
    /// The home network(s). Required.
    pub lan_subnets: Vec<IpNet>,
    /// Admin page username.
    pub admin_user: String,
    /// Argon2id PHC hash of the admin password.
    pub admin_password_hash: String,
    /// Name to report for the service account.
    #[serde(default = "default_account_name")]
    pub account_name: String,
    /// Where the snapshot written by `lanroll-shares.sh` is visible to the app.
    pub shares_snapshot: PathBuf,
    /// Oldest snapshot accepted. The cron job runs every 5 minutes.
    #[serde(default = "default_max_age")]
    pub max_snapshot_age_minutes: u64,
    /// How the app's store folder maps to the dataset on the NAS. Required in the app.
    #[serde(default)]
    pub path_map: Option<PathMap>,
    /// Test fixtures only.
    #[serde(default = "default_root")]
    pub root: PathBuf,
}

fn default_account_name() -> String {
    "lanroll".into()
}
fn default_max_age() -> u64 {
    15
}
fn default_root() -> PathBuf {
    PathBuf::from("/")
}

impl TrueNasConfig {
    fn common(&self) -> CommonConfig {
        CommonConfig {
            lan_subnets: self.lan_subnets.clone(),
            admin_user: self.admin_user.clone(),
            admin_password_hash: self.admin_password_hash.clone(),
            account_name: self.account_name.clone(),
            root: self.root.clone(),
            path_map: self.path_map.clone(),
        }
    }
}

/// What `lanroll-shares.sh` writes.
#[derive(Debug, Deserialize)]
pub struct Snapshot {
    /// Unix seconds when the script ran.
    pub generated_at: u64,
    /// `sharing.smb.query` output.
    pub smb: Vec<Share>,
    /// `sharing.nfs.query` output.
    pub nfs: Vec<Share>,
}

/// One share from the middleware. Older NFS shares list `paths`, newer ones `path`.
#[derive(Debug, Deserialize)]
pub struct Share {
    /// The shared folder.
    #[serde(default)]
    pub path: Option<PathBuf>,
    /// Older NFS shares: several folders.
    #[serde(default)]
    pub paths: Vec<PathBuf>,
}

impl Snapshot {
    /// Parses and checks the snapshot's age against `now`.
    pub fn parse(text: &str, now: u64, max_age_secs: u64) -> Result<Self, AdapterError> {
        let snap: Snapshot = serde_json::from_str(text)
            .map_err(|e| AdapterError::CannotVerify(format!("share snapshot is not valid: {e}")))?;
        if snap.generated_at > now + 300 {
            return Err(AdapterError::CannotVerify("share snapshot is from the future; check the NAS clock".into()));
        }
        if now.saturating_sub(snap.generated_at) > max_age_secs {
            return Err(AdapterError::CannotVerify(
                "share snapshot is too old; is the lanroll-shares cron job running?".into(),
            ));
        }
        Ok(snap)
    }

    /// Every shared folder, labelled by kind.
    pub fn shares(&self) -> Vec<(String, PathBuf)> {
        let list = |kind: &str, shares: &[Share]| -> Vec<(String, PathBuf)> {
            shares
                .iter()
                .flat_map(|s| s.path.iter().chain(s.paths.iter()))
                .map(|p| (kind.to_string(), p.clone()))
                .collect()
        };
        let mut out = list("smb", &self.smb);
        out.extend(list("nfs", &self.nfs));
        out
    }
}

/// The store must be inside a dataset of a pool, not the apps pool area or `/mnt` itself.
pub fn check_truenas_location(nas_path: &Path) -> Result<(), AdapterError> {
    match kit::parts_below(nas_path, Path::new("/mnt")).as_deref() {
        Some([pool, _, ..]) if !pool.starts_with('.') => Ok(()),
        _ => Err(AdapterError::CannotVerify("the store must be in a dataset, /mnt/<pool>/<dataset>".into())),
    }
}

/// The TrueNAS adapter.
#[derive(Debug, Clone)]
pub struct TrueNasAdapter {
    config: TrueNasConfig,
    common: CommonConfig,
}

impl TrueNasAdapter {
    /// Creates the adapter from its config.
    pub fn new(config: TrueNasConfig) -> Self {
        let common = config.common();
        Self { config, common }
    }

    fn snapshot_file(&self) -> PathBuf {
        self.common.at(&self.config.shares_snapshot.to_string_lossy())
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl NasAdapter for TrueNasAdapter {
    fn id(&self) -> &'static str {
        "truenas"
    }

    fn detect(&self) -> Result<bool, AdapterError> {
        Ok(self.snapshot_file().is_file())
    }

    fn storage_candidates(&self) -> Result<Vec<PathBuf>, AdapterError> {
        // The dataset is chosen in the app's install form.
        Ok(vec![])
    }

    fn ensure_service_account(&self) -> Result<ServiceAccount, AdapterError> {
        Ok(kit::current_account(&self.config.account_name))
    }

    fn secure_store(&self, path: &Path, account: &ServiceAccount) -> Result<(), AdapterError> {
        kit::secure_dir(path, account)
    }

    fn verify_not_shared(&self, path: &Path) -> Result<(), AdapterError> {
        let store = self.common.nas_path(path)?;
        check_truenas_location(&store)?;
        let text = kit::read_share_file(&self.snapshot_file())?.ok_or_else(|| {
            AdapterError::CannotVerify("no share snapshot; set up the lanroll-shares cron job".into())
        })?;
        let snap = Snapshot::parse(&text, now(), self.config.max_snapshot_age_minutes * 60)?;
        self.common.check_overlaps(&store, &snap.shares())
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
