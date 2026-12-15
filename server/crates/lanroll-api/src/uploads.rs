//! Resumable uploads and thumbnails (docs/PROTOCOL.md, "Uploads" and "Library").

use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{post, put};
use axum::{Json, Router};
use http_body_util::BodyExt;
use lanroll_core::library::MAX_THUMBNAIL_SIZE;
use lanroll_core::{BeginUpload, ThumbSize, UploadRequest};
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;

use crate::{ApiError, AuthedDevice, PhoneApi};

/// Largest body accepted by one `PATCH` (64 MiB). Bigger files take several.
pub const MAX_CHUNK: u64 = 64 * 1024 * 1024;

const UPLOAD_OFFSET: &str = "upload-offset";
const UPLOAD_LENGTH: &str = "upload-length";

pub(crate) fn routes() -> Router<Arc<PhoneApi>> {
    Router::new()
        .route("/v1/uploads", post(begin))
        .route("/v1/uploads/{id}", axum::routing::head(status).patch(append))
        .route("/v1/uploads/{id}/complete", post(complete))
        .route(
            "/v1/assets/{id}/thumbnail/{size}",
            put(put_thumbnail).get(get_thumbnail).layer(DefaultBodyLimit::max(MAX_THUMBNAIL_SIZE + 1)),
        )
}

/// Marks an upload as being written, so two requests can't write it at once.
struct Busy {
    api: Arc<PhoneApi>,
    id: String,
}

impl Busy {
    fn take(api: &Arc<PhoneApi>, id: &str) -> Result<Self, ApiError> {
        let mut set = api.busy_uploads.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !set.insert(id.to_string()) {
            return Err(ApiError::new(StatusCode::CONFLICT, "upload_busy", "this upload is already being written"));
        }
        Ok(Self { api: api.clone(), id: id.to_string() })
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.api.busy_uploads.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&self.id);
    }
}

#[derive(Deserialize)]
struct BeginBody {
    sha256: String,
    size: u64,
    filename: String,
    taken_at: Option<i64>,
    kind: String,
}

#[derive(Serialize)]
#[serde(untagged)]
enum BeginResponse {
    Duplicate { asset_id: String, duplicate: bool },
    Deleted { duplicate: bool, deleted: bool },
    Started { upload_id: String, offset: u64 },
}

async fn begin(
    State(api): State<Arc<PhoneApi>>,
    AuthedDevice(me): AuthedDevice,
    body: Result<Json<BeginBody>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<BeginResponse>, ApiError> {
    let Json(b) = body.map_err(|e| ApiError::bad_request(e.body_text()))?;
    let req =
        UploadRequest { sha256_hex: b.sha256, size: b.size, filename: b.filename, taken_at: b.taken_at, kind: b.kind };
    Ok(Json(match api.core.begin_upload(&me.user_id, &req)? {
        BeginUpload::Duplicate { asset_id } => BeginResponse::Duplicate { asset_id, duplicate: true },
        BeginUpload::Deleted => BeginResponse::Deleted { duplicate: true, deleted: true },
        BeginUpload::Started { upload_id, offset } => BeginResponse::Started { upload_id, offset },
    }))
}

fn header_u64(value: u64) -> HeaderValue {
    HeaderValue::from(value)
}

async fn status(
    State(api): State<Arc<PhoneApi>>,
    AuthedDevice(me): AuthedDevice,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let state = api.core.upload_state(&me.user_id, &id)?;
    let mut res = StatusCode::NO_CONTENT.into_response();
    res.headers_mut().insert(UPLOAD_OFFSET, header_u64(state.offset));
    res.headers_mut().insert(UPLOAD_LENGTH, header_u64(state.size));
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(res)
}

#[derive(Serialize)]
struct OffsetBody {
    offset: u64,
}

async fn append(
    State(api): State<Arc<PhoneApi>>,
    AuthedDevice(me): AuthedDevice,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> Result<Json<OffsetBody>, ApiError> {
    let state = api.core.upload_state(&me.user_id, &id)?;
    let _busy = Busy::take(&api, &id)?;
    let claimed: u64 = headers
        .get(UPLOAD_OFFSET)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| ApiError::bad_request("Upload-Offset header is required"))?;
    if claimed != state.offset {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "offset_mismatch",
            format!("the server has {} bytes; resume from there", state.offset),
        ));
    }

    let mut file = tokio::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o600)
        .open(&state.part_path)
        .await
        .map_err(|e| ApiError::internal(&e.to_string()))?;
    let mut body = body;
    let mut written: u64 = 0;
    let rollback = |file: tokio::fs::File, len: u64| async move {
        let _ = file.set_len(len).await;
    };
    while let Some(frame) = body.frame().await {
        let Ok(frame) = frame else {
            // The phone went away mid-chunk: keep what arrived; HEAD reports it.
            let _ = file.flush().await;
            return Err(ApiError::bad_request("the upload was interrupted"));
        };
        let Ok(data) = frame.into_data() else { continue };
        let len = data.len() as u64;
        if written + len > MAX_CHUNK || state.offset + written + len > state.size {
            rollback(file, state.offset).await;
            return Err(ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "too_large", "more bytes than allowed"));
        }
        file.write_all(&data).await.map_err(|e| ApiError::internal(&e.to_string()))?;
        written += len;
    }
    file.flush().await.map_err(|e| ApiError::internal(&e.to_string()))?;
    file.sync_data().await.map_err(|e| ApiError::internal(&e.to_string()))?;
    Ok(Json(OffsetBody { offset: state.offset + written }))
}

#[derive(Serialize)]
struct CompleteBody {
    asset_id: String,
}

async fn complete(
    State(api): State<Arc<PhoneApi>>,
    AuthedDevice(me): AuthedDevice,
    Path(id): Path<String>,
) -> Result<Json<CompleteBody>, ApiError> {
    api.core.upload_state(&me.user_id, &id)?;
    let busy = Busy::take(&api, &id)?;
    let core = api.core.clone();
    let user = me.user_id.clone();
    let asset_id = tokio::task::spawn_blocking(move || core.complete_upload(&user, &id))
        .await
        .map_err(|e| ApiError::internal(&e.to_string()))??;
    drop(busy);
    Ok(Json(CompleteBody { asset_id }))
}

async fn put_thumbnail(
    State(api): State<Arc<PhoneApi>>,
    AuthedDevice(me): AuthedDevice,
    Path((id, size)): Path<(String, String)>,
    body: Result<Bytes, axum::extract::rejection::BytesRejection>,
) -> Result<StatusCode, ApiError> {
    let size = ThumbSize::parse(&size)?;
    let bytes =
        body.map_err(|_| ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "too_large", "thumbnails are at most 512 KB"))?;
    api.core.put_thumbnail(&me.user_id, &id, size, &bytes)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn get_thumbnail(
    State(api): State<Arc<PhoneApi>>,
    AuthedDevice(me): AuthedDevice,
    Path((id, size)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let size = ThumbSize::parse(&size)?;
    let bytes = api.core.thumbnail(&me.user_id, &id, size)?.ok_or_else(ApiError::not_found)?;
    let mut res = bytes.into_response();
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=86400"));
    Ok(res)
}

#[cfg(test)]
mod tests;
