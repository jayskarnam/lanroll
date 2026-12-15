# Lanroll

> **Your camera roll, on your own network.** Your photos and videos back themselves up to your own NAS as soon as you get home. No cloud, no passwords, and nobody else can get in. That includes other devices on your own Wi-Fi.

**Status:** 🟡 Design phase. There's no runnable code yet. The design is in [`docs/DESIGN.md`](docs/DESIGN.md) and the threat model is in [`docs/THREAT_MODEL.md`](docs/THREAT_MODEL.md).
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

## Architecture

```
┌──────────────────────┐        home network only          ┌───────────────────────────┐
│ Phone app            │   TLS 1.3 + mutual auth (mTLS)    │ NAS server (Docker)       │
│  • device key in     │ ────────────────────────────────▶ │  • NAS identity key       │
│    Secure Enclave /  │   phone pins the NAS's key;       │  • list of paired phones  │
│    StrongBox         │   NAS checks the phone's key      │  • photo store (+ trash)  │
│  • photo watcher     │   against its paired list         │  • admin page (pairing)   │
│  • upload/restore    │                                   │                           │
└──────────────────────┘                                   └───────────────────────────┘
        ▲                                                             ▲
        │  ways to pair a phone: admin-page QR · approval from a      │
        └──── phone that's already paired · recovery sheet ───────────┘
```

Two components:

- **`server/`** is a single service in a Docker container. It listens on the home network only.
- **`app/`** is the phone app. It watches the photo library, then uploads, browses, restores and deletes.

## Security in one paragraph

The phone and NAS authenticate each other with **TLS 1.3 mutual authentication using ECDSA P-256 keys**. Each phone's private key is created in its security chip, can't be exported, and only works after Face ID, fingerprint or the phone passcode. Each phone stores the NAS's key at pairing and won't talk to anything else. The NAS accepts only keys on its list of paired phones, and any phone on that list can be revoked. There are no passwords in the normal flow. The recovery secret is 128 bits of randomness, and the NAS stores only an Argon2id hash of it. The service has no internet exposure, and the photo folder is kept out of the NAS's file shares (SMB/NFS). There is **no home-made cryptography**. The full details are in [`docs/THREAT_MODEL.md`](docs/THREAT_MODEL.md), and vulnerability reporting is in [`SECURITY.md`](SECURITY.md).

## Pairing and recovery

| Situation | How a phone gets access |
|---|---|
| First phone | Scan the one-time QR code on the NAS admin page (valid 5 minutes, single use) |
| New phone, old one still works | Approve the new phone from the old one with Face ID or fingerprint |
| **Phone lost** | Scan the **recovery sheet** on the home network. The lost phone is cut off automatically and a new sheet is made. |
| Phone *and* recovery sheet lost | Log in to the NAS admin page and scan a new pairing QR code |

Photos taken since the phone last synced at home exist only on that phone, so they can't be recovered if it's lost. The app shows when it last synced and nudges you if it's been a while.

## Roadmap

- [ ] **M1** Server: keys, list of paired phones, pairing through the admin-page QR code
- [ ] **M2** Upload pipeline (resumable uploads, SHA-256 de-duplication, originals preserved)
- [ ] **M3** Automatic sync on arriving home (iOS background limits, Android background jobs)
- [ ] **M4** Browse, download, restore, delete (with trash)
- [ ] **M5** Approving new phones from a paired phone, recovery sheet, revoking phones
- [ ] **M6** Security review and adversarial tests

## Open decisions

These are tracked in [`docs/DESIGN.md#open-decisions`](docs/DESIGN.md#open-decisions):

- Mobile platform(s) for the first release: iOS, Android or both
- Server language and stack
- Single user vs. several users with separate libraries
- Strictly home-only vs. optional WireGuard access when away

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

Contributions are welcome once M1 has started. Until then, comment on design issues. If you're an AI coding agent, read [`AGENTS.md`](AGENTS.md) first.

## License

Mozilla Public License 2.0 (MPL-2.0). See `LICENSE`. Changes to Lanroll's own files must stay open source; you can combine Lanroll with code under other licenses.
