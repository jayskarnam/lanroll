//! Photo and video storage: resumable uploads, per-user de-duplication and
//! thumbnails. The server never decodes image or video content (ADR-0008).
//!
//! Layout under the store (all folders `0700`, files `0600`):
//! ```text
//! users/<user-id>/uploads/<upload-id>.part      bytes received so far
//! users/<user-id>/objects/<aa>/<sha256-hex>     finished originals, written once
//! users/<user-id>/thumbs/<asset-id>-<s|m>.jpg   thumbnails made by the phone
//! ```

use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use rusqlite::{OptionalExtension, params};

use crate::{Core, CoreError, secret};

/// Largest single photo or video accepted (64 GiB).
pub const MAX_ASSET_SIZE: u64 = 64 * 1024 * 1024 * 1024;
/// Largest thumbnail accepted (512 KiB).
pub const MAX_THUMBNAIL_SIZE: usize = 512 * 1024;
/// Unfinished uploads are discarded after this long (7 days).
pub const UPLOAD_TTL_SECS: i64 = 7 * 24 * 60 * 60;
/// Longest file name accepted.
pub const MAX_FILENAME_LEN: usize = 255;

/// What kind of item an upload is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetKind {
    /// A photo (including RAW and the still half of a Live Photo).
    Photo,
    /// A video (including the motion half of a Live Photo).
    Video,
}

impl AssetKind {
    /// Parses `photo` or `video`.
    pub fn parse(s: &str) -> Result<Self, CoreError> {
        match s {
            "photo" => Ok(Self::Photo),
            "video" => Ok(Self::Video),
            _ => Err(CoreError::InvalidInput("kind must be photo or video")),
        }
    }

    /// The wire and database name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Photo => "photo",
            Self::Video => "video",
        }
    }
}

/// Thumbnail sizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThumbSize {
    /// About 256 px.
    Small,
    /// About 1024 px.
    Medium,
}

impl ThumbSize {
    /// Parses `s` or `m`.
    pub fn parse(s: &str) -> Result<Self, CoreError> {
        match s {
            "s" => Ok(Self::Small),
            "m" => Ok(Self::Medium),
            _ => Err(CoreError::NotFound),
        }
    }

    fn suffix(self) -> &'static str {
        match self {
            Self::Small => "s",
            Self::Medium => "m",
        }
    }
}

/// What a phone declares when it starts an upload.
#[derive(Clone, Debug)]
pub struct UploadRequest {
    /// Lowercase hex SHA-256 of the whole file.
    pub sha256_hex: String,
    /// Total size in bytes.
    pub size: u64,
    /// Original file name, for example `IMG_1234.HEIC`. Never logged.
    pub filename: String,
    /// When the photo was taken (Unix seconds), if known.
    pub taken_at: Option<i64>,
    /// `photo` or `video`.
    pub kind: String,
}

/// Result of starting an upload.
#[derive(Debug, PartialEq, Eq)]
pub enum BeginUpload {
    /// This user already has this exact file; nothing to send.
    Duplicate {
        /// The existing asset.
        asset_id: String,
    },
    /// Send bytes starting at `offset` (non-zero when resuming).
    Started {
        /// Upload id.
        upload_id: String,
        /// Bytes already received.
        offset: u64,
    },
}

/// An upload in progress.
#[derive(Debug, PartialEq, Eq)]
pub struct UploadState {
    /// Upload id.
    pub upload_id: String,
    /// Declared total size.
    pub size: u64,
    /// Bytes received so far (the length of the part file).
    pub offset: u64,
    /// Where the bytes are being written.
    pub part_path: PathBuf,
}

/// A stored photo or video.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    /// Asset id, `a_...`.
    pub id: String,
    /// Owner.
    pub user_id: String,
    /// Lowercase hex SHA-256.
    pub sha256_hex: String,
    /// Size in bytes.
    pub size: u64,
    /// Photo or video.
    pub kind: AssetKind,
    /// Original file name.
    pub filename: String,
    /// When it was taken, if known.
    pub taken_at: Option<i64>,
    /// When it was stored.
    pub created_at: i64,
    /// In the trash since (M3).
    pub trashed_at: Option<i64>,
}

