//! The conformance suite every adapter must pass (see `docs/NAS_ADAPTERS.md`).
//!
//! Adapter crates call [`run`] from a test with a [`Harness`] that knows how to
//! create and remove a real file share on that NAS.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

use crate::{AdapterError, NasAdapter, is_local_network};

/// NAS-specific actions the suite needs in order to test an adapter for real.
pub trait Harness {
    /// Exposes `path` through a file share (SMB where possible).
    fn create_share(&self, path: &Path) -> Result<(), AdapterError>;
    /// Removes every share created by [`Harness::create_share`].
    fn remove_shares(&self) -> Result<(), AdapterError>;
    /// A username and password that are valid NAS admin credentials.
    fn admin_credentials(&self) -> (String, String);
    /// A username and password for an account that exists but is not an admin, if any.
    fn non_admin_credentials(&self) -> Option<(String, String)>;
}

/// One failed requirement.
#[derive(Debug, PartialEq, Eq)]
pub struct Failure {
    /// Short name of the check.
    pub check: &'static str,
    /// What went wrong.
    pub detail: String,
}

/// Runs every check against `adapter`, using `scratch` (an empty folder on the NAS).
/// Returns all failures; an empty list means the adapter conforms.
pub fn run(adapter: &dyn NasAdapter, harness: &dyn Harness, scratch: &Path) -> Vec<Failure> {
    let mut failures = Vec::new();
    let mut fail = |check: &'static str, detail: String| failures.push(Failure { check, detail });

    match adapter.detect() {
        Ok(true) => {}
        other => fail("detect", format!("expected Ok(true) on the target NAS, got {other:?}")),
    }

    match adapter.lan_subnets() {
        Ok(nets) if nets.is_empty() => fail("lan_subnets", "no home networks returned".into()),
        Ok(nets) => {
            for n in nets.iter().filter(|n| !is_local_network(n)) {
                fail("lan_subnets", format!("{n} is not a home/local network"));
            }
        }
        Err(e) => fail("lan_subnets", e.to_string()),
    }

    let store = scratch.join("lanroll-store");
    match fs::create_dir_all(&store) {
        Ok(()) => check_store(adapter, &store, &mut fail),
        Err(e) => fail("secure_store", format!("cannot create scratch store: {e}")),
    }

    match adapter.verify_not_shared(&store) {
        Ok(()) => {}
        Err(e) => fail("verify_not_shared", format!("unshared folder reported as unsafe: {e}")),
    }
    for target in [store.clone(), scratch.to_path_buf()] {
        if let Err(e) = harness.create_share(&target) {
            fail("verify_not_shared", format!("harness could not create share: {e}"));
            continue;
        }
        if adapter.verify_not_shared(&store).is_ok() {
            fail("verify_not_shared", format!("store reported safe while {} is shared", target.display()));
        }
        if let Err(e) = harness.remove_shares() {
            fail("verify_not_shared", format!("harness could not remove share: {e}"));
        }
    }

    let auth = adapter.admin_auth();
    let (user, pass) = harness.admin_credentials();
    if !matches!(auth.verify(&user, &pass), Ok(true)) {
        fail("admin_auth", "valid admin credentials were rejected".into());
    }
    let wrong = format!("{pass}-wrong");
    if !matches!(auth.verify(&user, &wrong), Ok(false)) {
        fail("admin_auth", "a wrong password was accepted".into());
    }
    if let Some((u, p)) = harness.non_admin_credentials()
        && !matches!(auth.verify(&u, &p), Ok(false))
    {
        fail("admin_auth", "a non-admin account was accepted".into());
    }

    failures
}

