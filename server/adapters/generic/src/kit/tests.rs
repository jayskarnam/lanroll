use std::path::{Path, PathBuf};

use super::*;

#[test]
fn parts_below_refuses_escapes() {
    assert_eq!(parts_below(Path::new("/a/b/c"), Path::new("/a")), Some(vec!["b".into(), "c".into()]));
    assert_eq!(parts_below(Path::new("/a"), Path::new("/a")), Some(vec![]));
    assert_eq!(parts_below(Path::new("/x/b"), Path::new("/a")), None);
    assert_eq!(parts_below(Path::new("/a/../etc"), Path::new("/a")), None);
}

#[test]
fn path_map_translates_only_inside_the_mount() {
    let map = PathMap { container: "/data".into(), host: "/mnt/user/appdata/lanroll".into() };
    assert_eq!(map.to_host(Path::new("/data/store")).ok(), Some(PathBuf::from("/mnt/user/appdata/lanroll/store")));
    assert_eq!(map.to_host(Path::new("/data")).ok(), Some(PathBuf::from("/mnt/user/appdata/lanroll")));
    assert!(matches!(map.to_host(Path::new("/elsewhere")), Err(AdapterError::CannotVerify(_))));
    assert!(matches!(map.to_host(Path::new("/data/../etc")), Err(AdapterError::CannotVerify(_))));
}

#[test]
fn common_config_roots_paths() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let cfg = CommonConfig {
        lan_subnets: vec![],
        admin_user: "a".into(),
        admin_password_hash: "h".into(),
        account_name: "lanroll".into(),
        root: dir.path().to_path_buf(),
        path_map: None,
    };
    assert_eq!(cfg.at("/etc/exports"), dir.path().join("etc/exports"));
    let inside = canonical(dir.path()).join("volume1/@appdata");
    assert_eq!(cfg.on_nas(&inside), Some(PathBuf::from("/volume1/@appdata")));
    assert_eq!(cfg.on_nas(Path::new("/somewhere/else")), None);
    let parsed: CommonConfig = toml::from_str("lan_subnets = []\nadmin_user = \"a\"\nadmin_password_hash = \"h\"")?;
    assert_eq!((parsed.root, parsed.account_name), (PathBuf::from("/"), "lanroll".to_string()));
    Ok(())
}

#[test]
fn shares_from_files_reads_both_kinds() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let smb = dir.path().join("smb.conf");
    let nfs = dir.path().join("exports");
    std::fs::write(&smb, "[a]\npath = /a\n")?;
    std::fs::write(&nfs, "/b *(rw)\n")?;
    let got = shares_from_files(&[smb, dir.path().join("missing")], &[nfs])?;
    assert_eq!(got, vec![("smb".into(), PathBuf::from("/a")), ("nfs".into(), PathBuf::from("/b"))]);
    Ok(())
}

#[test]
fn nas_paths_with_and_without_a_container() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    std::fs::create_dir_all(dir.path().join("volume1/real"))?;
    std::os::unix::fs::symlink(dir.path().join("volume1/real"), dir.path().join("volume1/link"))?;
    let mut cfg: CommonConfig = toml::from_str("lan_subnets = []\nadmin_user = \"a\"\nadmin_password_hash = \"h\"")?;
    cfg.root = dir.path().to_path_buf();
    assert_eq!(cfg.nas_path(&dir.path().join("volume1/link"))?, PathBuf::from("/volume1/real"));
    assert!(matches!(cfg.nas_path(Path::new("/elsewhere")), Err(AdapterError::CannotVerify(_))));
    // A share given through a symlink still matches the real folder.
    let shares = vec![("smb".to_string(), PathBuf::from("/volume1/link"))];
    assert!(matches!(cfg.check_overlaps(Path::new("/volume1/real/x"), &shares), Err(AdapterError::Shared { .. })));
    assert!(cfg.check_overlaps(Path::new("/volume2/x"), &shares).is_ok());

    cfg.path_map = Some(PathMap { container: "/data".into(), host: "/mnt/user/appdata/lanroll".into() });
    assert_eq!(cfg.nas_path(Path::new("/data/s"))?, PathBuf::from("/mnt/user/appdata/lanroll/s"));
    assert_eq!(cfg.share_path(Path::new("/volume1/link")), PathBuf::from("/volume1/link"));
    Ok(())
}
