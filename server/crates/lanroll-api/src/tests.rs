//! Router-level tests. Full TLS tests live in `lanroll-server/tests/`.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use http_body_util::BodyExt;
use lanroll_core::clock::ManualClock;
use lanroll_core::{Core, CoreError};
use lanroll_tls::{Fingerprint, PhoneCa};
use rcgen::{KeyPair, PKCS_ECDSA_P256_SHA256, PublicKeyData};
use tower::ServiceExt;

use super::*;

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct Env {
    core: Arc<Core>,
    clock: Arc<ManualClock>,
    router: Router,
}

fn env() -> Result<Env, Box<dyn std::error::Error>> {
    let clock = Arc::new(ManualClock::new(1_800_000_000));
    let core = Arc::new(Core::open_in_memory(PhoneCa::generate()?, Fingerprint([9; 32]), clock.clone())?);
    let router = phone_router(PhoneApi::new(core.clone(), clock.clone()));
    Ok(Env { core, clock, router })
}

fn peer(fpr: Option<Fingerprint>) -> PeerInfo {
    PeerInfo { addr: SocketAddr::from(([192, 168, 1, 20], 50000)), client_fingerprint: fpr }
}

async fn call(
    router: &Router,
    method: &str,
    path: &str,
    body: Option<serde_json::Value>,
    peer_info: Option<PeerInfo>,
) -> Result<(StatusCode, serde_json::Value), Box<dyn std::error::Error>> {
    let mut req = Request::builder().method(method).uri(path);
    if body.is_some() {
        req = req.header("content-type", "application/json");
    }
    let mut req = req.body(match body {
        Some(b) => Body::from(serde_json::to_vec(&b)?),
        None => Body::empty(),
    })?;
    if let Some(p) = peer_info {
        req.extensions_mut().insert(p);
    }
    let res = router.clone().oneshot(req).await?;
    let status = res.status();
    let bytes = res.into_body().collect().await?.to_bytes();
    let json = if bytes.is_empty() { serde_json::Value::Null } else { serde_json::from_slice(&bytes)? };
    Ok((status, json))
}

fn pair_body(code: &str, name: &str) -> Result<(serde_json::Value, Vec<u8>), rcgen::Error> {
    let conn = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?.subject_public_key_info();
    let appr = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?.subject_public_key_info();
    Ok((
        serde_json::json!({
            "pairing_secret": code, "device_name": name,
            "connection_pubkey": B64.encode(&conn), "approval_pubkey": B64.encode(&appr),
        }),
        conn,
    ))
}

#[tokio::test]
async fn pair_then_list_devices() -> TestResult {
    let e = env()?;
    let user = e.core.create_user("Ana")?;
    let code = e.core.create_pairing_code(&user.id)?;
    let (body, conn) = pair_body(code.secret.expose(), "Ana's phone")?;
    let (status, json) = call(&e.router, "POST", "/v1/pair", Some(body), Some(peer(None))).await?;
    assert_eq!(status, StatusCode::OK, "{json}");
    assert_eq!(json["user_id"], user.id.as_str());
    assert!(json["recovery_sheet"]["code"].as_str().is_some_and(|c| c.len() == 39));
    assert!(B64.decode(json["client_cert"].as_str().unwrap_or_default()).is_ok());

    let fpr = Fingerprint::of_spki(&conn);
    let (status, json) = call(&e.router, "GET", "/v1/devices", None, Some(peer(Some(fpr)))).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json.as_array().map(Vec::len), Some(1));
    assert_eq!(json[0]["this_device"], true);
    assert_eq!(json[0]["last_seen"], e.clock.now());

    let (status, json) = call(&e.router, "GET", "/v1/info", None, Some(peer(Some(fpr)))).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        json,
        serde_json::json!({ "server_version": env!("CARGO_PKG_VERSION"), "api_versions": [1], "features": [] })
    );

    let id = e.core.list_devices(&user.id)?[0].id.clone();
    e.core.revoke_device(&user.id, &id)?;
    let (status, json) = call(&e.router, "GET", "/v1/info", None, Some(peer(Some(fpr)))).await?;
    assert_eq!((status, json["error"].as_str()), (StatusCode::UNAUTHORIZED, Some("revoked")));
    assert_eq!(json.get("server_version"), None);
    Ok(())
}

#[tokio::test]
async fn devices_and_info_require_a_paired_active_certificate() -> TestResult {
    let e = env()?;
    for p in [None, Some(peer(None)), Some(peer(Some(Fingerprint([1; 32]))))] {
        for path in ["/v1/devices", "/v1/info"] {
            let (status, json) = call(&e.router, "GET", path, None, p).await?;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
            assert!(json["error"] == "not_paired" || json["error"] == "revoked");
            assert_eq!(json.get("server_version"), None);
        }
    }
    Ok(())
}

