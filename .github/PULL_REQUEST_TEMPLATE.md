## What and why
<!-- One milestone item or one fix. Link the issue. -->

## How it was tested
<!-- Commands run, and for adapters the conformance output (simulated, and real hardware if you have it). -->

## Checklist
- [ ] `cargo fmt`, `cargo clippy -- -D warnings` and the tests pass; coverage is at least 95% and didn't drop
- [ ] Auth, pairing, recovery, TLS or delete changes have negative tests (unpaired, revoked, wrong NAS key, reused or expired secret, too many attempts)
- [ ] Docs updated in this pull request: the guide pages and, for behaviour or API changes, `DESIGN.md` / `PROTOCOL.md`
- [ ] `CHANGELOG.md` has a line under Unreleased, if a user or installer would notice
- [ ] No secrets, keys, codes or identifying filenames in logs or test output
