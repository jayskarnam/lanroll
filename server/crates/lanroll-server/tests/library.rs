//! End-to-end library, approvals and trash over real TLS.

mod common;

use common::{Error, start};

#[tokio::test]
async fn delete_with_face_id_approval_then_restore_and_purge() -> Result<(), Error> {
    let server = start("127.0.0.0/8").await?;
    let (_, phone, _) = server.paired_phone("Ana").await?;
    let client = server.phone_client(&phone)?;

    let data = b"a photo worth keeping".to_vec();
    let sha = hex::encode(lanroll_core::secret::sha256(&data));
    let begin = serde_json::json!({"sha256": sha, "size": data.len(), "filename": "IMG_1.HEIC", "taken_at": 1_800_000_000, "kind": "photo"});
    let id = client.post("/v1/uploads", &begin).await?.json()?["upload_id"].as_str().ok_or("no upload")?.to_string();
    client.request_raw("PATCH", &format!("/v1/uploads/{id}"), data.clone(), &[("upload-offset", "0")]).await?;
    let asset = client.post(&format!("/v1/uploads/{id}/complete"), &serde_json::json!({})).await?.json()?["asset_id"]
        .as_str()
        .ok_or("no asset")?
        .to_string();

    let page = client.get("/v1/assets").await?.json()?;
    assert_eq!(page["assets"][0]["id"], asset.as_str());
    assert_eq!(client.get(&format!("/v1/assets/{asset}/original")).await?.body, data);

    // Delete without approval: refused.
    let path = format!("/v1/assets/{asset}");
    let res = client.request("DELETE", &path, None).await?;
    assert_eq!((res.status, res.json()?["error"].clone()), (403, "approval_required".into()));

    // Delete with a Face ID approval: moves to trash.
    let nonce = client.post("/v1/approval/nonce", &serde_json::json!({})).await?.json()?["nonce"]
        .as_str()
        .ok_or("no nonce")?
        .to_string();
    let sig = phone.sign_approval("DELETE", &path, b"", &nonce)?;
    let res =
        client.request_raw("DELETE", &path, vec![], &[("lanroll-approval", &sig), ("lanroll-nonce", &nonce)]).await?;
    assert_eq!(res.status, 204);
    // The same signature can't be replayed.
    let res =
        client.request_raw("DELETE", &path, vec![], &[("lanroll-approval", &sig), ("lanroll-nonce", &nonce)]).await?;
    assert_eq!(res.json()?["error"], "approval_invalid");
    assert_eq!(client.get("/v1/trash").await?.json()?[0]["id"], asset.as_str());

    assert_eq!(client.post(&format!("/v1/trash/{asset}/restore"), &serde_json::json!({})).await?.status, 204);
    let nonce = client.post("/v1/approval/nonce", &serde_json::json!({})).await?.json()?["nonce"]
        .as_str()
        .ok_or("no nonce")?
        .to_string();
    let sig = phone.sign_approval("DELETE", &path, b"", &nonce)?;
    client.request_raw("DELETE", &path, vec![], &[("lanroll-approval", &sig), ("lanroll-nonce", &nonce)]).await?;

    let body = serde_json::to_vec(&serde_json::json!({"all": true}))?;
    let nonce = client.post("/v1/approval/nonce", &serde_json::json!({})).await?.json()?["nonce"]
        .as_str()
        .ok_or("no nonce")?
        .to_string();
    let sig = phone.sign_approval("POST", "/v1/trash/purge", &body, &nonce)?;
    let res = client
        .request_raw("POST", "/v1/trash/purge", body, &[("lanroll-approval", &sig), ("lanroll-nonce", &nonce)])
        .await?;
    assert_eq!(res.json()?["purged"], 1);
    assert_eq!(client.get(&format!("/v1/assets/{asset}/original")).await?.status, 404);
    // The phone that still has the photo is told not to send it again.
    assert_eq!(client.post("/v1/uploads", &begin).await?.json()?["deleted"], true);
    Ok(())
}
