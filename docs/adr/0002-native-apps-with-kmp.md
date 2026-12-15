# ADR-0002: Native apps with shared Kotlin Multiplatform logic

- Status: Accepted
- Date: 2026-12-14

## Context
Lanroll needs iPhone and Android apps. Every TLS connection must use a private key held in the phone's security chip (Secure Enclave / StrongBox), and syncing has to run in the background under each platform's own rules.

## Decision
- Native UI and platform code: **Swift / SwiftUI** on iOS, **Kotlin / Jetpack Compose** on Android.
- Shared, platform-independent logic in **Kotlin Multiplatform** (`app/shared`): protocol models, sync engine, upload state machine, recovery-sheet format.
- Keys, TLS and background scheduling stay native. The shared code reaches the network only through a `Transport` interface that each app implements.

## Why
- Hardware-backed client certificates and background uploads need direct use of each platform's APIs. Cross-platform UI frameworks (Flutter, React Native) would need native bridges for exactly the parts that matter most.
- Kotlin Multiplatform shares the logic without forcing a shared UI, so each app still looks and behaves natively.

## Trade-offs
- Two UI codebases to maintain.
- iOS developers need some Kotlin to work on shared logic.

## Alternatives considered
- **Flutter / React Native:** one UI, but the security and background parts would still be native, through plugin bridges.
- **Two fully separate native apps:** simplest tooling, but the sync and protocol logic would be written twice and could drift apart.
