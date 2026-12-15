use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;

use lanroll_tls::{Fingerprint, PhoneCa};

use super::*;
use crate::clock::ManualClock;

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct Env {
    core: Core,
    clock: Arc<ManualClock>,
    dir: tempfile::TempDir,
}

fn env() -> Result<Env, Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let clock = Arc::new(ManualClock::new(1_800_000_000));
    let core = Core::open_in_memory(PhoneCa::generate()?, Fingerprint([5; 32]), clock.clone())?
        .with_storage(dir.path().to_path_buf());
    Ok(Env { core, clock, dir })
}

fn sha_hex(data: &[u8]) -> String {
    hex::encode(secret::sha256(data))
}

fn req(data: &[u8]) -> UploadRequest {
    UploadRequest {
        sha256_hex: sha_hex(data),
        size: data.len() as u64,
        filename: "IMG_0001.HEIC".into(),
        taken_at: Some(1_799_000_000),
        kind: "photo".into(),
    }
}

/// Writes bytes to the part file the way the API does.
fn send(state: &UploadState, bytes: &[u8]) -> Result<(), std::io::Error> {
    use std::io::Write;
    let mut f = fs::OpenOptions::new().append(true).create(true).mode(0o600).open(&state.part_path)?;
    f.write_all(bytes)
}

fn started(b: BeginUpload) -> Result<(String, u64), String> {
    match b {
        BeginUpload::Started { upload_id, offset } => Ok((upload_id, offset)),
        other => Err(format!("expected Started, got {other:?}")),
    }
}

#[test]
fn upload_resume_and_complete() -> TestResult {
    let e = env()?;
    let u = e.core.create_user("Ana")?;
    let data = b"the bytes of a photo".repeat(1000);
    let (id, offset) = started(e.core.begin_upload(&u.id, &req(&data))?)?;
    assert_eq!(offset, 0);

    // First half arrives, then the phone asks again (as after a dropped connection).
    let state = e.core.upload_state(&u.id, &id)?;
    send(&state, &data[..5000])?;
    assert_eq!(started(e.core.begin_upload(&u.id, &req(&data))?)?, (id.clone(), 5000));
    assert_eq!(e.core.upload_state(&u.id, &id)?.offset, 5000);
    assert!(matches!(e.core.complete_upload(&u.id, &id), Err(CoreError::Incomplete)));

    send(&state, &data[5000..])?;
    let asset_id = e.core.complete_upload(&u.id, &id)?;
    let asset = e.core.asset(&u.id, &asset_id)?;
    assert_eq!(
        (asset.size, asset.kind, asset.filename.as_str()),
        (data.len() as u64, AssetKind::Photo, "IMG_0001.HEIC")
    );
    assert_eq!(asset.taken_at, Some(1_799_000_000));
    let stored = e.core.asset_path(&asset)?;
    assert_eq!(fs::read(&stored)?, data);
    assert_eq!(fs::metadata(&stored)?.permissions().mode() & 0o777, 0o600);
    assert_eq!(fs::metadata(stored.parent().ok_or("no parent")?)?.permissions().mode() & 0o777, 0o700);
    assert!(!state.part_path.exists());
    // The upload is gone once completed.
    assert!(matches!(e.core.upload_state(&u.id, &id), Err(CoreError::NotFound)));
    assert!(e.core.audit_log(5)?.iter().any(|a| a.event == "asset_added" && a.detail == asset_id));
    Ok(())
}

#[test]
fn duplicates_are_per_user() -> TestResult {
    let e = env()?;
    let ana = e.core.create_user("Ana")?;
    let ben = e.core.create_user("Ben")?;
    let data = b"same photo".to_vec();
    let (id, _) = started(e.core.begin_upload(&ana.id, &req(&data))?)?;
    send(&e.core.upload_state(&ana.id, &id)?, &data)?;
    let asset = e.core.complete_upload(&ana.id, &id)?;

    assert_eq!(e.core.begin_upload(&ana.id, &req(&data))?, BeginUpload::Duplicate { asset_id: asset.clone() });
    // Ben has the same file: he is NOT told it's a duplicate, and gets his own copy.
    let (ben_upload, offset) = started(e.core.begin_upload(&ben.id, &req(&data))?)?;
    assert_eq!(offset, 0);
    send(&e.core.upload_state(&ben.id, &ben_upload)?, &data)?;
    let ben_asset = e.core.complete_upload(&ben.id, &ben_upload)?;
    assert_ne!(ben_asset, asset);
    // Neither can see the other's asset or upload.
    assert!(matches!(e.core.asset(&ben.id, &asset), Err(CoreError::NotFound)));
    assert!(matches!(e.core.asset(&ana.id, &ben_asset), Err(CoreError::NotFound)));
    Ok(())
}

