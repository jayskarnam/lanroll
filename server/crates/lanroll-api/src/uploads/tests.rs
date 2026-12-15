use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use lanroll_core::clock::ManualClock;
use lanroll_core::{Core, PairRequest};
use lanroll_tls::{Fingerprint, PhoneCa};
use rcgen::{KeyPair, PKCS_ECDSA_P256_SHA256, PublicKeyData};
use tower::ServiceExt;

use crate::{PeerInfo, PhoneApi, phone_router};

type TestResult = Result<(), Box<dyn std::error::Error>>;
type Res = (StatusCode, axum::http::HeaderMap, Vec<u8>);

struct Env {
    router: axum::Router,
    core: Arc<Core>,
    _dir: tempfile::TempDir,
}

fn env() -> Result<Env, Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let clock = Arc::new(ManualClock::new(1_800_000_000));
    let core = Arc::new(
        Core::open_in_memory(PhoneCa::generate()?, Fingerprint([2; 32]), clock.clone())?
            .with_storage(dir.path().to_path_buf()),
    );
    Ok(Env { router: phone_router(PhoneApi::new(core.clone(), clock)), core, _dir: dir })
}

/// Pairs a phone for a new person and returns its connection-key fingerprint.
fn phone(core: &Core, name: &str) -> Result<Fingerprint, Box<dyn std::error::Error>> {
    let user = core.create_user(name)?;
    let conn = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?.subject_public_key_info();
    let appr = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?.subject_public_key_info();
    let code = core.create_pairing_code(&user.id)?;
    core.pair(
        code.secret.expose(),
        PairRequest { device_name: name.into(), connection_spki: conn.clone(), approval_spki: appr },
    )?;
    Ok(Fingerprint::of_spki(&conn))
}

async fn call(
    e: &Env,
    who: Fingerprint,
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
        .insert(PeerInfo { addr: SocketAddr::from(([192, 168, 1, 9], 4000)), client_fingerprint: Some(who) });
    let res = e.router.clone().oneshot(req).await?;
    let status = res.status();
    let headers = res.headers().clone();
    Ok((status, headers, res.into_body().collect().await?.to_bytes().to_vec()))
}

fn json(r: &Res) -> serde_json::Value {
    serde_json::from_slice(&r.2).unwrap_or(serde_json::Value::Null)
}

fn begin_body(data: &[u8]) -> Vec<u8> {
    let sha = hex::encode(lanroll_core::secret::sha256(data));
    serde_json::json!({"sha256": sha, "size": data.len(), "filename": "IMG_1.HEIC", "taken_at": 1_799_000_000, "kind": "photo"})
        .to_string()
        .into_bytes()
}

const JSON: (&str, &str) = ("content-type", "application/json");

