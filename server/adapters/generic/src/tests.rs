use std::cell::RefCell;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use argon2::{Argon2, PasswordHasher};
use lanroll_adapter_api::conformance::{self, Harness};
use lanroll_adapter_api::{AdapterError, NasAdapter};

use super::*;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn hash(pw: &str) -> Result<String, Box<dyn std::error::Error>> {
    Ok(Argon2::default()
        .hash_password_with_salt(pw.as_bytes(), b"0123456789abcdef")
        .map_err(|e| e.to_string())?
        .to_string())
}

fn config(dir: &Path) -> Result<GenericConfig, Box<dyn std::error::Error>> {
    Ok(GenericConfig {
        storage_roots: vec![dir.to_path_buf(), dir.join("missing")],
        lan_subnets: vec!["192.168.1.0/24".parse()?],
        smb_conf: dir.join("smb.conf"),
        nfs_exports: dir.join("exports"),
        extra_shared_paths: vec![],
        admin_user: "admin".into(),
        admin_password_hash: hash("correct horse")?,
        account_name: "lanroll".into(),
    })
}

#[test]
fn parses_samba_and_nfs_configs() {
    let smb = "[global]\n  workgroup = HOME\n# path = /commented\n; path = /also\n[photos]\n  Path = \"/srv/photos\"\n[x]\npath=\n";
    assert_eq!(parse_smb_paths(smb), vec![PathBuf::from("/srv/photos")]);
    let exports = "# comment\n/srv/nfs 192.168.1.0/24(rw)\n\"/srv/with space\" *(ro)\n\n\"/broken\n";
    assert_eq!(parse_nfs_exports(exports), vec![PathBuf::from("/srv/nfs"), PathBuf::from("/srv/with space")]);
}

#[test]
fn detects_shares_over_inside_and_above_the_store() -> TestResult {
    let dir = tempfile::tempdir()?;
    let store = dir.path().join("store");
    fs::create_dir(&store)?;
    let adapter = GenericAdapter::new(config(dir.path())?);
    adapter.verify_not_shared(&store)?;

    for (file, body) in [
        ("smb.conf", format!("[p]\npath = {}\n", store.display())),
        ("smb.conf", format!("[p]\npath = {}\n", dir.path().display())),
        ("smb.conf", format!("[p]\npath = {}/store/inner\n", dir.path().display())),
        ("exports", format!("{} *(rw)\n", store.display())),
    ] {
        fs::write(dir.path().join(file), body)?;
        let err = adapter.verify_not_shared(&store);
        assert!(matches!(err, Err(AdapterError::Shared { .. })), "{file}: {err:?}");
        fs::remove_file(dir.path().join(file))?;
    }

    fs::write(dir.path().join("smb.conf"), "[p]\npath = /somewhere/else\n")?;
    adapter.verify_not_shared(&store)?;

    let mut cfg = config(dir.path())?;
    cfg.extra_shared_paths = vec![store.clone()];
    assert!(matches!(GenericAdapter::new(cfg).verify_not_shared(&store), Err(AdapterError::Shared { .. })));
    Ok(())
}

#[test]
fn unreadable_share_config_is_unsafe() -> TestResult {
    let dir = tempfile::tempdir()?;
    let mut cfg = config(dir.path())?;
    // A directory where a file is expected can't be read as text.
    fs::create_dir(dir.path().join("smb.conf"))?;
    cfg.smb_conf = dir.path().join("smb.conf");
    let err = GenericAdapter::new(cfg).verify_not_shared(dir.path());
    assert!(matches!(err, Err(AdapterError::CannotVerify(_))));
    Ok(())
}

#[test]
fn lan_subnets_must_be_present_and_local() -> TestResult {
    let dir = tempfile::tempdir()?;
    let mut cfg = config(dir.path())?;
    assert!(GenericAdapter::new(cfg.clone()).lan_subnets().is_ok());
    cfg.lan_subnets = vec![];
    assert!(matches!(GenericAdapter::new(cfg.clone()).lan_subnets(), Err(AdapterError::Config(_))));
    cfg.lan_subnets = vec!["8.8.8.0/24".parse()?];
    assert!(matches!(GenericAdapter::new(cfg).lan_subnets(), Err(AdapterError::Config(_))));
    Ok(())
}