#[test]
fn hash_mismatch_discards_everything() -> TestResult {
    let e = env()?;
    let u = e.core.create_user("U")?;
    let data = b"declared bytes".to_vec();
    let (id, _) = started(e.core.begin_upload(&u.id, &req(&data))?)?;
    let state = e.core.upload_state(&u.id, &id)?;
    send(&state, b"DIFFERENT byte")?;
    assert!(matches!(e.core.complete_upload(&u.id, &id), Err(CoreError::HashMismatch)));
    assert!(!state.part_path.exists());
    assert!(matches!(e.core.upload_state(&u.id, &id), Err(CoreError::NotFound)));
    assert!(e.core.audit_log(3)?.iter().any(|a| a.event == "upload_hash_mismatch"));
    // A fresh attempt starts from zero.
    assert_eq!(started(e.core.begin_upload(&u.id, &req(&data))?)?.1, 0);
    Ok(())
}

#[test]
fn invalid_requests_are_rejected() -> TestResult {
    let e = env()?;
    let u = e.core.create_user("U")?;
    let good = req(b"x");
    let cases: Vec<(UploadRequest, &str)> = vec![
        (UploadRequest { sha256_hex: "abc".into(), ..good.clone() }, "short hash"),
        (UploadRequest { sha256_hex: good.sha256_hex.to_uppercase(), ..good.clone() }, "upper hash"),
        (UploadRequest { sha256_hex: "z".repeat(64), ..good.clone() }, "not hex"),
        (UploadRequest { filename: "../../etc/passwd".into(), ..good.clone() }, "slash"),
        (UploadRequest { filename: "a\\b".into(), ..good.clone() }, "backslash"),
        (UploadRequest { filename: "..".into(), ..good.clone() }, "dotdot"),
        (UploadRequest { filename: String::new(), ..good.clone() }, "empty"),
        (UploadRequest { filename: "x".repeat(MAX_FILENAME_LEN + 1), ..good.clone() }, "long"),
        (UploadRequest { filename: "a\nb".into(), ..good.clone() }, "control"),
        (UploadRequest { kind: "document".into(), ..good.clone() }, "kind"),
        (UploadRequest { size: 0, ..good.clone() }, "zero"),
    ];
    for (r, why) in cases {
        assert!(matches!(e.core.begin_upload(&u.id, &r), Err(CoreError::InvalidInput(_))), "{why}");
    }
    let huge = UploadRequest { size: MAX_ASSET_SIZE + 1, ..good.clone() };
    assert!(matches!(e.core.begin_upload(&u.id, &huge), Err(CoreError::TooLarge)));
    let video = UploadRequest { kind: "video".into(), ..good };
    assert!(e.core.begin_upload(&u.id, &video).is_ok());
    Ok(())
}

#[test]
fn bad_ids_never_reach_the_file_system() -> TestResult {
    let e = env()?;
    let u = e.core.create_user("U")?;
    for id in ["../../keys/nas", "p_../../x", "p_ABCDEFGHIJKLMNOPQRSTUVWXYZ", "p_short", "a_aaaaaaaaaaaaaaaaaaaaaaaaaa"]
    {
        assert!(matches!(e.core.upload_state(&u.id, id), Err(CoreError::NotFound)), "{id}");
        assert!(matches!(e.core.complete_upload(&u.id, id), Err(CoreError::NotFound)), "{id}");
        assert!(matches!(e.core.thumbnail(&u.id, id, ThumbSize::Small), Err(CoreError::NotFound)), "{id}");
    }
    assert!(matches!(e.core.begin_upload("../etc", &req(b"x")), Err(CoreError::NotFound)));
    assert!(is_valid_id("p", "p_abcdefghijklmnopqrstuvwxyz"));
    assert!(!is_valid_id("p", "p_abcdefghijklmnopqrstuvwxy1"));
    assert!(!is_valid_id("p", "a_abcdefghijklmnopqrstuvwxyz"));
    Ok(())
}

