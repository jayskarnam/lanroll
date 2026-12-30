//! The phone-facing HTTP API (see `docs/PROTOCOL.md`), plus HTTP helpers shared
//! with the admin API: JSON errors, connection info and a rate limiter.
#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};

use axum::extract::{FromRequestParts, State};
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use lanroll_core::{Clock, Core, CoreError, Device, PairRequest};
use lanroll_tls::Fingerprint;
use serde::{Deserialize, Serialize};

/// What the server knows about the connection a request arrived on.
/// Inserted by the connection loop, never by the client.
#[derive(Clone, Copy, Debug)]
pub struct PeerInfo {
    /// Remote address.
    pub addr: SocketAddr,
    /// Fingerprint of the verified client certificate, if one was presented.
    pub client_fingerprint: Option<Fingerprint>,
}

/// An API error: an HTTP status and a stable error code (see PROTOCOL.md).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    /// HTTP status.
    pub status: StatusCode,
    /// Stable machine-readable code.
    pub code: &'static str,
    /// Human-readable text. Never contains secrets.
    pub message: String,
}

impl ApiError {
    /// Builds an error.
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self { status, code, message: message.into() }
    }

    /// 400 `bad_request`.
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "bad_request", message)
    }

    /// 401 `not_paired`.
    pub fn not_paired() -> Self {
        Self::new(StatusCode::UNAUTHORIZED, "not_paired", "this phone is not paired")
    }

    /// 404 `not_found`.
    pub fn not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", "not found")
    }

    /// 429 `rate_limited`.
    pub fn rate_limited() -> Self {
        Self::new(StatusCode::TOO_MANY_REQUESTS, "rate_limited", "too many attempts, try again later")
    }

    /// 500 `internal`. Details go to the log, not the client.
    pub fn internal(detail: &str) -> Self {
        tracing::error!(detail, "internal error");
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", "something went wrong on the server")
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}: {}", self.status.as_u16(), self.code, self.message)
    }
}

impl std::error::Error for ApiError {}

impl From<CoreError> for ApiError {
    fn from(e: CoreError) -> Self {
        match e {
            CoreError::NotFound => Self::not_found(),
            CoreError::SecretInvalid => Self::new(StatusCode::UNAUTHORIZED, "secret_invalid", "the code is not valid"),
            CoreError::InvalidKey => Self::bad_request("a public key is not a valid P-256 key"),
            CoreError::InvalidName => Self::bad_request("the name is empty, too long or has control characters"),
            CoreError::AlreadyPaired => Self::new(StatusCode::CONFLICT, "already_paired", "this key is already paired"),
            CoreError::InvalidInput(why) => Self::bad_request(why),
            CoreError::TooLarge => Self::new(StatusCode::PAYLOAD_TOO_LARGE, "too_large", "over the size limit"),
            CoreError::HashMismatch => Self::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "hash_mismatch",
                "the bytes don't match their SHA-256; start again",
            ),
            CoreError::Incomplete => Self::new(StatusCode::CONFLICT, "incomplete", "not every byte has arrived yet"),
            CoreError::BadThumbnail => Self::new(StatusCode::BAD_REQUEST, "bad_thumbnail", "thumbnails must be JPEG"),
            CoreError::RateLimited => Self::rate_limited(),
            CoreError::LockedOut => Self::new(
                StatusCode::FORBIDDEN,
                "locked_out",
                "too many recovery attempts; the NAS admin must clear the lockout",
            ),
            CoreError::ApprovalInvalid => {
                Self::new(StatusCode::FORBIDDEN, "approval_invalid", "the approval is not valid")
            }
            CoreError::NonceExpired => {
                Self::new(StatusCode::FORBIDDEN, "nonce_expired", "the approval expired; ask for a new nonce")
            }
            other => Self::internal(&other.to_string()),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = Json(serde_json::json!({ "error": self.code, "message": self.message }));
        let mut response = (self.status, body).into_response();
        if self.status == StatusCode::UNAUTHORIZED {
            response.headers_mut().insert(header::CONNECTION, HeaderValue::from_static("close"));
        }
        response
    }
}

/// A sliding-window limiter keyed by IP address.
#[derive(Debug)]
pub struct RateLimiter {
    max: usize,
    window_secs: i64,
    clock: Arc<dyn Clock>,
    hits: Mutex<HashMap<IpAddr, Vec<i64>>>,
}

impl RateLimiter {
    /// Allows `max` events per `window_secs` per IP.
    pub fn new(max: usize, window_secs: i64, clock: Arc<dyn Clock>) -> Self {
        Self { max, window_secs, clock, hits: Mutex::new(HashMap::new()) }
    }

    fn with_hits<T>(&self, ip: IpAddr, f: impl FnOnce(&mut Vec<i64>, i64) -> T) -> T {
        let now = self.clock.now();
        let mut map = self.hits.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let entry = map.entry(ip).or_default();
        entry.retain(|t| now - t < self.window_secs);
        f(entry, now)
    }

    /// True if `ip` is currently over the limit.
    pub fn is_limited(&self, ip: IpAddr) -> bool {
        self.with_hits(ip, |hits, _| hits.len() >= self.max)
    }

    /// Records one event for `ip`.
    pub fn record(&self, ip: IpAddr) {
        self.with_hits(ip, |hits, now| hits.push(now));
    }

    /// Forgets all events for `ip`.
    pub fn clear(&self, ip: IpAddr) {
        self.with_hits(ip, |hits, _| hits.clear());
    }
}

