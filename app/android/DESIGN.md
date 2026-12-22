# Android app: design

What the app does, where the code starts, how the logic works, and why it's built this way. For building and testing, see the [guide](../../docs/apps/android.md).

This page covers the Android app only. Rules for the whole product (pairing, recovery, deleting, access) are in [`docs/DESIGN.md`](../../docs/DESIGN.md), which wins if the two disagree.

## In short
The app backs up the phone's photos and videos to the person's own NAS, by itself, when the phone is on home Wi-Fi. The person can also browse, save back and delete what's on the NAS, and manage which phones have access. Only a paired phone can connect, and dangerous actions need a fingerprint, face or PIN every time.

## Use cases

| # | Use case | Starts from | Business logic | Unlock needed |
|---|---|---|---|---|
| 1 | Pair the first phone with the admin page's code | Welcome → Scan or paste | `AppModel.pair` | No |
| 2 | Save the recovery sheet (a person's first phone, or after recovering) | Shown once after pairing | `UiState.sheet`, `dismissSheet` | No |
| 3 | Join from a new phone, approved on an old one | Welcome → scan the old phone's code | `requestJoin`, `checkJoin` | On the old phone |
| 4 | Replace a lost phone with the recovery sheet | Welcome → scan the sheet | `checkRecovery`, `recover` | No (the sheet is the proof) |
| 5 | Back up automatically | Android starts `BackupWorker` | `sync` | No |
| 6 | Back up now, or pause | Backup tab | `backUpNow`, `stopSync` | No |
| 7 | Browse the library | Library tab | `assets`, `thumbnail` | To open the tab |
| 8 | Save an original to this phone | Library → photo | `download` | To open the tab |
| 9 | Move a photo to the NAS Trash | Library → photo | `delete` | **Every time** |
| 10 | Restore from the Trash | Trash tab | `restore` | To open the tab |
| 11 | Delete for good, or empty the Trash | Trash tab | `purge` | **Every time** |
| 12 | See phones and recent activity | Phones tab | `devices`, `activity` | No |
| 13 | Approve a new phone | Phones tab | `approve` | **Every time** |
| 14 | Turn a new phone away | Phones tab | `deny` | No |
| 15 | Remove a phone, including this one | Phones tab | `revoke` | **Every time** |

All the logic methods are in [`AppModel`](src/main/kotlin/app/lanroll/android/kit/AppModel.kt).

## Where the code starts

Android starts the app in one of two ways. Either way, `LanrollApplication` runs first.

| Starting point | When | What it does |
|---|---|---|
| [`LanrollApplication`](src/main/kotlin/app/lanroll/android/LanrollApplication.kt) | Every start | Builds the one `AppModel` with its real parts (keys, photos, files), and turns automatic backup on or off as the phone is paired or unpaired |
| [`MainActivity`](src/main/kotlin/app/lanroll/android/MainActivity.kt) | The person opens the app | Shows [`RootScreen`](src/main/kotlin/app/lanroll/android/ui/RootScreen.kt), which picks the screen from `UiState`: recovery sheet, main tabs, pairing, or welcome |
| [`BackupWorker`](src/main/kotlin/app/lanroll/android/platform/BackgroundBackup.kt) | Android's WorkManager, with the app closed | Calls `AppModel.sync` |

**New to the code?** Read `LanrollApplication`, then `AppModel`, then `SyncCoordinator`, then the shared [`SyncEngine`](../shared/DESIGN.md).

## Layers

```
 ui/         Compose screens. Read UiState, call AppModel. No logic.
   │
 kit/        Business logic. No Android UI or system services, so it's tested without a phone.
   │         AppModel → SyncCoordinator → shared SyncEngine → shared LanrollClient → PinnedTransport → NAS
   │
 platform/   Thin adapters to Android, passed in to kit/ through interfaces.
             HardwareKeys · UserPresence · PhotoLibrary · BackgroundBackup
```

Screens and background backup share the same `AppModel`, so there is one set of rules and never two backups at once.

## Which phones it works on
Android phones differ far more than iPhones do, so the app checks the phone itself, not its brand or model. It checks when pairing, because that is when the keys are made.

| The phone has | What happens |
|---|---|
| Android 9 or older | Can't install the app |
| No screen lock | Pairing stops and asks for one. Without it, nothing could protect the approval key |
| StrongBox (a separate security chip) | Both keys are made there. Common on newer high-end phones, optional for makers |
| No StrongBox, but a TEE (a protected area of the main processor) | Both keys are made there |
| Neither | **Pairing is refused.** There is no software fallback ([security rule 2](../../AGENTS.md)) |

What changes with the Android version:

| | Android 10 | 11 and 12 | 13 | 14 and newer |
|---|---|---|---|---|
| Approve dangerous actions with | Fingerprint or secure face only. Pairing asks for one to be set up | Fingerprint, face or PIN | same | same |
| Adding a new fingerprint | Makes the approval key unusable: pair again | No effect | same | same |
| Photo permission | All storage photos | same | Photos and videos | Can be limited to chosen photos |

## What the app and the NAS check about each other

| Check | When | If it fails |
|---|---|---|
| The NAS holds the pinned key | Every connection | Nothing is sent |
| TLS 1.3 | Every connection | No connection |
| The phone is paired and not revoked | Every request, by the NAS | The app deletes its keys and pairing |
| Approval signature | Every dangerous action, by the NAS | Refused |
| Versions and features on each side | **Never** | See Known gaps |
| The phone's keys really are in hardware | **Only by the app** | See Known gaps |

## Business logic

### Pairing (use cases 1, 3, 4)
1. The scanned code gives the NAS address and the NAS key's fingerprint. The screen shows the fingerprint to compare with the admin page.
2. The phone makes two keys in its security hardware. Without a screen lock or secure hardware, it stops here.
3. It connects, accepts only a NAS holding the fingerprinted key, and sends its two public keys with the proof: the pairing code, another phone's approval, or the recovery code.
4. The NAS returns a certificate. The app saves it with the address and fingerprint, and clears old backup records.

If a saved pairing can't be used any more, the app goes back to the welcome screen.

### Backup (use cases 5, 6)
```
 trigger ─▶ paired, photo access, no backup running? ─no─▶ stop
                │ yes
                ▼
        list photos and videos not finished yet
                ▼
        per item: SHA-256 ─▶ ask the NAS
                ├─ already there ────────▶ thumbnails ─▶ done
                ├─ deleted for good ─────▶ skip for ever
                └─ new ─▶ send 8 MB chunks ─▶ NAS checks the hash ─▶ thumbnails ─▶ done
```
- **What triggers it.** WorkManager holds three requests, all waiting for unmetered Wi-Fi: a photo was added, 15 minutes have passed, and one catch-up each time the app starts. Work that came due while the phone was out runs when it joins Wi-Fi.
- **How it knows it's home.** Not by the Wi-Fi's name. Only the paired NAS can complete the connection, so on any other network it fails and nothing is sent.
- **When it stops.** Lost connection, pause, or Android ending the background run: the next run resumes from the last chunk. If the phone was removed on the NAS, the app deletes its keys and pairing.
- **Edited photos** count as new items, so the edit is backed up too.
- **It never deletes anything,** on the phone or on the NAS.

### Dangerous actions (use cases 9, 11, 13, 15)
The NAS issues a one-time number, the person unlocks the approval key, the key signs the action together with that number, and the NAS checks the signature. Cancelling the prompt sends nothing. Details: [`PROTOCOL.md`](../../docs/PROTOCOL.md).

### Saving an original (use case 8)
The app downloads in 8 MB pieces into a hidden file, checks the SHA-256, and only then shows it in the gallery. A damaged download is discarded.

### What it keeps on the phone

| What | Where | Notes |
|---|---|---|
| Connection key, approval key | Android Keystore | Can't be exported |
| NAS address, fingerprint, certificate, phone name | `nas.properties` | Not secret |
| How far each photo got | `backup.log` | Hashes and NAS IDs, never filenames |

All of it is left out of cloud backup and phone-to-phone transfer. Thumbnails from the NAS stay in memory.

## Design decisions
Decisions for this app only. Those that affect the whole product are in [`docs/adr/`](../../docs/adr/README.md), above all [two keys per phone](../../docs/adr/0005-two-device-keys.md), [home network only](../../docs/adr/0007-home-network-only.md) and [phones make thumbnails](../../docs/adr/0008-phone-made-thumbnails.md).

| # | Decision | Why | Instead of |
|---|---|---|---|
| A1 | WorkManager for automatic backup | Works with the app closed and after a restart, with no battery drain from waiting | An always-running service: permanent notification, and Android 15 stops data-sync services after 6 hours a day |
| A2 | One catch-up backup each time the app starts | After the app is swiped away, WorkManager reschedules everything, which cancelled the backup that joining Wi-Fi had just started | Waiting up to 15 minutes for the next check |
| A3 | Logic in `kit/` behind interfaces | Tested on a computer, also against the real server; 95% coverage gate | Logic in screens or workers, testable only on a phone |
| A4 | One `AppModel` per process, one `UiState` | Screens and background backup can't disagree | A view model per screen |
| A5 | Actions run in the app's scope, not the screen's | Leaving a screen never cuts off a pairing or a delete | Cancelling with the screen |
| A6 | OkHttp with our own trust and key managers | TLS 1.3 only, pinned NAS key, hardware client key | The system's certificate authorities, which the design forbids |
| A7 | StrongBox, else TEE, else refuse | A software key could be copied. Only an emulator running a debug build may use one | Falling back to software keys |
| A8 | Backup records in a file that's only added to | Cheap with many thousands of photos, and survives a crash | Rewriting one file per photo, or a database |
| A9 | Ask for the photo-location permission | Android otherwise strips the location, so the backup wouldn't be the original | Backing up altered files |
| A10 | Library and Trash lock when the app is left | Someone holding an unlocked phone can't casually browse | Relying on the phone's lock alone |
| A11 | The recovery sheet blocks screenshots | A copy on the phone is lost with the phone, or ends up in a cloud album | Allowing screenshots |
| A12 | ZXing for QR codes | Works offline and without Google services | Google's ML Kit |
| A13 | Android 10 or newer | TLS 1.3 is built in | Shipping our own TLS library |

Changing one of these? Update this table in the same pull request. If it affects the server or the iPhone app too, write an ADR.

## Known gaps
- **No version or feature check.** The app and the NAS don't tell each other their version or what they support, and there are no feature flags. Phones update from a store while the NAS is updated by hand, so they will drift apart. Today an app that uses something its NAS doesn't have gets a plain error. This has to be settled before the API first changes.
- **The NAS trusts the app about hardware keys.** It accepts any valid key and can't tell that a changed app made it in software. Android can prove it (key attestation); the server doesn't ask.
- Not yet tried on a real phone. Camera scanning, fingerprint and face unlock are untested.
- "Restore all to this phone" isn't built. Photos are saved one at a time.
- A thumbnail missing on the NAS isn't made again from the original, as [`MOBILE.md`](../../docs/MOBILE.md#thumbnails) asks.
- Background backup needs Wi-Fi that Android considers working, which normally means it has internet.
- Some phone makers restrict background work further, which can delay backups.