fn check_store(adapter: &dyn NasAdapter, store: &Path, fail: &mut impl FnMut(&'static str, String)) {
    let account = match adapter.ensure_service_account() {
        Ok(a) => a,
        Err(e) => return fail("ensure_service_account", e.to_string()),
    };
    if let Err(e) = adapter.secure_store(store, &account) {
        return fail("secure_store", e.to_string());
    }
    match fs::metadata(store) {
        Ok(meta) => {
            let mode = meta.permissions().mode() & 0o777;
            if mode != 0o700 {
                fail("secure_store", format!("mode is {mode:o}, expected 700"));
            }
            if meta.uid() != account.uid {
                fail("secure_store", format!("owner uid {} is not {}", meta.uid(), account.uid));
            }
        }
        Err(e) => fail("secure_store", e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AdminAuthenticator, ServiceAccount};
    use ipnet::IpNet;
    use std::cell::RefCell;
    use std::path::PathBuf;

    /// A well-behaved adapter backed by an in-memory share list.
    struct GoodAdapter {
        shares: std::sync::Arc<std::sync::Mutex<Vec<PathBuf>>>,
        nets: Vec<IpNet>,
        detects: bool,
        account_ok: bool,
        chmod_to: u32,
    }

    struct Auth;
    impl AdminAuthenticator for Auth {
        fn verify(&self, u: &str, p: &str) -> Result<bool, AdapterError> {
            Ok(u == "admin" && p == "pw")
        }
    }

    struct BadAuth;
    impl AdminAuthenticator for BadAuth {
        fn verify(&self, _: &str, _: &str) -> Result<bool, AdapterError> {
            Ok(true)
        }
    }

    fn me() -> ServiceAccount {
        let uid = fs::metadata(std::env::temp_dir()).map(|m| m.uid()).unwrap_or(0);
        let probe = tempfile::tempdir().ok().and_then(|d| fs::metadata(d.path()).ok());
        let (uid, gid) = probe.map(|m| (m.uid(), m.gid())).unwrap_or((uid, 0));
        ServiceAccount { name: "me".into(), uid, gid }
    }

    impl NasAdapter for GoodAdapter {
        fn id(&self) -> &'static str {
            "good"
        }
        fn detect(&self) -> Result<bool, AdapterError> {
            Ok(self.detects)
        }
        fn storage_candidates(&self) -> Result<Vec<PathBuf>, AdapterError> {
            Ok(vec![])
        }
        fn ensure_service_account(&self) -> Result<ServiceAccount, AdapterError> {
            if self.account_ok { Ok(me()) } else { Err(AdapterError::Config("no account".into())) }
        }
        fn secure_store(&self, p: &Path, _: &ServiceAccount) -> Result<(), AdapterError> {
            fs::set_permissions(p, fs::Permissions::from_mode(self.chmod_to))?;
            Ok(())
        }
        fn verify_not_shared(&self, p: &Path) -> Result<(), AdapterError> {
            let shares = self.shares.lock().map_err(|_| AdapterError::CannotVerify("lock".into()))?;
            for s in shares.iter() {
                if p.starts_with(s) || s.starts_with(p) {
                    return Err(AdapterError::Shared { share: s.display().to_string() });
                }
            }
            Ok(())
        }
        fn admin_auth(&self) -> Box<dyn AdminAuthenticator> {
            Box::new(Auth)
        }
        fn lan_subnets(&self) -> Result<Vec<IpNet>, AdapterError> {
            Ok(self.nets.clone())
        }
    }

    struct H {
        shares: std::sync::Arc<std::sync::Mutex<Vec<PathBuf>>>,
        broken: bool,
        non_admin: bool,
        calls: RefCell<u32>,
    }
    impl Harness for H {
        fn create_share(&self, p: &Path) -> Result<(), AdapterError> {
            *self.calls.borrow_mut() += 1;
            if self.broken {
                return Err(AdapterError::Config("cannot share".into()));
            }
            self.shares.lock().map_err(|_| AdapterError::Config("lock".into()))?.push(p.into());
            Ok(())
        }
        fn remove_shares(&self) -> Result<(), AdapterError> {
            self.shares.lock().map_err(|_| AdapterError::Config("lock".into()))?.clear();
            Ok(())
        }
        fn admin_credentials(&self) -> (String, String) {
            ("admin".into(), "pw".into())
        }
        fn non_admin_credentials(&self) -> Option<(String, String)> {
            self.non_admin.then(|| ("bob".into(), "pw".into()))
        }
    }

    fn setup(nets: &[&str]) -> (GoodAdapter, H) {
        let shares = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let adapter = GoodAdapter {
            shares: shares.clone(),
            nets: nets.iter().filter_map(|n| n.parse().ok()).collect(),
            detects: true,
            account_ok: true,
            chmod_to: 0o700,
        };
        let h = H { shares, broken: false, non_admin: true, calls: RefCell::new(0) };
        (adapter, h)
    }

    fn checks(f: &[Failure]) -> Vec<&'static str> {
        f.iter().map(|x| x.check).collect()
    }

    #[test]
    fn a_correct_adapter_passes() -> Result<(), std::io::Error> {
        let dir = tempfile::tempdir()?;
        let (a, h) = setup(&["192.168.1.0/24"]);
        let failures = run(&a, &h, dir.path());
        assert!(failures.is_empty(), "{failures:?}");
        assert_eq!(*h.calls.borrow(), 2);
        Ok(())
    }

    #[test]
    fn detects_every_kind_of_mistake() -> Result<(), std::io::Error> {
        let dir = tempfile::tempdir()?;
        let (mut a, mut h) = setup(&["8.8.8.0/24"]);
        a.detects = false;
        a.chmod_to = 0o755;
        h.broken = true;
        let f = run(&a, &h, dir.path());
        let c = checks(&f);
        assert!(c.contains(&"detect"));
        assert!(c.contains(&"lan_subnets"));
        assert!(c.contains(&"secure_store"));
        assert!(c.contains(&"verify_not_shared"));
        Ok(())
    }

    #[test]
    fn adapter_that_ignores_shares_fails() -> Result<(), std::io::Error> {
        struct Blind(GoodAdapter);
        impl NasAdapter for Blind {
            fn id(&self) -> &'static str {
                "blind"
            }
            fn detect(&self) -> Result<bool, AdapterError> {
                self.0.detect()
            }
            fn storage_candidates(&self) -> Result<Vec<PathBuf>, AdapterError> {
                self.0.storage_candidates()
            }
            fn ensure_service_account(&self) -> Result<ServiceAccount, AdapterError> {
                self.0.ensure_service_account()
            }
            fn secure_store(&self, p: &Path, a: &ServiceAccount) -> Result<(), AdapterError> {
                self.0.secure_store(p, a)
            }
            fn verify_not_shared(&self, _: &Path) -> Result<(), AdapterError> {
                Ok(())
            }
            fn admin_auth(&self) -> Box<dyn AdminAuthenticator> {
                Box::new(BadAuth)
            }
            fn lan_subnets(&self) -> Result<Vec<IpNet>, AdapterError> {
                Ok(vec![])
            }
        }
        let dir = tempfile::tempdir()?;
        let (a, h) = setup(&[]);
        let f = run(&Blind(a), &h, dir.path());
        let c = checks(&f);
        assert_eq!(c.iter().filter(|x| **x == "verify_not_shared").count(), 2);
        assert!(c.contains(&"admin_auth"));
        assert!(c.contains(&"lan_subnets"));
        assert!(f.iter().any(|x| x.detail.contains("wrong password")));
        assert!(f.iter().any(|x| x.detail.contains("non-admin")));
        Ok(())
    }

    #[test]
    fn missing_account_and_store_problems_are_reported() -> Result<(), std::io::Error> {
        let dir = tempfile::tempdir()?;
        let (mut a, mut h) = setup(&["10.0.0.0/8"]);
        a.account_ok = false;
        h.non_admin = false;
        let f = run(&a, &h, dir.path());
        assert_eq!(checks(&f), vec!["ensure_service_account"]);

        // A scratch path that cannot hold a folder.
        let file = dir.path().join("plain-file");
        fs::write(&file, b"x")?;
        let (a, h) = setup(&["10.0.0.0/8"]);
        let f = run(&a, &h, &file);
        assert!(checks(&f).contains(&"secure_store"));
        Ok(())
    }

    #[test]
    fn error_paths_in_lan_and_auth_are_reported() -> Result<(), std::io::Error> {
        struct Erring(GoodAdapter);
        struct ErrAuth;
        impl AdminAuthenticator for ErrAuth {
            fn verify(&self, _: &str, _: &str) -> Result<bool, AdapterError> {
                Err(AdapterError::CannotVerify("down".into()))
            }
        }
        impl NasAdapter for Erring {
            fn id(&self) -> &'static str {
                "erring"
            }
            fn detect(&self) -> Result<bool, AdapterError> {
                Err(AdapterError::CannotVerify("no".into()))
            }
            fn storage_candidates(&self) -> Result<Vec<PathBuf>, AdapterError> {
                Ok(vec![])
            }
            fn ensure_service_account(&self) -> Result<ServiceAccount, AdapterError> {
                self.0.ensure_service_account()
            }
            fn secure_store(&self, _: &Path, _: &ServiceAccount) -> Result<(), AdapterError> {
                Err(AdapterError::Permissions("nope".into()))
            }
            fn verify_not_shared(&self, _: &Path) -> Result<(), AdapterError> {
                Err(AdapterError::CannotVerify("unknown".into()))
            }
            fn admin_auth(&self) -> Box<dyn AdminAuthenticator> {
                Box::new(ErrAuth)
            }
            fn lan_subnets(&self) -> Result<Vec<IpNet>, AdapterError> {
                Err(AdapterError::Config("none".into()))
            }
        }
        let dir = tempfile::tempdir()?;
        let (a, h) = setup(&[]);
        let f = run(&Erring(a), &h, dir.path());
        let c = checks(&f);
        for want in ["detect", "lan_subnets", "secure_store", "verify_not_shared", "admin_auth"] {
            assert!(c.contains(&want), "missing {want} in {c:?}");
        }
        Ok(())
    }

    #[test]
    fn harness_remove_failure_is_reported() -> Result<(), std::io::Error> {
        struct BadRemove(H);
        impl Harness for BadRemove {
            fn create_share(&self, p: &Path) -> Result<(), AdapterError> {
                self.0.create_share(p)
            }
            fn remove_shares(&self) -> Result<(), AdapterError> {
                self.0.remove_shares()?;
                Err(AdapterError::Config("stuck".into()))
            }
            fn admin_credentials(&self) -> (String, String) {
                self.0.admin_credentials()
            }
            fn non_admin_credentials(&self) -> Option<(String, String)> {
                None
            }
        }
        let dir = tempfile::tempdir()?;
        let (a, h) = setup(&["10.0.0.0/8"]);
        let f = run(&a, &BadRemove(h), dir.path());
        assert!(f.iter().any(|x| x.detail.contains("could not remove")));
        Ok(())
    }
}