#[test]
fn same_hash_with_different_size_restarts() -> TestResult {
    let e = env()?;
    let u = e.core.create_user("U")?;
    let data = b"0123456789";
    let (first, _) = started(e.core.begin_upload(&u.id, &req(data))?)?;
    let state = e.core.upload_state(&u.id, &first)?;
    send(&state, b"01234")?;
    let lying = UploadRequest { size: 99, ..req(data) };
    let (second, offset) = started(e.core.begin_upload(&u.id, &lying)?)?;
    assert_ne!(first, second);
    assert_eq!(offset, 0);
    assert!(!state.part_path.exists());
    Ok(())
}

#[test]
fn thumbnails_are_checked_but_never_decoded() -> TestResult {
    let e = env()?;
    let u = e.core.create_user("U")?;
    let other = e.core.create_user("O")?;
    let data = b"photo";
    let (id, _) = started(e.core.begin_upload(&u.id, &req(data))?)?;
    send(&e.core.upload_state(&u.id, &id)?, data)?;
    let asset = e.core.complete_upload(&u.id, &id)?;

    assert_eq!(e.core.thumbnail(&u.id, &asset, ThumbSize::Small)?, None);
    let jpeg = [&[0xFF, 0xD8, 0xFF, 0xE0][..], &[0u8; 100]].concat();
    e.core.put_thumbnail(&u.id, &asset, ThumbSize::Small, &jpeg)?;
    assert_eq!(e.core.thumbnail(&u.id, &asset, ThumbSize::Small)?, Some(jpeg.clone()));
    assert_eq!(e.core.thumbnail(&u.id, &asset, ThumbSize::Medium)?, None);

    let png = [0x89, b'P', b'N', b'G', 0, 0];
    assert!(matches!(e.core.put_thumbnail(&u.id, &asset, ThumbSize::Medium, &png), Err(CoreError::BadThumbnail)));
    let big = [&[0xFF, 0xD8, 0xFF][..], &vec![0u8; MAX_THUMBNAIL_SIZE]].concat();
    assert!(matches!(e.core.put_thumbnail(&u.id, &asset, ThumbSize::Medium, &big), Err(CoreError::TooLarge)));
    // Another user can neither read nor write this asset's thumbnails.
    assert!(matches!(e.core.thumbnail(&other.id, &asset, ThumbSize::Small), Err(CoreError::NotFound)));
    assert!(matches!(e.core.put_thumbnail(&other.id, &asset, ThumbSize::Small, &jpeg), Err(CoreError::NotFound)));
    assert!(matches!(ThumbSize::parse("xl"), Err(CoreError::NotFound)));
    assert_eq!(ThumbSize::parse("m")?, ThumbSize::Medium);
    Ok(())
}

#[test]
fn stale_uploads_are_purged_after_seven_days() -> TestResult {
    let e = env()?;
    let u = e.core.create_user("U")?;
    let (old, _) = started(e.core.begin_upload(&u.id, &req(b"old"))?)?;
    let old_state = e.core.upload_state(&u.id, &old)?;
    send(&old_state, b"o")?;
    e.clock.advance(UPLOAD_TTL_SECS - 10);
    let (fresh, _) = started(e.core.begin_upload(&u.id, &req(b"fresh"))?)?;
    assert_eq!(e.core.purge_stale_uploads()?, 0);
    e.clock.advance(10);
    assert_eq!(e.core.purge_stale_uploads()?, 1);
    assert!(!old_state.part_path.exists());
    assert!(matches!(e.core.upload_state(&u.id, &old), Err(CoreError::NotFound)));
    assert!(e.core.upload_state(&u.id, &fresh).is_ok());
    Ok(())
}