/// True for an id this server could have made with `prefix` (`u`, `d`, `p`, `a`).
/// Checked before an id is ever used in a file path.
pub fn is_valid_id(prefix: &str, id: &str) -> bool {
    id.strip_prefix(prefix).and_then(|rest| rest.strip_prefix('_')).is_some_and(|body| {
        body.len() == 26 && body.bytes().all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b))
    })
}

fn parse_sha256(hex_str: &str) -> Result<[u8; 32], CoreError> {
    let bad = CoreError::InvalidInput("sha256 must be 64 lowercase hex characters");
    if hex_str.bytes().any(|b| b.is_ascii_uppercase()) {
        return Err(bad);
    }
    let mut out = [0u8; 32];
    hex::decode_to_slice(hex_str, &mut out).map_err(|_| bad)?;
    Ok(out)
}

fn to_hex(bytes: &[u8]) -> String {
    hex::encode(bytes)
}

fn check_filename(name: &str) -> Result<(), CoreError> {
    let bad = CoreError::InvalidInput("file name is empty, too long, or contains / \\ or control characters");
    if name.is_empty()
        || name.len() > MAX_FILENAME_LEN
        || name == "."
        || name == ".."
        || name.chars().any(|c| c == '/' || c == '\\' || c.is_control())
    {
        return Err(bad);
    }
    Ok(())
}

fn private_dir(path: &Path) -> Result<(), CoreError> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(path)?;
    Ok(())
}

