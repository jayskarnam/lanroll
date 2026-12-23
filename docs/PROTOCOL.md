# Protocol

The HTTP API between the phone apps and the NAS server. Version 1, under `/v1/`. JSON bodies unless stated otherwise.

> Status: draft. Field names may change until M1 ships. Behavior is defined in [`DESIGN.md`](DESIGN.md).

## Transport
- HTTPS over **TLS 1.3 only**, home network only. The key exchange prefers the post-quantum hybrid **X25519MLKEM768** and falls back to X25519 ([ADR-0009](adr/0009-aws-lc-rs-post-quantum.md)).
- **Phone port** (default `8443`): this API. **Admin port** (default `8444`): the [admin API](#admin-api), same NAS certificate, no client certificates.
- The phone pins the **SHA-256 of the NAS certificate's public key** (SubjectPublicKeyInfo), shown as 64 hex characters. Pinning the key rather than the certificate lets the certificate be renewed without re-pairing.
- Connections from outside the home networks are closed before the TLS handshake. A client certificate from a revoked phone fails the handshake.
- **Client certificate required** on every endpoint except the five marked 🔓.
- Every authenticated request acts **only on the calling phone's user**. IDs belonging to another user behave exactly like IDs that don't exist (`404 not_found`).

## Approval signatures
Some requests also need a signature from the phone's **approval key** (Face ID / fingerprint). They're marked ✋.

1. `POST /v1/approval/nonce` → `{ "nonce": "<base64, 32 bytes>", "expires_in": 60 }`. The nonce belongs to the phone that asked for it.
2. The phone signs this exact text with its approval key (ECDSA P-256, SHA-256):
   ```
   lanroll-approval-v1\n<METHOD>\n<PATH>\n<hex sha256 of body>\n<nonce>
   ```
3. It sends the request with the header `Lanroll-Approval: <base64 DER signature>` and `Lanroll-Nonce: <nonce>`. `<PATH>` is the path plus query string exactly as sent; `<hex sha256 of body>` is of the empty string when there's no body.

The server checks the signature against the approval key on file for the calling phone, uses each nonce once (even when the signature is wrong), and rejects nonces older than 60 seconds. Missing headers → `403 approval_required`; wrong signature, wrong phone, other request or reused nonce → `403 approval_invalid`; too old → `403 nonce_expired`.

## Endpoints

### The NAS itself
| | Method & path | Notes |
|---|---|---|
| | `GET /v1/info` | `{server_version, api_versions, features}`, for example `{"server_version": "1.2.0", "api_versions": [1], "features": []}` |

`features` names optional features added since the first release; everything else on this page is always there. The app ignores names it doesn't know and hides features that aren't listed. If no API version is shared, it pauses backups and says what to update. A server from before this request answers `404 not_found`, which means API version 1 and no optional features. Why: [ADR-0010](adr/0010-nas-info.md).

| Feature name | Meaning |
|---|---|
| *(none yet)* | |

### Pairing and recovery
| | Method & path | Body → Response |
|---|---|---|
| 🔓 | `POST /v1/pair` | `{pairing_secret, device_name, connection_pubkey, approval_pubkey}` → `{device_id, user_id, client_cert, recovery_sheet?}`. Keys are base64 DER SubjectPublicKeyInfo (P-256); `client_cert` is base64 DER. `recovery_sheet` (`{nas_fingerprint, code}`) only for the person's first phone. Limited to 10 attempts per IP per 10 minutes. |
| 🔓 | `POST /v1/pair/request` | `{device_name, connection_pubkey, approval_pubkey}` → `201 {request_id, code}`. `code` is 6 digits; the request lasts 5 minutes. Same rate limit as `/v1/pair`. |
| 🔓 | `GET /v1/pair/status?request_id=…` | → `{state: "waiting" \| "approved" \| "denied" \| "expired", device_id?, user_id?, client_cert?}`. The certificate is handed out once; later calls see `expired`. |
| | `GET /v1/pair/requests` | Waiting requests the calling phone may approve: `[{request_id, device_name, code, created_at}]` |
| ✋ | `POST /v1/pair/approve` | `{request_id, code}` → `{device_id}`. The new phone joins the **approver's** person. A wrong code is `secret_invalid`. |
| | `POST /v1/pair/deny` | `{request_id}` → `204` |
| 🔓 | `POST /v1/recover/check` | `{recovery_secret}` → `{user_name, devices: [{id, name, last_seen}]}`, so the app can show whose sheet it is and let the user choose phones to keep. Counts as a recovery attempt. |
| 🔓 | `POST /v1/recover` | `{recovery_secret, device_name, connection_pubkey, approval_pubkey, keep_device_ids?}` → `{device_id, user_id, client_cert, new_recovery_sheet: {nas_fingerprint, code}, revoked}`. Every phone of that person **not** in `keep_device_ids` (default: none) is revoked. The old sheet stops working. |

Recovery attempts: 5 per hour per IP address; the 6th locks that address out until the admin clears it (`locked_out`, `403`). Recovery is only accepted from home-network addresses.

### Phones
| | Method & path | Notes |
|---|---|---|
| | `GET /v1/devices` | The calling user's paired phones: `[{id, name, created_at, last_seen, this_device}]` |
| ✋ | `DELETE /v1/devices/{id}` | Revoke one of the calling user's phones (including itself) → `204` |
| | `GET /v1/activity?since=…` | The calling user's recent security events (phones added, approved, revoked, recoveries), so every paired phone can warn "a new phone was added": `[{at, event, detail}]`. `detail` holds only IDs and device names. |

### Uploads (resumable)
| | Method & path | Notes |
|---|---|---|
| | `POST /v1/uploads` | `{sha256, size, filename, taken_at?, kind}` → `{upload_id, offset}`, or `{asset_id, duplicate: true}` if the file is already in **this user's** library (Trash included, so a photo deleted on the NAS isn't sent again). Asking again for the same file returns the same `upload_id` and how far it got. |
| | `PATCH /v1/uploads/{upload_id}` | Raw bytes, header `Upload-Offset: <n>` (must equal what the server has) → `{offset}`. At most 64 MiB per request. |
| | `HEAD /v1/uploads/{upload_id}` | `204` with `Upload-Offset` (bytes received) and `Upload-Length` (declared size), to resume after a dropped connection |
| | `POST /v1/uploads/{upload_id}/complete` | The server hashes what it received. Match → `{asset_id}`. Mismatch → `422 hash_mismatch` and everything received is discarded. |

