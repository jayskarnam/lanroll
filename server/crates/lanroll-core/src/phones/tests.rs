use std::sync::Arc;

use lanroll_tls::{Fingerprint, PhoneCa, PhoneRegistry};
use rcgen::{KeyPair, PKCS_ECDSA_P256_SHA256, PublicKeyData};

use super::*;
use crate::clock::ManualClock;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn core() -> Result<(Core, Arc<ManualClock>), Box<dyn std::error::Error>> {
    let clock = Arc::new(ManualClock::new(1_800_000_000));
    Ok((Core::open_in_memory(PhoneCa::generate()?, Fingerprint([8; 32]), clock.clone())?, clock))
}

fn keys(name: &str) -> Result<PairRequest, rcgen::Error> {
    Ok(PairRequest {
        device_name: name.into(),
        connection_spki: KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?.subject_public_key_info(),
        approval_spki: KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?.subject_public_key_info(),
    })
}

/// A person with one paired phone. Returns (user id, device, recovery code).
fn person(core: &Core, name: &str) -> Result<(String, Device, String), Box<dyn std::error::Error>> {
    let user = core.create_user(name)?;
    let out = core.pair(core.create_pairing_code(&user.id)?.secret.expose(), keys(name)?)?;
    let code = out.recovery_sheet.ok_or("no sheet")?.code.expose().to_string();
    Ok((user.id, out.device, code))
}

#[test]
fn approved_request_joins_the_approvers_person() -> TestResult {
    let (core, _) = core()?;
    let (ana, ana_phone, _) = person(&core, "Ana")?;
    let ipad = keys("Ana's iPad")?;
    let fpr = Fingerprint::of_spki(&ipad.connection_spki);
    let (id, code) = core.create_pair_request(ipad)?;
    assert_eq!(code.len(), 6);
    assert!(code.chars().all(|c| c.is_ascii_digit()));
    assert_eq!(core.pair_request_status(&id)?, RequestStatus::Waiting);
    let pending = core.pending_pair_requests()?;
    assert_eq!(
        (pending.len(), pending[0].device_name.as_str(), pending[0].code.as_str()),
        (1, "Ana's iPad", code.as_str())
    );

    assert!(matches!(core.approve_pair_request(&ana_phone, &id, "000000x"), Err(CoreError::SecretInvalid)));
    let device = core.approve_pair_request(&ana_phone, &id, &code)?;
    assert_eq!(device.user_id, ana);
    assert!(core.is_active(&fpr));
    match core.pair_request_status(&id)? {
        RequestStatus::Approved { device_id, user_id, client_cert_der } => {
            assert_eq!((device_id, user_id), (device.id, ana));
            assert!(!client_cert_der.is_empty());
        }
        other => return Err(format!("unexpected {other:?}").into()),
    }
    // Can't approve twice, and it no longer shows as pending.
    assert!(matches!(core.approve_pair_request(&ana_phone, &id, &code), Err(CoreError::NotFound)));
    assert!(core.pending_pair_requests()?.is_empty());
    assert!(core.audit_log(3)?.iter().any(|e| e.event == "device_approved"));
    Ok(())
}

#[test]
fn requests_expire_can_be_denied_and_are_capped() -> TestResult {
    let (core, clock) = core()?;
    let (_, phone, _) = person(&core, "Ana")?;
    let (late, code) = core.create_pair_request(keys("late")?)?;
    clock.advance(PAIR_REQUEST_TTL_SECS);
    assert_eq!(core.pair_request_status(&late)?, RequestStatus::Expired);
    assert!(matches!(core.approve_pair_request(&phone, &late, &code), Err(CoreError::NotFound)));

    let (no, _) = core.create_pair_request(keys("no")?)?;
    core.deny_pair_request(&no)?;
    assert_eq!(core.pair_request_status(&no)?, RequestStatus::Denied);
    assert!(matches!(core.deny_pair_request(&no), Err(CoreError::NotFound)));
    assert!(matches!(core.pair_request_status("r_nope"), Err(CoreError::NotFound)));

    // "no" was denied, so up to MAX_PENDING_REQUESTS can wait at once.
    for i in 0..MAX_PENDING_REQUESTS {
        core.create_pair_request(keys(&format!("p{i}"))?)?;
    }
    assert!(matches!(core.create_pair_request(keys("one too many")?), Err(CoreError::RateLimited)));
    assert!(matches!(
        core.create_pair_request(PairRequest { device_name: String::new(), ..keys("x")? }),
        Err(CoreError::InvalidName)
    ));
    assert!(matches!(
        core.create_pair_request(PairRequest { approval_spki: vec![1], ..keys("x")? }),
        Err(CoreError::InvalidKey)
    ));
    Ok(())
}

