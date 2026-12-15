# Protocol

The HTTP API between the phone apps and the NAS server. Version 1, under `/v1/`. JSON bodies unless stated otherwise.

> Status: draft. Field names may change until M1 ships. Behavior is defined in [`DESIGN.md`](DESIGN.md).

## Transport
- HTTPS over **TLS 1.3 only**, on one port (default `8443`), home network only.
- The phone pins the NAS certificate's SHA-256 fingerprint.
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
| 🔓 | `POST /v1/pair` | `{pairing_secret, device_name, connection_pubkey, approval_pubkey}` → `{device_id, client_cert, recovery_sheet?}` (`recovery_sheet` only for the first phone) |
| 🔓 | `POST /v1/pair/request` | `{device_name, connection_pubkey, approval_pubkey}` → `{request_id, code}` |
| 🔓 | `GET /v1/pair/status?request_id=…` | → `{state: "waiting" \| "approved" \| "denied" \| "expired", device_id?, client_cert?}` |
| ✋ | `POST /v1/pair/approve` | `{request_id, code}` → `204` |
| 🔓 | `POST /v1/recover` | `{recovery_secret, device_name, connection_pubkey, approval_pubkey, revoke_device_ids}` → `{device_id, client_cert, new_recovery_sheet}` |

### Phones
| | Method & path | Notes |
|---|---|---|
| | `GET /v1/devices` | List the calling user's paired phones (name, added, last seen) |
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

## Errors
`{ "error": "<code>", "message": "<human text>" }` with a matching HTTP status. Codes include `not_paired`, `revoked`, `approval_required`, `approval_invalid`, `nonce_expired`, `secret_invalid`, `locked_out`, `not_home_network`, `hash_mismatch`, `not_found`, `too_large`, `bad_thumbnail`.

Error messages never reveal whether a pairing or recovery secret was "close", and responses for wrong secrets take the same time as for right ones.
