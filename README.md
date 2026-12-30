# Lanroll

> **Your camera roll, on your own network.** Your photos and videos back themselves up to your own NAS as soon as you get home. No cloud, no passwords, and nobody else can get in. That includes other devices on your own Wi-Fi.

**Status:** 🟡 Pre-release. The server is feature-complete (M1–M5) with adapters for Synology, QNAP, TrueNAS and Unraid in beta; the shared phone code is done (M6) and the iPhone app is in review (M7). No release has been published yet.
**Docs:** start at [`docs/`](docs/README.md). To install: [Getting started](docs/getting-started.md).
**License:** MPL-2.0

---

## Why

Existing self-hosted photo tools (Immich, Ente, Syncthing, PhotoPrism) are good, but none of them offer all of these together:

- **Access tied to the device.** Each phone's key is created inside its security chip (Secure Enclave / StrongBox) and can never be copied off it.
- **Closed to everyone else.** The server can't be reached from the internet *or* by any device on your home network that hasn't been paired.
- **A clear plan for a lost phone.** A printed recovery sheet sets up a new phone and cuts off the lost one automatically.
- **Hard to wipe.** Deleting from the app moves files to a trash folder. Nothing is erased for good straight away.

See [How this compares](#how-this-compares) below.

## What it does

| | |
|---|---|
| 📶 **Syncs when you get home** | When the phone joins your home Wi-Fi *and* confirms it's talking to your real NAS, new photos and videos upload. |
| 🔐 **Only paired phones** | Every connection is TLS 1.3 with authentication on both sides (mTLS). Devices without a paired key are turned away during the connection handshake. |
| 📱 **Works on any phone you pair** | Pair a second phone, or a replacement, and it sees the whole library. |
| 🆘 **Lost-phone recovery** | Scan the recovery sheet on a new phone. It gets access, the lost phone is cut off, and you can restore the whole library to the new phone. |
| 🗑️ **Deleting is safe** | Deleting from the NAS needs Face ID or fingerprint, and files sit in trash for 30 days. Deleting a photo on the phone never deletes it from the NAS. |
| 🧬 **Keeps originals** | HEIC, RAW, Live Photos and full-quality video are stored unchanged. Duplicates are skipped by SHA-256 hash. |
| 🗄️ **Any NAS** | NAS support comes from plug-in adapters. A generic one works on any Linux NAS that runs Docker, and anyone can add an adapter for their brand. |
| 📱 **iPhone and Android** | Native apps for both. |
| 👨‍👩‍👧 **Whole household** | Several people can share one NAS. Each has a private library, their own phones and their own recovery sheet. |

## Architecture

```
┌──────────────────────┐        home network only          ┌───────────────────────────┐
│ Phone app            │   TLS 1.3 + mutual auth (mTLS)    │ NAS server (Rust)         │
│ (Swift / Kotlin)     │ ────────────────────────────────▶ │  • NAS identity key       │
│  • connection key +  │   phone pins the NAS's key;       │  • list of paired phones  │
│    approval key in   │   NAS checks the phone's key      │  • photo store (+ trash)  │
│    Secure Enclave /  │   against its paired list         │  • admin page (pairing)   │
│    StrongBox         │                                   │  • NAS adapter (Synology, │
│  • photo watcher     │                                   │    QNAP, TrueNAS, generic)│
└──────────────────────┘                                   └───────────────────────────┘
        ▲                                                             ▲
        │  ways to pair a phone: admin-page QR · approval from a      │
        └──── phone that's already paired · recovery sheet ───────────┘
```

| Part | Built with | Details |
|---|---|---|
| **`server/`** | Rust (rustls, tokio, axum) | [Lanroll server](docs/server.md) |
| **`server/adapters/`** | One Rust crate per NAS brand | [NAS onboarding](docs/nas/README.md) |
| **`app/ios`** | Swift / SwiftUI | [iPhone app](docs/apps/ios.md) |
| **`app/android`** | Kotlin / Jetpack Compose | [Android app](docs/apps/android.md) |
| **`app/shared`** | Kotlin Multiplatform | [Shared code](docs/apps/shared.md) |
| Phone ↔ NAS API | HTTPS, TLS 1.3 + mTLS | [Interfaces](docs/nas/interfaces.md), [`docs/PROTOCOL.md`](docs/PROTOCOL.md) |

## Security in one paragraph

The phone and NAS authenticate each other with **TLS 1.3 mutual authentication using ECDSA P-256 keys**. Each phone has two private keys created in its security chip that can't be exported: a connection key used for background sync, and an approval key that needs Face ID, fingerprint or the passcode for every delete or access change. Each phone stores the NAS's key at pairing and won't talk to anything else. The NAS accepts only keys on its list of paired phones, and any phone on that list can be revoked. There are no passwords in the normal flow. The recovery secret is 128 bits of randomness, and the NAS stores only an Argon2id hash of it. The service has no internet exposure, and the photo folder is kept out of the NAS's file shares (SMB/NFS). There is **no home-made cryptography**. The full details are in [`docs/THREAT_MODEL.md`](docs/THREAT_MODEL.md), and vulnerability reporting is in [`SECURITY.md`](SECURITY.md).

## Pairing and recovery

| Situation | How a phone gets access |
|---|---|
| First phone | Scan the one-time QR code on the NAS admin page (valid 5 minutes, single use) |
| New phone, old one still works | Approve the new phone from the old one with Face ID or fingerprint |
| **Phone lost** | Scan the **recovery sheet** on the home network. The lost phone is cut off automatically and a new sheet is made. |
| Phone *and* recovery sheet lost | Log in to the NAS admin page and scan a new pairing QR code |

Photos taken since the phone last synced at home exist only on that phone, so they can't be recovered if it's lost. The app shows when it last synced and nudges you if it's been a while.

## Roadmap

**Where we are:** the server and both apps are built and pass their tests. Nothing is released yet, and the apps haven't been tried on real phones. Next come real-device testing, the gaps listed below, and a security review.

### Done

| | Milestone | What it brought | Merged |
|---|---|---|---|
| ✅ | **M0** Design | Design, threat model, protocol, decision records | – |
| ✅ | **M1** Server core | People, phone certificates, TLS 1.3 with both sides proving who they are, pairing, adapter interface and conformance suite | [#1](https://github.com/jayskarnam/lanroll/pull/1) |
| ✅ | **M2** Uploads | Resumable uploads, no duplicates, untouched originals, thumbnails | [#2](https://github.com/jayskarnam/lanroll/pull/2) |
| ✅ | **M3** Library and safety | Browse, download, signed approvals, Trash, restore, delete for good | [#3](https://github.com/jayskarnam/lanroll/pull/3) |
| ✅ | **M4** Phones and recovery | Approve and remove phones, recovery sheets, lockouts, admin page | [#4](https://github.com/jayskarnam/lanroll/pull/4) |
| ✅ | **M5** NAS adapters | Synology, QNAP, TrueNAS and Unraid, all in beta until tested on real hardware | [#5](https://github.com/jayskarnam/lanroll/pull/5) |
| ✅ | **M6** Shared phone code | API client, backup engine, code and QR formats | [#6](https://github.com/jayskarnam/lanroll/pull/6) |
| ✅ | **M7** iPhone app | Pairing, backup, library, Trash, phones, recovery | [#7](https://github.com/jayskarnam/lanroll/pull/7) |
| ✅ | **M8** Android app | The same, plus automatic backup when joining Wi-Fi, saving originals to the phone, and a simulated NAS for trying it | [#9](https://github.com/jayskarnam/lanroll/pull/9) |

### In progress

| | What | Why | |
|---|---|---|---|
| 🚧 | App and NAS tell each other their versions | An app can say "update your NAS" instead of showing an error | [#10](https://github.com/jayskarnam/lanroll/pull/10) |

### Planned before 1.0

| | What | Where |
|---|---|---|
| ⬜ | Try both apps on real phones: camera scanning, fingerprint and face unlock, background backup | Apps |
| ⬜ | Back up by itself on arriving home. Today this waits until iOS allows it or the app is opened | iPhone |
| ⬜ | Notice new photos, and keep uploading after the app is suspended | iPhone |
| ⬜ | Lock the library behind Face ID | iPhone |
| ⬜ | Save originals back to the phone | iPhone |
| ⬜ | Show the newest activity first | iPhone |
| ⬜ | "Restore all to this phone" after a lost phone | Both apps |
| ⬜ | Make missing thumbnails again from the original | Both apps |
| ⬜ | Run the conformance suite on a real Synology, QNAP, TrueNAS and Unraid | NAS |
| ⬜ | **M9** Security review and adversarial testing | All |
| ⬜ | **v1.0.0** First stable release ([`RELEASING.md`](RELEASING.md)) | All |

### Under consideration

- Have the NAS check that an Android phone's keys really are in secure hardware.
- Sharing albums between people on the same NAS.

Remote access isn't planned: Lanroll works on the home network only ([ADR-0007](docs/adr/0007-home-network-only.md)).

Each app's own list of gaps is in its design document: [iPhone](app/ios/DESIGN.md#known-gaps), [Android](app/android/DESIGN.md#known-gaps). A pull request that finishes something here updates this section. Every change keeps test coverage at **95% or higher** ([`docs/TESTING.md`](docs/TESTING.md)).

## Open decisions

Decided: Rust server, native iPhone + Android apps, every NAS through adapters, MPL-2.0, two keys per phone, several users per NAS, home network only, thumbnails made on the phone. The reasons are in [`docs/adr/`](docs/adr/README.md).

Still open: sharing albums between users (deferred).

## How this compares

| | Lanroll | Immich | Ente (self-hosted) | Syncthing |
|---|---|---|---|---|
| Runs on a home NAS | ✅ | ✅ | ⚠️ needs S3-compatible storage | ✅ |
| Device keys locked in the security chip | ✅ | ❌ (imported .p12) | ❌ | ❌ |
| Unpaired home-network devices blocked | ✅ by design | ⚠️ with a reverse proxy + mTLS | ❌ | ✅ (device IDs) |
| Lost-phone recovery that cuts off the old phone | ✅ | ⚠️ password login | ✅ recovery key | ❌ |
| Deleting can't wipe the library | ✅ 30-day trash | ✅ trash | ✅ trash | ❌ deletes sync both ways |
| Full photo-gallery features (search, faces, albums) | ❌ not a goal | ✅ | ✅ | ❌ |

If you want a full photo gallery, use Immich or Ente. Lanroll focuses only on **secure, automatic backup and recovery**.

## Contributing

Contributions are welcome, especially **adapters for more NAS brands** ([Adding a NAS brand](docs/nas/extending.md#adding-a-nas-brand)). Start with [`CONTRIBUTING.md`](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md). If you're an AI coding agent, read [`AGENTS.md`](AGENTS.md) first.

## License

Mozilla Public License 2.0 (MPL-2.0). See `LICENSE`. Changes to Lanroll's own files must stay open source; you can combine Lanroll with code under other licenses.
