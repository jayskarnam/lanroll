use std::io::Cursor;
use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;

use super::cli::{Command, parse, run_sync};
use super::*;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn config_text(dir: &Path, extra: &str) -> Result<String, Box<dyn std::error::Error>> {
    let hash = lanroll_core::secret::argon2_hash("admin-password-123")?;
    Ok(format!(
        "store = \"{store}\"\nphone_listen = \"127.0.0.1:0\"\nadmin_listen = \"127.0.0.1:0\"\nphone_address = \"192.168.1.10:8443\"\n{extra}\n\
         [generic]\nlan_subnets = [\"127.0.0.0/8\"]\nsmb_conf = \"{d}/smb.conf\"\nnfs_exports = \"{d}/exports\"\nadmin_user = \"admin\"\nadmin_password_hash = \"{hash}\"\n",
        store = dir.join("store").display(),
        d = dir.display(),
    ))
}

#[test]
fn config_parses_with_defaults_and_rejects_unknown_fields() -> TestResult {
    let c = Config::parse("store = \"/s\"\nphone_address = \"[fd00::1]:8443\"")?;
    assert_eq!(c.phone_listen, SocketAddr::from(([0, 0, 0, 0], 8443)));
    assert_eq!(c.admin_listen, SocketAddr::from(([0, 0, 0, 0], 8444)));
    assert_eq!(c.host(), "fd00::1");
    assert!(c.adapters().is_empty());
    assert!(matches!(c.select_adapter(), Err(ServerError::Adapter(_))));
    assert_eq!(Config::parse("store = \"/s\"\nphone_address = \"nas\"")?.host(), "nas");
    assert!(matches!(Config::parse("store = \"/s\"\nphone_address = \"x\"\nwhat = 1"), Err(ServerError::Config(_))));
    assert!(matches!(Config::load(Path::new("/nonexistent/lanroll.toml")), Err(ServerError::Config(_))));
    Ok(())
}

#[test]
fn init_is_idempotent_and_start_succeeds() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("config.toml");
    std::fs::write(&path, config_text(dir.path(), "adapter = \"generic\"")?)?;
    let config = Config::load(&path)?;
    let adapter = config.select_adapter()?;
    let fpr1 = init(&config, adapter.as_ref())?;
    let fpr2 = init(&config, adapter.as_ref())?;
    assert_eq!(fpr1, fpr2, "re-running init must keep the same NAS key");
    let store = dir.path().join("store");
    for (p, want) in [
        (store.clone(), 0o700),
        (store.join("keys"), 0o700),
        (store.join("lanroll.db"), 0o600),
        (store.join("keys/nas.key"), 0o600),
    ] {
        assert_eq!(std::fs::metadata(&p)?.permissions().mode() & 0o777, want, "{}", p.display());
    }
    let app = App::start(config, adapter.as_ref(), Arc::new(lanroll_core::SystemClock))?;
    assert_eq!(app.core().nas_fingerprint().to_hex(), fpr1);
    assert!(format!("{app:?}").contains("App"));
    Ok(())
}

#[test]
fn refuses_shared_or_unsafe_store() -> TestResult {
    let dir = tempfile::tempdir()?;
    let config = Config::parse(&config_text(dir.path(), "")?)?;
    let adapter = config.select_adapter()?;

    // Start before init: no keys yet.
    std::fs::create_dir_all(dir.path().join("store"))?;
    std::fs::set_permissions(dir.path().join("store"), std::fs::Permissions::from_mode(0o700))?;
    assert!(matches!(
        App::start(config.clone(), adapter.as_ref(), Arc::new(lanroll_core::SystemClock)),
        Err(ServerError::Tls(_))
    ));

    init(&config, adapter.as_ref())?;

    // Loosened permissions block start-up.
    std::fs::set_permissions(dir.path().join("store"), std::fs::Permissions::from_mode(0o755))?;
    let err = App::start(config.clone(), adapter.as_ref(), Arc::new(lanroll_core::SystemClock)).err();
    assert!(matches!(err, Some(ServerError::Adapter(AdapterError::Permissions(_)))));
    std::fs::set_permissions(dir.path().join("store"), std::fs::Permissions::from_mode(0o700))?;

    // A Samba share over the store blocks both init and start-up.
    std::fs::write(dir.path().join("smb.conf"), format!("[p]\npath = {}\n", dir.path().display()))?;
    assert!(matches!(init(&config, adapter.as_ref()), Err(ServerError::Adapter(AdapterError::Shared { .. }))));
    let err = App::start(config, adapter.as_ref(), Arc::new(lanroll_core::SystemClock)).err();
    assert!(matches!(err, Some(ServerError::Adapter(AdapterError::Shared { .. }))));
    Ok(())
}

