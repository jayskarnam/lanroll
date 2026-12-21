use std::net::SocketAddr;
use std::sync::Arc;

use aws_lc_rs::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use http_body_util::BodyExt;
use lanroll_core::approvals::approval_message;
use lanroll_core::clock::ManualClock;
use lanroll_core::{Core, PairRequest};
use lanroll_tls::{Fingerprint, PhoneCa};
use rcgen::{KeyPair, PKCS_ECDSA_P256_SHA256, PublicKeyData};
use tower::ServiceExt;

use crate::{PeerInfo, PhoneApi, phone_router};

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct Env {
    router: axum::Router,
    core: Arc<Core>,
}

struct Keys {
    conn: KeyPair,
    approval: KeyPair,
}

impl Keys {
    fn new() -> Result<Self, rcgen::Error> {
        Ok(Self {
            conn: KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?,
            approval: KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?,
        })
    }
    fn fpr(&self) -> Fingerprint {
        Fingerprint::of_spki(&self.conn.subject_public_key_info())
    }
    fn body(&self, name: &str) -> serde_json::Value {
        serde_json::json!({
            "device_name": name,
            "connection_pubkey": B64.encode(self.conn.subject_public_key_info()),
            "approval_pubkey": B64.encode(self.approval.subject_public_key_info()),
        })
    }
}

fn env() -> Result<Env, Box<dyn std::error::Error>> {
    let clock = Arc::new(ManualClock::new(1_800_000_000));
    let core = Arc::new(Core::open_in_memory(PhoneCa::generate()?, Fingerprint([6; 32]), clock.clone())?);
    Ok(Env { router: phone_router(PhoneApi::new(core.clone(), clock)), core })
}

/// A person with one paired phone; returns (user id, keys, recovery code).
fn person(core: &Core, name: &str) -> Result<(String, Keys, String), Box<dyn std::error::Error>> {
    let user = core.create_user(name)?;
    let keys = Keys::new()?;
    let out = core.pair(
        core.create_pairing_code(&user.id)?.secret.expose(),
        PairRequest {
            device_name: name.into(),
            connection_spki: keys.conn.subject_public_key_info(),
            approval_spki: keys.approval.subject_public_key_info(),
        },
    )?;
    Ok((user.id, keys, out.recovery_sheet.ok_or("no sheet")?.code.expose().to_string()))
}

async fn call(
    e: &Env,
    who: Option<Fingerprint>,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> Result<(StatusCode, serde_json::Value), Box<dyn std::error::Error>> {
    let mut req = Request::builder().method(method).uri(path).header("content-type", "application/json");
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let mut req = req.body(Body::from(body))?;
    req.extensions_mut().insert(PeerInfo { addr: SocketAddr::from(([192, 168, 1, 77], 1)), client_fingerprint: who });
    let res = e.router.clone().oneshot(req).await?;
    let status = res.status();
    let bytes = res.into_body().collect().await?.to_bytes();
    Ok((status, serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)))
}

async fn approved(
    e: &Env,
    k: &Keys,
    path: &str,
    body: &[u8],
) -> Result<(StatusCode, serde_json::Value), Box<dyn std::error::Error>> {
    let (_, n) = call(e, Some(k.fpr()), "POST", "/v1/approval/nonce", &[], vec![]).await?;
    let nonce = n["nonce"].as_str().ok_or("no nonce")?.to_string();
    let signer = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &k.approval.serialize_der())
        .map_err(|e| e.to_string())?;
    let sig = signer
        .sign(&aws_lc_rs::rand::SystemRandom::new(), &approval_message("POST", path, body, &nonce))
        .map_err(|e| e.to_string())?;
    let sig = data_encoding::BASE64.encode(sig.as_ref());
    call(e, Some(k.fpr()), "POST", path, &[("lanroll-approval", &sig), ("lanroll-nonce", &nonce)], body.to_vec()).await
}

