use std::fs;
use std::path::{Path, PathBuf};

use lanroll_adapter_api::conformance;
use lanroll_adapter_generic::kit::PathMap;
use lanroll_adapter_generic::kit::testing::{SmbFileHarness, config, put};

use super::*;

type TestResult = Result<(), Box<dyn std::error::Error>>;

const PRIVATE: &str = "shareExport=\"-\"\nshareExportNFS=\"-\"\nshareUseCache=\"prefer\"\n";

fn unraid() -> Result<tempfile::TempDir, Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    put(dir.path(), "/boot/config/ident.cfg", "NAME=\"Tower\"\n")?;
    put(dir.path(), "/boot/config/shares/appdata.cfg", PRIVATE)?;
    put(dir.path(), "/boot/config/shares/photos.cfg", "shareExport=\"e\"\nshareExportNFS=\"-\"\n")?;
    fs::create_dir_all(dir.path().join("mnt/user/appdata"))?;
    Ok(dir)
}

#[test]
fn detects_unraid_config() -> TestResult {
    let dir = unraid()?;
    let adapter = UnraidAdapter::new(config(dir.path()));
    assert!(adapter.detect()?);
    assert_eq!(adapter.id(), "unraid");
    assert_eq!(adapter.storage_candidates()?, vec![PathBuf::from("/mnt/user/appdata/lanroll")]);
    fs::remove_file(dir.path().join("boot/config/ident.cfg"))?;
    assert!(!adapter.detect()?);
    Ok(())
}

#[test]
fn finds_the_share_of_a_path() {
    for (p, share) in
        [("/mnt/user/appdata/lanroll", "appdata"), ("/mnt/cache/appdata/x", "appdata"), ("/mnt/disk3/a", "a")]
    {
        assert_eq!(share_of(Path::new(p)).ok().as_deref(), Some(share), "{p}");
    }
    assert!(matches!(share_of(Path::new("/mnt/user")), Err(AdapterError::Shared { .. })));
    for p in ["/mnt/disks/usb/x", "/mnt/remotes/nas/x", "/mnt", "/boot/x"] {
        assert!(matches!(share_of(Path::new(p)), Err(AdapterError::CannotVerify(_))), "{p}");
    }
    assert_eq!(cfg_value(" shareExport = \"e\" \n", "shareExport").as_deref(), Some("e"));
    assert_eq!(cfg_value("x=1", "shareExport"), None);
}

#[test]
fn exported_or_unknown_shares_are_refused() -> TestResult {
    let dir = unraid()?;
    let adapter = UnraidAdapter::new(config(dir.path()));
    adapter.verify_not_shared(&dir.path().join("mnt/user/appdata/lanroll"))?;

    fs::create_dir_all(dir.path().join("mnt/user/photos"))?;
    let err = adapter.verify_not_shared(&dir.path().join("mnt/user/photos/lanroll"));
    assert!(matches!(err, Err(AdapterError::Shared { ref share }) if share == "smb:photos"), "{err:?}");

    put(dir.path(), "/boot/config/shares/photos.cfg", "shareExport=\"-\"\nshareExportNFS=\"e\"\n")?;
    let err = adapter.verify_not_shared(&dir.path().join("mnt/user/photos/lanroll"));
    assert!(matches!(err, Err(AdapterError::Shared { ref share }) if share == "nfs:photos"), "{err:?}");

    put(dir.path(), "/boot/config/shares/photos.cfg", "shareExport=\"-\"\n")?;
    let err = adapter.verify_not_shared(&dir.path().join("mnt/user/photos/lanroll"));
    assert!(matches!(err, Err(AdapterError::CannotVerify(_))), "{err:?}");

    fs::create_dir_all(dir.path().join("mnt/user/nocfg"))?;
    let err = adapter.verify_not_shared(&dir.path().join("mnt/user/nocfg/lanroll"));
    assert!(matches!(err, Err(AdapterError::CannotVerify(_))), "{err:?}");
    Ok(())
}

#[test]
fn smb_extra_exposing_the_store_is_caught() -> TestResult {
    let dir = unraid()?;
    let adapter = UnraidAdapter::new(config(dir.path()));
    let store = dir.path().join("mnt/user/appdata/lanroll");
    for extra in ["[root]\npath = /mnt/user\n", "[d]\npath = /mnt/disk1/appdata\n", "[all]\npath = /mnt\n"] {
        put(dir.path(), "/boot/config/smb-extra.conf", extra)?;
        assert!(matches!(adapter.verify_not_shared(&store), Err(AdapterError::Shared { .. })), "{extra}");
    }
    put(dir.path(), "/boot/config/smb-extra.conf", "[other]\npath = /mnt/disk1/media\n")?;
    adapter.verify_not_shared(&store)?;
    Ok(())
}

#[test]
fn works_from_a_container_with_a_path_map() -> TestResult {
    let dir = unraid()?;
    let mut cfg = config(dir.path());
    cfg.path_map = Some(PathMap { container: "/data".into(), host: "/mnt/cache/appdata/lanroll".into() });
    let adapter = UnraidAdapter::new(cfg.clone());
    adapter.verify_not_shared(Path::new("/data/store"))?;
    cfg.path_map = Some(PathMap { container: "/data".into(), host: "/mnt/user/photos/lanroll".into() });
    assert!(matches!(UnraidAdapter::new(cfg).verify_not_shared(Path::new("/data")), Err(AdapterError::Shared { .. })));
    Ok(())
}

#[test]
fn unraid_adapter_passes_conformance_suite() -> TestResult {
    let dir = unraid()?;
    let harness = SmbFileHarness::new(dir.path().join("boot/config/smb-extra.conf"), dir.path());
    let scratch = dir.path().join("mnt/user/appdata/scratch");
    fs::create_dir_all(&scratch)?;
    let adapter = UnraidAdapter::new(config(dir.path()));
    let failures = conformance::run(&adapter, &harness, &scratch);
    assert!(failures.is_empty(), "{failures:?}");
    Ok(())
}
