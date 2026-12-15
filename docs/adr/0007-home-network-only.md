# ADR-0007: Home network only, no remote access

- Status: Accepted
- Date: 2026-12-14

## Context
An optional WireGuard mode for syncing away from home was an open question.

## Decision
Lanroll works **only on the home network**. There is no WireGuard mode, relay, tunnel or other remote access, and the server rejects connections from outside the adapter's home subnets.

## Why
- Keeps the attack surface as small as possible: nothing reachable from the internet.
- Matches the core promise: photos sync when you get home.
- Simpler to build, test and explain.

## Trade-offs
- Nothing backs up while you're away, so photos taken on a trip exist only on the phone until you get home. The app shows the last sync time and nudges the user.

## Alternatives considered
- **Optional WireGuard mode:** convenient for long trips, but adds a second way in and much more to secure. Can be revisited with a new ADR if there's strong demand.
