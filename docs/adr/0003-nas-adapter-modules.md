# ADR-0003: NAS support through adapter modules

- Status: Accepted
- Date: 2026-12-14

## Context
Lanroll should run on any NAS. Brands differ in how they package apps, where volumes live, how users and file shares are managed, and how admins sign in. The maintainer wants anyone to be able to add support for a new NAS.

## Decision
- Each NAS brand is a separate crate under `server/adapters/<name>/` implementing the `NasAdapter` trait from `lanroll-adapter-api`.
- The core server contains **no** brand-specific code.
- Adapters are compiled in as cargo features. At start, the first adapter whose `detect()` is true is used. `generic` (Docker/systemd on any Linux) is the fallback and ships first.
- Every adapter must pass a shared **conformance suite**, run on real hardware or an official VM, before merging.

Details: [`../NAS_ADAPTERS.md`](../NAS_ADAPTERS.md).

## Why
- Contributors can add a NAS without touching security-critical core code.
- The conformance suite makes "the photo folder isn't reachable over file shares" a tested property of every adapter, not a promise.

## Trade-offs
- Compiled-in adapters (not runtime plugins) mean a new NAS needs a new release. That's deliberate: loading code at runtime would be a security risk.
- Conformance tests need real NAS hardware or VMs, which slows down contributions a little.

## Alternatives considered
- **Docker only, no adapters:** simplest, but it can't check share settings or use the NAS's own admin login, and some NAS models can't run Docker.
- **Runtime plugins (dynamic libraries or scripts):** easier to add, but they would let unreviewed code run inside the server.
