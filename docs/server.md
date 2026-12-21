# Lanroll server

The Lanroll server is a Rust program that runs on the NAS. It talks to paired phones on one port and to the admin page on another, keeps each person's photos in a private photo store, and refuses to start unless its NAS adapter proves that store isn't shared. This page covers what it does, how the code is organised, and how to build, run and test it. Code: [`server/`](../server/). Overview: [introduction](README.md#the-lanroll-server).

## What it does

| Area | What the server does |
|---|---|
| Connections | TLS 1.3 only, with post-quantum hybrid key exchange. Phone port 8443 requires a client certificate from a paired phone; admin port 8444 uses the NAS certificate and a sign-in. Connections from outside the home network are closed before TLS |
| People and phones | People, one-time pairing codes, phone certificates from the NAS's own phone CA, approving a new phone from a paired one, removing phones |
| Recovery | A recovery sheet per person (stored as an Argon2id hash), 5 tries an hour, lockouts the admin clears; recovery cuts off the lost phone by default |
| Uploads | Resumable chunked uploads up to 64 GiB, SHA-256 checked before storing, duplicates detected per person, phone-made thumbnails stored as opaque bytes |
| Library | Paged browsing, downloads with `Range`, delete to the Trash, restore, purge with an approval signature, automatic purge after 30 days |
| Admin page | People, pairing QR codes, phones, lockouts, audit log; never photos |
| Start-up checks | Strict settings, private home network, adapter detection, photo store not shared, owned by the server's account, mode 0700 |

The full behaviour is specified in [`DESIGN.md`](DESIGN.md); every request in [`PROTOCOL.md`](PROTOCOL.md); the threats it defends against in [`THREAT_MODEL.md`](THREAT_MODEL.md).

## Code layout

| Crate | Job |
|---|---|
| `crates/lanroll-server` | The program: settings, `init`, start-up checks, listeners, housekeeping |
| `crates/lanroll-core` | Rules and data: people, phones, codes, uploads, library, Trash, audit log (SQLite) |
| `crates/lanroll-tls` | NAS identity, phone CA, paired-phone check, TLS 1.3 settings |
| `crates/lanroll-api` | Phone API |
| `crates/lanroll-admin` | Admin API and admin page |
| `crates/lanroll-adapter-api` | The adapter trait and the conformance suite |
| `adapters/<brand>` | One adapter per NAS ([NAS onboarding](nas/README.md)) |
| `crates/lanroll-testkit` | Test-only simulated phone and pinned TLS client |

More detail, including the files in the photo store: [`ARCHITECTURE.md`](ARCHITECTURE.md).

## Build and test

Requires Rust 1.85 or newer, `cmake` and `clang`.

```sh
cd server
cargo build --release
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo llvm-cov --workspace --fail-under-lines 95 \
  --ignore-filename-regex '(crates/lanroll-server/src/main\.rs|/tests/|/tests\.rs)'
```

Every crate uses `#![forbid(unsafe_code)]`. Coverage must stay at 95% of lines or more and never drop ([`TESTING.md`](TESTING.md)).

## Run it on your computer

For development, run the server with the generic adapter on any Linux machine or VM. The simplest way is the Docker setup in [Linux with Docker](nas/linux.md); to run the binary directly:

```sh
cp config.example.toml dev.toml          # edit store, phone_address, lan_subnets
./target/release/lanroll-server hash-password      # paste the result into dev.toml
./target/release/lanroll-server init --config dev.toml
./target/release/lanroll-server serve --config dev.toml
```

The admin page is then at `https://<machine address>:8444/admin`.

## Try the admin API

```sh
# Add a person, then make a pairing code for them (the QR payload is in the answer).
curl -sk -u admin:<password> https://192.168.1.10:8444/admin/v1/users \
  -H 'content-type: application/json' -d '{"name":"Ana"}'
curl -sk -u admin:<password> -X POST https://192.168.1.10:8444/admin/v1/users/<id>/pairing-code
```

`-k` is needed because the NAS certificate is self-signed. Phones don't need it: they pin the NAS key.

## Where to go next
- Run it on a NAS: [NAS onboarding](nas/README.md).
- Add a request or change a limit: [Extending and testing](nas/extending.md).
- Why it's built this way: [ADR-0001 Rust server](adr/0001-rust-server.md), [ADR-0007 home network only](adr/0007-home-network-only.md), [ADR-0009 post-quantum key exchange](adr/0009-aws-lc-rs-post-quantum.md).
