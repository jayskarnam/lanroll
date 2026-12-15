//! The admin API, served on its own port (TLS 1.3, no client certificates).
//!
//! The admin signs in with the NAS's admin login through the adapter's
//! [`AdminAuthenticator`] (HTTP Basic over TLS). The admin can manage people,
//! pairing codes and phones, and read the audit log. There is deliberately no
//! endpoint that returns photos or file names (ADR-0006).
#![forbid(unsafe_code)]

use std::sync::Arc;

use axum::extract::{FromRequestParts, Path, Query, State};
use axum::http::request::Parts;
use axum::http::{StatusCode, header};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use lanroll_adapter_api::AdminAuthenticator;
use lanroll_api::{ApiError, PeerInfo, RateLimiter};
use lanroll_core::{Clock, Core, User};
use serde::{Deserialize, Serialize};

/// Wrong sign-ins allowed per IP per 15 minutes before a lockout.
pub const LOGIN_FAILURES: usize = 5;

/// Shared state for the admin API.
pub struct AdminApi {
    core: Arc<Core>,
    auth: Arc<dyn AdminAuthenticator>,
    failures: RateLimiter,
    phone_address: String,
}

impl std::fmt::Debug for AdminApi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdminApi").field("phone_address", &self.phone_address).finish_non_exhaustive()
    }
}

impl AdminApi {
    /// `phone_address` is the `host:port` phones should connect to; it goes into QR codes.
    pub fn new(
        core: Arc<Core>,
        auth: Arc<dyn AdminAuthenticator>,
        clock: Arc<dyn Clock>,
        phone_address: String,
    ) -> Arc<Self> {
        Arc::new(Self { core, auth, failures: RateLimiter::new(LOGIN_FAILURES, 900, clock), phone_address })
    }
}

/// The router for the admin port.
pub fn admin_router(api: Arc<AdminApi>) -> Router {
    Router::new()
        .route("/admin/v1/users", get(list_users).post(create_user))
        .route("/admin/v1/users/{id}", delete(remove_user))
        .route("/admin/v1/users/{id}/pairing-code", post(pairing_code))
        .route("/admin/v1/users/{id}/devices", get(user_devices))
        .route("/admin/v1/users/{id}/devices/{device_id}", delete(revoke_device))
        .route("/admin/v1/audit", get(audit))
        .route("/admin/v1/lockouts", get(lockouts).delete(clear_lockouts))
        .merge(page::routes())
        .fallback(|| async { ApiError::not_found() })
        .with_state(api)
}

/// A signed-in admin.
#[derive(Debug)]
pub struct Admin;

fn unauthorized() -> ApiError {
    ApiError::new(StatusCode::UNAUTHORIZED, "admin_login_required", "admin sign-in required")
}

fn parse_basic(value: &str) -> Option<(String, String)> {
    let encoded = value.strip_prefix("Basic ")?;
    let decoded = String::from_utf8(B64.decode(encoded.trim()).ok()?).ok()?;
    let (user, pass) = decoded.split_once(':')?;
    Some((user.to_string(), pass.to_string()))
}

impl FromRequestParts<Arc<AdminApi>> for Admin {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, api: &Arc<AdminApi>) -> Result<Self, ApiError> {
        let ip = parts.extensions.get::<PeerInfo>().ok_or_else(unauthorized)?.addr.ip();
        if api.failures.is_limited(ip) {
            return Err(ApiError::rate_limited());
        }
        let creds = parts.headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(parse_basic);
        let Some((user, pass)) = creds else {
            return Err(unauthorized());
        };
        let auth = api.auth.clone();
        let ok = tokio::task::spawn_blocking(move || auth.verify(&user, &pass))
            .await
            .map_err(|e| ApiError::internal(&e.to_string()))?
            .map_err(|e| ApiError::internal(&e.to_string()))?;
        if ok {
            api.failures.clear(ip);
            Ok(Admin)
        } else {
            api.failures.record(ip);
            Err(unauthorized())
        }
    }
}

#[derive(Serialize)]
struct UserBody {
    id: String,
    name: String,
    created_at: i64,
    removed: bool,
}

impl From<User> for UserBody {
    fn from(u: User) -> Self {
        Self { id: u.id, name: u.name, created_at: u.created_at, removed: u.removed }
    }
}

async fn list_users(_: Admin, State(api): State<Arc<AdminApi>>) -> Result<Json<Vec<UserBody>>, ApiError> {
    Ok(Json(api.core.list_users()?.into_iter().map(UserBody::from).collect()))
}

