//! Required security tests (docs/TESTING.md, "TLS and access" and "Pairing"),
//! run against a real server over real TLS.

mod common;

use std::time::Duration;

use common::{Error, start};
use lanroll_testkit::{Client, Phone, Versions, basic_auth};
use lanroll_tls::{Fingerprint, PhoneCa};
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[tokio::test]
async fn paired_phone_reaches_its_devices() -> Result<(), Error> {
    let server = start("127.0.0.0/8").await?;
    let (user, phone, pair) = server.paired_phone("Ana").await?;
    assert_eq!(pair["user_id"], user.as_str());
    let sheet = &pair["recovery_sheet"];
    assert_eq!(sheet["nas_fingerprint"], server.pin.to_hex());
    assert_eq!(sheet["code"].as_str().map(str::len), Some(39));

    let res = server.phone_client(&phone)?.get("/v1/devices").await?;
    assert_eq!(res.status, 200);
    assert_eq!(res.json()?[0]["this_device"], true);
    Ok(())
}

#[tokio::test]
async fn no_certificate_only_reaches_pairing() -> Result<(), Error> {
    let server = start("127.0.0.0/8").await?;
    let anon = server.anonymous_phone_client();
    let res = anon.get("/v1/devices").await?;
    assert_eq!((res.status, res.json()?["error"].clone()), (401, "not_paired".into()));
    assert_eq!(res.headers.get("connection").and_then(|v| v.to_str().ok()), Some("close"));
    // Pairing is reachable (and refuses a bad code).
    let res = anon.post("/v1/pair", &Phone::new()?.pair_body("AAAAAAAAAAAAAAAAAAAAAAAAAA", "x")).await?;
    assert_eq!(res.json()?["error"], "secret_invalid");
    Ok(())
}

#[tokio::test]
async fn certificate_from_another_ca_fails_the_handshake() -> Result<(), Error> {
    let server = start("127.0.0.0/8").await?;
    let phone = Phone::new()?;
    let foreign =
        PhoneCa::generate()?.issue(&rcgen::PublicKeyData::subject_public_key_info(&phone.connection), "d_fake")?;
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(phone.connection.serialize_der()));
    let client = Client::new(server.running.phone_addr, server.pin).with_identity(foreign, key);
    assert!(client.get("/v1/devices").await.is_err());
    Ok(())
}

#[tokio::test]
async fn revoked_phone_fails_the_handshake() -> Result<(), Error> {
    let server = start("127.0.0.0/8").await?;
    let (user, phone, pair) = server.paired_phone("Ben").await?;
    let client = server.phone_client(&phone)?;
    assert_eq!(client.get("/v1/devices").await?.status, 200);

    let device = pair["device_id"].as_str().ok_or("no device id")?;
    let res = server.admin().request("DELETE", &format!("/admin/v1/users/{user}/devices/{device}"), None).await?;
    assert_eq!(res.status, 204);
    assert!(client.get("/v1/devices").await.is_err(), "revoked phone must not complete the handshake");
    Ok(())
}

#[tokio::test]
async fn removing_a_person_locks_out_their_phones() -> Result<(), Error> {
    let server = start("127.0.0.0/8").await?;
    let (user, phone, _) = server.paired_phone("Cy").await?;
    assert_eq!(server.admin().request("DELETE", &format!("/admin/v1/users/{user}"), None).await?.status, 204);
    assert!(server.phone_client(&phone)?.get("/v1/devices").await.is_err());
    Ok(())
}

#[tokio::test]
async fn tls12_is_refused_on_both_ports() -> Result<(), Error> {
    let server = start("127.0.0.0/8").await?;
    for addr in [server.running.phone_addr, server.running.admin_addr] {
        let client = Client::new(addr, server.pin).with_versions(Versions::Tls12);
        assert!(client.get("/").await.is_err(), "TLS 1.2 accepted on {addr}");
    }
    Ok(())
}

