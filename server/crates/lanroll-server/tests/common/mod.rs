//! Starts a real server (real TLS, real sockets, generic adapter) in a temp folder.
#![allow(dead_code)]

use std::path::Path;
use std::sync::Arc;

use lanroll_core::Core;
use lanroll_server::{App, Config, Running};
use lanroll_testkit::{Client, Phone, basic_auth};
use lanroll_tls::Fingerprint;
use tokio::sync::watch;

pub type Error = lanroll_testkit::Error;

pub const ADMIN_PASSWORD: &str = "admin-password-123";

pub struct Server {
    pub dir: tempfile::TempDir,
    pub running: Running,
    pub core: Arc<Core>,
    pub pin: Fingerprint,
    _shutdown: watch::Sender<bool>,
}

fn config(dir: &Path, lan: &str) -> Result<Config, Error> {
    let hash = lanroll_core::secret::argon2_hash(ADMIN_PASSWORD)?;
    let text = format!(
        "store = \"{store}\"\nphone_listen = \"127.0.0.1:0\"\nadmin_listen = \"127.0.0.1:0\"\nphone_address = \"127.0.0.1:8443\"\n\
         [generic]\nlan_subnets = [\"{lan}\"]\nsmb_conf = \"{d}/smb.conf\"\nnfs_exports = \"{d}/exports\"\nadmin_user = \"admin\"\nadmin_password_hash = \"{hash}\"\n",
        store = dir.join("store").display(),
        d = dir.display(),
    );
    Ok(Config::parse(&text)?)
}

/// Starts a server whose home network is `lan` (use 127.0.0.0/8 for normal tests).
pub async fn start(lan: &str) -> Result<Server, Error> {
    let dir = tempfile::tempdir()?;
    let config = config(dir.path(), lan)?;
    let adapter = config.select_adapter()?;
    let fpr = lanroll_server::init(&config, adapter.as_ref())?;
    let app = App::start(config, adapter.as_ref(), Arc::new(lanroll_core::SystemClock))?;
    let core = app.core().clone();
    let (tx, rx) = watch::channel(false);
    let running = app.run(rx).await?;
    assert_eq!(core.nas_fingerprint().to_hex(), fpr);
    Ok(Server { dir, running, pin: core.nas_fingerprint(), core, _shutdown: tx })
}

impl Server {
    pub fn admin(&self) -> Client {
        Client::new(self.running.admin_addr, self.pin)
            .with_header("authorization", &basic_auth("admin", ADMIN_PASSWORD))
    }

    pub fn anonymous_phone_client(&self) -> Client {
        Client::new(self.running.phone_addr, self.pin)
    }

    pub async fn add_person(&self, name: &str) -> Result<String, Error> {
        let res = self.admin().post("/admin/v1/users", &serde_json::json!({ "name": name })).await?;
        assert_eq!(res.status, 201, "{:?}", res.json());
        Ok(res.json()?["id"].as_str().ok_or("no id")?.to_string())
    }

    pub async fn pairing_code(&self, user_id: &str) -> Result<serde_json::Value, Error> {
        let res = self.admin().post(&format!("/admin/v1/users/{user_id}/pairing-code"), &serde_json::json!({})).await?;
        assert_eq!(res.status, 200);
        res.json()
    }

    /// Adds a person and pairs a new phone for them. Returns (user id, phone, pair response).
    pub async fn paired_phone(&self, name: &str) -> Result<(String, Phone, serde_json::Value), Error> {
        let user = self.add_person(name).await?;
        let (phone, response) = self.pair_another(&user, name).await?;
        Ok((user, phone, response))
    }

    pub async fn pair_another(&self, user_id: &str, name: &str) -> Result<(Phone, serde_json::Value), Error> {
        let code = self.pairing_code(user_id).await?;
        let mut phone = Phone::new()?;
        let body = phone.pair_body(code["code"].as_str().ok_or("no code")?, &format!("{name}'s phone"));
        let res = self.anonymous_phone_client().post("/v1/pair", &body).await?;
        assert_eq!(res.status, 200, "{:?}", res.json());
        let json = res.json()?;
        phone.accept_pairing(&json)?;
        Ok((phone, json))
    }

    pub fn phone_client(&self, phone: &Phone) -> Result<Client, Error> {
        phone.client(self.running.phone_addr, self.pin)
    }
}