#[tokio::test]
async fn upload_in_chunks_with_resume_then_complete() -> TestResult {
    let e = env()?;
    let ana = phone(&e.core, "Ana")?;
    let data: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();

    let r = call(&e, ana, "POST", "/v1/uploads", &[JSON], begin_body(&data)).await?;
    assert_eq!(r.0, StatusCode::OK, "{:?}", json(&r));
    let id = json(&r)["upload_id"].as_str().ok_or("no upload id")?.to_string();
    assert_eq!(json(&r)["offset"], 0);

    let r = call(&e, ana, "PATCH", &format!("/v1/uploads/{id}"), &[("upload-offset", "0")], data[..100_000].to_vec())
        .await?;
    assert_eq!((r.0, json(&r)["offset"].as_u64()), (StatusCode::OK, Some(100_000)));

    // Resuming: HEAD tells the phone where to continue.
    let r = call(&e, ana, "HEAD", &format!("/v1/uploads/{id}"), &[], vec![]).await?;
    assert_eq!(r.0, StatusCode::NO_CONTENT);
    assert_eq!(r.1.get("upload-offset").and_then(|v| v.to_str().ok()), Some("100000"));
    assert_eq!(r.1.get("upload-length").and_then(|v| v.to_str().ok()), Some("300000"));

    // A wrong offset is refused and nothing is written.
    let r =
        call(&e, ana, "PATCH", &format!("/v1/uploads/{id}"), &[("upload-offset", "0")], data[..10].to_vec()).await?;
    assert_eq!((r.0, json(&r)["error"].as_str()), (StatusCode::CONFLICT, Some("offset_mismatch")));
    let r = call(&e, ana, "PATCH", &format!("/v1/uploads/{id}"), &[], data[..10].to_vec()).await?;
    assert_eq!(r.0, StatusCode::BAD_REQUEST);

    // Completing early is refused.
    let r = call(&e, ana, "POST", &format!("/v1/uploads/{id}/complete"), &[], vec![]).await?;
    assert_eq!((r.0, json(&r)["error"].as_str()), (StatusCode::CONFLICT, Some("incomplete")));

    let r =
        call(&e, ana, "PATCH", &format!("/v1/uploads/{id}"), &[("upload-offset", "100000")], data[100_000..].to_vec())
            .await?;
    assert_eq!(json(&r)["offset"].as_u64(), Some(300_000));
    let r = call(&e, ana, "POST", &format!("/v1/uploads/{id}/complete"), &[], vec![]).await?;
    assert_eq!(r.0, StatusCode::OK);
    let asset = json(&r)["asset_id"].as_str().ok_or("no asset")?.to_string();

    // Sending it again is reported as a duplicate.
    let r = call(&e, ana, "POST", "/v1/uploads", &[JSON], begin_body(&data)).await?;
    assert_eq!((json(&r)["duplicate"].as_bool(), json(&r)["asset_id"].as_str()), (Some(true), Some(asset.as_str())));
    Ok(())
}

#[tokio::test]
async fn too_many_bytes_are_refused_and_rolled_back() -> TestResult {
    let e = env()?;
    let ana = phone(&e.core, "Ana")?;
    let data = b"exactly twenty bytes".to_vec();
    let r = call(&e, ana, "POST", "/v1/uploads", &[JSON], begin_body(&data)).await?;
    let id = json(&r)["upload_id"].as_str().ok_or("no id")?.to_string();
    call(&e, ana, "PATCH", &format!("/v1/uploads/{id}"), &[("upload-offset", "0")], data[..5].to_vec()).await?;
    let mut extra = data[5..].to_vec();
    extra.extend_from_slice(b"!!!");
    let r = call(&e, ana, "PATCH", &format!("/v1/uploads/{id}"), &[("upload-offset", "5")], extra).await?;
    assert_eq!((r.0, json(&r)["error"].as_str()), (StatusCode::PAYLOAD_TOO_LARGE, Some("too_large")));
    let r = call(&e, ana, "HEAD", &format!("/v1/uploads/{id}"), &[], vec![]).await?;
    assert_eq!(r.1.get("upload-offset").and_then(|v| v.to_str().ok()), Some("5"));
    Ok(())
}

