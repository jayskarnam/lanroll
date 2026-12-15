# Contributing to Lanroll

Thanks for helping. Lanroll protects people's private photos, so a few rules matter more than usual.

## Before you start
- Read [`docs/DESIGN.md`](docs/DESIGN.md) and [`docs/THREAT_MODEL.md`](docs/THREAT_MODEL.md).
- For anything larger than a small fix, open an issue first so we can agree on the approach.
- **Found a security problem?** Don't open an issue. See [`SECURITY.md`](SECURITY.md).

## Ways to help
| You want to… | Start here |
|---|---|
| Add support for a NAS | [`docs/NAS_ADAPTERS.md`](docs/NAS_ADAPTERS.md#adding-a-new-nas-step-by-step) |
| Work on the server (Rust) | [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) |
| Work on the apps (Swift / Kotlin) | [`docs/MOBILE.md`](docs/MOBILE.md) |
| Change the API | [`docs/PROTOCOL.md`](docs/PROTOCOL.md), plus a matching update to `DESIGN.md` |
| Propose a big design change | Write a new ADR in [`docs/adr/`](docs/adr/) |

## Pull requests
- Keep them small: one roadmap item or one fix each.
- Behavior changes update `docs/DESIGN.md` (and `PROTOCOL.md` if the API changes) in the same PR.
- Changes to pairing, recovery, TLS, approval signatures or delete need **negative tests**: an unpaired client, a revoked client, a wrong NAS key, a reused or expired secret, too many attempts, a missing or invalid approval signature.
- Server code: `cargo fmt`, `cargo clippy -- -D warnings` and `cargo test` must pass. No `unsafe`.
- **Coverage must stay at 95% or higher and must not drop.** See [`docs/TESTING.md`](docs/TESTING.md).
- Commit messages in the imperative mood ("Add pairing endpoint").

## Security rules
The full list is in [`AGENTS.md`](AGENTS.md#3-security-rules-must--must-not). It applies to humans too. In short: TLS 1.3 with mutual authentication only, keys stay in hardware, no home-made crypto, no internet exposure, deletes go through the trash, and nothing sensitive in logs.

## License
By contributing, you agree your contribution is licensed under the [MPL-2.0](LICENSE).
