use std::sync::Arc;

use lanroll_tls::{Fingerprint, PhoneCa, PhoneRegistry};
use rcgen::{KeyPair, PKCS_ECDSA_P256_SHA256, PublicKeyData};

use super::*;
use crate::clock::ManualClock;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn core_with_clock() -> Result<(Core, Arc<ManualClock>), CoreError> {
    let clock = Arc::new(ManualClock::new(1_800_000_000));
    let ca = PhoneCa::generate().map_err(CoreError::from)?;
    let core = Core::open_in_memory(ca, Fingerprint([7; 32]), clock.clone())?;
    Ok((core, clock))
}

fn spki() -> Result<Vec<u8>, rcgen::Error> {
    Ok(KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?.subject_public_key_info())
}

fn request(name: &str) -> Result<PairRequest, rcgen::Error> {
    Ok(PairRequest { device_name: name.into(), connection_spki: spki()?, approval_spki: spki()? })
}

#[test]
fn first_phone_gets_recovery_sheet_second_does_not() -> TestResult {
    let (core, _) = core_with_clock()?;
    let ana = core.create_user("Ana")?;

    let code = core.create_pairing_code(&ana.id)?;
    let first = core.pair(code.secret.expose(), request("Ana's iPhone")?)?;
    let sheet = first.recovery_sheet.ok_or("first phone should get a sheet")?;
    assert_eq!(sheet.nas_fingerprint, Fingerprint([7; 32]).to_hex());
    assert_eq!(sheet.code.expose().split('-').count(), 8);
    assert_eq!(first.device.user_id, ana.id);
    assert!(!first.client_cert_der.is_empty());

    // Codes are accepted in lower case with spaces, as a person might type them.
    let code2 = core.create_pairing_code(&ana.id)?;
    let typed = code2.secret.expose().to_lowercase();
    let second = core.pair(&format!(" {typed} "), request("Ana's iPad")?)?;
    assert!(second.recovery_sheet.is_none());

    let devices = core.list_devices(&ana.id)?;
    assert_eq!(devices.len(), 2);
    assert_eq!(core.audit_log(10)?.iter().filter(|e| e.event == "device_paired").count(), 2);
    Ok(())
}

#[test]
fn pairing_code_is_single_use() -> TestResult {
    let (core, _) = core_with_clock()?;
    let u = core.create_user("U")?;
    let code = core.create_pairing_code(&u.id)?;
    core.pair(code.secret.expose(), request("p1")?)?;
    assert!(matches!(core.pair(code.secret.expose(), request("p2")?), Err(CoreError::SecretInvalid)));
    Ok(())
}

#[test]
fn pairing_code_expires_after_five_minutes() -> TestResult {
    let (core, clock) = core_with_clock()?;
    let u = core.create_user("U")?;
    let code = core.create_pairing_code(&u.id)?;
    assert_eq!(code.expires_at - clock.now(), PAIRING_CODE_TTL_SECS);
    clock.advance(PAIRING_CODE_TTL_SECS);
    assert!(matches!(core.pair(code.secret.expose(), request("p")?), Err(CoreError::SecretInvalid)));
    Ok(())
}

#[test]
fn wrong_pairing_code_is_rejected_and_audited() -> TestResult {
    let (core, _) = core_with_clock()?;
    let u = core.create_user("U")?;
    core.create_pairing_code(&u.id)?;
    assert!(matches!(core.pair("AAAAAAAAAAAAAAAAAAAAAAAAAA", request("p")?), Err(CoreError::SecretInvalid)));
    assert!(core.audit_log(5)?.iter().any(|e| e.event == "pairing_failed"));
    Ok(())
}

#[test]
fn invalid_keys_and_names_are_rejected() -> TestResult {
    let (core, _) = core_with_clock()?;
    let u = core.create_user("U")?;
    let code = core.create_pairing_code(&u.id)?;
    let bad_key = PairRequest { device_name: "p".into(), connection_spki: b"junk".to_vec(), approval_spki: spki()? };
    assert!(matches!(core.pair(code.secret.expose(), bad_key), Err(CoreError::InvalidKey)));
    let bad_approval = PairRequest { device_name: "p".into(), connection_spki: spki()?, approval_spki: vec![] };
    assert!(matches!(core.pair(code.secret.expose(), bad_approval), Err(CoreError::InvalidKey)));
    for name in ["", "   ", "a\u{0007}b", &"x".repeat(MAX_NAME_LEN + 1)] {
        assert!(matches!(core.pair(code.secret.expose(), request(name)?), Err(CoreError::InvalidName)));
        assert!(matches!(core.create_user(name), Err(CoreError::InvalidName)));
    }
    // The code was not used up by the failed attempts.
    assert!(core.pair(code.secret.expose(), request("ok")?).is_ok());
    Ok(())
}

#[test]
fn same_connection_key_cannot_pair_twice() -> TestResult {
    let (core, _) = core_with_clock()?;
    let u = core.create_user("U")?;
    let req = request("p")?;
    let again =
        PairRequest { device_name: "p2".into(), connection_spki: req.connection_spki.clone(), approval_spki: spki()? };
    core.pair(core.create_pairing_code(&u.id)?.secret.expose(), req)?;
    let code = core.create_pairing_code(&u.id)?;
    assert!(matches!(core.pair(code.secret.expose(), again), Err(CoreError::AlreadyPaired)));
    // A failed attempt does not burn the code.
    assert!(core.pair(code.secret.expose(), request("p3")?).is_ok());
    Ok(())
}

