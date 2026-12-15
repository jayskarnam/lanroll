# NAS Syncer: Design

Status: draft. This document is the spec. Change it in the same PR as any change in behavior.

## Goals
1. When the phone joins the home network, new photos and videos sync to the NAS automatically.
2. Only the app on a paired phone can reach the photos. The internet can't, other devices on the home network can't, and the NAS's file shares can't.
3. Several phones can be paired. A **replacement phone after a loss** gets the full library back.
4. From the app you can browse, download/restore and delete NAS photos.
5. Only standard, proven cryptography is used.

## Non-goals
- Gallery features (search, face recognition, albums, sharing). Use Immich or Ente for those.
- Access from the internet (a possible optional WireGuard mode is listed under open decisions).
- Deleting a photo on the phone also deleting it on the NAS. The NAS is the backup.

## Components
| Component | Runs on | Job |
|---|---|---|
| `server` | NAS, in Docker | TLS endpoint, list of paired phones, photo store, trash, admin page |
| `app` | iOS / Android | Hardware keys, photo watcher, upload, browse, restore, delete |
| Admin page | Served by `server`, home network only, behind the NAS admin login | Make pairing QR codes, list or revoke phones, clear recovery lockouts |

## Who gets access
| Who / what | Access |
|---|---|
| Paired phone (app) | Upload, browse, download, delete (moves to trash) |
| Unpaired phone with a valid pairing QR code, approval from a paired phone, or the recovery sheet | Pairing/recovery endpoints only, then full access once paired |
| Other devices on the home network | Rejected during the TLS handshake |
| Internet | Can't reach the server at all |
| NAS file shares | No access (photo store kept out of shares, permissions `0700`) |

## Cryptography
| Purpose | Choice |
|---|---|
| Transport | TLS 1.3 only, mutual authentication |
| NAS identity | ECDSA P-256 key made on the NAS at first start; self-signed certificate; phones pin its SHA-256 fingerprint |
| Phone identity | ECDSA P-256 key in the Secure Enclave or StrongBox, non-exportable, needs user presence |
| Pairing secret | 128-bit value from a CSPRNG, single use, expires after 5 minutes |
| Recovery secret | 128-bit value from a CSPRNG, stored as an Argon2id hash, single use |
| Content IDs | SHA-256 of the file's bytes |

P-256 is used because it's the only curve the Secure Enclave supports.

## Pairing a phone
Each way gives the phone a **fresh** hardware key. Keys never move between phones.

### A. QR code from the admin page (first phone, or last resort)
1. The owner signs in to the admin page and clicks "Pair phone".
2. The page shows a QR code: `{nas_addr, nas_fpr, pairing_secret, expiry}`.
3. The app scans it, pins `nas_fpr`, makes its key and calls `POST /pair` with `{pairing_secret, device_pubkey, device_name}` over TLS (server authenticated, no client certificate yet).
4. The server checks the secret (constant time, single use, not expired), adds the key to the paired list and returns a client certificate for it.

### B. Approval from a paired phone
1. The new phone shows "Request access" with a 6-digit code. It calls `POST /pair/request`.
2. The paired phone shows the waiting request with the same code. The user checks the codes match and approves with Face ID or fingerprint (`POST /pair/approve`, sent over mTLS).
3. The new phone's key is added to the list.

### C. Recovery sheet (lost phone)
Made at first setup, and again after every recovery:
- A QR code plus a written code: `{nas_fpr, recovery_secret}`, the secret shown as 12 groups of 4 Base32 characters.
- The server stores `argon2id(recovery_secret)` only.

Flow (must be on the home network):
1. App → "Recover" → scan or type the sheet. The app pins `nas_fpr` and makes its key.
2. `POST /recover` with `{recovery_secret, device_pubkey, device_name}`.
3. The server checks the secret and then:
   - pairs the new phone,
   - **revokes the other phones** the user picks (all of them by default),
   - notifies any phones still paired and writes an audit log entry,
   - cancels the old secret and returns a **new recovery sheet** for the user to print or save.
4. The app offers **"Restore all to this phone"**: download the library, or chosen albums or date ranges, into the camera roll, skipping files already there by SHA-256.

Abuse limits: 5 attempts per hour per source, then a lockout that only the admin page can clear. Only accepted from home-network addresses.

If the sheet is lost too, use way A.

## Endpoints without client authentication
Only these accept TLS connections without a client certificate: `POST /pair`, `POST /pair/request`, `GET /pair/status`, `POST /recover`. Everything else needs mTLS with a key on the paired list.

## Detecting home and syncing
- Trigger: on the home Wi-Fi **and** a successful TLS handshake with the pinned NAS key.
- iOS: arriving-home location alerts, `PHPhotoLibraryChangeObserver` and `BGProcessingTask`. Best effort, usually within minutes.
- Android: `WorkManager` with network constraints, plus a `MediaStore` content observer.
- Upload: chunked and resumable. The server de-duplicates by SHA-256. Originals are stored byte for byte (HEIC, RAW, Live Photo pairs, video).

## Deleting
- `DELETE /assets/{id}` needs a fresh user-presence check on the phone (the key is used under Face ID or fingerprint) and moves the file to trash.
- Trash is purged after 30 days. `POST /trash/purge` needs a second confirmation.
- No endpoint deletes for good in one step.

## Revoking phones
Any paired phone or the admin page can revoke a phone. The revoked key is rejected at the next TLS handshake, and open sessions are closed.

## Open decisions
- [ ] Mobile platform(s) for the first release
- [ ] Server language/stack (candidates: Go, Rust)
- [ ] Single user vs. multiple users
- [ ] Optional WireGuard mode for syncing away from home
- [ ] Supported NAS platforms (Synology, QNAP, TrueNAS, Unraid, generic Linux)
