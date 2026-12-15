//! Library, downloads, approvals and trash (docs/PROTOCOL.md).

use std::io::SeekFrom;
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use lanroll_core::library::TRASH_RETENTION_SECS;
use lanroll_core::{Asset, Device, PurgeTarget};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::{ApiError, AuthedDevice, PhoneApi};

pub(crate) fn routes() -> Router<Arc<PhoneApi>> {
    Router::new()
        .route("/v1/approval/nonce", post(nonce))
        .route("/v1/assets", get(list))
        .route("/v1/assets/{id}", get(one).delete(trash))
        .route("/v1/assets/{id}/original", get(original))
        .route("/v1/trash", get(list_trash))
        .route("/v1/trash/{id}/restore", post(restore))
        .route("/v1/trash/purge", post(purge))
        .route("/v1/devices/{id}", delete(revoke_device))
}

/// Header carrying the base64 DER approval signature.
pub const APPROVAL_HEADER: &str = "lanroll-approval";
/// Header carrying the nonce the signature covers.
pub const NONCE_HEADER: &str = "lanroll-nonce";

/// Checks the approval signature for this exact request (AGENTS.md rule 11).
pub(crate) fn require_approval(
    api: &PhoneApi,
    device: &Device,
    method: &Method,
    uri: &Uri,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<(), ApiError> {
    let get = |name| headers.get(name).and_then(|v: &HeaderValue| v.to_str().ok());
    let (Some(signature), Some(nonce)) = (get(APPROVAL_HEADER), get(NONCE_HEADER)) else {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "approval_required",
            "this needs Face ID or fingerprint approval",
        ));
    };
    let path = uri.path_and_query().map_or_else(|| uri.path(), |p| p.as_str());
    Ok(api.core.check_approval(device, method.as_str(), path, body, nonce, signature)?)
}

#[derive(Serialize)]
struct NonceBody {
    nonce: String,
    expires_in: i64,
}

async fn nonce(State(api): State<Arc<PhoneApi>>, AuthedDevice(me): AuthedDevice) -> Result<Json<NonceBody>, ApiError> {
    Ok(Json(NonceBody {
        nonce: api.core.create_approval_nonce(&me)?,
        expires_in: lanroll_core::approvals::NONCE_TTL_SECS,
    }))
}

#[derive(Serialize)]
struct AssetBody {
    id: String,
    sha256: String,
    size: u64,
    kind: &'static str,
    filename: String,
    taken_at: Option<i64>,
    created_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    trashed_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    purge_at: Option<i64>,
}

impl From<Asset> for AssetBody {
    fn from(a: Asset) -> Self {
        Self {
            purge_at: a.trashed_at.map(|t| t + TRASH_RETENTION_SECS),
            id: a.id,
            sha256: a.sha256_hex,
            size: a.size,
            kind: a.kind.as_str(),
            filename: a.filename,
            taken_at: a.taken_at,
            created_at: a.created_at,
            trashed_at: a.trashed_at,
        }
    }
}

#[derive(Deserialize)]
struct ListQuery {
    cursor: Option<String>,
    limit: Option<u32>,
}

#[derive(Serialize)]
struct PageBody {
    assets: Vec<AssetBody>,
    next_cursor: Option<String>,
}

async fn list(
    State(api): State<Arc<PhoneApi>>,
    AuthedDevice(me): AuthedDevice,
    q: Result<Query<ListQuery>, axum::extract::rejection::QueryRejection>,
) -> Result<Json<PageBody>, ApiError> {
    let Query(q) = q.map_err(|e| ApiError::bad_request(e.body_text()))?;
    let page = api.core.list_assets(&me.user_id, q.cursor.as_deref(), q.limit.unwrap_or(100))?;
    Ok(Json(PageBody { assets: page.assets.into_iter().map(AssetBody::from).collect(), next_cursor: page.next_cursor }))
}

async fn one(
    State(api): State<Arc<PhoneApi>>,
    AuthedDevice(me): AuthedDevice,
    Path(id): Path<String>,
) -> Result<Json<AssetBody>, ApiError> {
    Ok(Json(api.core.asset(&me.user_id, &id)?.into()))
}

/// Parses a single `bytes=` range against a file of `len` bytes.
/// `Ok(None)` means no (usable) Range header: send everything.
fn parse_range(value: Option<&str>, len: u64) -> Result<Option<(u64, u64)>, ()> {
    let Some(spec) = value.and_then(|v| v.strip_prefix("bytes=")) else {
        return Ok(None);
    };
    if spec.contains(',') {
        return Ok(None); // multiple ranges: send the whole file instead
    }
    let (a, b) = spec.split_once('-').ok_or(())?;
    let (start, end) = match (a.trim(), b.trim()) {
        ("", "") => return Err(()),
        ("", suffix) => {
            let n: u64 = suffix.parse().map_err(|_| ())?;
            if n == 0 {
                return Err(());
            }
            (len.saturating_sub(n), len.saturating_sub(1))
        }
        (s, "") => (s.parse().map_err(|_| ())?, len.saturating_sub(1)),
        (s, e) => {
            let (s, e): (u64, u64) = (s.parse().map_err(|_| ())?, e.parse().map_err(|_| ())?);
            (s, e.min(len.saturating_sub(1)))
        }
    };
    if len == 0 || start > end || start >= len {
        return Err(());
    }
    Ok(Some((start, end)))
}

