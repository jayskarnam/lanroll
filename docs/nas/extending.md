# Extending and testing

This page is for developers changing what Lanroll does on a NAS: adding an API, customizing a NAS setup, testing on simulated and real NAS, the guardrails and performance expectations, building from source, and adding a new NAS brand. Every change follows [`AGENTS.md`](../../AGENTS.md) and [`CONTRIBUTING.md`](../../CONTRIBUTING.md); the interfaces you'll touch are summarised on [Interfaces](interfaces.md).

## Adding an API

A new request starts as a change to the spec and ends with a test proving who may *not* call it. Rules live in the core; the API crates only read requests and write answers.

1. **Specify it.** Add the request, its answer and its errors to [`PROTOCOL.md`](../PROTOCOL.md), and mark whether it needs an approval signature (✋) or works without a client certificate (🔓, which needs the maintainer's agreement). If it changes behaviour, update [`DESIGN.md`](../DESIGN.md). If it changes a recorded decision, write a new record in [`docs/adr/`](../adr/README.md).
2. **Put the rule in `lanroll-core`.** Scope it to the calling phone's person, so another person's IDs behave as missing. Unit-test what must be refused as well as what must work.
3. **Add the route** to `lanroll-api` (phone port) or `lanroll-admin` (admin port). On the phone port, take the authenticated phone as an argument so only paired phones reach it. Delete, purge, approving and removing a phone require an approval signature.
4. **Test it end to end** in `server/crates/lanroll-server/tests/` with `lanroll-testkit`, over real TLS. Include the negative cases: an unpaired phone, a removed phone, another person's data, a missing or reused signature.
5. **Use it from the apps.** Add the call to `LanrollClient` in [`app/shared`](../apps/shared.md) with tests, and to the mock NAS (`app/ios/Lanroll/Demo/MockNas.swift`) so the UI tests can drive it. Then add it to the screens.
6. **Check and open one pull request**: `cargo fmt`, `cargo clippy -- -D warnings`, tests, coverage at 95% or more and not lower than before. Add a line to `CHANGELOG.md` under Unreleased.

Two rules keep a new API from weakening the design: no NAS-brand code outside an adapter, and no new dependency that touches cryptography, TLS or parsing untrusted input without the maintainer's review.

## Customizing a NAS setup

What an installer may change, and what needs a code change:

| To change | How | Where |
|---|---|---|
| The address phones use | `phone_address` | [The settings file](README.md#the-settings-file) |
| Which networks may connect | `lan_subnets` (private ranges only) | The settings file |
| The admin sign-in | `admin_user`, `admin_password_hash` | The settings file |
| Ports | `phone_listen`, `admin_listen`; then update `phone_address` and any firewall | The settings file |
| The photo store's location | `store`, only within what the adapter allows (see each NAS page); in containers, the mount and `path_map` too | The settings file and the package files |
| Folders exposed by other services (Linux) | `extra_shared_paths` | [Linux with Docker](linux.md#how-the-adapter-works) |
| Force a particular adapter | `adapter = "<id>"` | The settings file |
| Rate limits, timeouts, size caps, Trash retention | Constants in the code; a change needs a pull request, a `DESIGN.md` update, and for security limits the maintainer's review | [Guardrails](#guardrails-and-performance) |
| How a brand checks shares or signs in the admin | The brand's adapter | [Adding a NAS brand](#adding-a-nas-brand) |

## Testing

| Level | What it proves | Run it |
|---|---|---|
| Unit | Single functions: secrets, hashing, nonces, paths, rate limits | `cd server && cargo test --workspace` |
| Integration | The real server over real TLS 1.3 with real phone keys | Part of `cargo test` (`crates/lanroll-server/tests/`) |
| Security (negative) | Everything that must be refused | Part of `cargo test`; required list in [`TESTING.md`](../TESTING.md) |
| Adapter conformance, simulated | Each adapter on a fake copy of its NAS's file system: detection, 0700 store, a share over the store is refused, private subnets, admin sign-in | `cargo test -p lanroll-adapter-<brand>` |
| Adapter conformance, real NAS | The same suite on real hardware or the vendor's VM, creating real shares | Not scripted yet (open item); until then, paste a manual run's output in the pull request |
| Coverage | 95% of lines or more, never lower | `cargo llvm-cov --workspace --fail-under-lines 95` |
| Apps | Shared logic on the JVM and iOS simulator; iPhone unit and UI tests | [Getting started: build and test](../getting-started.md#2-build-and-test) |

An adapter moves from Beta to Available when the real-NAS run passes and its output is attached to a pull request.

## Guardrails and performance

### Limits the server enforces

| Guardrail | Limit |
|---|---|
| Connections from outside the home network | Dropped before anything is read |
| TLS handshake | 10 seconds |
| Request headers | 30 seconds to arrive |
| Pairing attempts | 10 per address per 10 minutes |
| Admin sign-in failures | 5 per address, then locked for 15 minutes |
| Recovery attempts | 5 per address per hour, then locked until the admin clears it |
| Pairing code, new-phone request | 5 minutes each; at most 20 requests waiting |
| Approval nonce | 60 seconds, single use |
| Upload | 64 MiB per piece, 64 GiB per item; unfinished uploads discarded after 7 days |
| Thumbnail | 512 KiB, must start like a JPEG |
| Library page | 500 items |
| Names | Person or phone 64 characters; filename 255 bytes |
| Trash | Purged after 30 days |

### Performance
There are no speed targets or performance tests yet. Home NAS hardware is often modest, so these are the measurements to add, each with a target the maintainer sets for the smallest NAS Lanroll supports:

1. Upload throughput on the home network, compared with copying the same file over SMB. The server should not be the bottleneck.
2. Time to answer a library page and a thumbnail for one person with tens of thousands of items.
3. Memory use while several phones upload at once.
4. Start-up time, including the share check.
5. Time for the hourly clean-up with a full Trash.

A benchmark built on `lanroll-testkit`, which already connects and uploads over real TLS, run in CI, would catch slowdowns between pull requests. Open decision: which numbers count as too slow.

## Building from source

Use this to test a change on a NAS before it is released. *On your computer*, from `server/`:

| To build | Command | Notes |
|---|---|---|
| Container image | `docker buildx build --platform linux/amd64 -f adapters/generic/package/Dockerfile -t ghcr.io/jayskarnam/lanroll:latest --load .` | Use `linux/arm64` for ARM. Copy it to a NAS with `docker save ghcr.io/jayskarnam/lanroll:latest \| gzip > lanroll.tar.gz`, then `docker load -i lanroll.tar.gz` on the NAS |
| Static Linux binary | `rustup target add x86_64-unknown-linux-musl`, then `cargo build --release --locked -p lanroll-server --target x86_64-unknown-linux-musl` | Needs `musl-tools`, `cmake` and `clang` on a Linux computer |
| Synology package | The binary above, then `adapters/synology/package/build.sh target/x86_64-unknown-linux-musl/release/lanroll-server <version> x86_64` | Makes `lanroll-<version>-x86_64.spk` |
| QNAP package | Not scripted yet | See [QNAP](qnap.md#whats-missing-before-qnap-is-supported) |

The release workflow ([`RELEASING.md`](../../RELEASING.md)) runs the same commands.

## Adding a NAS brand

A new brand is one new adapter crate that answers the [adapter interface](interfaces.md#what-a-nas-adapter-implements) and passes the same conformance suite as the others.

1. Copy the closest adapter in `server/adapters/` (Synology or QNAP for a native package, TrueNAS or Unraid for a container) to `server/adapters/<brand>` and rename the crate `lanroll-adapter-<brand>`.
2. From the brand's own documentation, work out where shares are configured and which folders can never be shared. Anything you can't check must stop the server, never let it start.
3. Implement the trait with the shared helpers in `lanroll_adapter_generic::kit` (share-file parsing, the 0700 check, password sign-in, path mapping for containers).
4. Add a cargo feature and a settings section for it in `lanroll-server`, so it is compiled in.
5. Pass the conformance suite on a simulated file system in the crate's tests, then on real hardware, and attach that output to the pull request.
6. Add a `package/` folder, a page in `docs/nas/` modelled on the existing ones, a row in the tables in [NAS onboarding](README.md#how-nas-support-works) and [`NAS_ADAPTERS.md`](../NAS_ADAPTERS.md), and a release job that builds its package.

### Each brand's developer documentation

| Brand | Developer documentation | Used for |
|---|---|---|
| Synology | [Synology DSM 7.2.2 Developer Guide](https://help.synology.com/developer-guide/) | `.spk` packages, `INFO`, privileges, start scripts |
| QNAP | [QDK on GitHub](https://github.com/qnap-dev/QDK) | Building QPKG packages |
| TrueNAS | [Installing custom apps](https://apps.truenas.com/managing-apps/installing-custom-apps/index.html) | Custom apps installed from YAML |
| Unraid | [Community Applications](https://docs.unraid.net/community-applications/) | Container templates and the Apps tab |