#[test]
fn home_network_check_handles_mapped_addresses() -> TestResult {
    let lan: Vec<IpNet> = vec!["192.168.1.0/24".parse()?, "fd00::/8".parse()?];
    assert!(is_home(&"192.168.1.7:1".parse()?, &lan));
    assert!(is_home(&"[::ffff:192.168.1.7]:1".parse()?, &lan));
    assert!(is_home(&"[fd00::5]:1".parse()?, &lan));
    assert!(!is_home(&"192.168.2.7:1".parse()?, &lan));
    assert!(!is_home(&"8.8.8.8:1".parse()?, &lan));
    Ok(())
}

#[test]
fn cli_parses_commands() {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    assert_eq!(parse(&[]).ok(), Some(Command::Help));
    assert_eq!(parse(&s(&["--help"])).ok(), Some(Command::Help));
    assert_eq!(parse(&s(&["init", "--config", "a.toml"])).ok(), Some(Command::Init("a.toml".into())));
    assert_eq!(parse(&s(&["serve", "--config", "b.toml"])).ok(), Some(Command::Serve("b.toml".into())));
    assert_eq!(parse(&s(&["hash-password"])).ok(), Some(Command::HashPassword));
    assert_eq!(parse(&s(&["start", "--config", "c.toml"])).ok(), Some(Command::Start("c.toml".into())));
    for bad in [&["init"][..], &["serve", "--cfg", "x"], &["hash-password", "x"], &["explode"]] {
        assert!(parse(&s(bad)).is_err(), "{bad:?}");
    }
}

#[test]
fn cli_runs_help_hash_and_init() -> TestResult {
    let mut out = Vec::new();
    assert_eq!(run_sync(&Command::Help, &mut Cursor::new(""), &mut out)?, 0);
    assert!(String::from_utf8(out)?.contains("usage"));

    let mut out = Vec::new();
    run_sync(&Command::HashPassword, &mut Cursor::new("a long enough password\n"), &mut out)?;
    let phc = String::from_utf8(out)?;
    assert!(phc.starts_with("$argon2id$"));
    assert!(lanroll_core::secret::argon2_verify("a long enough password", phc.trim()));
    assert!(run_sync(&Command::HashPassword, &mut Cursor::new("short\n"), &mut Vec::new()).is_err());

    let dir = tempfile::tempdir()?;
    let path = dir.path().join("c.toml");
    std::fs::write(&path, config_text(dir.path(), "")?)?;
    let mut out = Vec::new();
    run_sync(&Command::Init(path.clone()), &mut Cursor::new(""), &mut out)?;
    assert!(String::from_utf8(out)?.contains("NAS key fingerprint"));
    assert!(run_sync(&Command::Serve(path.clone()), &mut Cursor::new(""), &mut Vec::new()).is_err());
    assert!(run_sync(&Command::Start(path), &mut Cursor::new(""), &mut Vec::new()).is_err());
    Ok(())
}

#[test]
fn example_config_is_valid() -> TestResult {
    let config = Config::parse(include_str!("../../../config.example.toml"))?;
    assert_eq!(config.phone_listen.port(), 8443);
    assert!(config.select_adapter().is_ok_and(|a| a.id() == "generic"));
    Ok(())
}

#[test]
fn errors_render() {
    for e in [
        ServerError::Config("c".into()),
        ServerError::Adapter(AdapterError::Config("a".into())),
        ServerError::Tls(TlsError::InvalidPublicKey),
        ServerError::Core(CoreError::NotFound),
        ServerError::Io(std::io::Error::other("i")),
    ] {
        assert!(!e.to_string().is_empty());
    }
}

#[tokio::test]
async fn housekeeping_runs_and_stops_on_shutdown() -> TestResult {
    let dir = tempfile::tempdir()?;
    let config = Config::parse(&config_text(dir.path(), "")?)?;
    let adapter = config.select_adapter()?;
    init(&config, adapter.as_ref())?;
    let app = App::start(config, adapter.as_ref(), Arc::new(lanroll_core::SystemClock))?;
    let (tx, rx) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(housekeeping(app.core().clone(), std::time::Duration::from_millis(20), rx));
    tokio::time::sleep(std::time::Duration::from_millis(70)).await;
    tx.send(true)?;
    tokio::time::timeout(std::time::Duration::from_secs(2), task).await??;
    Ok(())
}