#[tokio::test]
async fn hash_mismatch_is_reported_and_nothing_stored() -> TestResult {
    let e = env()?;
    let ana = phone(&e.core, "Ana")?;
    let r = call(&e, ana, "POST", "/v1/uploads", &[JSON], begin_body(b"declared")).await?;
    let id = json(&r)["upload_id"].as_str().ok_or("no id")?.to_string();
    call(&e, ana, "PATCH", &format!("/v1/uploads/{id}"), &[("upload-offset", "0")], b"tampered".to_vec()).await?;
    let r = call(&e, ana, "POST", &format!("/v1/uploads/{id}/complete"), &[], vec![]).await?;
    assert_eq!((r.0, json(&r)["error"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("hash_mismatch")));
    let r = call(&e, ana, "HEAD", &format!("/v1/uploads/{id}"), &[], vec![]).await?;
    assert_eq!(r.0, StatusCode::NOT_FOUND);
    Ok(())
}

#[tokio::test]
async fn people_cannot_touch_each_others_uploads_or_thumbnails() -> TestResult {
    let e = env()?;
    let ana = phone(&e.core, "Ana")?;
    let ben = phone(&e.core, "Ben")?;
    let data = b"ana's photo".to_vec();
    let r = call(&e, ana, "POST", "/v1/uploads", &[JSON], begin_body(&data)).await?;
    let id = json(&r)["upload_id"].as_str().ok_or("no id")?.to_string();

    for (m, path, h) in [
        ("HEAD", format!("/v1/uploads/{id}"), vec![]),
        ("PATCH", format!("/v1/uploads/{id}"), vec![("upload-offset", "0")]),
        ("POST", format!("/v1/uploads/{id}/complete"), vec![]),
    ] {
        let r = call(&e, ben, m, &path, &h, data.clone()).await?;
        assert_eq!(r.0, StatusCode::NOT_FOUND, "{m} {path}");
    }

    call(&e, ana, "PATCH", &format!("/v1/uploads/{id}"), &[("upload-offset", "0")], data.clone()).await?;
    let r = call(&e, ana, "POST", &format!("/v1/uploads/{id}/complete"), &[], vec![]).await?;
    let asset = json(&r)["asset_id"].as_str().ok_or("no asset")?.to_string();

    // Ben uploading the same bytes is NOT told Ana has them.
    let r = call(&e, ben, "POST", "/v1/uploads", &[JSON], begin_body(&data)).await?;
    assert!(json(&r)["upload_id"].is_string());
    assert!(json(&r).get("duplicate").is_none());

    let jpeg = [&[0xFF, 0xD8, 0xFF, 0xDB][..], &[1u8; 64]].concat();
    let thumb = format!("/v1/assets/{asset}/thumbnail/s");
    assert_eq!(call(&e, ben, "PUT", &thumb, &[], jpeg.clone()).await?.0, StatusCode::NOT_FOUND);
    assert_eq!(call(&e, ben, "GET", &thumb, &[], vec![]).await?.0, StatusCode::NOT_FOUND);
    assert_eq!(call(&e, ana, "PUT", &thumb, &[], jpeg).await?.0, StatusCode::NO_CONTENT);
    assert_eq!(call(&e, ben, "GET", &thumb, &[], vec![]).await?.0, StatusCode::NOT_FOUND);
    Ok(())
}

#[tokio::test]
async fn thumbnails_round_trip_with_safe_headers() -> TestResult {
    let e = env()?;
    let ana = phone(&e.core, "Ana")?;
    let r = call(&e, ana, "POST", "/v1/uploads", &[JSON], begin_body(b"p")).await?;
    let id = json(&r)["upload_id"].as_str().ok_or("no id")?.to_string();
    call(&e, ana, "PATCH", &format!("/v1/uploads/{id}"), &[("upload-offset", "0")], b"p".to_vec()).await?;
    let asset = json(&call(&e, ana, "POST", &format!("/v1/uploads/{id}/complete"), &[], vec![]).await?)["asset_id"]
        .as_str()
        .ok_or("no asset")?
        .to_string();
    let path = format!("/v1/assets/{asset}/thumbnail/m");

    assert_eq!(call(&e, ana, "GET", &path, &[], vec![]).await?.0, StatusCode::NOT_FOUND);
    let jpeg = [&[0xFF, 0xD8, 0xFF, 0xE1][..], &[7u8; 2048]].concat();
    assert_eq!(call(&e, ana, "PUT", &path, &[], jpeg.clone()).await?.0, StatusCode::NO_CONTENT);
    let r = call(&e, ana, "GET", &path, &[], vec![]).await?;
    assert_eq!(r.2, jpeg);
    assert_eq!(r.1.get("content-type").and_then(|v| v.to_str().ok()), Some("image/jpeg"));
    assert_eq!(r.1.get("x-content-type-options").and_then(|v| v.to_str().ok()), Some("nosniff"));

    let r = call(&e, ana, "PUT", &path, &[], b"<svg onload=alert(1)>".to_vec()).await?;
    assert_eq!((r.0, json(&r)["error"].as_str()), (StatusCode::BAD_REQUEST, Some("bad_thumbnail")));
    let r = call(&e, ana, "PUT", &path, &[], vec![0xFF; 512 * 1024 + 10]).await?;
    assert_eq!(r.0, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        call(&e, ana, "GET", &format!("/v1/assets/{asset}/thumbnail/xl"), &[], vec![]).await?.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&e, ana, "GET", "/v1/assets/a_..%2F..%2Fkeys/thumbnail/s", &[], vec![]).await?.0,
        StatusCode::NOT_FOUND
    );
    Ok(())
}

