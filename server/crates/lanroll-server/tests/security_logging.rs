//! Required test: secrets, keys, recovery codes and passwords never appear in logs
//! (AGENTS.md rule 10). Runs in its own process so it can capture every log line.

mod common;

use std::io::Write;
use std::sync::{Arc, Mutex};

use common::{ADMIN_PASSWORD, Error, start};

#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<u8>>>);

impl Write for Capture {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().map_err(|_| std::io::Error::other("poisoned"))?.extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn secrets_never_reach_the_log() -> Result<(), Error> {
    let capture = Capture::default();
    let writer = capture.clone();
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || writer.clone())
        .with_ansi(false)
        .init();

    let server = start("127.0.0.0/8").await?;
    let user = server.add_person("Ana").await?;
    let code = server.pairing_code(&user).await?;
    let pairing_code = code["code"].as_str().ok_or("no code")?.to_string();
    let (phone, pair) = server.pair_another(&user, "Ana").await?;
    let recovery = pair["recovery_sheet"]["code"].as_str().ok_or("no recovery code")?.to_string();
    let cert = pair["client_cert"].as_str().ok_or("no cert")?.to_string();
    // Failed attempts must not log what was tried either.
    let tried = "TRIEDTRIEDTRIEDTRIEDTRIEDT";
    server.anonymous_phone_client().post("/v1/pair", &phone.pair_body(tried, "x")).await?;
    server.phone_client(&phone)?.get("/v1/devices").await?;

    let log = String::from_utf8(capture.0.lock().map_err(|_| "poisoned")?.clone())?;
    assert!(log.contains("device_paired"), "capture is not working:\n{log}");
    for secret in
        [pairing_code.as_str(), recovery.as_str(), &recovery.replace('-', ""), &cert[..40], ADMIN_PASSWORD, tried]
    {
        assert!(!log.contains(secret), "found a secret in the log: {secret}");
    }
    Ok(())
}