#[test]
fn start_up_discards_week_old_unfinished_uploads() -> TestResult {
    let dir = tempfile::tempdir()?;
    let config = Config::parse(&config_text(dir.path(), "")?)?;
    let adapter = config.select_adapter()?;
    init(&config, adapter.as_ref())?;
    let clock = Arc::new(lanroll_core::clock::ManualClock::new(1_800_000_000));
    let upload_id = {
        let app = App::start(config.clone(), adapter.as_ref(), clock.clone())?;
        let user = app.core().create_user("U")?;
        let req = lanroll_core::UploadRequest {
            sha256_hex: "0".repeat(64),
            size: 10,
            filename: "x.jpg".into(),
            taken_at: None,
            kind: "photo".into(),
        };
        match app.core().begin_upload(&user.id, &req)? {
            lanroll_core::BeginUpload::Started { upload_id, .. } => (user.id, upload_id),
            other => return Err(format!("unexpected {other:?}").into()),
        }
    };
    clock.advance(lanroll_core::library::UPLOAD_TTL_SECS + 1);
    let app = App::start(config, adapter.as_ref(), clock)?;
    assert!(matches!(app.core().upload_state(&upload_id.0, &upload_id.1), Err(CoreError::NotFound)));
    Ok(())
}

#[test]
fn brand_adapters_come_before_generic() -> TestResult {
    let dir = tempfile::tempdir()?;
    let brands = "\n[synology]\nlan_subnets = [\"10.0.0.0/24\"]\nadmin_user = \"a\"\nadmin_password_hash = \"h\"\nroot = \"/nope\"\n\
        [qnap]\nlan_subnets = [\"10.0.0.0/24\"]\nadmin_user = \"a\"\nadmin_password_hash = \"h\"\nroot = \"/nope\"\n\
        [truenas]\nlan_subnets = [\"10.0.0.0/24\"]\nadmin_user = \"a\"\nadmin_password_hash = \"h\"\nshares_snapshot = \"/nope/s.json\"\n\
        [wdmycloud]\nlan_subnets = [\"10.0.0.0/24\"]\nadmin_user = \"a\"\nadmin_password_hash = \"h\"\nroot = \"/nope\"\n\
        [unraid]\nlan_subnets = [\"10.0.0.0/24\"]\nadmin_user = \"a\"\nadmin_password_hash = \"h\"\nroot = \"/nope\"\n";
    let config = Config::parse(&(config_text(dir.path(), "")? + brands))?;
    let ids: Vec<&str> = config.adapters().iter().map(|a| a.id()).collect();
    assert_eq!(ids, ["synology", "qnap", "truenas", "unraid", "wdmycloud", "generic"]);
    // None of the brands detects its NAS here, so generic is chosen.
    assert!(config.select_adapter().is_ok_and(|a| a.id() == "generic"));
    Ok(())
}

#[test]
fn packaged_configs_parse() -> TestResult {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../adapters");
    for (file, adapter) in [
        ("synology/package/lanroll.toml.in", "synology"),
        ("qnap/package/lanroll.toml.in", "qnap"),
        ("truenas/package/truenas.toml", "truenas"),
        ("unraid/package/unraid.toml", "unraid"),
        ("wdmycloud/package/lanroll/lanroll.toml.in", "wdmycloud"),
    ] {
        let config = Config::load(&root.join(file))?;
        assert_eq!(config.adapter.as_deref(), Some(adapter), "{file}");
        assert_eq!(config.adapters().len(), 1, "{file}");
    }
    Ok(())
}

#[test]
fn start_as_drops_to_an_unprivileged_user_only() -> TestResult {
    let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let start = args(&["start", "--run-as", "10001", "--config", "c.toml"]);
    assert_eq!(cli::parse(&start)?, cli::Command::StartAs(10001, "c.toml".into()));
    for bad in ["0", "-1", "root", "4294967295", ""] {
        assert!(cli::parse(&args(&["start", "--run-as", bad, "--config", "c.toml"])).is_err(), "{bad}");
    }
    assert!(cli::parse(&args(&["start", "--run-as", "10001"])).is_err());
    assert!(cli::run_sync(&cli::Command::StartAs(1, "c".into()), &mut std::io::empty(), &mut Vec::new()).is_err());
    let command = cli::as_user(Path::new("/bin/x"), 10001, Path::new("c.toml"));
    assert_eq!(command.get_args().collect::<Vec<_>>(), ["start", "--config", "c.toml"]);
    Ok(())
}
