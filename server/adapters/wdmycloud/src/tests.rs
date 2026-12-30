use std::fs;
use std::path::Path;

use lanroll_adapter_api::conformance;
use lanroll_adapter_generic::kit::testing::{SmbFileHarness, config, put};

use super::*;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// A fake My Cloud OS 5 file system with two volumes and one share.
fn mycloud() -> Result<tempfile::TempDir, Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    for d in ["etc/NAS_CFG", "mnt/HD/HD_a2/Public", "mnt/HD/HD_b2", "mnt/HD/other", "shares"] {
        fs::create_dir_all(dir.path().join(d))?;
    }
    put(dir.path(), "/etc/samba/smb.conf", "[global]\nworkgroup = W\n[Public]\npath = /mnt/HD/HD_a2/Public\n")?;
    Ok(dir)
}

#[test]
fn detects_my_cloud_only() -> TestResult {
    let dir = mycloud()?;
    let adapter = WdMyCloudAdapter::new(config(dir.path()));
    assert!(adapter.detect()?);
    assert_eq!(adapter.id(), "wdmycloud");
    assert!(!WdMyCloudAdapter::new(config(&dir.path().join("nothing"))).detect()?);
    Ok(())
}

#[test]
fn candidates_are_hidden_folders_on_volumes() -> TestResult {
    let dir = mycloud()?;
    let got = WdMyCloudAdapter::new(config(dir.path())).storage_candidates()?;
    assert_eq!(got, ["HD_a2", "HD_b2"].map(|v| dir.path().join("mnt/HD").join(v).join(".lanroll")));
    assert!(WdMyCloudAdapter::new(config(Path::new("/does/not/exist"))).storage_candidates()?.is_empty());
    Ok(())
}

#[test]
fn share_locations_and_volume_roots_are_refused() {
    for p in ["/mnt/HD/HD_a2/.lanroll/store", "/mnt/HD/HD_b2/.lanroll"] {
        assert!(check_mycloud_location(Path::new(p)).is_ok(), "{p}");
    }
    for p in ["/mnt/HD/HD_a2/Public/lanroll", "/mnt/HD/HD_a2/lanroll", "/mnt/HD/HD_a2"] {
        assert!(matches!(check_mycloud_location(Path::new(p)), Err(AdapterError::Shared { .. })), "{p}");
    }
    for p in ["/shares/.lanroll", "/mnt/HD/HD_a/.x", "/mnt/HD/HD_/.x", "/mnt/HD/HD_A2/.x", "/mnt/HD/usb/.x", "/", "rel"]
    {
        assert!(matches!(check_mycloud_location(Path::new(p)), Err(AdapterError::CannotVerify(_))), "{p}");
    }
}

#[test]
fn reads_samba_and_nfs_config() -> TestResult {
    let dir = mycloud()?;
    let adapter = WdMyCloudAdapter::new(config(dir.path()));
    let store = dir.path().join("mnt/HD/HD_a2/.lanroll/store");
    fs::create_dir_all(&store)?;
    adapter.verify_not_shared(&store)?;

    // A share over the whole volume, written directly, through a symlink, or in an included file.
    std::os::unix::fs::symlink(dir.path().join("mnt/HD/HD_a2"), dir.path().join("shares/all"))?;
    put(dir.path(), "/etc/samba/extra.conf", "[x]\npath = /mnt/HD/HD_a2\n")?;
    for conf in ["[v]\npath=/mnt/HD/HD_a2\n", "[v]\npath=/shares/all\n", "[global]\ninclude = /etc/samba/extra.conf\n"]
    {
        put(dir.path(), SMB_CONF, conf)?;
        assert!(matches!(adapter.verify_not_shared(&store), Err(AdapterError::Shared { .. })), "{conf}");
    }
    put(dir.path(), SMB_CONF, "[global]\n")?;
    put(dir.path(), "/etc/exports", "/mnt/HD/HD_a2 *(rw)\n")?;
    assert!(matches!(adapter.verify_not_shared(&store), Err(AdapterError::Shared { .. })));
    Ok(())
}

#[test]
fn a_samba_config_it_cannot_read_stops_the_server() -> TestResult {
    let dir = mycloud()?;
    let adapter = WdMyCloudAdapter::new(config(dir.path()));
    let store = dir.path().join("mnt/HD/HD_a2/.lanroll/store");
    fs::create_dir_all(&store)?;
    let many: String = (0..40).map(|i| format!("include = /etc/samba/{i}.conf\n")).collect();
    for conf in ["include = /etc/samba/%m.conf\n", "include = rel.conf\n", "include = /etc/samba/gone.conf\n", &many] {
        put(dir.path(), SMB_CONF, conf)?;
        assert!(matches!(adapter.verify_not_shared(&store), Err(AdapterError::CannotVerify(_))), "{conf}");
    }
    // An include loop ends, and comments are ignored.
    put(dir.path(), SMB_CONF, "# include = nope\ninclude = /etc/samba/smb.conf\n")?;
    adapter.verify_not_shared(&store)?;
    fs::remove_file(dir.path().join("etc/samba/smb.conf"))?;
    assert!(matches!(adapter.verify_not_shared(&store), Err(AdapterError::CannotVerify(_))));
    Ok(())
}

#[test]
fn mycloud_adapter_passes_conformance_suite() -> TestResult {
    let dir = mycloud()?;
    let harness = SmbFileHarness::new(dir.path().join("etc/samba/smb.conf"), dir.path());
    let scratch = dir.path().join("mnt/HD/HD_a2/.scratch");
    fs::create_dir_all(&scratch)?;
    let failures = conformance::run(&WdMyCloudAdapter::new(config(dir.path())), &harness, &scratch);
    assert!(failures.is_empty(), "{failures:?}");
    Ok(())
}