Rules:
- `sha256`: 64 lowercase hex characters. `size`: 1 byte to 64 GiB. `kind`: `photo` or `video` (a Live Photo is uploaded as one of each). `filename`: 1–255 bytes, no `/`, `\` or control characters; stored for restoring, never logged. `taken_at`: Unix seconds, optional.
- One request at a time may write an upload; a second gets `409 upload_busy`.
- If a chunk would go past the declared size, it is refused (`413 too_large`) and that chunk's bytes are dropped.
- If the connection drops mid-chunk, the bytes that arrived are kept; `HEAD` says where to resume.
- Unfinished uploads are discarded 7 days after they were started.

### Library
| | Method & path | Notes |
|---|---|---|
| | `GET /v1/assets?cursor=…&limit=…` | `{assets: [...], next_cursor}`: newest first by `taken_at` (upload time if unknown), Trash excluded. `limit` 1–500, default 100. Pass `next_cursor` back as `cursor`; `null` on the last page. |
| | `GET /v1/assets/{id}` | `{id, sha256, size, kind, filename, taken_at, created_at}` (plus `trashed_at`, `purge_at` if in the Trash) |
| | `GET /v1/assets/{id}/original` | Original bytes as `application/octet-stream`. One `Range: bytes=…` range is supported (`206` with `Content-Range`; `416 bad_range` if outside the file); several ranges get the whole file. Items in the Trash can still be downloaded. |
| | `PUT /v1/assets/{id}/thumbnail/{size}` | `size` is `s` (≈256 px) or `m` (≈1024 px); body is JPEG bytes, ≤ 512 KiB, starting with `FF D8 FF`; anything else is refused with `bad_thumbnail` or `too_large`. The server never decodes it. Uploading again replaces it. → `204` |
| | `GET /v1/assets/{id}/thumbnail/{size}` | `image/jpeg` with `nosniff`; `404` if missing (the app then regenerates it) |
| ✋ | `DELETE /v1/assets/{id}` | Moves to the Trash → `204`. Nothing is removed from disk. |

### Trash
| | Method & path | Notes |
|---|---|---|
| | `GET /v1/trash` | Items, most recently deleted first, each with `trashed_at` and `purge_at` (30 days later) |
| | `POST /v1/trash/{id}/restore` | Back to the library → `204` |
| ✋ | `POST /v1/trash/purge` | `{"ids": [...]}` or `{"all": true}` → `{purged: n}`. Deletes for good; only items already in the caller's Trash are touched. |

Items in the Trash are deleted for good automatically 30 days after they were deleted. After a purge the server keeps only the file's SHA-256, so `POST /v1/uploads` for the same file answers `{duplicate: true, deleted: true}` and the phone doesn't send it back.

## Codes and formats
| What | Format |
|---|---|
| Pairing code | 128 random bits, 26 Base32 characters (`A–Z`, `2–7`). Case, spaces and dashes are ignored. Valid 5 minutes, single use. |
| Recovery code | 160 random bits, 32 Base32 characters shown as 8 groups of 4 (`ABCD-EFGH-…`). Stored only as an Argon2id hash. |
| Pairing QR code | JSON text: `{"v":1,"addr":"<host:port>","fpr":"<64 hex>","code":"<pairing code>","exp":<unix seconds>}` |
| Recovery sheet QR code | Made by the app, not the server: `{"v":1,"kind":"recovery","addr":"<host:port>","fpr":"<64 hex>","code":"ABCD-EFGH-…"}`. `addr` is a hint (the NAS's address can change); `fpr` is what the new phone pins. The sheet also prints the code and the fingerprint as text. |
| "Add a phone" QR code | Shown by a paired phone so a new phone can find and pin the NAS before asking to join: `{"v":1,"kind":"nas","addr":"<host:port>","fpr":"<64 hex>"}`. Holds no secret; the new phone still needs an approval. |

## Errors
`{ "error": "<code>", "message": "<human text>" }` with a matching HTTP status. A `401` also carries `Connection: close`. Codes include `bad_request`, `bad_range`, `not_paired`, `offset_mismatch`, `upload_busy`, `incomplete`, `revoked`, `already_paired`, `rate_limited`, `admin_login_required`, `approval_required`, `approval_invalid`, `nonce_expired`, `secret_invalid`, `locked_out`, `not_found`, `hash_mismatch`, `too_large`, `bad_thumbnail`, `internal`. `internal` never includes details; they go to the server log.

## Admin API
Served on the admin port. Every request needs HTTP Basic auth with the NAS admin login, checked by the adapter. Five wrong sign-ins from one IP within 15 minutes lock that IP out for 15 minutes, even with the right password. There is **no endpoint that returns photos or file names**.

| Method & path | Notes |
|---|---|
| `GET /admin/v1/users` | `[{id, name, created_at, removed}]` |
| `POST /admin/v1/users` | `{name}` → `201` with the new person |
| `DELETE /admin/v1/users/{id}` | Removes a person: revokes their phones and cancels their codes; their library is kept |
| `POST /admin/v1/users/{id}/pairing-code` | → `{user_id, code, expires_at, qr_payload, qr_svg}`. `qr_svg` is the QR code drawn as SVG. |
| `GET /admin/v1/users/{id}/devices` | That person's paired phones |
| `DELETE /admin/v1/users/{id}/devices/{device_id}` | Revokes a phone |
| `GET /admin/v1/audit?limit=…` | Newest audit entries (max 1000); ids and event names only |
| `GET /admin/v1/lockouts` | Addresses locked out of recovery: `[{ip, locked_at}]` |
| `DELETE /admin/v1/lockouts` | Clears all recovery lockouts and their attempt counts → `{cleared}` |

### Admin page
`GET /admin` serves a small static page (`/admin/app.js`, `/admin/app.css`) on the admin port. The files hold no data, so they need no login; the page asks for the NAS admin login and keeps it in memory only, then calls the admin API above. Served with a strict Content-Security-Policy (`default-src 'none'`, own script and styles only, QR as a `data:` image), `X-Frame-Options: DENY`, `nosniff`, `no-referrer` and `no-store`. The page inserts server data with `textContent` only.

Error messages never reveal whether a pairing or recovery secret was "close", and responses for wrong secrets take the same time as for right ones.
