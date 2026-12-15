# Lanroll server

The NAS side of Lanroll, in Rust. Design: [`../docs/ARCHITECTURE.md`](../docs/ARCHITECTURE.md). API: [`../docs/PROTOCOL.md`](../docs/PROTOCOL.md).

## What works today (M1–M3)
- TLS 1.3 only, with post-quantum hybrid key exchange, on two ports: phones (`8443`) and admin (`8444`)
- Connections from outside the home network are dropped before TLS
- People, one-time pairing codes, phone pairing with client certificates from the NAS's own phone CA, recovery sheet for each person's first phone
- Revoking a phone or removing a person locks those phones out at the TLS handshake
- Admin API behind the NAS admin login, with lockout after 5 wrong passwords
- Generic adapter (any Linux, Docker or systemd); refuses to run if the store is on an SMB/NFS share or has loose permissions
- Audit log

**M2:** resumable chunked uploads (up to 64 GiB per item), SHA-256 check before anything is stored, duplicate detection per person, phone-made thumbnails stored as opaque bytes, and clean-up of uploads abandoned for 7 days.

**M3:** browsing (paged, newest first), downloads with `Range` support, Face ID approvals signed by the phone's approval key (single-use 60-second nonces), delete to Trash, restore, purge, automatic purge after 30 days, and a hash-only record so deleted photos aren't uploaded again.

Coming next: approvals between phones and recovery (M4), brand adapters (M5). See the [roadmap](../README.md#roadmap).

## Build and test
Requires Rust (stable) plus `cmake` and `clang` (for aws-lc-rs).

```bash
cd server
cargo build --release
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo llvm-cov --workspace --fail-under-lines 95 \
  --ignore-filename-regex '(crates/lanroll-server/src/main\.rs|/tests/|/tests\.rs)'
```

## Run it (generic adapter)
1. Copy [`config.example.toml`](config.example.toml) to `/etc/lanroll/lanroll.toml` and edit it.
2. Hash an admin password and paste it into the config:
   ```bash
   lanroll-server hash-password      # type the password, press Enter
   ```
3. Set up the store, keys and database (safe to run again):
   ```bash
   lanroll-server init --config /etc/lanroll/lanroll.toml
   ```
   It prints the **NAS key fingerprint**. Phones pin this value.
4. Start it:
   ```bash
   lanroll-server serve --config /etc/lanroll/lanroll.toml
   ```

   In a container, `lanroll-server start --config …` does both steps: `init`, then `serve`.

Docker and systemd files are in [`adapters/generic/package/`](adapters/generic/package/). For Synology, QNAP, TrueNAS and Unraid, see the README in each folder under [`adapters/`](adapters/).

The admin page is at `https://<nas>:8444/admin`.

## Try the admin API
```bash
# Add a person, then make a pairing code for them (the QR payload is in the response).
curl -sk -u admin:YOUR-PASSWORD https://192.168.1.10:8444/admin/v1/users -d '{"name":"Ana"}' -H 'content-type: application/json'
curl -sk -u admin:YOUR-PASSWORD -X POST https://192.168.1.10:8444/admin/v1/users/<id>/pairing-code
```
`-k` is needed because the NAS certificate is self-signed. Phones don't need it: they pin the NAS key.

## Crates
| Crate | Job |
|---|---|
| `lanroll-server` | Binary, config, `init`, start-up checks, listeners |
| `lanroll-core` | Users, phones, pairing codes, recovery sheets, audit log (SQLite) |
| `lanroll-tls` | NAS identity, phone CA, paired-phone verifier, TLS 1.3 configs |
| `lanroll-api` | Phone API |
| `lanroll-admin` | Admin API |
| `lanroll-adapter-api` | Adapter trait and conformance suite |
| `adapters/generic` | Generic Linux adapter |
| `lanroll-testkit` | Test-only simulated phone and pinned TLS client |
