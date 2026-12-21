use std::net::SocketAddr;
use std::sync::Arc;

use aws_lc_rs::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use data_encoding::BASE64;
use http_body_util::BodyExt;
use lanroll_core::approvals::{NONCE_TTL_SECS, approval_message};
use lanroll_core::clock::ManualClock;
use lanroll_core::{Core, PairRequest, UploadRequest};
use lanroll_tls::{Fingerprint, PhoneCa};
use rcgen::{KeyPair, PKCS_ECDSA_P256_SHA256, PublicKeyData};
use tower::ServiceExt;

use super::parse_range;
use crate::{PeerInfo, PhoneApi, phone_router};

type TestResult = Result<(), Box<dyn std::error::Error>>;
type Res = (StatusCode, axum::http::HeaderMap, Vec<u8>);

struct Env {
    router: axum::Router,
    core: Arc<Core>,
    clock: Arc<ManualClock>,
    _dir: tempfile::TempDir,
}

struct Phone {
    fpr: Fingerprint,
    approval: KeyPair,
    user: String,
    device: String,
}

fn env() -> Result<Env, Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let clock = Arc::new(ManualClock::new(1_800_000_000));
    let core = Arc::new(
        Core::open_in_memory(PhoneCa::generate()?, Fingerprint([4; 32]), clock.clone())?
            .with_storage(dir.path().to_path_buf()),
    );
    Ok(Env { router: phone_router(PhoneApi::new(core.clone(), clock.clone())), core, clock, _dir: dir })
}

fn phone_for(core: &Core, user: &str) -> Result<Phone, Box<dyn std::error::Error>> {
    let conn = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?;
    let approval = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?;
    let out = core.pair(
        core.create_pairing_code(user)?.secret.expose(),
        PairRequest {
            device_name: "p".into(),
            connection_spki: conn.subject_public_key_info(),
            approval_spki: approval.subject_public_key_info(),
        },
    )?;
    Ok(Phone { fpr: out.device.connection_fingerprint, approval, user: user.into(), device: out.device.id })
}

fn new_person(core: &Core, name: &str) -> Result<Phone, Box<dyn std::error::Error>> {
    let user = core.create_user(name)?;
    phone_for(core, &user.id)
}

fn store(core: &Core, user: &str, data: &[u8], taken_at: i64) -> Result<String, Box<dyn std::error::Error>> {
    let req = UploadRequest {
        sha256_hex: hex::encode(lanroll_core::secret::sha256(data)),
        size: data.len() as u64,
        filename: "IMG.HEIC".into(),
        taken_at: Some(taken_at),
        kind: "photo".into(),
    };
    let lanroll_core::BeginUpload::Started { upload_id, .. } = core.begin_upload(user, &req)? else {
        return Err("expected a new upload".into());
    };
    std::fs::write(core.upload_state(user, &upload_id)?.part_path, data)?;
    Ok(core.complete_upload(user, &upload_id)?)
}

async fn call(
    e: &Env,
    p: &Phone,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> Result<Res, Box<dyn std::error::Error>> {
    let mut req = Request::builder().method(method).uri(path);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let mut req = req.body(Body::from(body))?;
    req.extensions_mut()
        .insert(PeerInfo { addr: SocketAddr::from(([192, 168, 1, 3], 1)), client_fingerprint: Some(p.fpr) });
    let res = e.router.clone().oneshot(req).await?;
    let (status, headers) = (res.status(), res.headers().clone());
    Ok((status, headers, res.into_body().collect().await?.to_bytes().to_vec()))
}

fn json(r: &Res) -> serde_json::Value {
    serde_json::from_slice(&r.2).unwrap_or(serde_json::Value::Null)
}

/// Gets a nonce and signs this exact request with the phone's approval key.
async fn approved(
    e: &Env,
    p: &Phone,
    method: &str,
    path: &str,
    body: &[u8],
) -> Result<Res, Box<dyn std::error::Error>> {
    let r = call(e, p, "POST", "/v1/approval/nonce", &[], vec![]).await?;
    let nonce = json(&r)["nonce"].as_str().ok_or("no nonce")?.to_string();
    let signer = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &p.approval.serialize_der())
        .map_err(|e| e.to_string())?;
    let sig = signer
        .sign(&aws_lc_rs::rand::SystemRandom::new(), &approval_message(method, path, body, &nonce))
        .map_err(|e| e.to_string())?;
    let sig = BASE64.encode(sig.as_ref());
    call(
        e,
        p,
        method,
        path,
        &[("lanroll-approval", &sig), ("lanroll-nonce", &nonce), ("content-type", "application/json")],
        body.to_vec(),
    )
    .await
}

