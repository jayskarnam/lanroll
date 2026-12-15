use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Body;
use axum::http::Request;
use http_body_util::BodyExt;
use lanroll_adapter_api::AdapterError;
use lanroll_core::clock::ManualClock;
use lanroll_tls::{Fingerprint, PhoneCa};
use tower::ServiceExt;

use super::*;

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct FixedAuth;
impl AdminAuthenticator for FixedAuth {
    fn verify(&self, u: &str, p: &str) -> Result<bool, AdapterError> {
        if u == "broken" {
            return Err(AdapterError::CannotVerify("auth backend down".into()));
        }
        Ok(u == "admin" && p == "pw")
    }
}

struct Env {
    core: Arc<Core>,
    clock: Arc<ManualClock>,
    router: Router,
}

fn env() -> Result<Env, Box<dyn std::error::Error>> {
    let clock = Arc::new(ManualClock::new(1_800_000_000));
    let core = Arc::new(Core::open_in_memory(PhoneCa::generate()?, Fingerprint([3; 32]), clock.clone())?);
    let api = AdminApi::new(core.clone(), Arc::new(FixedAuth), clock.clone(), "192.168.1.10:8443".into());
    assert!(format!("{api:?}").contains("192.168.1.10"));
    Ok(Env { core, clock, router: admin_router(api) })
}

fn basic(u: &str, p: &str) -> String {
    format!("Basic {}", B64.encode(format!("{u}:{p}")))
}

async fn call(
    e: &Env,
    method: &str,
    path: &str,
    auth: Option<&str>,
    body: Option<serde_json::Value>,
) -> Result<(StatusCode, serde_json::Value), Box<dyn std::error::Error>> {
    let mut req = Request::builder().method(method).uri(path);
    if let Some(a) = auth {
        req = req.header("authorization", a);
    }
    if body.is_some() {
        req = req.header("content-type", "application/json");
    }
    let mut req = req.body(body.map(|b| Body::from(b.to_string())).unwrap_or_default())?;
    req.extensions_mut()
        .insert(PeerInfo { addr: SocketAddr::from(([192, 168, 1, 5], 1234)), client_fingerprint: None });
    let res = e.router.clone().oneshot(req).await?;
    let status = res.status();
    let bytes = res.into_body().collect().await?.to_bytes();
    Ok((status, if bytes.is_empty() { serde_json::Value::Null } else { serde_json::from_slice(&bytes)? }))
}

#[tokio::test]
async fn admin_manages_people_codes_and_phones() -> TestResult {
    let e = env()?;
    let ok = basic("admin", "pw");
    let (s, user) = call(&e, "POST", "/admin/v1/users", Some(&ok), Some(serde_json::json!({"name": "Ana"}))).await?;
    assert_eq!(s, StatusCode::CREATED);
    let id = user["id"].as_str().ok_or("no id")?.to_string();

    let (s, list) = call(&e, "GET", "/admin/v1/users", Some(&ok), None).await?;
    assert_eq!((s, list.as_array().map(Vec::len)), (StatusCode::OK, Some(1)));

    let (s, code) = call(&e, "POST", &format!("/admin/v1/users/{id}/pairing-code"), Some(&ok), None).await?;
    assert_eq!(s, StatusCode::OK);
    let qr: serde_json::Value = serde_json::from_str(code["qr_payload"].as_str().ok_or("no qr")?)?;
    assert_eq!(qr["addr"], "192.168.1.10:8443");
    assert_eq!(qr["fpr"], Fingerprint([3; 32]).to_hex());
    assert_eq!(qr["code"], code["code"]);
    assert_eq!(qr["exp"], e.clock.now() + lanroll_core::PAIRING_CODE_TTL_SECS);

    let (s, devices) = call(&e, "GET", &format!("/admin/v1/users/{id}/devices"), Some(&ok), None).await?;
    assert_eq!((s, devices.as_array().map(Vec::len)), (StatusCode::OK, Some(0)));
    let (s, _) = call(&e, "DELETE", &format!("/admin/v1/users/{id}/devices/d_nope"), Some(&ok), None).await?;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let (s, _) = call(&e, "DELETE", &format!("/admin/v1/users/{id}"), Some(&ok), None).await?;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = call(&e, "POST", &format!("/admin/v1/users/{id}/pairing-code"), Some(&ok), None).await?;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let (s, log) = call(&e, "GET", "/admin/v1/audit?limit=2", Some(&ok), None).await?;
    assert_eq!((s, log.as_array().map(Vec::len)), (StatusCode::OK, Some(2)));
    assert_eq!(log[0]["event"], "user_removed");
    Ok(())
}