#[tokio::test]
async fn pairing_errors_map_to_protocol_codes() -> TestResult {
    let e = env()?;
    let user = e.core.create_user("U")?;
    let code = e.core.create_pairing_code(&user.id)?;

    let (wrong, _) = pair_body("WRONGWRONGWRONGWRONGWRONGW", "p")?;
    let (s, j) = call(&e.router, "POST", "/v1/pair", Some(wrong), Some(peer(None))).await?;
    assert_eq!((s, j["error"].as_str()), (StatusCode::UNAUTHORIZED, Some("secret_invalid")));

    let (mut bad_b64, _) = pair_body(code.secret.expose(), "p")?;
    bad_b64["connection_pubkey"] = "%%%".into();
    let (s, j) = call(&e.router, "POST", "/v1/pair", Some(bad_b64), Some(peer(None))).await?;
    assert_eq!((s, j["error"].as_str()), (StatusCode::BAD_REQUEST, Some("bad_request")));

    let (mut bad_key, _) = pair_body(code.secret.expose(), "p")?;
    bad_key["approval_pubkey"] = B64.encode(b"nope").into();
    let (s, _) = call(&e.router, "POST", "/v1/pair", Some(bad_key), Some(peer(None))).await?;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let (bad_name, _) = pair_body(code.secret.expose(), "")?;
    let (s, _) = call(&e.router, "POST", "/v1/pair", Some(bad_name), Some(peer(None))).await?;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let (s, _) = call(&e.router, "POST", "/v1/pair", Some(serde_json::json!({"x": 1})), Some(peer(None))).await?;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    Ok(())
}

#[tokio::test]
async fn pairing_is_rate_limited_per_ip() -> TestResult {
    let e = env()?;
    for _ in 0..PAIR_ATTEMPTS {
        let (b, _) = pair_body("WRONGWRONGWRONGWRONGWRONGW", "p")?;
        let (s, _) = call(&e.router, "POST", "/v1/pair", Some(b), Some(peer(None))).await?;
        assert_eq!(s, StatusCode::UNAUTHORIZED);
    }
    let user = e.core.create_user("U")?;
    let code = e.core.create_pairing_code(&user.id)?;
    let (good, _) = pair_body(code.secret.expose(), "p")?;
    let (s, j) = call(&e.router, "POST", "/v1/pair", Some(good), Some(peer(None))).await?;
    assert_eq!((s, j["error"].as_str()), (StatusCode::TOO_MANY_REQUESTS, Some("rate_limited")));
    // The window slides: after 10 minutes a fresh code works.
    e.clock.advance(600);
    let (fresh, _) = pair_body(e.core.create_pairing_code(&user.id)?.secret.expose(), "p")?;
    let (s, _) = call(&e.router, "POST", "/v1/pair", Some(fresh), Some(peer(None))).await?;
    assert_eq!(s, StatusCode::OK);
    Ok(())
}

#[tokio::test]
async fn already_paired_key_conflicts_and_unknown_route_is_404() -> TestResult {
    let e = env()?;
    let user = e.core.create_user("U")?;
    let (body, _) = pair_body(e.core.create_pairing_code(&user.id)?.secret.expose(), "p")?;
    call(&e.router, "POST", "/v1/pair", Some(body.clone()), Some(peer(None))).await?;
    let mut again = body;
    again["pairing_secret"] = e.core.create_pairing_code(&user.id)?.secret.expose().into();
    let (s, j) = call(&e.router, "POST", "/v1/pair", Some(again), Some(peer(None))).await?;
    assert_eq!((s, j["error"].as_str()), (StatusCode::CONFLICT, Some("already_paired")));

    let (s, j) = call(&e.router, "GET", "/v1/nope", None, Some(peer(None))).await?;
    assert_eq!((s, j["error"].as_str()), (StatusCode::NOT_FOUND, Some("not_found")));
    Ok(())
}

#[test]
fn core_errors_map_and_internal_errors_hide_details() {
    let e = ApiError::from(CoreError::Internal("secret detail".into()));
    assert_eq!(e.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(!e.message.contains("secret detail"));
    assert_eq!(ApiError::from(CoreError::NotFound).code, "not_found");
    let resp = ApiError::not_paired().into_response();
    assert_eq!(resp.headers().get("connection").and_then(|v| v.to_str().ok()), Some("close"));
}

#[test]
fn api_errors_display_their_code() {
    let e = ApiError::not_found();
    assert_eq!(e.to_string(), "404 not_found: not found");
    let as_error: &dyn std::error::Error = &e;
    assert!(as_error.source().is_none());
}

#[test]
fn rate_limiter_counts_per_ip_and_clears() {
    let clock = Arc::new(ManualClock::new(0));
    let l = RateLimiter::new(2, 60, clock.clone());
    let a: IpAddr = [10, 0, 0, 1].into();
    let b: IpAddr = [10, 0, 0, 2].into();
    l.record(a);
    l.record(a);
    assert!(l.is_limited(a));
    assert!(!l.is_limited(b));
    l.clear(a);
    assert!(!l.is_limited(a));
    l.record(a);
    l.record(a);
    clock.advance(60);
    assert!(!l.is_limited(a));
    assert!(format!("{l:?}").contains("RateLimiter"));
}