#[tokio::test]
async fn browse_pages_and_metadata() -> TestResult {
    let e = env()?;
    let ana = new_person(&e.core, "Ana")?;
    let ben = new_person(&e.core, "Ben")?;
    let a1 = store(&e.core, &ana.user, b"one", 1_700_000_001)?;
    let a2 = store(&e.core, &ana.user, b"two", 1_700_000_002)?;
    store(&e.core, &ben.user, b"ben's", 1_700_000_003)?;

    let r = call(&e, &ana, "GET", "/v1/assets?limit=1", &[], vec![]).await?;
    assert_eq!(json(&r)["assets"][0]["id"], a2.as_str());
    let cursor = json(&r)["next_cursor"].as_str().ok_or("no cursor")?.to_string();
    let r = call(&e, &ana, "GET", &format!("/v1/assets?limit=1&cursor={cursor}"), &[], vec![]).await?;
    assert_eq!(json(&r)["assets"][0]["id"], a1.as_str());
    assert!(json(&r)["next_cursor"].is_null());
    let r = call(&e, &ana, "GET", "/v1/assets?limit=abc", &[], vec![]).await?;
    assert_eq!(r.0, StatusCode::BAD_REQUEST);

    let r = call(&e, &ana, "GET", &format!("/v1/assets/{a1}"), &[], vec![]).await?;
    assert_eq!((json(&r)["kind"].as_str(), json(&r)["size"].as_u64()), (Some("photo"), Some(3)));
    assert!(json(&r).get("trashed_at").is_none());
    // Ben sees none of Ana's items, even by id.
    assert_eq!(call(&e, &ben, "GET", &format!("/v1/assets/{a1}"), &[], vec![]).await?.0, StatusCode::NOT_FOUND);
    assert_eq!(
        call(&e, &ben, "GET", &format!("/v1/assets/{a1}/original"), &[], vec![]).await?.0,
        StatusCode::NOT_FOUND
    );
    let r = call(&e, &ben, "GET", "/v1/assets", &[], vec![]).await?;
    assert_eq!(json(&r)["assets"].as_array().map(Vec::len), Some(1));
    Ok(())
}

