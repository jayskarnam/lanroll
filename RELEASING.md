# Releasing Lanroll

This page defines how Lanroll is versioned, which branches and tags exist, and how a maintainer publishes a release. Users always install the latest release ([Getting started](docs/getting-started.md#1-get-the-latest-release)).

## Versions

Lanroll follows [Semantic Versioning](https://semver.org/): `MAJOR.MINOR.PATCH`.

| Change | Bump | Example |
|---|---|---|
| A fix that changes nothing anyone relies on | PATCH | 1.2.0 → 1.2.1 |
| New features, new API requests or fields, new NAS adapters, all backwards compatible | MINOR | 1.2.1 → 1.3.0 |
| Anything that breaks paired phones, the phone API (`/v1/` → `/v2/`), the settings file or the photo store's format | MAJOR | 1.3.0 → 2.0.0 |

Before 1.0.0, a MINOR bump may break things, and the release notes say so. Pre-releases add a suffix: `1.3.0-rc.1`.

A new optional feature that phones use also gets a name in `FEATURES` (`server/crates/lanroll-api/src/lib.rs`) and in [`PROTOCOL.md`](docs/PROTOCOL.md#the-nas-itself), so apps can tell which NASes have it.

The version lives in one place for the server, `version` under `[workspace.package]` in `server/Cargo.toml`, and the tag must match it.

## Branches and tags

| Name | What it is |
|---|---|
| `main` | Development. Always builds and passes CI, but may hold unreleased work |
| `vX.Y.Z` tags | Releases. Each points at the exact commit that was built and published |
| `release/X.Y` branches | Created only when an older release needs a fix after `main` has moved on. Fixes land on `main` first, then are cherry-picked |

Users check out the newest `vX.Y.Z` tag that has no pre-release suffix.

## What a release publishes

Pushing a `vX.Y.Z` tag runs [`.github/workflows/release.yml`](.github/workflows/release.yml), which:

1. Checks the tag matches the version in `server/Cargo.toml`.
2. Runs the full server checks again (format, clippy, tests, 95% coverage, dependency audit).
3. Builds and pushes the container image `ghcr.io/jayskarnam/lanroll:X.Y.Z` for `linux/amd64` and `linux/arm64`, and moves `latest` to it (not for pre-releases).
4. Builds the static binary `lanroll-server-X.Y.Z-x86_64-linux-musl` and the Synology package `lanroll-X.Y.Z-x86_64.spk`.
5. Creates the GitHub release with those files, their SHA-256 sums, and the notes from `CHANGELOG.md`.

The phone apps are released through the App Store and Google Play separately; their versions follow the same rules.

## Making a release

1. Make sure `main` is green and the milestone's issues are closed.
2. On a branch, set the version in `server/Cargo.toml`, run `cargo build` so `Cargo.lock` updates, and move the **Unreleased** entries in `CHANGELOG.md` under a new heading `## [X.Y.Z] - YYYY-MM-DD`.
3. Open a pull request titled `Release X.Y.Z`, get it reviewed and merge it.
4. Tag the merge commit and push the tag:

   ```sh
   git checkout main && git pull
   git tag -s vX.Y.Z -m "Lanroll X.Y.Z"
   git push origin vX.Y.Z
   ```
5. Watch the Release workflow. When it finishes, check the release page lists the image, the binary, the `.spk` and the sums, and install it on at least one NAS with [Getting started](docs/getting-started.md).
6. If something is wrong, delete the GitHub release and the tag, fix it on `main`, and release the next PATCH version. Never move a published tag.

## Security releases
Fixes for reported vulnerabilities follow [`SECURITY.md`](SECURITY.md): they are prepared privately, released as a PATCH on every supported line, and announced in the release notes once users can upgrade.
