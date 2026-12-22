# AGENTS.md — instructions for AI coding agents

This file is for AI agents (Claude, Codex, Cursor and others) working in this repo. Humans should start with `README.md`.

## 1. Project in three sentences
Lanroll backs up a phone's photos and videos to a NAS on the home network automatically, as soon as the phone gets home. Only phones paired with keys locked in their security chip can reach the server. Nothing on the internet can, and neither can any other device on the home network. A lost phone can be replaced using a printed recovery sheet, which also revokes the lost phone.

## 2. Where things are
| Path | What | Read when |
|---|---|---|
| `README.md` | Overview and the user-facing promises | Always |
| `docs/README.md` | Documentation index: introduction, guides, reference, project files | Always |
| `docs/getting-started.md`, `docs/nas/` | Install guides, one page per NAS, interfaces, extending and testing | Before changing install steps, packaging, adapters or limits |
| `docs/server.md`, `docs/apps/` | Guides for the server and each app | Before changing how a part is built or run |
| `docs/DESIGN.md` | Full design: components, pairing, recovery, sync, delete | Before changing behavior |
| `docs/THREAT_MODEL.md` | Who we defend against, and what's out of scope | Before touching auth, crypto, networking, storage or delete |
| `docs/ARCHITECTURE.md` | Code layout, Rust crates, data on disk | Before creating or moving code |
| `docs/PROTOCOL.md` | Phone ↔ NAS API, approval signatures | Before changing any endpoint or client call |
| `docs/NAS_ADAPTERS.md` | Adapter trait, rules, conformance suite | Before touching `server/adapters/` |
| `app/android/DESIGN.md`, `app/ios/DESIGN.md`, `app/shared/DESIGN.md` | Design of each app: use cases, where the code starts, business logic, design decisions, known gaps | **Before touching that app** |
| `docs/MOBILE.md` | Keys, TLS and background sync on iOS/Android | Before touching `app/` |
| `docs/adr/` | Why each major decision was made | Before proposing to change one |
| `docs/TESTING.md` | Test levels, required security tests, 95% coverage rule | Before writing or changing any code |
| `CONTRIBUTING.md` | Branches, PR rules, where docs live | Before opening a PR |
| `RELEASING.md`, `CHANGELOG.md` | Versioning, release steps, what changed | Before a release; add to `CHANGELOG.md` in any user-visible PR |
| `SECURITY.md` | How to report a vulnerability | — |
| `server/` | Rust workspace for the NAS service ([`server/README.md`](server/README.md)) | Before building or running the server |
| `app/` | `shared/` (Kotlin Multiplatform), `ios/` (Swift), `android/` (Kotlin) | Before building or running the apps |
| `dev/` | `sim-nas.sh`, a simulated NAS for trying the apps | When testing an app by hand |

**Stack:** Rust server (rustls, tokio, axum, RustCrypto), native Swift and Kotlin apps with shared Kotlin Multiplatform logic, one adapter crate per NAS brand. Don't switch languages or frameworks without a new ADR.

**Current phase: the phone apps (M6–M8).** The server (M1–M5) is done. Create code in the layout from `docs/ARCHITECTURE.md`. Anything not decided in `docs/DESIGN.md` or `docs/adr/` needs the maintainer: ask, don't guess.

## 3. Security rules (MUST / MUST NOT)
These come from the threat model. Breaking any of them is a bug, even if the tests pass.

