# Protocol

The HTTP API between the phone apps and the NAS server. Version 1, under `/v1/`. JSON bodies unless stated otherwise.

> Status: draft. Field names may change until M1 ships. Behavior is defined in [`DESIGN.md`](DESIGN.md).

## Transport
- HTTPS over **TLS 1.3 only**, home network only. The key exchange prefers the post-quantum hybrid **X25519MLKEM768** and falls back to X25519 ([ADR-0009](adr/0009-aws-lc-rs-post-quantum.md)).
- **Phone port** (default `8443`): this API. **Admin port** (default `8444`): the [admin API](#admin-api), same NAS certificate, no client certificates.
- The phone pins the **SHA-256 of the NAS certificate's public key** (SubjectPublicKeyInfo), shown as 64 hex characters. Pinning the key rather than the certificate lets the certificate be renewed without re-pairing.
- Connections from outside the home networks are closed before the TLS handshake. A client certificate from a revoked phone fails the handshake.
- **Client certificate required** on every endpoint except the four marked 🔓.
- Every authenticated request acts **only on the calling phone's user**. IDs belonging to another user behave exactly like IDs that don't exist (`404 not_found`).

## Approval signatures
Some requests also need a signature from the phone's **approval key** (Face ID / fingerprint). They're marked ✋.

1. `POST /v1/approval/nonce` → `{ "nonce": "<base64, 32 bytes>", "expires_in": 60 }`
2. The phone signs this exact text with its approval key (ECDSA P-256, SHA-256):
   ```
   lanroll-approval-v1\n<METHOD>\n<PATH>\n<hex sha256 of body>\n<nonce>
   ```
3. It sends the request with the header `Lanroll-Approval: <base64 DER signature>` and `Lanroll-Nonce: <nonce>`.

The server checks the signature against the approval key on file for the calling phone, uses each nonce once, and rejects nonces older than 60 seconds.

## Endpoints

### Pairing and recovery
| | Method & path | Body → Response |
|---|---|---|
| 🔓 | `POST /v1/pair` | `{pairing_secret, device_name, connection_pubkey, approval_pubkey}` → `{device_id, user_id, client_cert, recovery_sheet?}`. Keys are base64 DER SubjectPublicKeyInfo (P-256); `client_cert` is base64 DER. `recovery_sheet` (`{nas_fingerprint, code}`) only for the person's first phone. Limited to 10 attempts per IP per 10 minutes. |
| 🔓 | `POST /v1/pair/request` | `{device_name, connection_pubkey, approval_pubkey}` → `{request_id, code}` |
| 🔓 | `GET /v1/pair/status?request_id=…` | → `{state: "waiting" \| "approved" \| "denied" \| "expired", device_id?, client_cert?}` |
| ✋ | `POST /v1/pair/approve` | `{request_id, code}` → `204` |
| 🔓 | `POST /v1/recover` | `{recovery_secret, device_name, connection_pubkey, approval_pubkey, revoke_device_ids}` → `{device_id, client_cert, new_recovery_sheet}` |

### Phones
| | Method & path | Notes |
|---|---|---|
| | `GET /v1/devices` | The calling user's paired phones: `[{id, name, created_at, last_seen, this_device}]` |
| ✋ | `DELETE /v1/devices/{id}` | Revoke one of the calling user's phones |

### Uploads (resumable)
| | Method & path | Notes |
|---|---|---|
| | `POST /v1/uploads` | `{sha256, size, filename, taken_at, kind}` → `{upload_id, offset}`, or `{asset_id, duplicate: true}` if already in **this user's** library |
| | `PATCH /v1/uploads/{upload_id}` | Raw bytes, header `Upload-Offset: <n>` → `{offset}` |
| | `HEAD /v1/uploads/{upload_id}` | → header `Upload-Offset` (to resume) |
| | `POST /v1/uploads/{upload_id}/complete` | Server re-hashes; commits if the SHA-256 matches → `{asset_id}` |

### Library
| | Method & path | Notes |
|---|---|---|
| | `GET /v1/assets?cursor=…&limit=…` | Paged list, newest first |
| | `GET /v1/assets/{id}` | Metadata |
| | `GET /v1/assets/{id}/original` | Original bytes, supports `Range` |
| | `PUT /v1/assets/{id}/thumbnail/{size}` | `size` is `s` or `m`; body is JPEG bytes, ≤ 512 KB; the server checks only size and JPEG header |
| | `GET /v1/assets/{id}/thumbnail/{size}` | `image/jpeg` with `nosniff`; `404` if missing (the app then regenerates it) |
| ✋ | `DELETE /v1/assets/{id}` | Moves to trash |

### Trash
| | Method & path | Notes |
|---|---|---|
| | `GET /v1/trash` | Items and their purge dates |
| | `POST /v1/trash/{id}/restore` | Back to the library |
| ✋ | `POST /v1/trash/purge` | `{ids}` or `{all: true}`; deletes for good |

## Codes and formats
| What | Format |
|---|---|
| Pairing code | 128 random bits, 26 Base32 characters (`A–Z`, `2–7`). Case, spaces and dashes are ignored. Valid 5 minutes, single use. |
| Recovery code | 160 random bits, 32 Base32 characters shown as 8 groups of 4 (`ABCD-EFGH-…`). Stored only as an Argon2id hash. |
| Pairing QR code | JSON text: `{"v":1,"addr":"<host:port>","fpr":"<64 hex>","code":"<pairing code>","exp":<unix seconds>}` |

## Errors
`{ "error": "<code>", "message": "<human text>" }` with a matching HTTP status. A `401` also carries `Connection: close`. Codes include `bad_request`, `not_paired`, `revoked`, `already_paired`, `rate_limited`, `admin_login_required`, `approval_required`, `approval_invalid`, `nonce_expired`, `secret_invalid`, `locked_out`, `not_found`, `hash_mismatch`, `too_large`, `bad_thumbnail`, `internal`. `internal` never includes details; they go to the server log.

## Admin API
Served on the admin port. Every request needs HTTP Basic auth with the NAS admin login, checked by the adapter. Five wrong sign-ins from one IP within 15 minutes lock that IP out for 15 minutes, even with the right password. There is **no endpoint that returns photos or file names**.

| Method & path | Notes |
|---|---|
| `GET /admin/v1/users` | `[{id, name, created_at, removed}]` |
| `POST /admin/v1/users` | `{name}` → `201` with the new person |
| `DELETE /admin/v1/users/{id}` | Removes a person: revokes their phones and cancels their codes; their library is kept |
| `POST /admin/v1/users/{id}/pairing-code` | → `{user_id, code, expires_at, qr_payload}` |
| `GET /admin/v1/users/{id}/devices` | That person's paired phones |
| `DELETE /admin/v1/users/{id}/devices/{device_id}` | Revokes a phone |
| `GET /admin/v1/audit?limit=…` | Newest audit entries (max 1000); ids and event names only |

Error messages never reveal whether a pairing or recovery secret was "close", and responses for wrong secrets take the same time as for right ones.
