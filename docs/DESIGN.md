# Lanroll: Design

Status: draft. This document is the spec. Change it in the same PR as any change in behavior.

Related documents:
- [`ARCHITECTURE.md`](ARCHITECTURE.md): code layout, components and libraries
- [`PROTOCOL.md`](PROTOCOL.md): the API between phone and NAS
- [`NAS_ADAPTERS.md`](NAS_ADAPTERS.md): how support for each NAS brand is plugged in
- [`MOBILE.md`](MOBILE.md): iPhone and Android app design
- [`THREAT_MODEL.md`](THREAT_MODEL.md): who we defend against
- [`adr/`](adr/): the record of each design decision and why it was made

## Goals
1. When the phone joins the home network, new photos and videos sync to the NAS automatically.
2. Only the app on a paired phone can reach the photos. The internet can't, other devices on the home network can't, and the NAS's file shares can't.
3. Several phones can be paired. A **replacement phone after a loss** gets the full library back.
4. From the app you can browse, download/restore and delete NAS photos.
5. Only standard, proven cryptography is used.
6. **Runs on any NAS.** Brand-specific support lives in separate adapter modules that anyone can contribute.
7. **iPhone and Android** are both supported from the start.

## Non-goals
- Gallery features (search, face recognition, albums, sharing). Use Immich or Ente for those.
- Access from the internet (a possible optional WireGuard mode is listed under open decisions).
- Deleting a photo on the phone also deleting it on the NAS. The NAS is the backup.

## Decisions so far
| Topic | Decision | Record |
|---|---|---|
| Server language | Rust | [ADR-0001](adr/0001-rust-server.md) |
| Phone apps | Native Swift (iOS) and Kotlin (Android), with shared logic in Kotlin Multiplatform | [ADR-0002](adr/0002-native-apps-with-kmp.md) |
| NAS support | One adapter module per NAS brand, behind a shared interface, with required conformance tests | [ADR-0003](adr/0003-nas-adapter-modules.md) |
| License | MPL-2.0 | [ADR-0004](adr/0004-mpl-license.md) |
| Phone keys | Two hardware keys per phone: a **connection key** and an **approval key** | [ADR-0005](adr/0005-two-device-keys.md) |

## Components
| Component | Runs on | Job |
|---|---|---|
| `server` | NAS (native package or Docker) | TLS endpoint, list of paired phones, photo store, trash, admin page |
| NAS adapter | Inside `server` | Everything specific to one NAS brand: detection, storage locations, service account, share checks, admin login, packaging |
| `app/ios`, `app/android` | Phones | Hardware keys, photo watcher, upload, browse, restore, delete |
| `app/shared` | Both apps (Kotlin Multiplatform) | Protocol client, sync engine, recovery-sheet format |
| Admin page | Served by `server`, home network only, behind the NAS's own admin login | Make pairing QR codes, list or revoke phones, clear recovery lockouts |

## Who gets access
| Who / what | Access |
|---|---|
| Paired phone (app) | Upload, browse, download. Deleting, purging, approving new phones and revoking phones also need the approval key (Face ID / fingerprint). |
| Unpaired phone with a valid pairing QR code, approval from a paired phone, or the recovery sheet | Pairing/recovery endpoints only, then full access once paired |
| Other devices on the home network | Rejected during the TLS handshake |
| Internet | Can't reach the server at all |
| NAS file shares | No access (photo store kept out of shares, permissions `0700`; checked by the adapter) |

## Cryptography
| Purpose | Choice |
|---|---|
| Transport | TLS 1.3 only, mutual authentication (rustls) |
| NAS identity | ECDSA P-256 key made on the NAS at first start; self-signed certificate; phones pin its SHA-256 fingerprint |
| Phone certificates | Issued by a small certificate authority on the NAS that only signs paired phones' connection keys |
| Phone **connection key** | ECDSA P-256 in Secure Enclave / StrongBox, non-exportable, tied to this device, usable after first unlock (so background sync works) |
| Phone **approval key** | ECDSA P-256 in Secure Enclave / StrongBox, non-exportable, **needs Face ID / fingerprint / passcode for every use** |
| Pairing secret | 128-bit value from a CSPRNG, single use, expires after 5 minutes |
| Recovery secret | 128-bit value from a CSPRNG, stored as an Argon2id hash, single use |
| Content IDs | SHA-256 of the file's bytes |