1. **MUST** use TLS 1.3 only, with mutual authentication. No TLS 1.2 fallback, no plain HTTP, and no endpoint that skips client authentication, apart from the recovery and pairing endpoints listed in `docs/DESIGN.md`.
2. **MUST** create both phone keys in hardware (iOS Secure Enclave, Android StrongBox, or TEE-backed Keystore as a fallback), as non-exportable, this-device-only ECDSA P-256 keys. The **connection key** is usable after first unlock (for background sync). The **approval key** **MUST** require user presence on every use. **MUST NOT** write a phone private key to disk, logs, backups or the network. See ADR-0005.
3. **MUST** pin the NAS key's fingerprint on the phone. **MUST NOT** fall back to the system CA store or accept "trust on first use" outside the pairing flows.
4. **MUST NOT** invent, combine or adjust cryptographic primitives yourself. Use the platform's or a well-maintained library's implementation of standard ones (TLS 1.3, ECDSA P-256, SHA-256, Argon2id, a CSPRNG).
5. **MUST** store recovery secrets only as Argon2id hashes, compare them in constant time, rate-limit attempts (5 per hour, then a lockout that only the admin page can clear), and accept them only from the home network.
6. **MUST** make recovery sheets single-use and revoke the lost phone by default when recovery succeeds.
7. **MUST NOT** add internet exposure: no UPnP, no NAT-PMP, no cloud relay and no tunnels, unless a maintainer explicitly asks for one.
8. **MUST** keep the photo store out of the NAS's file shares (SMB, NFS, AFP, WebDAV). Its owner is the service account and its permissions are `0700`.
9. **MUST** route deletes through the trash (30-day retention). Removing something for good needs a separate, confirmed action. Deleting on the phone **MUST NOT** delete anything on the NAS.
10. **MUST NOT** log photo contents, file paths that could identify a person, keys, secrets or recovery codes.
11. **MUST** require a valid approval-key signature (single-use nonce, ≤60 s old) for delete, purge, approving a phone and revoking a phone. See `docs/PROTOCOL.md`.
12. **MUST NOT** put NAS-brand-specific code in the core server crates. It goes in an adapter, and every adapter **MUST** pass the conformance suite. Adapters are compiled in, never loaded at runtime.
13. **MUST** use `#![forbid(unsafe_code)]` in Lanroll's Rust crates, and **MUST NOT** add a dependency that touches crypto, TLS or untrusted-input parsing without maintainer review.
14. **MUST** scope every authenticated request to the calling phone's user. Another user's IDs behave like missing IDs. De-duplication is per user.
15. **MUST NOT** decode, resize or inspect image or video content on the server (ADR-0008). Thumbnails are opaque bytes checked only for size and JPEG header.

When a request conflicts with these rules, stop and explain the conflict instead of working around it.

## 4. Working style
- Make small PRs, one milestone item each (see the README roadmap).
- Any change to auth, pairing, recovery or delete needs a matching **negative test**: an unpaired client, a revoked client, a wrong NAS key, a reused recovery code, too many attempts.
- Update `docs/DESIGN.md` in the same PR when behavior changes, and `docs/PROTOCOL.md` when the API changes. The docs are the spec. Update the matching guide page too (`docs/getting-started.md`, `docs/nas/<nas>.md`, `docs/server.md`, `docs/apps/`), and add a line to `CHANGELOG.md` under Unreleased.
- Each app's own design decisions are in the `DESIGN.md` in its folder, with an `AGENTS.md` beside it. Decisions that affect more than one part go in `docs/adr/`.
- A change to a decision recorded in `docs/adr/` needs a new ADR, not an edit to the old one.
- Rust: `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test` must pass.
- **Line coverage MUST stay at 95% or higher** (`cargo llvm-cov --workspace --fail-under-lines 95`) and must not drop in any PR. Every required security test in `docs/TESTING.md` must exist.
- Prefer the platform's own security APIs over third-party wrappers.
- Write commit messages in the imperative mood ("Add pairing endpoint").

## 5. Words used here
- **Paired phone:** a phone whose public key is on the NAS's list of paired phones.
- **NAS key:** the NAS server's long-term TLS identity key.
- **Recovery sheet:** the printable QR code plus written code that holds the NAS key's fingerprint and a single-use 160-bit recovery secret.
- **Home network:** the NAS's local subnet(s). The NAS only accepts connections from these.
- **Trash:** a holding area for deleted files, purged automatically after 30 days.
- **Connection key / approval key:** the phone's two hardware keys. The first authenticates TLS connections; the second signs dangerous actions and needs Face ID / fingerprint.
- **Adapter:** a crate in `server/adapters/` that handles one NAS brand.
