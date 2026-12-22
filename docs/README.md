# Lanroll documentation

Lanroll backs up the photos and videos on your phones to a NAS on your home network, automatically, as soon as each phone gets home. Only phones you have paired can reach it: nothing on the internet can, and neither can any other device on your Wi-Fi. A lost phone is replaced with a printed recovery sheet, which also cuts the lost phone off.

This folder is the project's documentation. Start here, then follow the link for the part you work on.

## How Lanroll works

```
 Phone app (iPhone, Android)                         Lanroll server (on the NAS)
 ┌───────────────────────────┐   home network only   ┌──────────────────────────────┐
 │ two keys in the phone's   │   TLS 1.3, both sides │ phone API      (port 8443)   │
 │ security chip             │ ────────────────────▶ │ admin page     (port 8444)   │
 │ backs up new photos,      │   prove who they are  │ photo store, private to the  │
 │ browses, deletes to Trash │                       │ server, never a file share   │
 └───────────────────────────┘                       │ NAS adapter (Synology, QNAP, │
                                                     │ TrueNAS, Unraid, Linux)      │
                                                     └──────────────────────────────┘
```

Three parts, each with its own page:

### The Lanroll server
A Rust program that runs on the NAS. It accepts connections only from paired phones on the home network, stores each person's photos in a private folder, keeps deleted items in a Trash for 30 days, and serves an admin page where someone adds people and pairs their first phone.
Code: [`server/`](../server/) · Read more: [Lanroll server](server.md)

### NAS support
Everything that differs between NAS brands (where a private folder can live, how to tell it isn't shared, how to install) is in one adapter per brand. Adapters exist for Synology, QNAP, TrueNAS, Unraid and any Linux machine with Docker.
Code: [`server/adapters/`](../server/adapters/) · Read more: [NAS onboarding](nas/README.md)

### The phone apps
Native apps that create the phone's keys in its security chip, pair with the NAS, back up new photos when the phone is home, and ask for Face ID or a fingerprint before anything dangerous. Logic they share (API client, sync engine, code formats) is written once in Kotlin Multiplatform.
- **iPhone** (Swift, SwiftUI): code [`app/ios/`](../app/ios/) · [iPhone app](apps/ios.md)
- **Android** (Kotlin, Jetpack Compose): code [`app/android/`](../app/android/) · [Android app](apps/android.md)
- **Shared code** (Kotlin Multiplatform): code [`app/shared/`](../app/shared/) · [Shared code](apps/shared.md)

## Where to start

| You want to | Read |
|---|---|
| Install Lanroll and back up your first photo | [Getting started](getting-started.md) |
| Run Lanroll on your NAS, or add a new NAS brand | [NAS onboarding](nas/README.md) |
| Work on the server | [Lanroll server](server.md), then [`ARCHITECTURE.md`](ARCHITECTURE.md) |
| Work on an app | Design: [iPhone](../app/ios/DESIGN.md), [Android](../app/android/DESIGN.md), [shared code](../app/shared/DESIGN.md). Guide: [iPhone](apps/ios.md), [Android](apps/android.md), [shared code](apps/shared.md) |
| Report a security problem | [`SECURITY.md`](../SECURITY.md), never a public issue |
| Contribute | [`CONTRIBUTING.md`](../CONTRIBUTING.md); AI agents start with [`AGENTS.md`](../AGENTS.md) |

## All documents

**Guides** (how to do things)

| Document | What it covers |
|---|---|
| [Getting started](getting-started.md) | From a fresh download to a phone backing up: build and test, install, first-time setup, checking it works |
| [NAS onboarding](nas/README.md) | Preparing a NAS, the settings file, and one page per NAS: [Synology](nas/synology.md), [QNAP](nas/qnap.md), [TrueNAS](nas/truenas.md), [Unraid](nas/unraid.md), [Linux with Docker](nas/linux.md) |
| [Interfaces](nas/interfaces.md) | What the server offers phones and admins, and what every NAS adapter must implement |
| [Extending and testing](nas/extending.md) | Adding an API, customizing a NAS, testing, guardrails and performance, adding a NAS brand |
| [Lanroll server](server.md), [iPhone app](apps/ios.md), [Android app](apps/android.md), [Shared code](apps/shared.md) | Each part: what it does, how it's built, how to run and test it |

**Reference** (the specification; these win when anything disagrees)

| Document | What it defines |
|---|---|
| [`DESIGN.md`](DESIGN.md) | What Lanroll does: pairing, recovery, sync, delete, access rules |
| [`THREAT_MODEL.md`](THREAT_MODEL.md) | Who Lanroll defends against, and what's out of scope |
| [`PROTOCOL.md`](PROTOCOL.md) | Every request and answer between phones, the admin page and the server |
| [`NAS_ADAPTERS.md`](NAS_ADAPTERS.md) | The adapter trait, the rules adapters follow, the conformance suite |
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | Code layout, crates, data on disk |
| [`MOBILE.md`](MOBILE.md) | Keys, TLS and background sync on iOS and Android |
| [Android app design](../app/android/DESIGN.md), [iPhone app design](../app/ios/DESIGN.md), [shared code design](../app/shared/DESIGN.md) | Each app's use cases, where its code starts, business logic, design decisions and known gaps. They live next to the code |
| [`TESTING.md`](TESTING.md) | Test levels, required security tests, the 95% coverage rule |
| [`adr/`](adr/README.md) | Why each major decision was made |

**Project**

| Document | What it covers |
|---|---|
| [`CHANGELOG.md`](../CHANGELOG.md) | What changed in each release |
| [`RELEASING.md`](../RELEASING.md) | Versions, branches, and how a release is made |
| [`CONTRIBUTING.md`](../CONTRIBUTING.md), [`CODE_OF_CONDUCT.md`](../CODE_OF_CONDUCT.md) | How to contribute, and how we treat each other |
| [`SECURITY.md`](../SECURITY.md) | How to report a vulnerability |

## Words used in these docs

| Word | Meaning |
|---|---|
| Person | Someone with a library on the NAS. Each person has their own photos, phones and recovery sheet |
| Phone | A paired device. Its keys never leave its security chip |
| Admin | Whoever signs in to Lanroll's admin page to add people and pair their first phone |
| Photo store | The server's private folder on the NAS: database, keys, photos. Never a file share |
| NAS key | The server's long-term TLS identity. Phones pin its fingerprint |
| Connection key, approval key | The phone's two hardware keys. The first proves who it is on every connection; the second signs dangerous actions and needs Face ID or a fingerprint |
| Pairing code | A one-time code, shown as a QR code on the admin page, valid 5 minutes |
| Recovery sheet | A printable QR code and written code that sets up a new phone and cuts off a lost one |
| Trash | Where deleted items wait 30 days before they are removed for good |
| Adapter | The part of the server that knows one NAS brand |
| Home network | The NAS's local network(s). Nothing else may connect |