P-256 is used because it's the only curve the Secure Enclave supports.

## Pairing a phone
Each way gives the phone **fresh** hardware keys. Keys never move between phones. Exact messages are in [`PROTOCOL.md`](PROTOCOL.md).

### A. QR code from the admin page (first phone, or last resort)
1. The owner signs in to the admin page with the NAS's own admin login (provided by the adapter) and clicks "Pair phone".
2. The page shows a QR code: `{nas_addr, nas_fpr, pairing_secret, expiry}`.
3. The app scans it, pins `nas_fpr`, makes both keys and calls `POST /v1/pair`.
4. The server checks the secret (constant time, single use, not expired), adds the phone to the paired list and returns a client certificate for its connection key.

### B. Approval from a paired phone
1. The new phone calls `POST /v1/pair/request` and shows a 6-digit code.
2. The paired phone shows the waiting request with the same code. The user checks the codes match and approves. The approval is signed with the approval key, so it needs Face ID / fingerprint.
3. The new phone collects its certificate with `GET /v1/pair/status`.

### C. Recovery sheet (lost phone)
Made at first setup, and again after every recovery:
- A QR code plus a written code: `{nas_fpr, recovery_secret}`, the secret shown as 12 groups of 4 Base32 characters.
- The server stores `argon2id(recovery_secret)` only.

Flow (must be on the home network):
1. App → "Recover" → scan or type the sheet. The app pins `nas_fpr` and makes its keys.
2. `POST /v1/recover`.
3. The server checks the secret and then:
   - pairs the new phone,
   - **revokes the other phones** the user picks (all of them by default),
   - notifies any phones still paired and writes an audit log entry,
   - cancels the old secret and returns a **new recovery sheet** for the user to print or save.
4. The app offers **"Restore all to this phone"**: download the library, or chosen albums or date ranges, into the camera roll, skipping files already there by SHA-256.

Abuse limits: 5 attempts per hour per source, then a lockout that only the admin page can clear. Only accepted from home-network addresses.

If the sheet is lost too, use way A.

## Endpoints without client authentication
Only these accept TLS connections without a client certificate: `POST /v1/pair`, `POST /v1/pair/request`, `GET /v1/pair/status`, `POST /v1/recover`. Everything else needs mTLS with a certificate whose key is on the paired list.

## Detecting home and syncing
- Trigger: on the home Wi-Fi **and** a successful TLS handshake with the pinned NAS key.
- iOS: arriving-home location alerts, `PHPhotoLibraryChangeObserver` and `BGProcessingTask`. Best effort, usually within minutes.
- Android: `WorkManager` with network constraints, plus a `MediaStore` content observer.
- Upload: chunked and resumable. The server de-duplicates by SHA-256 and checks the hash before committing. Originals are stored byte for byte (HEIC, RAW, Live Photo pairs, video).

## Deleting
- `DELETE /v1/assets/{id}` needs an approval signature (Face ID / fingerprint on the phone) and moves the file to trash.
- Trash is purged automatically after 30 days. `POST /v1/trash/purge` needs its own approval signature.
- No endpoint deletes for good in one step.

## Revoking phones
Any paired phone (with an approval signature) or the admin page can revoke a phone. A revoked phone is rejected at its next TLS handshake, and its open connections are closed.

## NAS support
Brand-specific behavior lives only in adapters. The core server must not contain brand-specific code. See [`NAS_ADAPTERS.md`](NAS_ADAPTERS.md). The `generic` adapter (Docker or systemd on any Linux) is the fallback and ships first.

## Open decisions
- [x] Server language: Rust ([ADR-0001](adr/0001-rust-server.md))
- [x] Mobile platforms: iOS and Android ([ADR-0002](adr/0002-native-apps-with-kmp.md))
- [x] Supported NAS platforms: all, through adapters ([ADR-0003](adr/0003-nas-adapter-modules.md))
- [ ] Single user vs. multiple users with separate libraries
- [ ] Optional WireGuard mode for syncing away from home
- [ ] Thumbnails: generated on the NAS, or on the phone at upload time