#[tokio::test]
async fn downloads_support_ranges() -> TestResult {
    let e = env()?;
    let ana = new_person(&e.core, "Ana")?;
    let data: Vec<u8> = (0..=255u8).cycle().take(1000).collect();
    let id = store(&e.core, &ana.user, &data, 1)?;
    let path = format!("/v1/assets/{id}/original");

    let r = call(&e, &ana, "GET", &path, &[], vec![]).await?;
    assert_eq!((r.0, r.2.clone()), (StatusCode::OK, data.clone()));
    assert_eq!(r.1.get("accept-ranges").and_then(|v| v.to_str().ok()), Some("bytes"));

    for (range, start, end) in
        [("bytes=10-19", 10, 19), ("bytes=990-", 990, 999), ("bytes=-5", 995, 999), ("bytes=900-5000", 900, 999)]
    {
        let r = call(&e, &ana, "GET", &path, &[("range", range)], vec![]).await?;
        assert_eq!(r.0, StatusCode::PARTIAL_CONTENT, "{range}");
        assert_eq!(r.2, data[start..=end].to_vec(), "{range}");
        assert_eq!(
            r.1.get("content-range").and_then(|v| v.to_str().ok()),
            Some(format!("bytes {start}-{end}/1000").as_str())
        );
    }
    let r = call(&e, &ana, "GET", &path, &[("range", "bytes=2000-")], vec![]).await?;
    assert_eq!(r.0, StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(r.1.get("content-range").and_then(|v| v.to_str().ok()), Some("bytes */1000"));
    // Multiple ranges or other units: the whole file.
    assert_eq!(call(&e, &ana, "GET", &path, &[("range", "bytes=0-1,5-6")], vec![]).await?.0, StatusCode::OK);
    assert_eq!(call(&e, &ana, "GET", &path, &[("range", "items=0-1")], vec![]).await?.0, StatusCode::OK);
    Ok(())
}

#[test]
fn range_parser_edge_cases() {
    assert_eq!(parse_range(None, 10), Ok(None));
    assert_eq!(parse_range(Some("bytes=-"), 10), Err(()));
    assert_eq!(parse_range(Some("bytes=-0"), 10), Err(()));
    assert_eq!(parse_range(Some("bytes=5"), 10), Err(()));
    assert_eq!(parse_range(Some("bytes=a-3"), 10), Err(()));
    assert_eq!(parse_range(Some("bytes=3-b"), 10), Err(()));
    assert_eq!(parse_range(Some("bytes=x-"), 10), Err(()));
    assert_eq!(parse_range(Some("bytes=-x"), 10), Err(()));
    assert_eq!(parse_range(Some("bytes=5-2"), 10), Err(()));
    assert_eq!(parse_range(Some("bytes=0-0"), 0), Err(()));
    assert_eq!(parse_range(Some("bytes=-50"), 10), Ok(Some((0, 9))));
}

#[tokio::test]
async fn delete_needs_an_approval_and_goes_to_trash() -> TestResult {
    let e = env()?;
    let ana = new_person(&e.core, "Ana")?;
    let id = store(&e.core, &ana.user, b"photo", 1)?;
    let path = format!("/v1/assets/{id}");

    let r = call(&e, &ana, "DELETE", &path, &[], vec![]).await?;
    assert_eq!((r.0, json(&r)["error"].as_str()), (StatusCode::FORBIDDEN, Some("approval_required")));
    let r = call(&e, &ana, "DELETE", &path, &[("lanroll-approval", "AAAA"), ("lanroll-nonce", "nope")], vec![]).await?;
    assert_eq!(json(&r)["error"], "approval_invalid");

    assert_eq!(approved(&e, &ana, "DELETE", &path, b"").await?.0, StatusCode::NO_CONTENT);
    let r = call(&e, &ana, "GET", "/v1/trash", &[], vec![]).await?;
    let item = &json(&r)[0];
    assert_eq!(item["id"], id.as_str());
    assert_eq!(item["purge_at"].as_i64(), item["trashed_at"].as_i64().map(|t| t + 30 * 24 * 3600));
    // Still on disk, still downloadable, hidden from the library.
    assert_eq!(call(&e, &ana, "GET", &format!("{path}/original"), &[], vec![]).await?.0, StatusCode::OK);
    assert_eq!(
        json(&call(&e, &ana, "GET", "/v1/assets", &[], vec![]).await?)["assets"].as_array().map(Vec::len),
        Some(0)
    );

    assert_eq!(
        call(&e, &ana, "POST", &format!("/v1/trash/{id}/restore"), &[], vec![]).await?.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        json(&call(&e, &ana, "GET", "/v1/assets", &[], vec![]).await?)["assets"].as_array().map(Vec::len),
        Some(1)
    );
    Ok(())
}

#[tokio::test]
async fn expired_nonce_is_refused() -> TestResult {
    let e = env()?;
    let ana = new_person(&e.core, "Ana")?;
    let id = store(&e.core, &ana.user, b"photo", 1)?;
    let path = format!("/v1/assets/{id}");
    let r = call(&e, &ana, "POST", "/v1/approval/nonce", &[], vec![]).await?;
    assert_eq!(json(&r)["expires_in"], NONCE_TTL_SECS);
    let nonce = json(&r)["nonce"].as_str().ok_or("no nonce")?.to_string();
    let signer = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &ana.approval.serialize_der())
        .map_err(|e| e.to_string())?;
    let sig = BASE64.encode(
        signer
            .sign(&aws_lc_rs::rand::SystemRandom::new(), &approval_message("DELETE", &path, b"", &nonce))
            .map_err(|e| e.to_string())?
            .as_ref(),
    );
    e.clock.advance(NONCE_TTL_SECS + 1);
    let r = call(&e, &ana, "DELETE", &path, &[("lanroll-approval", &sig), ("lanroll-nonce", &nonce)], vec![]).await?;
    assert_eq!((r.0, json(&r)["error"].as_str()), (StatusCode::FORBIDDEN, Some("nonce_expired")));
    Ok(())
}

