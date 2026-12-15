//! New phones via approval from a paired phone, lost-phone recovery, and the
//! activity feed (docs/PROTOCOL.md, "Pairing and recovery").

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use lanroll_core::PairRequest;
use lanroll_core::phones::RequestStatus;
use serde::{Deserialize, Serialize};

use crate::library::require_approval;
use crate::{ApiError, AuthedDevice, PeerInfo, PhoneApi, decode_key};

pub(crate) fn routes() -> Router<Arc<PhoneApi>> {
    Router::new()
        .route("/v1/pair/request", post(request))
        .route("/v1/pair/status", get(status))
        .route("/v1/pair/requests", get(pending))
        .route("/v1/pair/approve", post(approve))
        .route("/v1/pair/deny", post(deny))
        .route("/v1/recover/check", post(recover_check))
        .route("/v1/recover", post(recover))
        .route("/v1/activity", get(activity))
}

fn json_body<T: serde::de::DeserializeOwned>(
    body: Result<Json<T>, axum::extract::rejection::JsonRejection>,
) -> Result<T, ApiError> {
    body.map(|Json(b)| b).map_err(|e| ApiError::bad_request(e.body_text()))
}

fn ip_of(peer: &PeerInfo) -> String {
    peer.addr.ip().to_canonical().to_string()
}

#[derive(Deserialize)]
struct NewPhone {
    device_name: String,
    connection_pubkey: String,
    approval_pubkey: String,
}

impl NewPhone {
    fn into_request(self) -> Result<PairRequest, ApiError> {
        Ok(PairRequest {
            device_name: self.device_name,
            connection_spki: decode_key("connection_pubkey", &self.connection_pubkey)?,
            approval_spki: decode_key("approval_pubkey", &self.approval_pubkey)?,
        })
    }
}

#[derive(Serialize)]
struct RequestCreated {
    request_id: String,
    code: String,
}