fn write_private_atomic(path: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    let tmp = path.with_extension("tmp");
    {
        let mut f = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

fn sha256_file(path: &Path) -> Result<[u8; 32], CoreError> {
    let mut ctx = aws_lc_rs::digest::Context::new(&aws_lc_rs::digest::SHA256);
    let mut file = fs::File::open(path)?;
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        ctx.update(&buf[..n]);
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(ctx.finish().as_ref());
    Ok(out)
}

const ASSET_COLS: &str = "id, user_id, sha256, size, kind, filename, taken_at, created_at, trashed_at";

fn asset_from_row(row: &rusqlite::Row<'_>) -> Result<Asset, rusqlite::Error> {
    let sha: Vec<u8> = row.get(2)?;
    let kind: String = row.get(4)?;
    let size: i64 = row.get(3)?;
    Ok(Asset {
        id: row.get(0)?,
        user_id: row.get(1)?,
        sha256_hex: to_hex(&sha),
        size: u64::try_from(size).unwrap_or(0),
        kind: if kind == "video" { AssetKind::Video } else { AssetKind::Photo },
        filename: row.get(5)?,
        taken_at: row.get(6)?,
        created_at: row.get(7)?,
        trashed_at: row.get(8)?,
    })
}

fn size_i64(size: u64) -> i64 {
    i64::try_from(size).unwrap_or(i64::MAX)
}

impl Core {
    fn storage(&self) -> Result<&Path, CoreError> {
        self.storage.as_deref().ok_or(CoreError::NoStorage)
    }

    fn user_dir(&self, user_id: &str) -> Result<PathBuf, CoreError> {
        if !is_valid_id("u", user_id) {
            return Err(CoreError::NotFound);
        }
        Ok(self.storage()?.join("users").join(user_id))
    }

    fn part_path(&self, user_id: &str, upload_id: &str) -> Result<PathBuf, CoreError> {
        if !is_valid_id("p", upload_id) {
            return Err(CoreError::NotFound);
        }
        Ok(self.user_dir(user_id)?.join("uploads").join(format!("{upload_id}.part")))
    }

    fn object_path(&self, user_id: &str, sha_hex: &str) -> Result<PathBuf, CoreError> {
        Ok(self.user_dir(user_id)?.join("objects").join(&sha_hex[..2]).join(sha_hex))
    }

    fn thumb_path(&self, user_id: &str, asset_id: &str, size: ThumbSize) -> Result<PathBuf, CoreError> {
        if !is_valid_id("a", asset_id) {
            return Err(CoreError::NotFound);
        }
        Ok(self.user_dir(user_id)?.join("thumbs").join(format!("{asset_id}-{}.jpg", size.suffix())))
    }

    /// Starts (or resumes) an upload for `user_id`. If this user already has a
    /// file with the same SHA-256, reports a duplicate instead. Other users'
    /// files are never considered (AGENTS.md rule 14).
    pub fn begin_upload(&self, user_id: &str, req: &UploadRequest) -> Result<BeginUpload, CoreError> {
        let sha = parse_sha256(&req.sha256_hex)?;
        check_filename(&req.filename)?;
        let kind = AssetKind::parse(&req.kind)?;
        if req.size == 0 {
            return Err(CoreError::InvalidInput("size must be greater than zero"));
        }
        if req.size > MAX_ASSET_SIZE {
            return Err(CoreError::TooLarge);
        }
        let uploads_dir = self.user_dir(user_id)?.join("uploads");
        let now = self.clock.now();

        let db = self.db()?;
        let existing: Option<String> = db
            .query_row(
                "SELECT id FROM assets WHERE user_id = ?1 AND sha256 = ?2",
                params![user_id, sha.to_vec()],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(asset_id) = existing {
            return Ok(BeginUpload::Duplicate { asset_id });
        }
        let pending: Option<(String, i64)> = db
            .query_row(
                "SELECT id, size FROM uploads WHERE user_id = ?1 AND sha256 = ?2",
                params![user_id, sha.to_vec()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((upload_id, size)) = pending {
            if size == size_i64(req.size) {
                let offset = fs::metadata(self.part_path(user_id, &upload_id)?).map(|m| m.len()).unwrap_or(0);
                return Ok(BeginUpload::Started { upload_id, offset });
            }
            // Same hash, different size: the earlier attempt can't be right. Start over.
            let _ = fs::remove_file(self.part_path(user_id, &upload_id)?);
            db.execute("DELETE FROM uploads WHERE id = ?1", [&upload_id])?;
        }

        private_dir(&uploads_dir)?;
        let upload_id = secret::new_id("p")?;
        db.execute(
            "INSERT INTO uploads (id, user_id, sha256, size, kind, filename, taken_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                upload_id,
                user_id,
                sha.to_vec(),
                size_i64(req.size),
                kind.as_str(),
                req.filename,
                req.taken_at,
                now
            ],
        )?;
        Ok(BeginUpload::Started { upload_id, offset: 0 })
    }

    /// The state of one of `user_id`'s uploads. Another user's upload looks missing.
    pub fn upload_state(&self, user_id: &str, upload_id: &str) -> Result<UploadState, CoreError> {
        let part_path = self.part_path(user_id, upload_id)?;
        let size: i64 = self
            .db()?
            .query_row("SELECT size FROM uploads WHERE id = ?1 AND user_id = ?2", params![upload_id, user_id], |r| {
                r.get(0)
            })
            .optional()?
            .ok_or(CoreError::NotFound)?;
        let offset = fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);
        Ok(UploadState { upload_id: upload_id.to_string(), size: u64::try_from(size).unwrap_or(0), offset, part_path })
    }

    /// Checks the received bytes against the declared SHA-256 and, if they match,
    /// stores them as an asset. On a mismatch everything received is discarded.
    /// Slow for big files: call it off the async runtime.
    pub fn complete_upload(&self, user_id: &str, upload_id: &str) -> Result<String, CoreError> {
        let state = self.upload_state(user_id, upload_id)?;
        if state.offset != state.size {
            return Err(CoreError::Incomplete);
        }
        let (sha, kind, filename, taken_at): (Vec<u8>, String, String, Option<i64>) = self.db()?.query_row(
            "SELECT sha256, kind, filename, taken_at FROM uploads WHERE id = ?1",
            [upload_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;

        // Hash without holding the database lock.
        let actual = sha256_file(&state.part_path)?;
        let now = self.clock.now();
        if !secret::ct_eq(&actual, &sha) {
            let _ = fs::remove_file(&state.part_path);
            let db = self.db()?;
            db.execute("DELETE FROM uploads WHERE id = ?1", [upload_id])?;
            Self::audit(&db, now, Some(user_id), "upload_hash_mismatch", upload_id)?;
            return Err(CoreError::HashMismatch);
        }

        let sha_hex = to_hex(&sha);
        let object = self.object_path(user_id, &sha_hex)?;
        let mut db = self.db()?;
        let tx = db.transaction()?;
        let existing: Option<String> = tx
            .query_row("SELECT id FROM assets WHERE user_id = ?1 AND sha256 = ?2", params![user_id, sha], |r| r.get(0))
            .optional()?;
        let asset_id = match existing {
            Some(id) => {
                let _ = fs::remove_file(&state.part_path);
                id
            }
            None => {
                if let Some(parent) = object.parent() {
                    private_dir(parent)?;
                }
                fs::File::open(&state.part_path)?.sync_all()?;
                fs::rename(&state.part_path, &object)?;
                let asset_id = secret::new_id("a")?;
                tx.execute(
                    "INSERT INTO assets (id, user_id, sha256, size, kind, filename, taken_at, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![asset_id, user_id, sha, size_i64(state.size), kind, filename, taken_at, now],
                )?;
                Self::audit(&tx, now, Some(user_id), "asset_added", &asset_id)?;
                asset_id
            }
        };
        tx.execute("DELETE FROM uploads WHERE id = ?1", [upload_id])?;
        tx.commit()?;
        Ok(asset_id)
    }

    /// One of `user_id`'s assets. Another user's asset looks missing.
    pub fn asset(&self, user_id: &str, asset_id: &str) -> Result<Asset, CoreError> {
        if !is_valid_id("a", asset_id) {
            return Err(CoreError::NotFound);
        }
        self.db()?
            .query_row(
                &format!("SELECT {ASSET_COLS} FROM assets WHERE id = ?1 AND user_id = ?2"),
                params![asset_id, user_id],
                asset_from_row,
            )
            .optional()?
            .ok_or(CoreError::NotFound)
    }

    /// Where an asset's original bytes are stored.
    pub fn asset_path(&self, asset: &Asset) -> Result<PathBuf, CoreError> {
        self.object_path(&asset.user_id, &asset.sha256_hex)
    }

    /// Stores a thumbnail the phone made. Only the size and the JPEG header are
    /// checked: the bytes are never decoded (ADR-0008).
    pub fn put_thumbnail(&self, user_id: &str, asset_id: &str, size: ThumbSize, bytes: &[u8]) -> Result<(), CoreError> {
        self.asset(user_id, asset_id)?;
        if bytes.len() > MAX_THUMBNAIL_SIZE {
            return Err(CoreError::TooLarge);
        }
        if !bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            return Err(CoreError::BadThumbnail);
        }
        let path = self.thumb_path(user_id, asset_id, size)?;
        if let Some(parent) = path.parent() {
            private_dir(parent)?;
        }
        write_private_atomic(&path, bytes)
    }

    /// A stored thumbnail, or `None` if the phone hasn't uploaded it yet.
    pub fn thumbnail(&self, user_id: &str, asset_id: &str, size: ThumbSize) -> Result<Option<Vec<u8>>, CoreError> {
        self.asset(user_id, asset_id)?;
        match fs::read(self.thumb_path(user_id, asset_id, size)?) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Discards uploads that were started more than [`UPLOAD_TTL_SECS`] ago and
    /// never completed. Returns how many were removed.
    pub fn purge_stale_uploads(&self) -> Result<usize, CoreError> {
        let cutoff = self.clock.now() - UPLOAD_TTL_SECS;
        let stale: Vec<(String, String)> = {
            let db = self.db()?;
            let mut stmt = db.prepare("SELECT id, user_id FROM uploads WHERE created_at <= ?1")?;
            let rows = stmt.query_map([cutoff], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<Result<_, _>>()?
        };
        for (upload_id, user_id) in &stale {
            if let Ok(path) = self.part_path(user_id, upload_id) {
                let _ = fs::remove_file(path);
            }
            self.db()?.execute("DELETE FROM uploads WHERE id = ?1", [upload_id])?;
        }
        Ok(stale.len())
    }
}

#[cfg(test)]
mod tests;
