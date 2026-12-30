# Lanroll: Design

Status: draft. This document is the spec. Change it in the same PR as any change in behavior.

Related documents:
- [`ARCHITECTURE.md`](ARCHITECTURE.md): code layout, components and libraries
- [`PROTOCOL.md`](PROTOCOL.md): the API between phone and NAS
- [`NAS_ADAPTERS.md`](NAS_ADAPTERS.md): how support for each NAS brand is plugged in
- [`MOBILE.md`](MOBILE.md): iPhone and Android app design
- [`THREAT_MODEL.md`](THREAT_MODEL.md): who we defend against
- [`TESTING.md`](TESTING.md): test levels, required security tests, 95% coverage rule
- [`adr/`](adr/): the record of each design decision and why it was made

## Goals
1. When the phone joins the home network, new photos and videos sync to the NAS automatically.
2. Only the app on a paired phone can reach the photos. The internet can't, other devices on the home network can't, and the NAS's file shares can't.
3. Several phones can be paired. A **replacement phone after a loss** gets the full library back.
4. From the app you can browse, download/restore and delete NAS photos.
5. Only standard, proven cryptography is used.
6. **Several people can share one NAS**, each with a private library and their own keys.
7. **Runs on any NAS.** Brand-specific support lives in separate adapter modules that anyone can contribute.
8. **iPhone and Android** are both supported.

## Non-goals
- Gallery features (search, face recognition, albums, sharing). Use Immich or Ente for those.
- Access from the internet or any remote access, including WireGuard ([ADR-0007](adr/0007-home-network-only.md)).
- Decoding images or video on the NAS ([ADR-0008](adr/0008-phone-made-thumbnails.md)).
- Sharing albums between users (for now).
- Deleting a photo on the phone also deleting it on the NAS. The NAS is the backup.

## Decisions so far
| Topic | Decision | Record |
|---|---|---|
| Server language | Rust | [ADR-0001](adr/0001-rust-server.md) |
| Phone apps | Native Swift (iOS) and Kotlin (Android), with shared logic in Kotlin Multiplatform | [ADR-0002](adr/0002-native-apps-with-kmp.md) |
| NAS support | One adapter module per NAS brand, behind a shared interface, with required conformance tests | [ADR-0003](adr/0003-nas-adapter-modules.md) |
| License | MPL-2.0 | [ADR-0004](adr/0004-mpl-license.md) |
| Phone keys | Two hardware keys per phone: a **connection key** and an **approval key** | [ADR-0005](adr/0005-two-device-keys.md) |
| Users | Several people per NAS; one user per phone; private libraries | [ADR-0006](adr/0006-multi-user.md) |
| Remote access | None. Home network only | [ADR-0007](adr/0007-home-network-only.md) |
| Thumbnails | Made on the phone; the NAS stores them as opaque bytes | [ADR-0008](adr/0008-phone-made-thumbnails.md) |
| Crypto library | aws-lc-rs; post-quantum hybrid key exchange | [ADR-0009](adr/0009-aws-lc-rs-post-quantum.md) |
| App and NAS versions | The NAS lists its API versions and optional features; the app adapts or says what to update | [ADR-0010](adr/0010-nas-info.md) |
| Testing | ≥ 95% line coverage, enforced in CI; named security tests | [`TESTING.md`](TESTING.md) |

## Components
| Component | Runs on | Job |
|---|---|---|
| `server` | NAS (native package or Docker) | TLS endpoint, list of paired phones, photo store, trash, admin page |
| NAS adapter | Inside `server` | Everything specific to one NAS brand: detection, storage locations, service account, share checks, admin login, packaging |
| `app/ios`, `app/android` | Phones | Hardware keys, photo watcher, upload, browse, restore, delete |
| `app/shared` | Both apps (Kotlin Multiplatform) | Protocol client, sync engine, recovery-sheet format |
| Admin page | Served by `server`, home network only, behind the NAS's own admin login | Add or remove people, make first-pairing QR codes, list or revoke phones, clear recovery lockouts. **Can't view photos.** |