#[tokio::test]
async fn new_phone_joins_after_approval_from_a_paired_phone() -> TestResult {
    let e = env()?;
    let (ana, ana_keys, _) = person(&e.core, "Ana")?;
    let ipad = Keys::new()?;
    let (s, created) =
        call(&e, None, "POST", "/v1/pair/request", &[], ipad.body("Ana's iPad").to_string().into_bytes()).await?;
    assert_eq!(s, StatusCode::OK);
    let id = created["request_id"].as_str().ok_or("no id")?.to_string();
    let code = created["code"].as_str().ok_or("no code")?.to_string();

    let (_, st) = call(&e, None, "GET", &format!("/v1/pair/status?request_id={id}"), &[], vec![]).await?;
    assert_eq!(st["state"], "waiting");
    // Only paired phones can see waiting requests.
    assert_eq!(call(&e, None, "GET", "/v1/pair/requests", &[], vec![]).await?.0, StatusCode::UNAUTHORIZED);
    let (_, list) = call(&e, Some(ana_keys.fpr()), "GET", "/v1/pair/requests", &[], vec![]).await?;
    assert_eq!((list[0]["device_name"].as_str(), list[0]["code"].as_str()), (Some("Ana's iPad"), Some(code.as_str())));

    let body = serde_json::json!({"request_id": id, "code": code}).to_string().into_bytes();
    let (s, err) = call(&e, Some(ana_keys.fpr()), "POST", "/v1/pair/approve", &[], body.clone()).await?;
    assert_eq!((s, err["error"].as_str()), (StatusCode::FORBIDDEN, Some("approval_required")));
    let wrong = serde_json::json!({"request_id": id, "code": "999999"}).to_string().into_bytes();
    assert_eq!(approved(&e, &ana_keys, "/v1/pair/approve", &wrong).await?.1["error"], "secret_invalid");
    let (s, ok) = approved(&e, &ana_keys, "/v1/pair/approve", &body).await?;
    assert_eq!(s, StatusCode::OK);

    let (_, st) = call(&e, None, "GET", &format!("/v1/pair/status?request_id={id}"), &[], vec![]).await?;
    assert_eq!(
        (st["state"].as_str(), st["device_id"].as_str(), st["user_id"].as_str()),
        (Some("approved"), ok["device_id"].as_str(), Some(ana.as_str()))
    );
    assert!(st["client_cert"].as_str().is_some_and(|c| B64.decode(c).is_ok()));
    assert_eq!(call(&e, Some(ipad.fpr()), "GET", "/v1/devices", &[], vec![]).await?.0, StatusCode::OK);
    Ok(())
}