async fn original(
    State(api): State<Arc<PhoneApi>>,
    AuthedDevice(me): AuthedDevice,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let asset = api.core.asset(&me.user_id, &id)?;
    let path = api.core.asset_path(&asset)?;
    let mut file = tokio::fs::File::open(&path).await.map_err(|e| ApiError::internal(&e.to_string()))?;
    let len = asset.size;
    let range = parse_range(headers.get(header::RANGE).and_then(|v| v.to_str().ok()), len);
    let (status, start, end) = match range {
        Ok(None) => (StatusCode::OK, 0, len.saturating_sub(1)),
        Ok(Some((s, e))) => (StatusCode::PARTIAL_CONTENT, s, e),
        Err(()) => {
            let mut res =
                ApiError::new(StatusCode::RANGE_NOT_SATISFIABLE, "bad_range", "the range is outside the file")
                    .into_response();
            res.headers_mut().insert(
                header::CONTENT_RANGE,
                HeaderValue::from_str(&format!("bytes */{len}")).map_err(|e| ApiError::internal(&e.to_string()))?,
            );
            return Ok(res);
        }
    };
    file.seek(SeekFrom::Start(start)).await.map_err(|e| ApiError::internal(&e.to_string()))?;
    let count = end - start + 1;
    let stream = tokio_util::io::ReaderStream::new(file.take(count));
    let mut res = Response::new(Body::from_stream(stream));
    *res.status_mut() = status;
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(count));
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    if status == StatusCode::PARTIAL_CONTENT {
        let cr = HeaderValue::from_str(&format!("bytes {start}-{end}/{len}"))
            .map_err(|e| ApiError::internal(&e.to_string()))?;
        h.insert(header::CONTENT_RANGE, cr);
    }
    Ok(res)
}

async fn trash(
    State(api): State<Arc<PhoneApi>>,
    AuthedDevice(me): AuthedDevice,
    Path(id): Path<String>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    api.core.asset(&me.user_id, &id)?;
    require_approval(&api, &me, &method, &uri, &headers, b"")?;
    api.core.trash_asset(&me.user_id, &id)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_trash(
    State(api): State<Arc<PhoneApi>>,
    AuthedDevice(me): AuthedDevice,
) -> Result<Json<Vec<AssetBody>>, ApiError> {
    Ok(Json(api.core.list_trash(&me.user_id)?.into_iter().map(AssetBody::from).collect()))
}

async fn restore(
    State(api): State<Arc<PhoneApi>>,
    AuthedDevice(me): AuthedDevice,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    api.core.restore_asset(&me.user_id, &id)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PurgeBody {
    #[serde(default)]
    ids: Option<Vec<String>>,
    #[serde(default)]
    all: bool,
}

#[derive(Serialize)]
struct PurgedBody {
    purged: usize,
}

async fn purge(
    State(api): State<Arc<PhoneApi>>,
    AuthedDevice(me): AuthedDevice,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<PurgedBody>, ApiError> {
    let parsed: PurgeBody = serde_json::from_slice(&body).map_err(|e| ApiError::bad_request(e.to_string()))?;
    let target = match (parsed.all, parsed.ids) {
        (true, None) => PurgeTarget::All,
        (false, Some(ids)) if !ids.is_empty() => PurgeTarget::Ids(ids),
        _ => return Err(ApiError::bad_request("send either {\"all\": true} or a non-empty {\"ids\": [...]}")),
    };
    require_approval(&api, &me, &method, &uri, &headers, &body)?;
    let core = api.core.clone();
    let user = me.user_id.clone();
    let purged = tokio::task::spawn_blocking(move || core.purge(&user, &target))
        .await
        .map_err(|e| ApiError::internal(&e.to_string()))??;
    Ok(Json(PurgedBody { purged }))
}

async fn revoke_device(
    State(api): State<Arc<PhoneApi>>,
    AuthedDevice(me): AuthedDevice,
    Path(id): Path<String>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    if !api.core.list_devices(&me.user_id)?.iter().any(|d| d.id == id) {
        return Err(ApiError::not_found());
    }
    require_approval(&api, &me, &method, &uri, &headers, b"")?;
    api.core.revoke_device(&me.user_id, &id)?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests;
