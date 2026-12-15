use std::fs;
use std::path::Path;

use lanroll_adapter_api::conformance;
use lanroll_adapter_generic::kit::testing::{SmbFileHarness, config, put};

use super::*;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn qts() -> Result<tempfile::TempDir, Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    put(dir.path(), "/etc/config/uLinux.conf", "[System]\nModel = TS-464\n")?;
    for d in ["share/CACHEDEV1_DATA/Public", "share/CACHEDEV2_DATA/.qpkg", "share/Download", "share/lower_DATA"] {
        fs::create_dir_all(dir.path().join(d))?;
    }
    Ok(dir)
}

#[test]
fn detects_qts() -> TestResult {
    let dir = qts()?;
    let adapter = QnapAdapter::new(config(dir.path()));
    assert!(adapter.detect()?);
    assert_eq!(adapter.id(), "qnap");
    put(dir.path(), "/etc/config/uLinux.conf", "nothing\n")?;
    assert!(!adapter.detect()?);
    Ok(())
}

#[test]
fn candidates_are_hidden_folders_on_data_volumes() -> TestResult {
    let dir = qts()?;
    let got = QnapAdapter::new(config(dir.path())).storage_candidates()?;
    assert_eq!(
        got,
        vec![dir.path().join("share/CACHEDEV1_DATA/.lanroll"), dir.path().join("share/CACHEDEV2_DATA/.lanroll")]
    );
    assert!(QnapAdapter::new(config(Path::new("/nope"))).storage_candidates()?.is_empty());
    Ok(())
}

#[test]
fn shared_folders_are_refused() {
    assert!(check_qnap_location(Path::new("/share/CACHEDEV1_DATA/.lanroll")).is_ok());
    assert!(check_qnap_location(Path::new("/share/MD0_DATA/.qpkg/x")).is_ok());
    for p in ["/share/CACHEDEV1_DATA/Public/x", "/share/HDA_DATA"] {
        assert!(matches!(check_qnap_location(Path::new(p)), Err(AdapterError::Shared { .. })), "{p}");
    }
    for p in ["/share/Public/.x", "/share/_DATA/.x", "/share", "/root/.lanroll", "/share/lower_DATA/.x"] {
        assert!(matches!(check_qnap_location(Path::new(p)), Err(AdapterError::CannotVerify(_))), "{p}");
    }
}

#[test]
fn reads_qnap_share_config() -> TestResult {
    let dir = qts()?;
    let adapter = QnapAdapter::new(config(dir.path()));
    let store = dir.path().join("share/CACHEDEV1_DATA/.lanroll");
    adapter.verify_not_shared(&store)?;
    put(dir.path(), "/etc/exports", "\"/share/CACHEDEV1_DATA/.lanroll\" *(rw)\n")?;
    assert!(matches!(adapter.verify_not_shared(&store), Err(AdapterError::Shared { .. })));
    put(dir.path(), "/etc/exports", "")?;
    put(dir.path(), "/etc/config/smb.conf", "[root]\npath = /share/CACHEDEV1_DATA\n")?;
    assert!(matches!(adapter.verify_not_shared(&store), Err(AdapterError::Shared { .. })));
    Ok(())
}

#[test]
fn qnap_adapter_passes_conformance_suite() -> TestResult {
    let dir = qts()?;
    let harness = SmbFileHarness::new(dir.path().join("etc/config/smb.conf"), dir.path());
    let scratch = dir.path().join("share/CACHEDEV1_DATA/.scratch");
    fs::create_dir_all(&scratch)?;
    let adapter = QnapAdapter::new(config(dir.path()));
    let failures = conformance::run(&adapter, &harness, &scratch);
    assert!(failures.is_empty(), "{failures:?}");
    assert!(adapter.lan_subnets().is_ok());
    Ok(())
}