#[tokio::test]
async fn deny_bad_bodies_and_unknown_requests() -> TestResult {
    let e = env()?;
    let (_, ana_keys, _) = person(&e.core, "Ana")?;
    let ipad = Keys::new()?;
    let (_, created) = call(&e, None, "POST", "/v1/pair/request", &[], ipad.body("x").to_string().into_bytes()).await?;
    let id = created["request_id"].as_str().ok_or("no id")?;
    let deny = serde_json::json!({"request_id": id}).to_string().into_bytes();
    assert_eq!(call(&e, None, "POST", "/v1/pair/deny", &[], deny.clone()).await?.0, StatusCode::UNAUTHORIZED);
    assert_eq!(
        call(&e, Some(ana_keys.fpr()), "POST", "/v1/pair/deny", &[], deny.clone()).await?.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(call(&e, Some(ana_keys.fpr()), "POST", "/v1/pair/deny", &[], deny).await?.0, StatusCode::NOT_FOUND);
    assert_eq!(
        call(&e, None, "GET", &format!("/v1/pair/status?request_id={id}"), &[], vec![]).await?.1["state"],
        "denied"
    );
    assert_eq!(call(&e, None, "GET", "/v1/pair/status", &[], vec![]).await?.0, StatusCode::BAD_REQUEST);
    assert_eq!(
        call(&e, Some(ana_keys.fpr()), "POST", "/v1/pair/deny", &[], b"{}".to_vec()).await?.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(approved(&e, &ana_keys, "/v1/pair/approve", b"nope").await?.0, StatusCode::BAD_REQUEST);
    let mut bad = ipad.body("y");
    bad["approval_pubkey"] = "%%".into();
    assert_eq!(
        call(&e, None, "POST", "/v1/pair/request", &[], bad.to_string().into_bytes()).await?.0,
        StatusCode::BAD_REQUEST
    );
    Ok(())
}

#[tokio::test]
async fn pair_requests_are_rate_limited() -> TestResult {
    let e = env()?;
    for _ in 0..crate::PAIR_ATTEMPTS {
        call(&e, None, "POST", "/v1/pair/request", &[], Keys::new()?.body("x").to_string().into_bytes()).await?;
    }
    let (s, body) =
        call(&e, None, "POST", "/v1/pair/request", &[], Keys::new()?.body("x").to_string().into_bytes()).await?;
    assert_eq!((s, body["error"].as_str()), (StatusCode::TOO_MANY_REQUESTS, Some("rate_limited")));
    Ok(())
}

#[tokio::test]
async fn recovery_check_then_recover() -> TestResult {
    let e = env()?;
    let (ana, lost, code) = person(&e.core, "Ana")?;
    let (s, check) = call(
        &e,
        None,
        "POST",
        "/v1/recover/check",
        &[],
        serde_json::json!({"recovery_secret": code}).to_string().into_bytes(),
    )
    .await?;
    assert_eq!((s, check["user_name"].as_str()), (StatusCode::OK, Some("Ana")));
    assert_eq!(check["devices"].as_array().map(Vec::len), Some(1));

    let new_phone = Keys::new()?;
    let mut body = new_phone.body("New iPhone");
    body["recovery_secret"] = code.clone().into();
    let (s, out) = call(&e, None, "POST", "/v1/recover", &[], body.to_string().into_bytes()).await?;
    assert_eq!(s, StatusCode::OK);
    assert_eq!((out["user_id"].as_str(), out["revoked"].as_u64()), (Some(ana.as_str()), Some(1)));
    assert!(out["new_recovery_sheet"]["code"].as_str().is_some_and(|c| c != code));
    assert_eq!(call(&e, Some(lost.fpr()), "GET", "/v1/devices", &[], vec![]).await?.0, StatusCode::UNAUTHORIZED);

    let (_, act) = call(&e, Some(new_phone.fpr()), "GET", "/v1/activity?since=0", &[], vec![]).await?;
    assert!(act.as_array().is_some_and(|a| a.iter().any(|x| x["event"] == "recovered")));
    assert_eq!(
        call(&e, Some(new_phone.fpr()), "GET", "/v1/activity?since=x", &[], vec![]).await?.0,
        StatusCode::BAD_REQUEST
    );
    Ok(())
}

#[tokio::test]
async fn wrong_recovery_codes_lock_out_the_address() -> TestResult {
    let e = env()?;
    let (_, _, code) = person(&e.core, "Ana")?;
    let wrong = serde_json::json!({"recovery_secret": "AAAA-BBBB-CCCC"}).to_string().into_bytes();
    for _ in 0..lanroll_core::phones::RECOVERY_ATTEMPTS_PER_HOUR {
        assert_eq!(call(&e, None, "POST", "/v1/recover/check", &[], wrong.clone()).await?.1["error"], "secret_invalid");
    }
    let right = serde_json::json!({"recovery_secret": code}).to_string().into_bytes();
    let (s, err) = call(&e, None, "POST", "/v1/recover/check", &[], right).await?;
    assert_eq!((s, err["error"].as_str()), (StatusCode::FORBIDDEN, Some("locked_out")));
    assert_eq!(call(&e, None, "POST", "/v1/recover", &[], b"{}".to_vec()).await?.0, StatusCode::BAD_REQUEST);
    Ok(())
}