#[test]
fn users_are_isolated() -> TestResult {
    let (core, _) = core_with_clock()?;
    let ana = core.create_user("Ana")?;
    let ben = core.create_user("Ben")?;
    let a = core.pair(core.create_pairing_code(&ana.id)?.secret.expose(), request("a")?)?;
    let b = core.pair(core.create_pairing_code(&ben.id)?.secret.expose(), request("b")?)?;

    assert_eq!(core.list_devices(&ana.id)?.iter().map(|d| d.id.clone()).collect::<Vec<_>>(), vec![a.device.id.clone()]);
    // Ben cannot revoke Ana's phone: it looks like it doesn't exist.
    assert!(matches!(core.revoke_device(&ben.id, &a.device.id), Err(CoreError::NotFound)));
    assert!(core.is_active(&a.device.connection_fingerprint));
    // Each person has their own recovery sheet.
    assert!(a.recovery_sheet.is_some() && b.recovery_sheet.is_some());
    Ok(())
}

#[test]
fn revoked_phone_is_no_longer_active() -> TestResult {
    let (core, clock) = core_with_clock()?;
    let u = core.create_user("U")?;
    let p = core.pair(core.create_pairing_code(&u.id)?.secret.expose(), request("p")?)?;
    let fpr = p.device.connection_fingerprint;
    clock.advance(30);
    let seen = core.authenticate(&fpr)?.ok_or("should authenticate")?;
    assert_eq!(seen.last_seen, Some(clock.now()));
    assert_eq!(core.list_devices(&u.id)?[0].last_seen, Some(clock.now()));

    core.revoke_device(&u.id, &p.device.id)?;
    assert!(!core.is_active(&fpr));
    assert!(core.authenticate(&fpr)?.is_none());
    assert!(core.list_devices(&u.id)?.is_empty());
    assert!(matches!(core.revoke_device(&u.id, &p.device.id), Err(CoreError::NotFound)));
    assert!(!core.is_active(&Fingerprint([0; 32])));
    Ok(())
}

#[test]
fn removing_a_person_revokes_phones_and_codes() -> TestResult {
    let (core, _) = core_with_clock()?;
    let u = core.create_user("U")?;
    let p = core.pair(core.create_pairing_code(&u.id)?.secret.expose(), request("p")?)?;
    let pending = core.create_pairing_code(&u.id)?;
    core.remove_user(&u.id)?;

    assert!(!core.is_active(&p.device.connection_fingerprint));
    assert!(matches!(core.pair(pending.secret.expose(), request("late")?), Err(CoreError::SecretInvalid)));
    assert!(core.get_user(&u.id)?.removed);
    assert!(matches!(core.create_pairing_code(&u.id), Err(CoreError::NotFound)));
    assert!(matches!(core.remove_user(&u.id), Err(CoreError::NotFound)));
    assert!(matches!(core.create_pairing_code("u_nobody"), Err(CoreError::NotFound)));
    assert_eq!(core.list_users()?.len(), 1);
    Ok(())
}

#[test]
fn database_persists_on_disk() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("lanroll.db");
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let ca_dir = dir.path().join("keys");
    std::fs::create_dir(&ca_dir)?;
    let ca = PhoneCa::generate_and_save(&ca_dir)?;
    let user_id = {
        let core = Core::open(&path, ca, Fingerprint([1; 32]), clock.clone())?;
        core.create_user("Ana")?.id
    };
    let core = Core::open(&path, PhoneCa::load(&ca_dir)?, Fingerprint([1; 32]), clock)?;
    assert_eq!(core.get_user(&user_id)?.name, "Ana");
    assert_eq!(core.nas_fingerprint(), Fingerprint([1; 32]));
    assert!(format!("{core:?}").contains("Core"));
    Ok(())
}

#[test]
fn errors_render_and_convert() {
    assert!(matches!(CoreError::from(lanroll_tls::TlsError::InvalidPublicKey), CoreError::InvalidKey));
    assert!(matches!(CoreError::from(lanroll_tls::TlsError::Config("x".into())), CoreError::Tls(_)));
    for e in [
        CoreError::NotFound,
        CoreError::SecretInvalid,
        CoreError::InvalidKey,
        CoreError::InvalidName,
        CoreError::AlreadyPaired,
        CoreError::Tls("t".into()),
        CoreError::Internal("i".into()),
    ] {
        assert!(!e.to_string().is_empty());
    }
}

#[test]
fn corrupt_fingerprint_in_database_is_an_error() -> TestResult {
    let (core, _) = core_with_clock()?;
    let u = core.create_user("U")?;
    core.pair(core.create_pairing_code(&u.id)?.secret.expose(), request("p")?)?;
    core.db()?.execute("UPDATE devices SET conn_fpr = x'00'", [])?;
    assert!(matches!(core.list_devices(&u.id), Err(CoreError::Db(_))));
    Ok(())
}