#[tokio::test]
async fn revoking_a_paired_phone_works_from_admin() -> TestResult {
    let e = env()?;
    let ok = basic("admin", "pw");
    let user = e.core.create_user("Ben")?;
    let key = rcgen_spki()?;
    let paired = e.core.pair(
        e.core.create_pairing_code(&user.id)?.secret.expose(),
        lanroll_core::PairRequest {
            device_name: "b".into(),
            connection_spki: key.clone(),
            approval_spki: rcgen_spki()?,
        },
    )?;
    let (s, devices) = call(&e, "GET", &format!("/admin/v1/users/{}/devices", user.id), Some(&ok), None).await?;
    assert_eq!((s, devices[0]["id"].as_str()), (StatusCode::OK, Some(paired.device.id.as_str())));
    let (s, _) =
        call(&e, "DELETE", &format!("/admin/v1/users/{}/devices/{}", user.id, paired.device.id), Some(&ok), None)
            .await?;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert!(e.core.authenticate(&Fingerprint::of_spki(&key))?.is_none());
    Ok(())
}

fn rcgen_spki() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    // Reuse the TLS crate to make a P-256 SPKI without another dependency.
    let ca = PhoneCa::generate()?;
    lanroll_tls::spki_of_cert(ca.cert_der()).ok_or_else(|| "no spki".into())
}

#[tokio::test]
async fn sign_in_is_required_and_locks_out_after_failures() -> TestResult {
    let e = env()?;
    let (s, j) = call(&e, "GET", "/admin/v1/users", None, None).await?;
    assert_eq!((s, j["error"].as_str()), (StatusCode::UNAUTHORIZED, Some("admin_login_required")));
    for bad in ["Bearer x", "Basic !!!", "Basic bm9jb2xvbg==", &basic("admin", "wrong")] {
        let (s, _) = call(&e, "GET", "/admin/v1/users", Some(bad), None).await?;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "{bad}");
    }
    // A correct sign-in clears earlier failures.
    let (s, _) = call(&e, "GET", "/admin/v1/users", Some(&basic("admin", "pw")), None).await?;
    assert_eq!(s, StatusCode::OK);

    for _ in 0..LOGIN_FAILURES {
        call(&e, "GET", "/admin/v1/users", Some(&basic("admin", "wrong")), None).await?;
    }
    // Locked out: even the right password is refused for 15 minutes.
    let (s, j) = call(&e, "GET", "/admin/v1/users", Some(&basic("admin", "pw")), None).await?;
    assert_eq!((s, j["error"].as_str()), (StatusCode::TOO_MANY_REQUESTS, Some("rate_limited")));
    e.clock.advance(900);
    let (s, _) = call(&e, "GET", "/admin/v1/users", Some(&basic("admin", "pw")), None).await?;
    assert_eq!(s, StatusCode::OK);
    Ok(())
}

#[tokio::test]
async fn bad_input_and_backend_errors() -> TestResult {
    let e = env()?;
    let ok = basic("admin", "pw");
    let (s, _) = call(&e, "POST", "/admin/v1/users", Some(&ok), Some(serde_json::json!({"nom": "x"}))).await?;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = call(&e, "POST", "/admin/v1/users", Some(&ok), Some(serde_json::json!({"name": ""}))).await?;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = call(&e, "GET", "/admin/v1/users/u_nobody/devices", Some(&ok), None).await?;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = call(&e, "GET", "/admin/v1/nothing", Some(&ok), None).await?;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, j) = call(&e, "GET", "/admin/v1/users", Some(&basic("broken", "x")), None).await?;
    assert_eq!((s, j["error"].as_str()), (StatusCode::INTERNAL_SERVER_ERROR, Some("internal")));
    let (s, _) = call(&e, "GET", "/admin/v1/audit", Some(&ok), None).await?;
    assert_eq!(s, StatusCode::OK);
    Ok(())
}

