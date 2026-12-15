# ADR-0004: License under MPL-2.0

- Status: Accepted
- Date: 2026-12-14

## Context
Lanroll is open source. Candidates were MIT, Apache-2.0, MPL-2.0 and AGPL-3.0. The apps need to be publishable on Apple's App Store and Google Play.

## Decision
Mozilla Public License 2.0.

## Why
- **Changes to Lanroll's own files must stay open.** For a privacy tool, the pairing, crypto and sync code is what people most need to be able to inspect.
- **Works with app stores.** Unlike GPL/AGPL, MPL-2.0 doesn't conflict with App Store terms (Firefox for iOS uses it).
- **Includes a patent grant**, which MIT lacks.
- Lanroll can be combined with code under other licenses, since the copyleft applies per file.

## Alternatives considered
- **MIT / Apache-2.0:** maximum adoption, but anyone could ship a closed, modified version of the security code.
- **AGPL-3.0:** strongest openness (used by Immich and Ente), but conflicts with App Store distribution unless every contributor signs an agreement.