async fn request(
    State(api): State<Arc<PhoneApi>>,
    Extension(peer): Extension<PeerInfo>,
    body: Result<Json<NewPhone>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<RequestCreated>, ApiError> {
    let ip = peer.addr.ip();
    if api.pair_limiter.is_limited(ip) {
        return Err(ApiError::rate_limited());
    }
    api.pair_limiter.record(ip);
    let req = json_body(body)?.into_request()?;
    let (request_id, code) = api.core.create_pair_request(req)?;
    Ok(Json(RequestCreated { request_id, code }))
}

#[derive(Deserialize)]
struct StatusQuery {
    request_id: String,
}

#[derive(Serialize)]
struct StatusBody {
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    device_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    user_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    client_cert: Option<String>,
}

async fn status(
    State(api): State<Arc<PhoneApi>>,
    q: Result<Query<StatusQuery>, axum::extract::rejection::QueryRejection>,
) -> Result<Json<StatusBody>, ApiError> {
    let Query(q) = q.map_err(|e| ApiError::bad_request(e.body_text()))?;
    let plain = |state| StatusBody { state, device_id: None, user_id: None, client_cert: None };
    Ok(Json(match api.core.pair_request_status(&q.request_id)? {
        RequestStatus::Waiting => plain("waiting"),
        RequestStatus::Denied => plain("denied"),
        RequestStatus::Expired => plain("expired"),
        RequestStatus::Approved { device_id, user_id, client_cert_der } => StatusBody {
            state: "approved",
            device_id: Some(device_id),
            user_id: Some(user_id),
            client_cert: Some(B64.encode(client_cert_der)),
        },
    }))
}

#[derive(Serialize)]
struct PendingBody {
    request_id: String,
    device_name: String,
    code: String,
    created_at: i64,
}

async fn pending(
    State(api): State<Arc<PhoneApi>>,
    AuthedDevice(_me): AuthedDevice,
) -> Result<Json<Vec<PendingBody>>, ApiError> {
    Ok(Json(
        api.core
            .pending_pair_requests()?
            .into_iter()
            .map(|r| PendingBody {
                request_id: r.id,
                device_name: r.device_name,
                code: r.code,
                created_at: r.created_at,
            })
            .collect(),
    ))
}

#[derive(Deserialize)]
struct ApproveBody {
    request_id: String,
    code: String,
}

#[derive(Serialize)]
struct Approved {
    device_id: String,
}

async fn approve(
    State(api): State<Arc<PhoneApi>>,
    AuthedDevice(me): AuthedDevice,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<Approved>, ApiError> {
    let parsed: ApproveBody = serde_json::from_slice(&body).map_err(|e| ApiError::bad_request(e.to_string()))?;
    require_approval(&api, &me, &method, &uri, &headers, &body)?;
    let device = api.core.approve_pair_request(&me, &parsed.request_id, &parsed.code)?;
    Ok(Json(Approved { device_id: device.id }))
}

#[derive(Deserialize)]
struct DenyBody {
    request_id: String,
}

async fn deny(
    State(api): State<Arc<PhoneApi>>,
    AuthedDevice(_me): AuthedDevice,
    body: Result<Json<DenyBody>, axum::extract::rejection::JsonRejection>,
) -> Result<StatusCode, ApiError> {
    api.core.deny_pair_request(&json_body(body)?.request_id)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct CheckBody {
    recovery_secret: String,
}

#[derive(Serialize)]
struct DeviceSummary {
    id: String,
    name: String,
    last_seen: Option<i64>,
}

#[derive(Serialize)]
struct CheckResponse {
    user_name: String,
    devices: Vec<DeviceSummary>,
}

async fn recover_check(
    State(api): State<Arc<PhoneApi>>,
    Extension(peer): Extension<PeerInfo>,
    body: Result<Json<CheckBody>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<CheckResponse>, ApiError> {
    let secret = lanroll_core::Secret::new(json_body(body)?.recovery_secret);
    let core = api.core.clone();
    let ip = ip_of(&peer);
    let (user, devices) = tokio::task::spawn_blocking(move || core.recovery_check(&ip, secret.expose()))
        .await
        .map_err(|e| ApiError::internal(&e.to_string()))??;
    Ok(Json(CheckResponse {
        user_name: user.name,
        devices: devices
            .into_iter()
            .map(|d| DeviceSummary { id: d.id, name: d.name, last_seen: d.last_seen })
            .collect(),
    }))
}

#[derive(Deserialize)]
struct RecoverBody {
    recovery_secret: String,
    #[serde(flatten)]
    phone: NewPhone,
    #[serde(default)]
    keep_device_ids: Vec<String>,
}

#[derive(Serialize)]
struct SheetBody {
    nas_fingerprint: String,
    code: String,
}

#[derive(Serialize)]
struct RecoverResponse {
    device_id: String,
    user_id: String,
    client_cert: String,
    new_recovery_sheet: SheetBody,
    revoked: usize,
}

async fn recover(
    State(api): State<Arc<PhoneApi>>,
    Extension(peer): Extension<PeerInfo>,
    body: Result<Json<RecoverBody>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<RecoverResponse>, ApiError> {
    let body = json_body(body)?;
    let secret = lanroll_core::Secret::new(body.recovery_secret);
    let req = body.phone.into_request()?;
    let keep = body.keep_device_ids;
    let core = api.core.clone();
    let ip = ip_of(&peer);
    let out = tokio::task::spawn_blocking(move || core.recover(&ip, secret.expose(), req, &keep))
        .await
        .map_err(|e| ApiError::internal(&e.to_string()))??;
    Ok(Json(RecoverResponse {
        device_id: out.device.id,
        user_id: out.user.id,
        client_cert: B64.encode(out.client_cert_der),
        new_recovery_sheet: SheetBody {
            nas_fingerprint: out.new_sheet.nas_fingerprint,
            code: out.new_sheet.code.expose().to_string(),
        },
        revoked: out.revoked,
    }))
}

#[derive(Deserialize)]
struct ActivityQuery {
    since: Option<i64>,
}

#[derive(Serialize)]
struct ActivityBody {
    at: i64,
    event: String,
    detail: String,
}

async fn activity(
    State(api): State<Arc<PhoneApi>>,
    AuthedDevice(me): AuthedDevice,
    q: Result<Query<ActivityQuery>, axum::extract::rejection::QueryRejection>,
) -> Result<Json<Vec<ActivityBody>>, ApiError> {
    let Query(q) = q.map_err(|e| ApiError::bad_request(e.body_text()))?;
    Ok(Json(
        api.core
            .activity(&me.user_id, q.since.unwrap_or(0))?
            .into_iter()
            .map(|e| ActivityBody { at: e.at, event: e.event, detail: e.detail })
            .collect(),
    ))
}

#[cfg(test)]
mod tests;