#[test]
fn approving_an_already_paired_key_is_refused() -> TestResult {
    let (core, _) = core()?;
    let (_, phone, _) = person(&core, "Ana")?;
    let req = keys("dup")?;
    let again = PairRequest {
        device_name: "dup2".into(),
        connection_spki: req.connection_spki.clone(),
        approval_spki: req.approval_spki.clone(),
    };
    let (first, c1) = core.create_pair_request(req)?;
    let (second, c2) = core.create_pair_request(again)?;
    core.approve_pair_request(&phone, &first, &c1)?;
    assert!(matches!(core.approve_pair_request(&phone, &second, &c2), Err(CoreError::AlreadyPaired)));
    Ok(())
}

#[test]
fn recovery_revokes_lost_phones_and_replaces_the_sheet() -> TestResult {
    let (core, _) = core()?;
    let (ana, lost, code) = person(&core, "Ana")?;
    let keep = core.pair(core.create_pairing_code(&ana)?.secret.expose(), keys("tablet")?)?.device;
    let (ben, ben_phone, _) = person(&core, "Ben")?;

    let (user, devices) = core.recovery_check("192.168.1.50", &code.to_lowercase().replace('-', " "))?;
    assert_eq!((user.id.as_str(), devices.len()), (ana.as_str(), 2));

    let new_phone = keys("new iPhone")?;
    let fpr = Fingerprint::of_spki(&new_phone.connection_spki);
    let out = core.recover("192.168.1.50", &code, new_phone, std::slice::from_ref(&keep.id))?;
    assert_eq!((out.user.id.as_str(), out.revoked), (ana.as_str(), 1));
    assert!(core.is_active(&fpr));
    assert!(!core.is_active(&lost.connection_fingerprint));
    assert!(core.is_active(&keep.connection_fingerprint));
    // Other people are never affected.
    assert!(core.is_active(&ben_phone.connection_fingerprint));
    assert_eq!(core.list_devices(&ben)?.len(), 1);
    // The old sheet stops working; the new one works.
    assert!(matches!(core.recovery_check("192.168.1.50", &code), Err(CoreError::SecretInvalid)));
    assert_ne!(out.new_sheet.code.expose(), code);
    let (again, _) = core.recovery_check("192.168.1.50", out.new_sheet.code.expose())?;
    assert_eq!(again.id, ana);
    let events: Vec<String> = core.activity(&ana, 0)?.into_iter().map(|e| e.event).collect();
    assert!(events.contains(&"recovered".to_string()) && events.contains(&"device_revoked".to_string()));
    assert!(core.activity(&ben, 0)?.iter().all(|e| e.event != "recovered"));
    Ok(())
}

#[test]
fn recovery_revokes_every_other_phone_by_default() -> TestResult {
    let (core, _) = core()?;
    let (ana, lost, code) = person(&core, "Ana")?;
    let tablet = core.pair(core.create_pairing_code(&ana)?.secret.expose(), keys("tablet")?)?.device;
    let out = core.recover("10.0.0.2", &code, keys("new")?, &[])?;
    assert_eq!(out.revoked, 2);
    assert!(!core.is_active(&lost.connection_fingerprint) && !core.is_active(&tablet.connection_fingerprint));
    Ok(())
}

#[test]
fn recovery_locks_out_after_five_attempts_until_admin_clears() -> TestResult {
    let (core, clock) = core()?;
    let (_, _, code) = person(&core, "Ana")?;
    for _ in 0..RECOVERY_ATTEMPTS_PER_HOUR {
        assert!(matches!(core.recovery_check("10.0.0.9", "AAAA-BBBB"), Err(CoreError::SecretInvalid)));
    }
    // The 6th attempt locks the address, even with the right code.
    assert!(matches!(core.recovery_check("10.0.0.9", &code), Err(CoreError::LockedOut)));
    clock.advance(7200);
    assert!(matches!(core.recover("10.0.0.9", &code, keys("x")?, &[]), Err(CoreError::LockedOut)));
    // Other addresses are unaffected.
    assert!(core.recovery_check("10.0.0.10", &code).is_ok());
    assert_eq!(core.recovery_lockouts()?.iter().map(|(ip, _)| ip.as_str()).collect::<Vec<_>>(), vec!["10.0.0.9"]);
    assert_eq!(core.clear_recovery_lockouts()?, 1);
    assert!(core.recovery_check("10.0.0.9", &code).is_ok());
    assert!(core.audit_log(20)?.iter().any(|e| e.event == "recovery_locked"));
    Ok(())
}

#[test]
fn removed_people_cannot_recover() -> TestResult {
    let (core, _) = core()?;
    let (ana, _, code) = person(&core, "Ana")?;
    core.remove_user(&ana)?;
    assert!(matches!(core.recovery_check("10.0.0.1", &code), Err(CoreError::SecretInvalid)));
    assert!(matches!(core.recover("10.0.0.1", &code, keys("x")?, &[]), Err(CoreError::SecretInvalid)));
    assert!(matches!(core.recover("10.0.0.1", &code, keys("")?, &[]), Err(CoreError::InvalidName)));
    Ok(())
}
