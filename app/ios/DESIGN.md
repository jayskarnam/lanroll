# iPhone app: design

What the app does, where the code starts, how the logic works, and why it's built this way. For building and testing, see the [guide](../../docs/apps/ios.md).

This page covers the iPhone app only. Rules for the whole product (pairing, recovery, deleting, access) are in [`docs/DESIGN.md`](../../docs/DESIGN.md), which wins if the two disagree.

## In short
The app backs up the iPhone's photos and videos to the person's own NAS over the home network. The person can also browse and delete what's on the NAS, and manage which phones have access. Only a paired phone can connect, and dangerous actions need Face ID, Touch ID or the passcode every time.

## Use cases

| # | Use case | Starts from | Business logic | Face ID needed |
|---|---|---|---|---|
| 1 | Pair the first phone with the admin page's code | Welcome | `AppModel.pair` | No |
| 2 | Save the recovery sheet (a person's first phone, or after recovering) | Shown once after pairing | `sheet` | No |
| 3 | Join from a new phone, approved on an old one | Welcome → scan the old phone's code | `requestJoin`, `checkJoin` | On the old phone |
| 4 | Replace a lost phone with the recovery sheet | Welcome → scan the sheet | `checkRecovery`, `recover` | No (the sheet is the proof) |
| 5 | Back up automatically | Opening the app, or iOS starts a background task | `sync` | No |
| 6 | Back up now, or pause | Backup tab | `backUpNow`, `stopSync` | No |
| 7 | Browse the library | Library tab | `assets`, `thumbnail` | No (see Known gaps) |
| 8 | Move a photo to the NAS Trash | Library → photo | `delete` | **Every time** |
| 9 | Restore from the Trash | Trash tab | `restore` | No |
| 10 | Delete for good, or empty the Trash | Trash tab | `purge` | **Every time** |
| 11 | See phones and recent activity | Phones tab | `devices`, `activity` | No |
| 12 | Approve a new phone | Phones tab | `approve` | **Every time** |
| 13 | Turn a new phone away | Phones tab | `deny` | No |
| 14 | Remove a phone, including this one | Phones tab | `revoke` | **Every time** |

All the logic methods are in [`AppModel`](Lanroll/Kit/AppModel.swift).

## Where the code starts

| Starting point | When | What it does |
|---|---|---|
| [`LanrollApp`](Lanroll/LanrollApp.swift) | Every start | Builds the one `AppModel` with its real parts and registers the background task. Backs up when the app comes to the front; asks for background time when it leaves |
| [`RootView`](Lanroll/Views/RootView.swift) | The person opens the app | Shows the welcome screen or the four tabs |
| [`BackgroundSync`](Lanroll/Platform/BackgroundSync.swift) | iOS decides, at the earliest 15 minutes after it was asked | Calls `AppModel.sync` |
| [`DemoMode`](Lanroll/Demo/DemoMode.swift) | Debug builds started with `-demo` | The same app with a mock NAS in memory |

**New to the code?** Read `LanrollApp`, then `AppModel`, then `SyncCoordinator`, then the shared [`SyncEngine`](../shared/DESIGN.md).

## Layers

```
 Views/      SwiftUI screens. Read AppModel, call its methods. No logic.
   │
 Kit/        Business logic, keys and connection. Unit tested on the simulator.
   │         AppModel → SyncCoordinator → shared SyncEngine → shared LanrollClient → PinnedTransport → NAS
   │
 Platform/   PhotoKit (PhotoLibrary) and background scheduling (BackgroundSync)
```

## Which phones it works on
Every iPhone that runs iOS 17 has a Secure Enclave, so there is one path and no hardware variants, unlike [Android](../android/DESIGN.md#which-phones-it-works-on). If the Secure Enclave isn't available, pairing stops; there is no software fallback. The approval key accepts Face ID, Touch ID or the passcode, so the iPhone needs a passcode.

## What the app and the NAS check about each other

| Check | When | If it fails |
|---|---|---|
| The NAS holds the pinned key | Every connection | Nothing is sent |
| TLS 1.3 | Every connection | No connection |
| The phone is paired and not revoked | Every request, by the NAS | The app asks to pair again |
| Approval signature | Every dangerous action, by the NAS | Refused |
| Versions and features on each side | **Never** | See Known gaps |
| The phone's keys really are in hardware | **Only by the app** | See Known gaps |

## Business logic

### Pairing (use cases 1, 3, 4)
1. The scanned code gives the NAS address and the NAS key's fingerprint, which the screen shows to compare.
2. The phone makes two keys in the Secure Enclave.
3. It connects, accepts only a NAS holding the fingerprinted key, and sends its two public keys with the proof: the pairing code, another phone's approval, or the recovery code.
4. The NAS returns a certificate. The app stores it in the Keychain and saves the address and fingerprint.

### Backup (use cases 5, 6)
`SyncCoordinator` lists the photos not finished yet and works in batches of 10: export the originals to temporary files, hand them to the shared [`SyncEngine`](../shared/DESIGN.md), delete the files, repeat. The engine hashes, skips what the NAS already has, sends in chunks, resumes and uploads thumbnails.

- **How it knows it's home.** Only the paired NAS can complete the connection. On any other network it fails and nothing is sent.
- **When it stops.** Lost connection, pause, or iOS ending the background task: the next run resumes from the last chunk.
- **It never deletes anything** from the photo library or the NAS.

### Dangerous actions (use cases 8, 10, 12, 14)
The NAS issues a one-time number, Face ID unlocks the approval key, the key signs the action together with that number, and the NAS checks the signature. Cancelling sends nothing. Details: [`PROTOCOL.md`](../../docs/PROTOCOL.md).

### What it keeps on the phone

| What | Where | Notes |
|---|---|---|
| Connection key, approval key | Secure Enclave | Can't be exported, this device only |
| Client certificate | Keychain | Not secret |
| NAS address, fingerprint, phone name | `nas.json` | Not secret |
| How far each photo got | `sync.json` | Hashes and NAS IDs, never filenames |

## Design decisions
Decisions for this app only, as built. Those that affect the whole product are in [`docs/adr/`](../../docs/adr/README.md), above all [two keys per phone](../../docs/adr/0005-two-device-keys.md), [home network only](../../docs/adr/0007-home-network-only.md) and [phones make thumbnails](../../docs/adr/0008-phone-made-thumbnails.md).

| # | Decision | Why | Instead of |
|---|---|---|---|
| I1 | Secure Enclave keys, no software fallback on a real iPhone | A software key could be copied. Only the simulator, which has no Secure Enclave, uses one | Falling back to Keychain keys |
| I2 | Logic in `Kit/` behind protocols | Unit tested with fakes; 95% coverage gate | Logic in views |
| I3 | Export originals to temporary files, 10 at a time | The engine reads by offset and needs the exact bytes, without using much spare space | Exporting the whole library, or holding videos in memory |
| I4 | `BGProcessingTask`, plus a backup each time the app opens | iOS doesn't let an app run all the time | None on iOS |
| I5 | Mock NAS in debug builds | Every screen can be tested and shown without a server | UI tests against a real NAS |
| I6 | iOS 17 or newer | Current SwiftUI, fewer special cases | Supporting older versions |

Changing one of these? Update this table in the same pull request. If it affects the server or the Android app too, write an ADR.

## Known gaps
[`MOBILE.md`](../../docs/MOBILE.md) asks for these, and the code doesn't do them yet:
- **Noticing arriving home.** There's no location alert or Wi-Fi check, so automatic backup runs only when iOS grants background time or the app is opened.
- **Noticing new photos** as they are taken.
- **Uploads that continue** in a background `URLSession` after the app is suspended.
- **App lock** on the library: it opens without Face ID.
- **Missing thumbnails** aren't made again from the original.

Also:
- **No version or feature check.** The app and the NAS don't tell each other their version or what they support, and there are no feature flags. This has to be settled before the API first changes.
- **The NAS trusts the app about hardware keys.** iOS has no direct way to prove to a server that a key is in the Secure Enclave.
- "Recent activity" shows the oldest 20 events instead of the newest.
- Originals can't be saved back to the phone (Android can).
- Not yet tried on a real iPhone.
