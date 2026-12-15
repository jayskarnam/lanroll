# Architecture

How the code is organized and which libraries it uses. The *behavior* is specified in [`DESIGN.md`](DESIGN.md). This document explains *where* that behavior lives.

> Status: the server workspace exists (M1). `app/` is planned and doesn't exist yet.

## Repository layout
```
lanroll/
├── server/                      Rust workspace (the NAS side)
│   ├── Cargo.toml               workspace manifest
│   ├── crates/
│   │   ├── lanroll-server/      binary: wires everything together, CLI, config
│   │   ├── lanroll-core/        pairing, recovery, paired-phone list, store, trash, audit log
│   │   ├── lanroll-tls/         rustls setup, NAS key, phone CA, client verifier
│   │   ├── lanroll-api/         HTTP routes (PROTOCOL.md) and approval-signature checks
│   │   ├── lanroll-admin/       admin page (pairing QR, phones, lockouts)
│   │   ├── lanroll-adapter-api/ the NasAdapter trait + conformance test suite
│   │   └── lanroll-testkit/     test-only: simulated phone and pinned TLS client
│   └── adapters/
│       ├── generic/             any Linux: Docker or systemd (fallback); also `kit`, the helpers all adapters share; package/ has Dockerfile, compose file, systemd unit
│       ├── synology/            DSM package (.spk)
│       ├── qnap/                QTS/QuTS package (.qpkg)
│       ├── truenas/             TrueNAS app
│       └── unraid/              Community Applications template
├── app/
│   ├── shared/                  Kotlin Multiplatform: protocol client, sync engine, recovery-sheet format
│   ├── ios/                     Swift / SwiftUI app
│   └── android/                 Kotlin / Jetpack Compose app
└── docs/                        this documentation
```

## Server

### Request path
```
phone ──TCP──▶ home-network check (source IP within the adapter's LAN subnets; otherwise closed)
                                   ▼
               TLS 1.3 + client cert ─▶ rustls ServerConfig (lanroll-tls)
                                   │  1. TLS 1.3 only
                                   │  2. client cert must chain to the phone CA
                                   │  3. cert's key fingerprint must be on the paired list (not revoked)
                                   ▼
                                 axum router (lanroll-api)
                                   │  approval-signature check on delete/purge/approve/revoke
                                   ▼
                                 lanroll-core ──▶ photo store (owned by service account, 0700)
                                              └─▶ SQLite database (paired phones, assets, trash, audit)
```
The admin API is served on a second port with the same NAS certificate and the same home-network check, but no client certificates; the admin signs in with the NAS admin login through the adapter.

Pairing and recovery endpoints are served on the phone port. A connection without a client certificate is accepted at the TLS layer **only** so it can reach those four endpoints. Every other route rejects a connection that has no verified client certificate.

### Libraries
Prefer well-maintained crates from the RustCrypto, rustls and tokio ecosystems. Adding any other dependency that touches crypto, TLS or parsing of untrusted input needs maintainer review.

| Need | Crate |
|---|---|
| Async runtime | `tokio` |
| TLS 1.3 + client auth | `rustls`, `tokio-rustls` with the **aws-lc-rs** provider (TLS 1.3 only, post-quantum hybrid key exchange preferred) |
| Certificates for the NAS and phone CA | `rcgen` (create), `x509-parser` or `rustls-pki-types` (read) |
| HTTP | `axum` on `hyper` |
| Recovery-secret hashing | `argon2` (RustCrypto) |
| Constant-time compare | `subtle` |
| SHA-256, random values, ECDSA verify | `aws-lc-rs` (same library as TLS) |
| P-256 key validation | `p256` (RustCrypto) |
| Database | `rusqlite` (bundled SQLite) |
| IP subnets | `ipnet` |
| Errors, logging | `thiserror`, `tracing` (with redaction; see AGENTS.md rule 10) |

### Code rules
- `#![forbid(unsafe_code)]` in every Lanroll crate.
- No `unwrap()`/`expect()` on data that comes from the network or disk.
- Secrets use types that are wiped on drop (`zeroize`) and never implement `Debug` with their contents.
- Builds target `x86_64`, `aarch64` and `armv7` Linux (musl, static). Release builds are reproducible.

### Data on the NAS
| What | Where | Notes |
|---|---|---|
| Photos and videos | `<store>/users/<user-id>/objects/<sha256-prefix>/<sha256>` | Content-addressed per user, written once, `0600` |
| Uploads in progress | `<store>/users/<user-id>/uploads/<upload-id>.part` | Bytes received so far; moved into `objects/` once the hash checks out |
| Thumbnails | `<store>/users/<user-id>/thumbs/<asset-id>-<size>.jpg` | Opaque bytes from the phone |
| Trash | `<store>/users/<user-id>/trash/` | Purged after 30 days |
| Database | `<store>/lanroll.db` | Users, paired phones, asset list, trash, audit log, recovery hashes |
| NAS key + phone CA key | `<store>/keys/` (`nas.crt`, `nas.key`, `phone-ca.crt`, `phone-ca.key`) | Folder `0700`, keys `0600`, service account only |

`<store>` is the folder picked at setup from the adapter's `storage_candidates()`, secured by `secure_store()` and checked by `verify_not_shared()` at every start.

## Testing
See [`TESTING.md`](TESTING.md). Line coverage must stay at 95% or higher.

## Phone apps
See [`MOBILE.md`](MOBILE.md).
