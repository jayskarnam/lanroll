# Testing

Lanroll guards private photos, so tests aren't optional. **Every PR must keep line coverage at 95% or higher**, and every security rule in [`../AGENTS.md`](../AGENTS.md) must have a test proving it holds.

## Coverage rule
| Code | Tool | Required |
|---|---|---|
| Rust server (whole workspace) | `cargo llvm-cov` | **≥ 95% lines**, enforced in CI (`--fail-under-lines 95`) |
| Kotlin Multiplatform `app/shared` | Kover | **≥ 95% lines** |
| iOS app logic (`app/ios`) | Xcode coverage (`xccov`) | **≥ 95% lines**, excluding generated code and SwiftUI previews |
| Android app logic (`app/android`) | Kover / JaCoCo | **≥ 95% lines**, excluding generated code and Compose previews |

- Coverage may never go down in a PR, even if it stays above 95%.
- Excluding code from coverage needs a comment explaining why and maintainer approval. Only generated code, previews and the `main()` wiring may be excluded.
- Coverage is a floor, not the goal. A line that runs but isn't checked by an assertion doesn't count as tested in review.

Run it locally:
```bash
cd server
cargo llvm-cov --workspace --fail-under-lines 95 \
  --ignore-filename-regex '(crates/lanroll-server/src/main\.rs|/tests/|/tests\.rs)'
cargo llvm-cov --workspace --html   # report in target/llvm-cov/html
```
If `llvm-tools` can't be installed on your machine, `cargo tarpaulin --workspace --exclude-files 'crates/lanroll-server/src/main.rs' --exclude-files '*/tests/*' --exclude-files '*/tests.rs'` gives the same measurement. Test code itself is not counted.

## Test levels
| Level | What | Where |
|---|---|---|
| Unit | Single functions and types: secret handling, hashing, nonce checks, path building, rate limiter | `#[cfg(test)]` modules next to the code |
| Integration | The real server over **real TLS 1.3** on real sockets, with phone keys and certificates made by `lanroll-testkit` | `server/crates/lanroll-server/tests/` |
| Security (negative) | Everything that must be **refused** (list below) | `server/crates/lanroll-server/tests/security_*.rs` |
| Adapter conformance | The shared suite every NAS adapter must pass | `lanroll-adapter-api` (`--features conformance`) |
| Property | Random inputs for upload resume, ranges, recovery-code parsing | `proptest` |
| Fuzz | Parsers of untrusted input (JSON bodies, headers, recovery codes) | `server/fuzz/` with `cargo fuzz` (nightly CI job) |
| App | Unit tests for shared logic; UI tests for pairing, recovery, delete | `app/*/` |

## Required security tests
Each of these must exist as a named test, and must fail if the protection is removed.

**TLS and access**
- TLS 1.2 client is rejected; plain HTTP is rejected
- Client with no certificate can reach only the five pairing/recovery endpoints
- Client certificate not signed by the phone CA is rejected
- Certificate of a **revoked** phone is rejected, including on an already-open connection
- Connection from outside the home subnets is rejected
- Phone with a wrong pinned NAS fingerprint refuses to connect (app tests)

**Pairing and recovery**
- Pairing secret: wrong, reused, expired → refused, in constant time
- Recovery secret: wrong → refused; correct → works once only; old sheet stops working
- 6th recovery attempt within an hour → locked out until cleared on the admin page
- Recovery revokes the lost phones by default, and only that user's phones
- Approving a new phone: wrong code, expired request, or a phone of **another user** → refused

**Approvals**
- Delete, purge, approve and revoke without an approval signature → `approval_required`
- Signature from the wrong key, over a different method/path/body, or with a reused or expired nonce → refused

**Multi-user isolation**
- User A can't list, download, delete, restore or thumbnail user B's assets, even by guessing IDs
- Uploading a file user B already has is **not** reported as a duplicate to user A
- User A's devices list doesn't show user B's phones

**Storage and delete**
- Delete moves to trash; nothing is erased before purge
- Trash items are purged after 30 days and not before
- Upload whose bytes don't match the declared SHA-256 is rejected and nothing is stored
- Path traversal in any ID or filename is rejected
- Thumbnail over 512 KB, or not starting with a JPEG header, is rejected

**Logging**
- Secrets, keys, recovery codes and filenames never appear in log output (captured-log test)

## Continuous integration
Every PR runs: `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`, the coverage check, and a dependency audit. Fuzzing runs nightly. A PR can't be merged unless all of these pass.