#[test]
fn admin_password_check() -> TestResult {
    let dir = tempfile::tempdir()?;
    let auth = GenericAdapter::new(config(dir.path())?).admin_auth();
    assert!(auth.verify("admin", "correct horse")?);
    assert!(!auth.verify("admin", "wrong")?);
    assert!(!auth.verify("root", "correct horse")?);
    assert!(!auth.verify("admi", "correct horse")?);
    Ok(())
}

#[test]
fn store_is_secured_and_candidates_listed() -> TestResult {
    let dir = tempfile::tempdir()?;
    let adapter = GenericAdapter::new(config(dir.path())?);
    assert!(adapter.detect()?);
    assert_eq!(adapter.id(), "generic");
    assert_eq!(adapter.storage_candidates()?, vec![dir.path().to_path_buf()]);
    let account = adapter.ensure_service_account()?;
    let store = dir.path().join("a/b");
    adapter.secure_store(&store, &account)?;
    assert_eq!(fs::metadata(&store)?.permissions().mode() & 0o777, 0o700);
    // Already-secured stores are fine to secure again.
    fs::set_permissions(&store, fs::Permissions::from_mode(0o755))?;
    adapter.secure_store(&store, &account)?;
    assert_eq!(fs::metadata(&store)?.permissions().mode() & 0o777, 0o700);
    Ok(())
}

#[test]
fn chown_to_another_account_fails_without_privileges() -> TestResult {
    if rustix::process::getuid().is_root() {
        return Ok(()); // root may chown; this check is for unprivileged runs
    }
    let dir = tempfile::tempdir()?;
    let adapter = GenericAdapter::new(config(dir.path())?);
    let other = ServiceAccount { name: "other".into(), uid: 0, gid: 0 };
    assert!(matches!(adapter.secure_store(dir.path(), &other), Err(AdapterError::Permissions(_))));
    Ok(())
}

#[test]
fn config_parses_with_defaults() -> TestResult {
    let parsed: GenericConfig =
        toml::from_str("lan_subnets = [\"10.0.0.0/8\"]\nadmin_user = \"a\"\nadmin_password_hash = \"h\"")?;
    assert_eq!(parsed.smb_conf, PathBuf::from("/etc/samba/smb.conf"));
    assert_eq!(parsed.nfs_exports, PathBuf::from("/etc/exports"));
    assert_eq!(parsed.account_name, "lanroll");
    assert!(parsed.storage_roots.is_empty() && parsed.extra_shared_paths.is_empty());
    assert!(
        toml::from_str::<GenericConfig>(
            "lan_subnets = []\nadmin_user = \"a\"\nadmin_password_hash = \"h\"\nsurprise = 1"
        )
        .is_err()
    );
    Ok(())
}

/// Harness that creates "shares" by writing the adapter's smb.conf.
struct SmbHarness {
    smb_conf: PathBuf,
    shares: RefCell<Vec<PathBuf>>,
}

impl Harness for SmbHarness {
    fn create_share(&self, path: &Path) -> Result<(), AdapterError> {
        self.shares.borrow_mut().push(path.to_path_buf());
        let body: String =
            self.shares.borrow().iter().enumerate().map(|(i, p)| format!("[s{i}]\npath = {}\n", p.display())).collect();
        fs::write(&self.smb_conf, body)?;
        Ok(())
    }
    fn remove_shares(&self) -> Result<(), AdapterError> {
        self.shares.borrow_mut().clear();
        fs::write(&self.smb_conf, "")?;
        Ok(())
    }
    fn admin_credentials(&self) -> (String, String) {
        ("admin".into(), "correct horse".into())
    }
    fn non_admin_credentials(&self) -> Option<(String, String)> {
        Some(("guest".into(), "correct horse".into()))
    }
}

#[test]
fn generic_adapter_passes_conformance_suite() -> TestResult {
    let dir = tempfile::tempdir()?;
    let cfg = config(dir.path())?;
    let harness = SmbHarness { smb_conf: cfg.smb_conf.clone(), shares: RefCell::new(vec![]) };
    let scratch = dir.path().join("scratch");
    fs::create_dir(&scratch)?;
    let failures = conformance::run(&GenericAdapter::new(cfg), &harness, &scratch);
    assert!(failures.is_empty(), "{failures:?}");
    Ok(())
}