#[tokio::test]
async fn requests_without_connection_info_are_refused() -> TestResult {
    let e = env()?;
    let req =
        Request::builder().uri("/admin/v1/users").header("authorization", basic("admin", "pw")).body(Body::empty())?;
    let res = e.router.clone().oneshot(req).await?;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    Ok(())
}

#[tokio::test]
async fn pairing_code_includes_a_qr_image() -> TestResult {
    let e = env()?;
    let ok = basic("admin", "pw");
    let user = e.core.create_user("Ana")?;
    let (s, code) = call(&e, "POST", &format!("/admin/v1/users/{}/pairing-code", user.id), Some(&ok), None).await?;
    assert_eq!(s, StatusCode::OK);
    let svg = code["qr_svg"].as_str().ok_or("no svg")?;
    assert!(svg.contains("<svg") && svg.contains("#14161A"));
    Ok(())
}

#[tokio::test]
async fn admin_sees_and_clears_recovery_lockouts() -> TestResult {
    let e = env()?;
    let ok = basic("admin", "pw");
    let (s, list) = call(&e, "GET", "/admin/v1/lockouts", Some(&ok), None).await?;
    assert_eq!((s, list.as_array().map(Vec::len)), (StatusCode::OK, Some(0)));
    for _ in 0..=lanroll_core::phones::RECOVERY_ATTEMPTS_PER_HOUR {
        let _ = e.core.recovery_check("192.168.1.66", "WRONG");
    }
    let (_, list) = call(&e, "GET", "/admin/v1/lockouts", Some(&ok), None).await?;
    assert_eq!(list[0]["ip"], "192.168.1.66");
    assert_eq!(call(&e, "DELETE", "/admin/v1/lockouts", None, None).await?.0, StatusCode::UNAUTHORIZED);
    let (s, cleared) = call(&e, "DELETE", "/admin/v1/lockouts", Some(&ok), None).await?;
    assert_eq!((s, cleared["cleared"].as_u64()), (StatusCode::OK, Some(1)));
    Ok(())
}

#[tokio::test]
async fn admin_page_is_served_with_a_strict_policy() -> TestResult {
    let e = env()?;
    for (path, kind) in [("/admin", "text/html"), ("/admin/app.js", "text/javascript"), ("/admin/app.css", "text/css")]
    {
        let mut req = Request::builder().uri(path).body(Body::empty())?;
        req.extensions_mut()
            .insert(PeerInfo { addr: SocketAddr::from(([192, 168, 1, 5], 1)), client_fingerprint: None });
        let res = e.router.clone().oneshot(req).await?;
        assert_eq!(res.status(), StatusCode::OK, "{path}");
        let h = res.headers();
        assert!(h.get("content-type").and_then(|v| v.to_str().ok()).is_some_and(|v| v.starts_with(kind)));
        assert_eq!(h.get("content-security-policy").and_then(|v| v.to_str().ok()), Some(page::CSP));
        assert_eq!(h.get("x-frame-options").and_then(|v| v.to_str().ok()), Some("DENY"));
        let body = res.into_body().collect().await?.to_bytes();
        assert!(!body.is_empty());
        // The page never puts server data into HTML.
        if path.ends_with(".js") {
            assert!(!String::from_utf8_lossy(&body).contains("innerHTML"));
        }
    }
    let mut req = Request::builder().uri("/").body(Body::empty())?;
    req.extensions_mut().insert(PeerInfo { addr: SocketAddr::from(([192, 168, 1, 5], 1)), client_fingerprint: None });
    let res = e.router.clone().oneshot(req).await?;
    assert!(res.status().is_redirection());
    Ok(())
}