## Who gets access
| Who / what | Access |
|---|---|
| Paired phone (app) | Upload, browse, download **its own user's library only**. Deleting, purging, approving new phones and revoking phones also need the approval key (Face ID / fingerprint). |
| Unpaired phone with a valid pairing QR code, approval from one of the same user's phones, or that user's recovery sheet | Pairing/recovery endpoints only, then full access once paired |
| Other devices on the home network | Rejected during the TLS handshake |
| Internet | Can't reach the server at all |
| Other users' phones | No access to this user's library, phones or recovery |
| NAS admin (admin page) | Manage people and phones; no access to photos |
| NAS file shares | No access (photo store kept out of shares, permissions `0700`; checked by the adapter) |

## Cryptography
| Purpose | Choice |
|---|---|
| Transport | TLS 1.3 only, mutual authentication (rustls, aws-lc-rs); post-quantum hybrid key exchange X25519MLKEM768 preferred ([ADR-0009](adr/0009-aws-lc-rs-post-quantum.md)) |
| NAS identity | ECDSA P-256 key made on the NAS at first start; self-signed certificate; phones pin the SHA-256 of its public key |
| Phone certificates | Issued by a small certificate authority on the NAS that only signs paired phones' connection keys |
| Phone **connection key** | ECDSA P-256 in Secure Enclave / StrongBox, non-exportable, tied to this device, usable after first unlock (so background sync works) |
| Phone **approval key** | ECDSA P-256 in Secure Enclave / StrongBox, non-exportable, **needs Face ID / fingerprint / passcode for every use** |
| Pairing secret | 128-bit value from a CSPRNG, single use, expires after 5 minutes |
| Recovery secret | 160-bit value from a CSPRNG, stored as an Argon2id hash, single use |
| Content IDs | SHA-256 of the file's bytes |

P-256 is used because it's the only curve the Secure Enclave supports.

## Users
See [ADR-0006](adr/0006-multi-user.md).
- Each phone belongs to exactly one user; a user can have several phones.
- Each user has a private library, their own list of phones and their own recovery sheet.
- The admin adds a person on the admin page, which makes that person's first-pairing QR code.
- Removing a person revokes all their phones. Their library stays until the admin deletes it separately, with a confirmation.
- Duplicate detection is per user and never reveals anything about other users' files.

## Pairing a phone
Each way gives the phone **fresh** hardware keys. Keys never move between phones. Exact messages are in [`PROTOCOL.md`](PROTOCOL.md).

### A. QR code from the admin page (first phone, or last resort)
1. The owner signs in to the admin page with the NAS's own admin login (provided by the adapter), picks or adds a person, and clicks "Pair phone".
2. The page shows a QR code: `{nas_addr, nas_fpr, pairing_secret, expiry}`. The secret is tied to that person.
3. The app scans it, pins `nas_fpr`, makes both keys and calls `POST /v1/pair`.
4. The server checks the secret (constant time, single use, not expired), adds the phone to that person's paired list and returns a client certificate for its connection key. If it's the person's first phone, it also returns their recovery sheet.

### B. Approval from a paired phone
1. The new phone calls `POST /v1/pair/request` and shows a 6-digit code. The request expires after 5 minutes.
2. One of the user's paired phones (`GET /v1/pair/requests`) shows the waiting request with the same code. The user checks the codes match and approves. The approval is signed with the approval key, so it needs Face ID / fingerprint. The new phone joins the approver's person, so a phone can only add phones to its own person. Any paired phone can also deny the request.
3. The new phone collects its certificate with `GET /v1/pair/status`, which hands it out once.

### C. Recovery sheet (lost phone)
Made at first setup, and again after every recovery:
- A QR code plus a written code: `{nas_fpr, recovery_secret}`, the secret shown as 8 groups of 4 Base32 characters.
- The server stores `argon2id(recovery_secret)` only.

