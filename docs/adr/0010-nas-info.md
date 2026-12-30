# ADR-0010: The NAS tells the app its version and features

- Status: Accepted
- Date: 2026-12-22

## Context
Phones update by themselves from a store. The NAS is updated by hand. So people will run apps and servers of different ages, and until now neither side could tell: an app using something its NAS doesn't have would only get a plain error.

## Decision
- The server answers `GET /v1/info` with its version, the API versions it speaks, and the **optional features added since the first release** ([`PROTOCOL.md`](../PROTOCOL.md#the-nas-itself)).
- Everything in the first release is always there and is never listed.
- The app compares API versions. With none in common, it pauses backups and says whether to update the NAS or the app.
- The app hides an optional feature the NAS doesn't list.
- A NAS that answers `not_found` is treated as having exactly the first release's features.
- Only paired phones get an answer. It is never used for a security decision; the server still checks every request.

## Why
- People see what to do ("update your NAS") instead of an error.
- It has to be in the first public release: apps already on phones can't learn to ask later.
- A stranger on the network can't look up the version to find known holes.

## Trade-offs
- One small extra request when the app opens and before a backup that has something to send.
- Every new optional feature needs a name in the server, in `PROTOCOL.md`, and a check in the apps.

## Alternatives considered
- **Compare server version numbers in the app:** the app would need a table of which version has what, and couldn't know about versions released after it.
- **Version in a header on every response:** no extra request, but it would also reach phones that aren't paired yet.
- **Remote feature flags from a cloud service:** Lanroll has no cloud ([ADR-0007](0007-home-network-only.md)).