/// Shared state for the phone API.
#[derive(Debug)]
pub struct PhoneApi {
    core: Arc<Core>,
    pair_limiter: RateLimiter,
    busy_uploads: Mutex<std::collections::HashSet<String>>,
}

/// Pairing attempts allowed per IP per 10 minutes.
pub const PAIR_ATTEMPTS: usize = 10;

impl PhoneApi {
    /// Creates the API state.
    pub fn new(core: Arc<Core>, clock: Arc<dyn Clock>) -> Arc<Self> {
        Arc::new(Self {
            core,
            pair_limiter: RateLimiter::new(PAIR_ATTEMPTS, 600, clock),
            busy_uploads: Mutex::default(),
        })
    }
}

/// The router for the phone port.
pub fn phone_router(api: Arc<PhoneApi>) -> Router {
    Router::new()
        .route("/v1/pair", post(pair))
        .route("/v1/devices", get(list_devices))
        .route("/v1/info", get(info))
        .merge(uploads::routes())
        .merge(library::routes())
        .merge(phones::routes())
        .fallback(|| async { ApiError::not_found() })
        .with_state(api)
}

/// The phone making the request, authenticated by its client certificate.
#[derive(Debug, Clone)]
pub struct AuthedDevice(pub Device);

impl FromRequestParts<Arc<PhoneApi>> for AuthedDevice {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, api: &Arc<PhoneApi>) -> Result<Self, ApiError> {
        let peer = parts.extensions.get::<PeerInfo>().ok_or_else(ApiError::not_paired)?;
        let fingerprint = peer.client_fingerprint.ok_or_else(ApiError::not_paired)?;
        match api.core.authenticate(&fingerprint)? {
            Some(device) => Ok(Self(device)),
            None => Err(ApiError::new(StatusCode::UNAUTHORIZED, "revoked", "this phone has been revoked")),
        }
    }
}

#[derive(Deserialize)]
struct PairBody {
    pairing_secret: String,
    device_name: String,
    connection_pubkey: String,
    approval_pubkey: String,
}

#[derive(Serialize)]
struct RecoverySheetBody {
    nas_fingerprint: String,
    code: String,
}

#[derive(Serialize)]
struct PairResponse {
    device_id: String,
    user_id: String,
    client_cert: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    recovery_sheet: Option<RecoverySheetBody>,
}

pub(crate) fn decode_key(field: &str, value: &str) -> Result<Vec<u8>, ApiError> {
    B64.decode(value).map_err(|_| ApiError::bad_request(format!("{field} is not valid base64")))
}

async fn pair(
    State(api): State<Arc<PhoneApi>>,
    Extension(peer): Extension<PeerInfo>,
    body: Result<Json<PairBody>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<PairResponse>, ApiError> {
    let ip = peer.addr.ip();
    if api.pair_limiter.is_limited(ip) {
        return Err(ApiError::rate_limited());
    }
    api.pair_limiter.record(ip);
    let Json(body) = body.map_err(|e| ApiError::bad_request(e.body_text()))?;
    let request = PairRequest {
        device_name: body.device_name,
        connection_spki: decode_key("connection_pubkey", &body.connection_pubkey)?,
        approval_spki: decode_key("approval_pubkey", &body.approval_pubkey)?,
    };
    let core = api.core.clone();
    let secret = lanroll_core::Secret::new(body.pairing_secret);
    let outcome = tokio::task::spawn_blocking(move || core.pair(secret.expose(), request))
        .await
        .map_err(|e| ApiError::internal(&e.to_string()))??;
    Ok(Json(PairResponse {
        device_id: outcome.device.id,
        user_id: outcome.device.user_id,
        client_cert: B64.encode(&outcome.client_cert_der),
        recovery_sheet: outcome
            .recovery_sheet
            .map(|s| RecoverySheetBody { nas_fingerprint: s.nas_fingerprint, code: s.code.expose().to_string() }),
    }))
}

/// Versions of the phone API this server answers (ADR-0010).
const API_VERSIONS: &[u32] = &[1];

/// Optional features added since the first release. Everything in the first release is always there
/// and isn't listed. Add a name here, and to PROTOCOL.md, with each new optional feature.
const FEATURES: &[&str] = &[];

#[derive(Serialize)]
struct InfoBody {
    server_version: &'static str,
    api_versions: &'static [u32],
    features: &'static [&'static str],
}

/// Only for paired phones: a stranger shouldn't learn which version runs here.
async fn info(_: AuthedDevice) -> Json<InfoBody> {
    Json(InfoBody { server_version: env!("CARGO_PKG_VERSION"), api_versions: API_VERSIONS, features: FEATURES })
}

#[derive(Serialize)]
struct DeviceBody {
    id: String,
    name: String,
    created_at: i64,
    last_seen: Option<i64>,
    this_device: bool,
}

async fn list_devices(
    State(api): State<Arc<PhoneApi>>,
    AuthedDevice(me): AuthedDevice,
) -> Result<Json<Vec<DeviceBody>>, ApiError> {
    let devices = api.core.list_devices(&me.user_id)?;
    Ok(Json(
        devices
            .into_iter()
            .map(|d| DeviceBody {
                this_device: d.id == me.id,
                id: d.id,
                name: d.name,
                created_at: d.created_at,
                last_seen: d.last_seen,
            })
            .collect(),
    ))
}

mod library;
mod phones;
mod uploads;

#[cfg(test)]
mod tests;