Flow (must be on the home network):
1. App → "Recover" → scan or type the sheet. The app pins `nas_fpr` and makes its keys.
2. `POST /v1/recover/check` shows whose sheet it is and lists that person's phones, so the user can tick any to keep (none by default).
3. `POST /v1/recover`.
4. The server checks the secret and then:
   - pairs the new phone,
   - **revokes that user's other phones** the user picks (all of them by default); other users are never affected,
   - writes an audit log entry, which phones still paired see through `GET /v1/activity`,
   - cancels the old secret and returns a **new recovery sheet** for the user to print or save.
5. The app offers **"Restore all to this phone"**: download the library, or chosen albums or date ranges, into the camera roll, skipping files already there by SHA-256.

Abuse limits: 5 attempts per hour per source, then a lockout that only the admin page can clear. Only accepted from home-network addresses.

If the sheet is lost too, use way A.

## Thumbnails
See [ADR-0008](adr/0008-phone-made-thumbnails.md). The phone makes small (≈256 px) and medium (≈1024 px) JPEG thumbnails and uploads them. The server stores them as opaque bytes after checking only the size (≤ 512 KB) and the JPEG header bytes. It never decodes images or video. A missing thumbnail is regenerated by the app from the original.

## Endpoints without client authentication
The admin API runs on its **own port** with the NAS admin login instead of client certificates (see [`PROTOCOL.md`](PROTOCOL.md#admin-api)). On the phone port, only these accept TLS connections without a client certificate: `POST /v1/pair`, `POST /v1/pair/request`, `GET /v1/pair/status`, `POST /v1/recover/check`, `POST /v1/recover`. On the admin port, the static admin page files (`/admin`, `/admin/app.js`, `/admin/app.css`) are served without the login because they hold no data. Everything else needs mTLS with a certificate whose key is on the paired list.

## Detecting home and syncing
- Trigger: on the home Wi-Fi **and** a successful TLS handshake with the pinned NAS key.
- iOS: arriving-home location alerts, `PHPhotoLibraryChangeObserver` and `BGProcessingTask`. Best effort, usually within minutes.
- Android: `WorkManager` with network constraints, plus a `MediaStore` content observer.
- Upload: chunked and resumable. The server de-duplicates by SHA-256 **per user** and checks the hash before committing; a mismatch discards the upload. Originals are stored byte for byte (HEIC, RAW, Live Photo pairs, video), content-addressed and written once. Unfinished uploads are discarded after 7 days.
- Items in the Trash still count as duplicates, so a photo deleted on the NAS isn't uploaded again from a phone that still has it. When the Trash is purged, the server keeps a hash-only record for the same reason (M3).

## Deleting
- `DELETE /v1/assets/{id}` needs an approval signature (Face ID / fingerprint on the phone) and moves the file to trash.
- Trash is purged automatically after 30 days (checked at start-up and hourly). `POST /v1/trash/purge` needs its own approval signature.
- After a purge, only the file's SHA-256 is kept (per user), so phones that still have the photo don't upload it again.
- No endpoint deletes for good in one step.

## Revoking phones
Any paired phone (with an approval signature) or the admin page can revoke a phone. A revoked phone is rejected at its next TLS handshake, and its open connections are closed.

## NAS support
Brand-specific behavior lives only in adapters. The core server must not contain brand-specific code. See [`NAS_ADAPTERS.md`](NAS_ADAPTERS.md). The `generic` adapter (Docker or systemd on any Linux) is the fallback and ships first.

## Open decisions
- [x] Server language: Rust ([ADR-0001](adr/0001-rust-server.md))
- [x] Mobile platforms: iOS and Android ([ADR-0002](adr/0002-native-apps-with-kmp.md))
- [x] Supported NAS platforms: all, through adapters ([ADR-0003](adr/0003-nas-adapter-modules.md))
- [x] Users: several per NAS, private libraries ([ADR-0006](adr/0006-multi-user.md))
- [x] Remote access: none ([ADR-0007](adr/0007-home-network-only.md))
- [x] Thumbnails: made on the phone ([ADR-0008](adr/0008-phone-made-thumbnails.md))
- [ ] Sharing albums between users (deferred)