#[tokio::test]
async fn purge_needs_approval_and_leaves_a_hash_record() -> TestResult {
    let e = env()?;
    let ana = new_person(&e.core, "Ana")?;
    let id = store(&e.core, &ana.user, b"bye", 1)?;
    approved(&e, &ana, "DELETE", &format!("/v1/assets/{id}"), b"").await?;

    let body = serde_json::json!({"all": true}).to_string().into_bytes();
    let r = call(&e, &ana, "POST", "/v1/trash/purge", &[("content-type", "application/json")], body.clone()).await?;
    assert_eq!(json(&r)["error"], "approval_required");
    for bad in [&b"{}"[..], b"{\"ids\": []}", b"{\"all\": true, \"ids\": [\"x\"]}", b"{\"surprise\": 1}", b"not json"] {
        let r = approved(&e, &ana, "POST", "/v1/trash/purge", bad).await?;
        assert_eq!(r.0, StatusCode::BAD_REQUEST, "{}", String::from_utf8_lossy(bad));
    }
    let r = approved(&e, &ana, "POST", "/v1/trash/purge", &body).await?;
    assert_eq!((r.0, json(&r)["purged"].as_u64()), (StatusCode::OK, Some(1)));
    assert_eq!(call(&e, &ana, "GET", &format!("/v1/assets/{id}"), &[], vec![]).await?.0, StatusCode::NOT_FOUND);

    let begin = serde_json::json!({"sha256": hex::encode(lanroll_core::secret::sha256(b"bye")), "size": 3, "filename": "x.jpg", "kind": "photo"});
    let r =
        call(&e, &ana, "POST", "/v1/uploads", &[("content-type", "application/json")], begin.to_string().into_bytes())
            .await?;
    assert_eq!((json(&r)["duplicate"].as_bool(), json(&r)["deleted"].as_bool()), (Some(true), Some(true)));

    let ids = serde_json::json!({"ids": ["a_aaaaaaaaaaaaaaaaaaaaaaaaaa"]}).to_string().into_bytes();
    assert_eq!(json(&approved(&e, &ana, "POST", "/v1/trash/purge", &ids).await?)["purged"], 0);
    Ok(())
}

#[tokio::test]
async fn revoking_phones_needs_approval_and_stays_within_the_person() -> TestResult {
    let e = env()?;
    let ana = new_person(&e.core, "Ana")?;
    let ana_old = phone_for(&e.core, &ana.user)?;
    let ben = new_person(&e.core, "Ben")?;

    let path = format!("/v1/devices/{}", ana_old.device);
    assert_eq!(json(&call(&e, &ana, "DELETE", &path, &[], vec![]).await?)["error"], "approval_required");
    // Ben can't remove Ana's phone, even with a valid approval of his own.
    assert_eq!(approved(&e, &ben, "DELETE", &path, b"").await?.0, StatusCode::NOT_FOUND);
    assert_eq!(approved(&e, &ana, "DELETE", &path, b"").await?.0, StatusCode::NO_CONTENT);
    assert!(e.core.authenticate(&ana_old.fpr)?.is_none());
    Ok(())
}
