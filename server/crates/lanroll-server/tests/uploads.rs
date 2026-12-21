//! End-to-end uploads over real TLS (docs/TESTING.md, "Storage and delete").

mod common;

use std::os::unix::fs::PermissionsExt;

use common::{Error, start};

fn sha256_hex(data: &[u8]) -> String {
    hex::encode(lanroll_core::secret::sha256(data))
}

#[tokio::test]
async fn a_large_video_uploads_in_chunks_and_lands_safely() -> Result<(), Error> {
    let server = start("127.0.0.0/8").await?;
    let (user, phone, _) = server.paired_phone("Ana").await?;
    let client = server.phone_client(&phone)?;
    // 5 MiB "video", sent as three chunks.
    let data: Vec<u8> = (0..5 * 1024 * 1024u32).map(|i| (i.wrapping_mul(31) >> 3) as u8).collect();
    let begin = serde_json::json!({"sha256": sha256_hex(&data), "size": data.len(), "filename": "IMG_0420.MOV", "kind": "video"});
    let res = client.post("/v1/uploads", &begin).await?;
    assert_eq!(res.status, 200);
    let id = res.json()?["upload_id"].as_str().ok_or("no upload id")?.to_string();

    let mut offset = 0usize;
    for chunk in data.chunks(2 * 1024 * 1024) {
        let off = offset.to_string();
        let res = client
            .request_raw("PATCH", &format!("/v1/uploads/{id}"), chunk.to_vec(), &[("upload-offset", &off)])
            .await?;
        assert_eq!(res.status, 200, "{:?}", res.json());
        offset += chunk.len();
        assert_eq!(res.json()?["offset"].as_u64(), Some(offset as u64));
    }
    let res = client.post(&format!("/v1/uploads/{id}/complete"), &serde_json::json!({})).await?;
    assert_eq!(res.status, 200);

    // The original is stored byte for byte, private to the service account.
    let objects = server.dir.path().join("store/users").join(&user).join("objects");
    let sha = sha256_hex(&data);
    let stored = objects.join(&sha[..2]).join(&sha);
    assert_eq!(std::fs::read(&stored)?, data);
    assert_eq!(std::fs::metadata(&stored)?.permissions().mode() & 0o777, 0o600);
    assert_eq!(
        std::fs::metadata(server.dir.path().join("store/users").join(&user))?.permissions().mode() & 0o777,
        0o700
    );

    // A second phone of the same person sees it as a duplicate.
    let (ipad, _) = server.pair_another(&user, "Ana iPad").await?;
    let res = server.phone_client(&ipad)?.post("/v1/uploads", &begin).await?;
    assert_eq!(res.json()?["duplicate"], true);
    Ok(())
}

#[tokio::test]
async fn unpaired_clients_cannot_upload() -> Result<(), Error> {
    let server = start("127.0.0.0/8").await?;
    let begin = serde_json::json!({"sha256": "0".repeat(64), "size": 1, "filename": "x.jpg", "kind": "photo"});
    let res = server.anonymous_phone_client().post("/v1/uploads", &begin).await?;
    assert_eq!((res.status, res.json()?["error"].clone()), (401, "not_paired".into()));
    Ok(())
}
