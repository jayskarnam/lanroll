use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

use lanroll_adapter_api::conformance::{self, Harness};
use lanroll_adapter_generic::kit::canonical;
use lanroll_adapter_generic::kit::testing::{PASSWORD, config as common, put};

use super::*;

type TestResult = Result<(), Box<dyn std::error::Error>>;

const SNAP: &str = "/mnt/tank/apps/lanroll/shares.json";

fn cfg(root: &Path) -> TrueNasConfig {
    let c = common(root);
    TrueNasConfig {
        lan_subnets: c.lan_subnets,
        admin_user: c.admin_user,
        admin_password_hash: c.admin_password_hash,
        account_name: c.account_name,
        shares_snapshot: SNAP.into(),
        max_snapshot_age_minutes: 15,
        path_map: None,
        root: root.to_path_buf(),
    }
}

fn snapshot(at: u64, smb: &[&str], nfs: &str) -> String {
    let smb: Vec<String> = smb.iter().map(|p| format!("{{\"id\":1,\"path\":\"{p}\",\"enabled\":false}}")).collect();
    format!("{{\"generated_at\":{at},\"smb\":[{}],\"nfs\":[{nfs}]}}", smb.join(","))
}

fn truenas() -> Result<tempfile::TempDir, Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    fs::create_dir_all(dir.path().join("mnt/tank/apps/lanroll/store"))?;
    put(dir.path(), SNAP, &snapshot(now(), &["/mnt/tank/media"], ""))?;
    Ok(dir)
}

#[test]
fn detects_by_snapshot() -> TestResult {
    let dir = truenas()?;
    let adapter = TrueNasAdapter::new(cfg(dir.path()));
    assert!(adapter.detect()?);
    assert_eq!(adapter.id(), "truenas");
    assert!(adapter.storage_candidates()?.is_empty());
    assert!(!TrueNasAdapter::new(cfg(&dir.path().join("x"))).detect()?);
    Ok(())
}

#[test]
fn snapshot_must_be_valid_and_fresh() {
    let now = 1_800_000_000;
    let ok = snapshot(now - 60, &["/mnt/a"], "{\"paths\":[\"/mnt/b\",\"/mnt/c\"]},{\"path\":\"/mnt/d\"}");
    let snap = Snapshot::parse(&ok, now, 900);
    let shares: Vec<PathBuf> = snap.map(|s| s.shares().into_iter().map(|(_, p)| p).collect()).unwrap_or_default();
    assert_eq!(shares, ["/mnt/a", "/mnt/b", "/mnt/c", "/mnt/d"].map(PathBuf::from));
    for bad in [snapshot(now - 901, &[], ""), snapshot(now + 301, &[], ""), "{}".into(), "not json".into()] {
        assert!(matches!(Snapshot::parse(&bad, now, 900), Err(AdapterError::CannotVerify(_))), "{bad}");
    }
}

#[test]
fn store_must_be_in_a_dataset() {
    assert!(check_truenas_location(Path::new("/mnt/tank/apps/lanroll")).is_ok());
    for p in ["/mnt/tank", "/mnt", "/mnt/.ix-apps/x", "/var/lib/lanroll"] {
        assert!(matches!(check_truenas_location(Path::new(p)), Err(AdapterError::CannotVerify(_))), "{p}");
    }
}

#[test]
fn shares_and_stale_snapshots_are_refused() -> TestResult {
    let dir = truenas()?;
    let adapter = TrueNasAdapter::new(cfg(dir.path()));
    let store = dir.path().join("mnt/tank/apps/lanroll/store");
    adapter.verify_not_shared(&store)?;

    // A disabled share still counts.
    put(dir.path(), SNAP, &snapshot(now(), &["/mnt/tank/apps"], ""))?;
    assert!(matches!(adapter.verify_not_shared(&store), Err(AdapterError::Shared { .. })));
    put(dir.path(), SNAP, &snapshot(now(), &[], "{\"path\":\"/mnt/tank/apps/lanroll/store/x\"}"))?;
    assert!(matches!(adapter.verify_not_shared(&store), Err(AdapterError::Shared { .. })));
    put(dir.path(), SNAP, &snapshot(now() - 3600, &[], ""))?;
    assert!(matches!(adapter.verify_not_shared(&store), Err(AdapterError::CannotVerify(_))));
    fs::remove_file(dir.path().join(SNAP.trim_start_matches('/')))?;
    assert!(matches!(adapter.verify_not_shared(&store), Err(AdapterError::CannotVerify(_))));
    Ok(())
}

#[test]
fn works_from_the_app_container() -> TestResult {
    let dir = truenas()?;
    let mut c = cfg(dir.path());
    c.path_map = Some(PathMap { container: "/data".into(), host: "/mnt/tank/apps/lanroll".into() });
    TrueNasAdapter::new(c.clone()).verify_not_shared(Path::new("/data/store"))?;
    c.path_map = Some(PathMap { container: "/data".into(), host: "/mnt/tank/media/lanroll".into() });
    assert!(matches!(TrueNasAdapter::new(c).verify_not_shared(Path::new("/data")), Err(AdapterError::Shared { .. })));
    Ok(())
}

#[test]
fn config_parses_from_toml() -> TestResult {
    let c: TrueNasConfig = toml::from_str(
        "lan_subnets = [\"10.0.0.0/24\"]\nadmin_user = \"a\"\nadmin_password_hash = \"h\"\nshares_snapshot = \"/data/shares.json\"\n\
         [path_map]\ncontainer = \"/data\"\nhost = \"/mnt/tank/apps/lanroll\"",
    )?;
    assert_eq!((c.max_snapshot_age_minutes, c.account_name.as_str()), (15, "lanroll"));
    assert_eq!(c.root, PathBuf::from("/"));
    let adapter = TrueNasAdapter::new(c);
    assert!(adapter.lan_subnets().is_ok());
    assert!(!adapter.admin_auth().verify("a", "b")?);
    Ok(())
}

/// Creates shares by rewriting the snapshot, like the cron job would.
struct SnapshotHarness {
    file: PathBuf,
    root: PathBuf,
    shares: RefCell<Vec<String>>,
}

impl SnapshotHarness {
    fn write(&self) -> Result<(), AdapterError> {
        let shares = self.shares.borrow();
        let refs: Vec<&str> = shares.iter().map(String::as_str).collect();
        fs::write(&self.file, snapshot(now(), &refs, ""))?;
        Ok(())
    }
}

impl Harness for SnapshotHarness {
    fn create_share(&self, path: &Path) -> Result<(), AdapterError> {
        let real = canonical(path);
        let nas = real.strip_prefix(&self.root).map(|p| Path::new("/").join(p)).unwrap_or(real);
        self.shares.borrow_mut().push(nas.to_string_lossy().into_owned());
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
        None
    }
}

#[test]
fn truenas_adapter_passes_conformance_suite() -> TestResult {
    let dir = truenas()?;
    let harness = SnapshotHarness {
        file: dir.path().join(SNAP.trim_start_matches('/')),
        root: canonical(dir.path()),
        shares: RefCell::new(vec![]),
    };
    let scratch = dir.path().join("mnt/tank/scratch");
    fs::create_dir_all(&scratch)?;
    let failures = conformance::run(&TrueNasAdapter::new(cfg(dir.path())), &harness, &scratch);
    assert!(failures.is_empty(), "{failures:?}");
    Ok(())
}