#[test]
fn storage_must_be_configured() -> TestResult {
    let e = env()?;
    let core = Core::open_in_memory(PhoneCa::generate()?, Fingerprint([5; 32]), e.clock.clone())?;
    let u = core.create_user("U")?;
    assert!(matches!(core.begin_upload(&u.id, &req(b"x")), Err(CoreError::NoStorage)));
    assert!(e.dir.path().exists());
    Ok(())
}

#[test]
fn kinds_round_trip() -> TestResult {
    for k in [AssetKind::Photo, AssetKind::Video] {
        assert_eq!(AssetKind::parse(k.as_str())?, k);
    }
    for e in [
        CoreError::InvalidInput("x"),
        CoreError::TooLarge,
        CoreError::HashMismatch,
        CoreError::Incomplete,
        CoreError::BadThumbnail,
        CoreError::NoStorage,
    ] {
        assert!(!e.to_string().is_empty());
    }
    Ok(())
}

#[test]
fn defensive_paths_are_covered() -> TestResult {
    let e = env()?;
    let u = e.core.create_user("U")?;
    // thumb_path refuses ids it didn't make, even if a caller skipped asset().
    assert!(matches!(e.core.thumb_path(&u.id, "../x", ThumbSize::Small), Err(CoreError::NotFound)));

    // complete_upload when an identical asset appeared meanwhile: reuse it, drop the part.
    let data = b"raced";
    let (id, _) = started(e.core.begin_upload(&u.id, &req(data))?)?;
    let state = e.core.upload_state(&u.id, &id)?;
    send(&state, data)?;
    e.core.db()?.execute(
        "INSERT INTO assets (id, user_id, sha256, size, kind, filename, created_at) VALUES ('a_aaaaaaaaaaaaaaaaaaaaaaaaaa', ?1, ?2, 5, 'photo', 'x', 0)",
        params![u.id, secret::sha256(data).to_vec()],
    )?;
    assert_eq!(e.core.complete_upload(&u.id, &id)?, "a_aaaaaaaaaaaaaaaaaaaaaaaaaa");
    assert!(!state.part_path.exists());

    // A thumbnail path that can't be read as a file is an error, not "missing".
    let thumb = e.core.thumb_path(&u.id, "a_aaaaaaaaaaaaaaaaaaaaaaaaaa", ThumbSize::Small)?;
    fs::create_dir_all(&thumb)?;
    assert!(matches!(e.core.thumbnail(&u.id, "a_aaaaaaaaaaaaaaaaaaaaaaaaaa", ThumbSize::Small), Err(CoreError::Io(_))));
    Ok(())
}

fn store(e: &Env, user: &str, data: &[u8], taken_at: Option<i64>) -> Result<String, Box<dyn std::error::Error>> {
    let r = UploadRequest { taken_at, ..req(data) };
    let (id, _) = started(e.core.begin_upload(user, &r)?)?;
    send(&e.core.upload_state(user, &id)?, data)?;
    Ok(e.core.complete_upload(user, &id)?)
}

#[test]
fn library_pages_newest_first_and_hides_trash() -> TestResult {
    let e = env()?;
    let u = e.core.create_user("U")?;
    let other = e.core.create_user("O")?;
    let mut ids = Vec::new();
    for i in 0..7u8 {
        ids.push(store(&e, &u.id, &[i; 3], Some(1_700_000_000 + i64::from(i)))?);
    }
    let undated = store(&e, &u.id, b"no date", None)?; // sorts by upload time, which is newer
    store(&e, &other.id, b"someone else's", None)?;
    e.core.trash_asset(&u.id, &ids[6])?;

    let mut seen = Vec::new();
    let mut cursor = None;
    loop {
        let page = e.core.list_assets(&u.id, cursor.as_deref(), 3)?;
        assert!(page.assets.len() <= 3);
        seen.extend(page.assets.iter().map(|a| a.id.clone()));
        match page.next_cursor {
            Some(c) => cursor = Some(c),
            None => break,
        }
    }
    let mut want = vec![undated];
    want.extend(ids[..6].iter().rev().cloned());
    assert_eq!(seen, want);

    for bad in ["nope", "x:a_aaaaaaaaaaaaaaaaaaaaaaaaaa", "5:../x"] {
        assert!(matches!(e.core.list_assets(&u.id, Some(bad), 10), Err(CoreError::InvalidInput(_))), "{bad}");
    }
    assert_eq!(e.core.list_assets(&u.id, None, 0)?.assets.len(), 1);
    Ok(())
}

