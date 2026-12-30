//! The Lanroll NAS server: config, first-time setup, start-up safety checks and
//! the TLS listeners for the phone port and the admin port.
#![forbid(unsafe_code)]

use std::fs;
use std::net::SocketAddr;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use hyper_util::rt::{TokioIo, TokioTimer};
use ipnet::IpNet;
use lanroll_adapter_api::{AdapterError, NasAdapter, select_adapter};
use lanroll_admin::{AdminApi, admin_router};
use lanroll_api::{PeerInfo, PhoneApi, phone_router};
use lanroll_core::{Clock, Core, CoreError};
use lanroll_tls::{NasIdentity, PhoneCa, TlsError};
use serde::Deserialize;
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls;

pub mod cli;

/// How long a client may take to finish the TLS handshake.
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a client may take to send request headers.
pub const HEADER_TIMEOUT: Duration = Duration::from_secs(30);

/// Errors while setting up or starting the server.
#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    /// The config file is missing or invalid.
    #[error("config error: {0}")]
    Config(String),
    /// The adapter refused (for example, the store is on a file share).
    #[error("{0}")]
    Adapter(#[from] AdapterError),
    /// Key material problem.
    #[error("{0}")]
    Tls(#[from] TlsError),
    /// Database problem.
    #[error("{0}")]
    Core(#[from] CoreError),
    /// File system problem.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

fn default_phone_listen() -> SocketAddr {
    SocketAddr::from(([0, 0, 0, 0], 8443))
}
fn default_admin_listen() -> SocketAddr {
    SocketAddr::from(([0, 0, 0, 0], 8444))
}

/// The server config file (TOML).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// The photo store folder. Must not be on a file share.
    pub store: PathBuf,
    /// Where phones connect.
    #[serde(default = "default_phone_listen")]
    pub phone_listen: SocketAddr,
    /// Where the admin page listens.
    #[serde(default = "default_admin_listen")]
    pub admin_listen: SocketAddr,
    /// `host:port` phones should use; written into pairing QR codes.
    pub phone_address: String,
    /// Force a specific adapter instead of detecting one.
    #[serde(default)]
    pub adapter: Option<String>,
    /// Settings for the Synology adapter.
    #[cfg(feature = "synology")]
    #[serde(default)]
    pub synology: Option<lanroll_adapter_synology::SynologyConfig>,
    /// Settings for the QNAP adapter.
    #[cfg(feature = "qnap")]
    #[serde(default)]
    pub qnap: Option<lanroll_adapter_qnap::QnapConfig>,
    /// Settings for the TrueNAS adapter.
    #[cfg(feature = "truenas")]
    #[serde(default)]
    pub truenas: Option<lanroll_adapter_truenas::TrueNasConfig>,
    /// Settings for the Unraid adapter.
    #[cfg(feature = "unraid")]
    #[serde(default)]
    pub unraid: Option<lanroll_adapter_unraid::UnraidConfig>,
    /// Settings for the WD My Cloud adapter.
    #[cfg(feature = "wdmycloud")]
    #[serde(default)]
    pub wdmycloud: Option<lanroll_adapter_wdmycloud::WdMyCloudConfig>,
    /// Settings for the generic adapter.
    #[cfg(feature = "generic")]
    #[serde(default)]
    pub generic: Option<lanroll_adapter_generic::GenericConfig>,
}

impl Config {
    /// Parses TOML.
    pub fn parse(text: &str) -> Result<Self, ServerError> {
        toml::from_str(text).map_err(|e| ServerError::Config(e.to_string()))
    }

    /// Reads and parses a config file.
    pub fn load(path: &Path) -> Result<Self, ServerError> {
        let text = fs::read_to_string(path).map_err(|e| ServerError::Config(format!("{}: {e}", path.display())))?;
        Self::parse(&text)
    }

    /// Every compiled-in adapter that has config, brand adapters first, `generic` last.
    pub fn adapters(&self) -> Vec<Box<dyn NasAdapter>> {
        let mut out: Vec<Box<dyn NasAdapter>> = Vec::new();
        #[cfg(feature = "synology")]
        if let Some(c) = &self.synology {
            out.push(Box::new(lanroll_adapter_synology::SynologyAdapter::new(c.clone())));
        }
        #[cfg(feature = "qnap")]
        if let Some(c) = &self.qnap {
            out.push(Box::new(lanroll_adapter_qnap::QnapAdapter::new(c.clone())));
        }
        #[cfg(feature = "truenas")]
        if let Some(c) = &self.truenas {
            out.push(Box::new(lanroll_adapter_truenas::TrueNasAdapter::new(c.clone())));
        }
        #[cfg(feature = "unraid")]
        if let Some(c) = &self.unraid {
            out.push(Box::new(lanroll_adapter_unraid::UnraidAdapter::new(c.clone())));
        }
        #[cfg(feature = "wdmycloud")]
        if let Some(c) = &self.wdmycloud {
            out.push(Box::new(lanroll_adapter_wdmycloud::WdMyCloudAdapter::new(c.clone())));
        }
        #[cfg(feature = "generic")]
        if let Some(g) = &self.generic {
            out.push(Box::new(lanroll_adapter_generic::GenericAdapter::new(g.clone())));
        }
        out
    }

    /// The adapter to use.
    pub fn select_adapter(&self) -> Result<Box<dyn NasAdapter>, ServerError> {
        Ok(select_adapter(self.adapters(), self.adapter.as_deref())?)
    }

    fn host(&self) -> String {
        self.phone_address
            .rsplit_once(':')
            .map(|(h, _)| h)
            .unwrap_or(&self.phone_address)
            .trim_matches(['[', ']'])
            .to_string()
    }
}

fn keys_dir(store: &Path) -> PathBuf {
    store.join("keys")
}

fn private_dir(path: &Path) -> Result<(), ServerError> {
    if !path.exists() {
        fs::DirBuilder::new().recursive(true).mode(0o700).create(path)?;
    }
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

/// First-time setup (safe to run again): secures the store, creates the NAS
/// identity, the phone CA and the database. Returns the NAS fingerprint.
pub fn init(config: &Config, adapter: &dyn NasAdapter) -> Result<String, ServerError> {
    adapter.verify_not_shared(&config.store)?;
    let account = adapter.ensure_service_account()?;
    adapter.secure_store(&config.store, &account)?;
    adapter.verify_not_shared(&config.store)?;
    let keys = keys_dir(&config.store);
    private_dir(&keys)?;
    private_dir(&config.store.join("users"))?;

    let identity = if keys.join("nas.key").exists() {
        NasIdentity::load(&keys)?
    } else {
        let id = NasIdentity::generate(&[config.host(), "lanroll.local".to_string()])?;
        id.save(&keys)?;
        id
    };
    if !keys.join("phone-ca.key").exists() {
        PhoneCa::generate_and_save(&keys)?;
    }
    let db = config.store.join("lanroll.db");
    Core::open(&db, PhoneCa::load(&keys)?, identity.fingerprint(), Arc::new(lanroll_core::SystemClock))?;
    fs::set_permissions(&db, fs::Permissions::from_mode(0o600))?;
    Ok(identity.fingerprint().to_hex())
}

/// A server that has passed its start-up checks, ready to listen.
pub struct App {
    core: Arc<Core>,
    phone_tls: Arc<rustls::ServerConfig>,
    admin_tls: Arc<rustls::ServerConfig>,
    phone_router: Router,
    admin_router: Router,
    lan: Arc<Vec<IpNet>>,
    config: Config,
}

impl std::fmt::Debug for App {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App").field("core", &self.core).field("lan", &self.lan).finish_non_exhaustive()
    }
}

impl App {
    /// Runs the start-up checks and loads everything. Refuses to start if the
    /// store is shared, has the wrong permissions, or setup hasn't been run.
    pub fn start(config: Config, adapter: &dyn NasAdapter, clock: Arc<dyn Clock>) -> Result<Self, ServerError> {
        adapter.verify_not_shared(&config.store)?;
        let mode = fs::metadata(&config.store)?.permissions().mode() & 0o777;
        if mode != 0o700 {
            return Err(ServerError::Adapter(AdapterError::Permissions(format!(
                "store mode is {mode:o}; run `lanroll-server init` to fix it"
            ))));
        }
        let lan = Arc::new(adapter.lan_subnets()?);
        let keys = keys_dir(&config.store);
        let identity = NasIdentity::load(&keys)?;
        let core = Arc::new(
            Core::open(&config.store.join("lanroll.db"), PhoneCa::load(&keys)?, identity.fingerprint(), clock.clone())?
                .with_storage(config.store.clone()),
        );
        let (uploads, trash) = (core.purge_stale_uploads()?, core.purge_expired_trash()?);
        if uploads + trash > 0 {
            tracing::info!(uploads, trash, "removed old unfinished uploads and expired trash");
        }
        let phone_tls = lanroll_tls::phone_server_config(&identity, &PhoneCa::load(&keys)?, core.clone())?;
        let admin_tls = lanroll_tls::admin_server_config(&identity)?;
        let auth: Arc<dyn lanroll_adapter_api::AdminAuthenticator> = Arc::from(adapter.admin_auth());
        Ok(Self {
            phone_router: phone_router(PhoneApi::new(core.clone(), clock.clone())),
            admin_router: admin_router(AdminApi::new(core.clone(), auth, clock, config.phone_address.clone())),
            core,
            phone_tls,
            admin_tls,
            lan,
            config,
        })
    }

    /// The core service (for tests and tools).
    pub fn core(&self) -> &Arc<Core> {
        &self.core
    }

    /// Binds both ports and serves until `shutdown` turns true.
    pub async fn run(self, shutdown: watch::Receiver<bool>) -> Result<Running, ServerError> {
        let phone = TcpListener::bind(self.config.phone_listen).await?;
        let admin = TcpListener::bind(self.config.admin_listen).await?;
        let running = Running { phone_addr: phone.local_addr()?, admin_addr: admin.local_addr()? };
        tracing::info!(phone = %running.phone_addr, admin = %running.admin_addr, "listening");
        tokio::spawn(housekeeping(self.core.clone(), HOUSEKEEPING_INTERVAL, shutdown.clone()));
        tokio::spawn(serve(phone, self.phone_tls, self.phone_router, self.lan.clone(), shutdown.clone()));
        tokio::spawn(serve(admin, self.admin_tls, self.admin_router, self.lan, shutdown));
        Ok(running)
    }
}

/// How often unfinished uploads and expired trash are cleaned up.
pub const HOUSEKEEPING_INTERVAL: Duration = Duration::from_secs(60 * 60);

/// Runs periodic clean-up until `shutdown` is true.
pub async fn housekeeping(core: Arc<Core>, every: Duration, mut shutdown: watch::Receiver<bool>) {
    let mut ticker = tokio::time::interval(every);
    ticker.tick().await;
    loop {
        tokio::select! {
            _ = ticker.tick() => {
                let core = core.clone();
                let done = tokio::task::spawn_blocking(move || {
                    Ok::<_, CoreError>((core.purge_stale_uploads()?, core.purge_expired_trash()?))
                });
                match done.await {
                    Ok(Ok((uploads, trash))) if uploads + trash > 0 => {
                        tracing::info!(uploads, trash, "housekeeping removed old uploads and expired trash");
                    }
                    Ok(Ok(_)) => {}
                    Ok(Err(e)) => tracing::warn!(error = %e, "upload clean-up failed"),
                    Err(e) => tracing::warn!(error = %e, "upload clean-up task failed"),
                }
            }
            _ = shutdown.changed() => return,
        }
    }
}

/// Addresses the running server is bound to.
#[derive(Clone, Copy, Debug)]
pub struct Running {
    /// Phone port.
    pub phone_addr: SocketAddr,
    /// Admin port.
    pub admin_addr: SocketAddr,
}

/// True if `addr` is inside one of the home networks.
pub fn is_home(addr: &SocketAddr, lan: &[IpNet]) -> bool {
    let ip = addr.ip().to_canonical();
    lan.iter().any(|n| n.contains(&ip))
}

/// Accepts connections until `shutdown` is true. Connections from outside the
/// home networks are closed before the TLS handshake.
pub async fn serve(
    listener: TcpListener,
    tls: Arc<rustls::ServerConfig>,
    router: Router,
    lan: Arc<Vec<IpNet>>,
    mut shutdown: watch::Receiver<bool>,
) {
    let acceptor = TlsAcceptor::from(tls);
    loop {
        let (tcp, addr) = tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok(pair) => pair,
                Err(e) => {
                    tracing::warn!(error = %e, "accept failed");
                    continue;
                }
            },
            _ = shutdown.changed() => return,
        };
        if !is_home(&addr, &lan) {
            tracing::warn!(peer = %addr.ip(), "refused connection from outside the home network");
            drop(tcp);
            continue;
        }
        let acceptor = acceptor.clone();
        let router = router.clone();
        tokio::spawn(async move {
            let tls = match tokio::time::timeout(HANDSHAKE_TIMEOUT, acceptor.accept(tcp)).await {
                Ok(Ok(tls)) => tls,
                Ok(Err(e)) => {
                    tracing::info!(peer = %addr.ip(), error = %e, "TLS handshake refused");
                    return;
                }
                Err(_) => {
                    tracing::info!(peer = %addr.ip(), "TLS handshake timed out");
                    return;
                }
            };
            let peer = PeerInfo { addr, client_fingerprint: lanroll_tls::client_fingerprint(tls.get_ref().1) };
            let service = router.layer(axum::Extension(peer));
            let hyper_service = hyper_util::service::TowerToHyperService::new(service);
            if let Err(e) = hyper::server::conn::http1::Builder::new()
                .timer(TokioTimer::new())
                .header_read_timeout(HEADER_TIMEOUT)
                .serve_connection(TokioIo::new(tls), hyper_service)
                .await
            {
                tracing::debug!(error = %e, "connection ended with error");
            }
        });
    }
}

#[cfg(test)]
mod tests;
