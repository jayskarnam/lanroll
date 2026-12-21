//! End-to-end: adding a phone with approval from another, and recovering a lost one.

mod common;

use common::{Error, start};
use lanroll_testkit::Phone;

#[tokio::test]
async fn a_paired_phone_approves_a_new_one() -> Result<(), Error> {
    let server = start("127.0.0.0/8").await?;
    let (user, iphone, _) = server.paired_phone("Ana").await?;
    let iphone_client = server.phone_client(&iphone)?;

    let mut ipad = Phone::new()?;
    let anon = server.anonymous_phone_client();
    let mut body = ipad.pair_body("", "Ana's iPad");
    body.as_object_mut().ok_or("not an object")?.remove("pairing_secret");
    let req = anon.post("/v1/pair/request", &body).await?.json()?;
    let request_id = req["request_id"].as_str().ok_or("no id")?.to_string();
    let code = req["code"].as_str().ok_or("no code")?.to_string();

    let waiting = iphone_client.get("/v1/pair/requests").await?.json()?;
    assert_eq!(waiting[0]["code"], code.as_str());

    let approve = serde_json::to_vec(&serde_json::json!({"request_id": request_id, "code": code}))?;
    let nonce = iphone_client.post("/v1/approval/nonce", &serde_json::json!({})).await?.json()?["nonce"]
        .as_str()
        .ok_or("no nonce")?
        .to_string();
    let sig = iphone.sign_approval("POST", "/v1/pair/approve", &approve, &nonce)?;
    let res = iphone_client
        .request_raw("POST", "/v1/pair/approve", approve, &[("lanroll-approval", &sig), ("lanroll-nonce", &nonce)])
        .await?;
    assert_eq!(res.status, 200);

    let status = anon.get(&format!("/v1/pair/status?request_id={request_id}")).await?.json()?;
    assert_eq!((status["state"].as_str(), status["user_id"].as_str()), (Some("approved"), Some(user.as_str())));
    ipad.accept_pairing(&status)?;
    let devices = server.phone_client(&ipad)?.get("/v1/devices").await?.json()?;
    assert_eq!(devices.as_array().map(Vec::len), Some(2));
    Ok(())
}

#[tokio::test]
async fn recovering_a_lost_phone_cuts_it_off() -> Result<(), Error> {
    let server = start("127.0.0.0/8").await?;
    let (_, lost, pair) = server.paired_phone("Ana").await?;
    let code = pair["recovery_sheet"]["code"].as_str().ok_or("no sheet")?.to_string();
    let (_, ben, _) = server.paired_phone("Ben").await?;
    let anon = server.anonymous_phone_client();

    let check = anon.post("/v1/recover/check", &serde_json::json!({"recovery_secret": code})).await?.json()?;
    assert_eq!(check["user_name"], "Ana");

    let mut new_phone = Phone::new()?;
    let mut body = new_phone.pair_body("", "New iPhone");
    let obj = body.as_object_mut().ok_or("not an object")?;
    obj.remove("pairing_secret");
    obj.insert("recovery_secret".into(), code.clone().into());
    let out = anon.post("/v1/recover", &body).await?.json()?;
    assert_eq!(out["revoked"], 1);
    new_phone.accept_pairing(&out)?;

    assert_eq!(server.phone_client(&new_phone)?.get("/v1/devices").await?.status, 200);
    assert!(server.phone_client(&lost)?.get("/v1/devices").await.is_err(), "the lost phone must be cut off");
    assert_eq!(server.phone_client(&ben)?.get("/v1/devices").await?.status, 200, "other people are unaffected");
    // The old sheet no longer works.
    let res = anon.post("/v1/recover/check", &serde_json::json!({"recovery_secret": code})).await?;
    assert_eq!(res.json()?["error"], "secret_invalid");
    Ok(())
}

#[tokio::test]
async fn the_admin_page_loads_over_tls() -> Result<(), Error> {
    let server = start("127.0.0.0/8").await?;
    let page = lanroll_testkit::Client::new(server.running.admin_addr, server.pin).get("/admin").await?;
    assert_eq!(page.status, 200);
    assert!(String::from_utf8_lossy(&page.body).contains("Lanroll admin"));
    Ok(())
}
