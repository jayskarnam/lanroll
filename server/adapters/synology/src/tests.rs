use std::fs;
use std::path::{Path, PathBuf};

use lanroll_adapter_api::conformance;
use lanroll_adapter_generic::kit::testing::{SmbFileHarness, config, put};

use super::*;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// A fake DSM 7 file system with two volumes.
fn dsm() -> Result<tempfile::TempDir, Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    put(dir.path(), "/etc.defaults/VERSION", "majorversion=\"7\"\nminorversion=\"2\"\nos_name=\"DSM\"\n")?;
    for d in ["volume1/@appdata", "volume1/photo", "volume2/@appdata", "volumeX/@appdata"] {
        fs::create_dir_all(dir.path().join(d))?;
    }
    Ok(dir)
}

#[test]
fn detects_dsm_7_only() -> TestResult {
    let dir = dsm()?;
    let adapter = SynologyAdapter::new(config(dir.path()));
    assert!(adapter.detect()?);
    assert_eq!(adapter.id(), "synology");
    put(dir.path(), "/etc.defaults/VERSION", "majorversion=\"6\"\n")?;
    assert!(!adapter.detect()?);
    assert!(!SynologyAdapter::new(config(&dir.path().join("nothing"))).detect()?);
    assert_eq!(dsm_major_version("buildnumber=\"1\"\n majorversion = \"7\""), Some(7));
    assert_eq!(dsm_major_version("majorversion=\"x\""), None);
    Ok(())
}

#[test]
fn candidates_are_appdata_folders_on_volumes() -> TestResult {
    let dir = dsm()?;
    let got = SynologyAdapter::new(config(dir.path())).storage_candidates()?;
    let want = vec![dir.path().join("volume1/@appdata/lanroll"), dir.path().join("volume2/@appdata/lanroll")];
    assert_eq!(got, want);
    assert!(SynologyAdapter::new(config(Path::new("/does/not/exist"))).storage_candidates()?.is_empty());
    Ok(())
}

#[test]
fn shared_folders_and_volume_roots_are_refused() {
    let ok = ["/volume1/@appdata/lanroll", "/volumeUSB1/@lanroll/x"];
    for p in ok {
        assert!(check_dsm_location(Path::new(p)).is_ok(), "{p}");
    }
    for p in ["/volume1/photo/lanroll", "/volume2/homes/ana", "/volume1"] {
        assert!(matches!(check_dsm_location(Path::new(p)), Err(AdapterError::Shared { .. })), "{p}");
    }
    for p in ["/var/lib/lanroll", "/volume/x", "/volumeABC/@x", "relative", "/"] {
        assert!(matches!(check_dsm_location(Path::new(p)), Err(AdapterError::CannotVerify(_))), "{p}");
    }
}

#[test]
fn reads_dsm_share_config() -> TestResult {
    let dir = dsm()?;
    let adapter = SynologyAdapter::new(config(dir.path()));
    let store = dir.path().join("volume1/@appdata/lanroll");
    adapter.verify_not_shared(&store)?;
    for (file, body) in [
        ("/etc/samba/smb.share.conf", "[weird]\npath=/volume1/@appdata\n"),
        ("/etc/samba/smb.conf", "[x]\npath = /volume1/@appdata/lanroll/inner\n"),
        ("/etc/exports", "/volume1/@appdata/lanroll 192.168.1.0/24(rw)\n"),
    ] {
        put(dir.path(), file, body)?;
        assert!(matches!(adapter.verify_not_shared(&store), Err(AdapterError::Shared { .. })), "{file}");
        fs::remove_file(dir.path().join(file.trim_start_matches('/')))?;
    }
    // A symlink from a shared folder into @appdata is caught by resolving it.
    fs::create_dir_all(&store)?;
    std::os::unix::fs::symlink(&store, dir.path().join("volume1/photo/sneaky"))?;
    put(dir.path(), "/etc/samba/smb.share.conf", "[p]\npath=/volume1/photo/sneaky\n")?;
    assert!(matches!(adapter.verify_not_shared(&store), Err(AdapterError::Shared { .. })));
    // Unreadable config means "can't tell".
    fs::remove_file(dir.path().join("etc/samba/smb.share.conf"))?;
    fs::create_dir(dir.path().join("etc/samba/smb.share.conf"))?;
    assert!(matches!(adapter.verify_not_shared(&store), Err(AdapterError::CannotVerify(_))));
    Ok(())
}

#[test]
fn synology_adapter_passes_conformance_suite() -> TestResult {
    let dir = dsm()?;
    let harness = SmbFileHarness::new(dir.path().join("etc/samba/smb.share.conf"), dir.path());
    let scratch: PathBuf = dir.path().join("volume1/@appdata/scratch");
    fs::create_dir_all(&scratch)?;
    let failures = conformance::run(&SynologyAdapter::new(config(dir.path())), &harness, &scratch);
    assert!(failures.is_empty(), "{failures:?}");
    Ok(())
}

#[test]
fn config_parses_from_toml() -> TestResult {
    let cfg: SynologyConfig =
        toml::from_str("lan_subnets = [\"192.168.1.0/24\"]\nadmin_user = \"a\"\nadmin_password_hash = \"h\"")?;
    let adapter = SynologyAdapter::new(cfg);
    assert_eq!(adapter.lan_subnets()?.len(), 1);
    assert!(!adapter.admin_auth().verify("a", "x")?);
    Ok(())
}