#[derive(Deserialize)]
struct NewUser {
    name: String,
}

async fn create_user(
    _: Admin,
    State(api): State<Arc<AdminApi>>,
    body: Result<Json<NewUser>, axum::extract::rejection::JsonRejection>,
) -> Result<(StatusCode, Json<UserBody>), ApiError> {
    let Json(body) = body.map_err(|e| ApiError::bad_request(e.body_text()))?;
    Ok((StatusCode::CREATED, Json(api.core.create_user(&body.name)?.into())))
}

async fn remove_user(
    _: Admin,
    State(api): State<Arc<AdminApi>>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    api.core.remove_user(&id)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
struct PairingCodeBody {
    user_id: String,
    code: String,
    expires_at: i64,
    /// The exact text to encode in the QR code the phone scans.
    qr_payload: String,
    /// The same, drawn as an SVG QR code.
    qr_svg: String,
}

fn qr_svg(text: &str) -> Result<String, ApiError> {
    let code = qrcode::QrCode::new(text.as_bytes()).map_err(|e| ApiError::internal(&e.to_string()))?;
    Ok(code
        .render::<qrcode::render::svg::Color<'_>>()
        .min_dimensions(240, 240)
        .dark_color(qrcode::render::svg::Color("#14161A"))
        .light_color(qrcode::render::svg::Color("#FFFFFF"))
        .build())
}

async fn pairing_code(
    _: Admin,
    State(api): State<Arc<AdminApi>>,
    Path(id): Path<String>,
) -> Result<Json<PairingCodeBody>, ApiError> {
    let code = api.core.create_pairing_code(&id)?;
    let qr = serde_json::json!({
        "v": 1,
        "addr": api.phone_address,
        "fpr": api.core.nas_fingerprint().to_hex(),
        "code": code.secret.expose(),
        "exp": code.expires_at,
    });
    let qr_payload = qr.to_string();
    Ok(Json(PairingCodeBody {
        user_id: code.user_id,
        code: code.secret.expose().to_string(),
        expires_at: code.expires_at,
        qr_svg: qr_svg(&qr_payload)?,
        qr_payload,
    }))
}

#[derive(Serialize)]
struct AdminDeviceBody {
    id: String,
    name: String,
    created_at: i64,
    last_seen: Option<i64>,
}

async fn user_devices(
    _: Admin,
    State(api): State<Arc<AdminApi>>,
    Path(id): Path<String>,
) -> Result<Json<Vec<AdminDeviceBody>>, ApiError> {
    api.core.get_user(&id)?;
    let devices = api.core.list_devices(&id)?;
    Ok(Json(
        devices
            .into_iter()
            .map(|d| AdminDeviceBody { id: d.id, name: d.name, created_at: d.created_at, last_seen: d.last_seen })
            .collect(),
    ))
}

async fn revoke_device(
    _: Admin,
    State(api): State<Arc<AdminApi>>,
    Path((id, device_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    api.core.revoke_device(&id, &device_id)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct AuditQuery {
    limit: Option<u32>,
}

#[derive(Serialize)]
struct AuditBody {
    at: i64,
    user_id: Option<String>,
    event: String,
    detail: String,
}

async fn audit(
    _: Admin,
    State(api): State<Arc<AdminApi>>,
    Query(q): Query<AuditQuery>,
) -> Result<Json<Vec<AuditBody>>, ApiError> {
    let limit = q.limit.unwrap_or(100).min(1000);
    Ok(Json(
        api.core
            .audit_log(limit)?
            .into_iter()
            .map(|e| AuditBody { at: e.at, user_id: e.user_id, event: e.event, detail: e.detail })
            .collect(),
    ))
}

#[derive(Serialize)]
struct LockoutBody {
    ip: String,
    locked_at: i64,
}

async fn lockouts(_: Admin, State(api): State<Arc<AdminApi>>) -> Result<Json<Vec<LockoutBody>>, ApiError> {
    Ok(Json(api.core.recovery_lockouts()?.into_iter().map(|(ip, locked_at)| LockoutBody { ip, locked_at }).collect()))
}

#[derive(Serialize)]
struct ClearedBody {
    cleared: usize,
}

async fn clear_lockouts(_: Admin, State(api): State<Arc<AdminApi>>) -> Result<Json<ClearedBody>, ApiError> {
    Ok(Json(ClearedBody { cleared: api.core.clear_recovery_lockouts()? }))
}

mod page;

#[cfg(test)]
mod tests;