#[tokio::test]
async fn plain_http_gets_no_http_answer() -> Result<(), Error> {
    let server = start("127.0.0.0/8").await?;
    for addr in [server.running.phone_addr, server.running.admin_addr] {
        let mut tcp = tokio::net::TcpStream::connect(addr).await?;
        tcp.write_all(b"GET /v1/devices HTTP/1.1\r\nHost: x\r\n\r\n").await?;
        let mut buf = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(5), tcp.read_to_end(&mut buf)).await;
        assert!(!String::from_utf8_lossy(&buf).contains("HTTP/1.1"), "plain HTTP answered on {addr}");
    }
    Ok(())
}

#[tokio::test]
async fn wrong_pinned_fingerprint_is_refused_by_the_client() -> Result<(), Error> {
    let server = start("127.0.0.0/8").await?;
    let client = Client::new(server.running.phone_addr, Fingerprint([0xAA; 32]));
    assert!(client.get("/v1/devices").await.is_err());
    Ok(())
}

#[tokio::test]
async fn connections_from_outside_the_home_network_are_dropped() -> Result<(), Error> {
    // The test connects from 127.0.0.1, which is outside 10.0.0.0/8.
    let server = start("10.0.0.0/8").await?;
    assert!(server.anonymous_phone_client().get("/v1/devices").await.is_err());
    assert!(server.admin().get("/admin/v1/users").await.is_err());
    Ok(())
}

#[tokio::test]
async fn pairing_codes_are_single_use_over_the_wire() -> Result<(), Error> {
    let server = start("127.0.0.0/8").await?;
    let user = server.add_person("Dee").await?;
    let code = server.pairing_code(&user).await?;
    let code = code["code"].as_str().ok_or("no code")?;
    let anon = server.anonymous_phone_client();
    assert_eq!(anon.post("/v1/pair", &Phone::new()?.pair_body(code, "one")).await?.status, 200);
    let res = anon.post("/v1/pair", &Phone::new()?.pair_body(code, "two")).await?;
    assert_eq!((res.status, res.json()?["error"].clone()), (401, "secret_invalid".into()));
    Ok(())
}

#[tokio::test]
async fn people_only_see_their_own_phones() -> Result<(), Error> {
    let server = start("127.0.0.0/8").await?;
    let (ana, ana_phone, _) = server.paired_phone("Ana").await?;
    let (ana_ipad, _) = server.pair_another(&ana, "Ana iPad").await?;
    let (_, ben_phone, ben_pair) = server.paired_phone("Ben").await?;

    let ana_view = server.phone_client(&ana_phone)?.get("/v1/devices").await?.json()?;
    assert_eq!(ana_view.as_array().map(Vec::len), Some(2));
    let ben_device = ben_pair["device_id"].as_str().ok_or("no id")?;
    assert!(!ana_view.to_string().contains(ben_device));

    let ben_view = server.phone_client(&ben_phone)?.get("/v1/devices").await?.json()?;
    assert_eq!(ben_view.as_array().map(Vec::len), Some(1));
    assert_eq!(server.phone_client(&ana_ipad)?.get("/v1/devices").await?.status, 200);
    Ok(())
}

#[tokio::test]
async fn admin_port_requires_the_admin_login() -> Result<(), Error> {
    let server = start("127.0.0.0/8").await?;
    let no_login = Client::new(server.running.admin_addr, server.pin);
    assert_eq!(no_login.get("/admin/v1/users").await?.status, 401);
    let wrong =
        Client::new(server.running.admin_addr, server.pin).with_header("authorization", &basic_auth("admin", "nope"));
    assert_eq!(wrong.get("/admin/v1/users").await?.status, 401);
    // The phone API is not served on the admin port, and vice versa.
    assert_eq!(server.admin().get("/v1/devices").await?.status, 404);
    assert_eq!(server.anonymous_phone_client().get("/admin/v1/users").await?.status, 404);
    Ok(())
}