#[test]
fn trash_restore_and_purge_with_tombstones() -> TestResult {
    let e = env()?;
    let u = e.core.create_user("U")?;
    let other = e.core.create_user("O")?;
    let a = store(&e, &u.id, b"keep me", None)?;
    let b = store(&e, &u.id, b"delete me", None)?;
    let jpeg = [0xFF, 0xD8, 0xFF, 0x00];
    e.core.put_thumbnail(&u.id, &b, ThumbSize::Small, &jpeg)?;

    e.core.trash_asset(&u.id, &a)?;
    e.core.trash_asset(&u.id, &a)?; // twice is fine
    e.core.trash_asset(&u.id, &b)?;
    assert!(matches!(e.core.trash_asset(&other.id, &a), Err(CoreError::NotFound)));
    assert_eq!(e.core.list_trash(&u.id)?.len(), 2);
    // Trashed items still count as duplicates, so phones don't send them again.
    assert!(matches!(e.core.begin_upload(&u.id, &req(b"delete me"))?, BeginUpload::Duplicate { .. }));

    e.core.restore_asset(&u.id, &a)?;
    assert!(matches!(e.core.restore_asset(&u.id, &a), Err(CoreError::NotFound)));
    assert!(matches!(e.core.restore_asset(&other.id, &b), Err(CoreError::NotFound)));

    // Purging someone else's or untrashed ids does nothing.
    assert_eq!(e.core.purge(&other.id, &PurgeTarget::Ids(vec![b.clone()]))?, 0);
    assert_eq!(e.core.purge(&u.id, &PurgeTarget::Ids(vec![a.clone()]))?, 0);
    let asset_b = e.core.asset(&u.id, &b)?;
    let path_b = e.core.asset_path(&asset_b)?;
    assert_eq!(e.core.purge(&u.id, &PurgeTarget::Ids(vec![b.clone()]))?, 1);
    assert!(!path_b.exists());
    assert!(!e.core.thumb_path(&u.id, &b, ThumbSize::Small)?.exists());
    assert!(matches!(e.core.asset(&u.id, &b), Err(CoreError::NotFound)));
    // The hash-only record stops the phone from sending it again...
    assert_eq!(e.core.begin_upload(&u.id, &req(b"delete me"))?, BeginUpload::Deleted);
    // ...but only for this person.
    assert!(matches!(e.core.begin_upload(&other.id, &req(b"delete me"))?, BeginUpload::Started { .. }));
    assert!(e.core.asset(&u.id, &a).is_ok());
    assert!(e.core.audit_log(20)?.iter().any(|x| x.event == "asset_purged" && x.detail == b));
    Ok(())
}

#[test]
fn trash_empties_itself_after_thirty_days_and_not_before() -> TestResult {
    let e = env()?;
    let u = e.core.create_user("U")?;
    let a = store(&e, &u.id, b"old", None)?;
    e.core.trash_asset(&u.id, &a)?;
    e.clock.advance(TRASH_RETENTION_SECS - 1);
    assert_eq!(e.core.purge_expired_trash()?, 0);
    let b = store(&e, &u.id, b"new", None)?;
    e.core.trash_asset(&u.id, &b)?;
    e.clock.advance(1);
    assert_eq!(e.core.purge_expired_trash()?, 1);
    assert!(matches!(e.core.asset(&u.id, &a), Err(CoreError::NotFound)));
    assert!(e.core.asset(&u.id, &b).is_ok());
    assert!(e.core.audit_log(5)?.iter().any(|x| x.event == "asset_expired"));
    assert_eq!(e.core.purge(&u.id, &PurgeTarget::All)?, 1);
    Ok(())
}
