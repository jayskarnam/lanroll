# Contributing to Lanroll

Thanks for helping. Lanroll protects people's private photos, so a few rules matter more than usual.

## Before you start
- Read [`docs/DESIGN.md`](docs/DESIGN.md) and [`docs/THREAT_MODEL.md`](docs/THREAT_MODEL.md).
- For anything larger than a small fix, open an issue first so we can agree on the approach.
- **Found a security problem?** Don't open an issue. See [`SECURITY.md`](SECURITY.md).

## Ways to help
| You want to… | Start here |
|---|---|
| Set up a development copy | [Getting started](docs/getting-started.md) |
| Add support for a NAS | [Adding a NAS brand](docs/nas/extending.md#adding-a-nas-brand) |
| Work on the server (Rust) | [Lanroll server](docs/server.md), [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) |
| Work on the apps (Swift / Kotlin) | [iPhone app](docs/apps/ios.md), [Android app](docs/apps/android.md), [Shared code](docs/apps/shared.md) |
| Change or add an API | [Adding an API](docs/nas/extending.md#adding-an-api), [`docs/PROTOCOL.md`](docs/PROTOCOL.md) |
| Propose a big design change | Write a new ADR in [`docs/adr/`](docs/adr/) |

## Branches and workflow
- Fork the repository and branch from `main`. Name branches after what they do: `fix/upload-resume`, `feat/qnap-build`, `docs/nas-pages`.
- `main` is always releasable: it must build and pass every check. Releases are tags on `main` (and on `release/X.Y` branches for fixes to an older release); see [`RELEASING.md`](RELEASING.md).
- Open a pull request against `main` and fill in the template. Every pull request needs passing CI and a maintainer's review; changes to auth, crypto, TLS, pairing, recovery, delete or adapters need the maintainer specifically.
- Add a line to [`CHANGELOG.md`](CHANGELOG.md) under **Unreleased** for anything a user or NAS installer would notice.

## Pull requests
- Keep them small: one roadmap item or one fix each.
- Behavior changes update `docs/DESIGN.md` (and `PROTOCOL.md` if the API changes) in the same PR.
- Changes to pairing, recovery, TLS, approval signatures or delete need **negative tests**: an unpaired client, a revoked client, a wrong NAS key, a reused or expired secret, too many attempts, a missing or invalid approval signature.
- Server code: `cargo fmt`, `cargo clippy -- -D warnings` and `cargo test` must pass. No `unsafe`.
- **Coverage must stay at 95% or higher and must not drop.** See [`docs/TESTING.md`](docs/TESTING.md).
- Commit messages in the imperative mood ("Add pairing endpoint").

## Documentation
The docs are the spec, and they live next to the code. A pull request that changes behaviour updates the matching page in the same pull request: [`docs/README.md`](docs/README.md) lists every page and what it owns. Guides (getting started, NAS pages) say how to do things; reference documents (`DESIGN.md`, `PROTOCOL.md`, `NAS_ADAPTERS.md`) define what is true, and win when the two disagree.

## Security rules
The full list is in [`AGENTS.md`](AGENTS.md#3-security-rules-must--must-not). It applies to humans too. In short: TLS 1.3 with mutual authentication only, keys stay in hardware, no home-made crypto, no internet exposure, deletes go through the trash, and nothing sensitive in logs.

## License
By contributing, you agree your contribution is licensed under the [MPL-2.0](LICENSE).
