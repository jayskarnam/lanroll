use std::sync::Arc;

use aws_lc_rs::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair};
use lanroll_tls::{Fingerprint, PhoneCa};
use rcgen::{KeyPair, PKCS_ECDSA_P256_SHA256, PublicKeyData};

use super::*;
use crate::PairRequest;
use crate::clock::ManualClock;

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct Phone {
    device: Device,
    approval: KeyPair,
}

type Setup = (Core, Arc<ManualClock>, Phone, Phone);

fn setup() -> Result<Setup, Box<dyn std::error::Error>> {
    let clock = Arc::new(ManualClock::new(1_800_000_000));
    let core = Core::open_in_memory(PhoneCa::generate()?, Fingerprint([1; 32]), clock.clone())?;
    let mut phones = Vec::new();
    for name in ["Ana", "Ben"] {
        let user = core.create_user(name)?;
        let approval = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?;
        let conn = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?;
        let out = core.pair(
            core.create_pairing_code(&user.id)?.secret.expose(),
            PairRequest {
                device_name: name.into(),
                connection_spki: conn.subject_public_key_info(),
                approval_spki: approval.subject_public_key_info(),
            },
        )?;
        phones.push(Phone { device: out.device, approval });
    }
    let ben = phones.pop().ok_or("no ben")?;
    let ana = phones.pop().ok_or("no ana")?;
    Ok((core, clock, ana, ben))
}

fn sign(key: &KeyPair, message: &[u8]) -> Result<String, Box<dyn std::error::Error>> {
    let signer =
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &key.serialize_der()).map_err(|e| e.to_string())?;
    let sig = signer.sign(&aws_lc_rs::rand::SystemRandom::new(), message).map_err(|e| e.to_string())?;
    Ok(BASE64.encode(sig.as_ref()))
}

const PATH: &str = "/v1/assets/a_aaaaaaaaaaaaaaaaaaaaaaaaaa";

#[test]
fn a_correct_signature_is_accepted_once() -> TestResult {
    let (core, _, ana, _) = setup()?;
    let nonce = core.create_approval_nonce(&ana.device)?;
    let sig = sign(&ana.approval, &approval_message("DELETE", PATH, b"", &nonce))?;
    core.check_approval(&ana.device, "DELETE", PATH, b"", &nonce, &sig)?;
    // Replaying the same nonce and signature fails.
    assert!(matches!(
        core.check_approval(&ana.device, "DELETE", PATH, b"", &nonce, &sig),
        Err(CoreError::ApprovalInvalid)
    ));
    Ok(())
}

#[test]
fn signature_must_cover_this_exact_request() -> TestResult {
    let (core, _, ana, _) = setup()?;
    let cases: [(&str, &str, &[u8]); 3] = [
        ("POST", PATH, b""),
        ("DELETE", "/v1/assets/a_bbbbbbbbbbbbbbbbbbbbbbbbbb", b""),
        ("DELETE", PATH, b"{\"all\":true}"),
    ];
    for (method, path, body) in cases {
        let nonce = core.create_approval_nonce(&ana.device)?;
        let sig = sign(&ana.approval, &approval_message("DELETE", PATH, b"", &nonce))?;
        let res = core.check_approval(&ana.device, method, path, body, &nonce, &sig);
        assert!(matches!(res, Err(CoreError::ApprovalInvalid)), "{method} {path}");
    }
    assert!(core.audit_log(10)?.iter().any(|e| e.event == "approval_rejected"));
    Ok(())
}

#[test]
fn wrong_key_other_device_and_garbage_are_rejected() -> TestResult {
    let (core, _, ana, ben) = setup()?;
    // Signed with Ben's approval key, presented as Ana.
    let nonce = core.create_approval_nonce(&ana.device)?;
    let sig = sign(&ben.approval, &approval_message("DELETE", PATH, b"", &nonce))?;
    assert!(matches!(
        core.check_approval(&ana.device, "DELETE", PATH, b"", &nonce, &sig),
        Err(CoreError::ApprovalInvalid)
    ));
    // Ana's nonce can't be used by Ben's phone.
    let nonce = core.create_approval_nonce(&ana.device)?;
    let sig = sign(&ben.approval, &approval_message("DELETE", PATH, b"", &nonce))?;
    assert!(matches!(
        core.check_approval(&ben.device, "DELETE", PATH, b"", &nonce, &sig),
        Err(CoreError::ApprovalInvalid)
    ));
    // Unknown nonce, bad base64.
    assert!(matches!(
        core.check_approval(&ana.device, "DELETE", PATH, b"", "made-up", "AAAA"),
        Err(CoreError::ApprovalInvalid)
    ));
    let nonce = core.create_approval_nonce(&ana.device)?;
    assert!(matches!(
        core.check_approval(&ana.device, "DELETE", PATH, b"", &nonce, "%%%"),
        Err(CoreError::ApprovalInvalid)
    ));
    Ok(())
}

#[test]
fn nonces_expire_after_sixty_seconds() -> TestResult {
    let (core, clock, ana, _) = setup()?;
    let nonce = core.create_approval_nonce(&ana.device)?;
    let sig = sign(&ana.approval, &approval_message("DELETE", PATH, b"", &nonce))?;
    clock.advance(NONCE_TTL_SECS);
    assert!(matches!(
        core.check_approval(&ana.device, "DELETE", PATH, b"", &nonce, &sig),
        Err(CoreError::NonceExpired)
    ));
    // Old nonces are cleaned out when new ones are made.
    clock.advance(NONCE_TTL_SECS + 1);
    core.create_approval_nonce(&ana.device)?;
    let count: i64 = core.db()?.query_row("SELECT COUNT(*) FROM approval_nonces", [], |r| r.get(0))?;
    assert_eq!(count, 1);
    Ok(())
}