#[tokio::test]
async fn bad_begin_requests_are_refused() -> TestResult {
    let e = env()?;
    let ana = phone(&e.core, "Ana")?;
    let r = call(&e, ana, "POST", "/v1/uploads", &[JSON], b"{\"sha256\":1}".to_vec()).await?;
    assert_eq!(r.0, StatusCode::BAD_REQUEST);
    let bad = serde_json::json!({"sha256": "00", "size": 1, "filename": "x", "kind": "photo"}).to_string().into_bytes();
    let r = call(&e, ana, "POST", "/v1/uploads", &[JSON], bad).await?;
    assert_eq!((r.0, json(&r)["error"].as_str()), (StatusCode::BAD_REQUEST, Some("bad_request")));
    let huge = serde_json::json!({"sha256": "0".repeat(64), "size": u64::MAX, "filename": "x", "kind": "video"})
        .to_string()
        .into_bytes();
    let r = call(&e, ana, "POST", "/v1/uploads", &[JSON], huge).await?;
    assert_eq!(r.0, StatusCode::PAYLOAD_TOO_LARGE);
    Ok(())
}

#[tokio::test]
async fn an_upload_can_only_be_written_by_one_request_at_a_time() -> TestResult {
    let e = env()?;
    let ana = phone(&e.core, "Ana")?;
    let r = call(&e, ana, "POST", "/v1/uploads", &[JSON], begin_body(b"busy")).await?;
    let id = json(&r)["upload_id"].as_str().ok_or("no id")?.to_string();
    let api = PhoneApi::new(e.core.clone(), Arc::new(ManualClock::new(0)));
    let held = super::Busy::take(&api, &id)?;
    assert!(matches!(super::Busy::take(&api, &id), Err(err) if err.code == "upload_busy"));
    drop(held);
    assert!(super::Busy::take(&api, &id).is_ok());
    Ok(())
}

#[tokio::test]
async fn an_interrupted_chunk_keeps_what_arrived() -> TestResult {
    let e = env()?;
    let ana = phone(&e.core, "Ana")?;
    let r = call(&e, ana, "POST", "/v1/uploads", &[JSON], begin_body(b"0123456789")).await?;
    let id = json(&r)["upload_id"].as_str().ok_or("no id")?.to_string();
    let chunks: Vec<Result<Vec<u8>, std::io::Error>> =
        vec![Ok(b"01234".to_vec()), Err(std::io::Error::other("connection reset"))];
    let mut req = Request::builder()
        .method("PATCH")
        .uri(format!("/v1/uploads/{id}"))
        .header("upload-offset", "0")
        .body(Body::from_stream(futures_util::stream::iter(chunks)))?;
    req.extensions_mut()
        .insert(PeerInfo { addr: SocketAddr::from(([192, 168, 1, 9], 4000)), client_fingerprint: Some(ana) });
    let res = e.router.clone().oneshot(req).await?;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    let r = call(&e, ana, "HEAD", &format!("/v1/uploads/{id}"), &[], vec![]).await?;
    assert_eq!(r.1.get("upload-offset").and_then(|v| v.to_str().ok()), Some("5"));
    Ok(())
}
