# Shared code: design

What the iPhone and Android apps share, where it's used from, and why it's built this way. For building and testing, see the [guide](../../docs/apps/shared.md).

## In short
Everything about talking to the NAS that is the same on both phones, written once in Kotlin Multiplatform: the API client, the backup engine, and the formats of codes and QR codes. It holds no keys and opens no connections. Each app supplies those.

It has no screens and no starting point of its own. Each app builds a `LanrollClient` and a `SyncEngine` and calls them.

## Use cases

| Use case | Entry point | Called from |
|---|---|---|
| Read a scanned or pasted code | [`ScannedCode.parse`](src/commonMain/kotlin/app/lanroll/shared/ScannedCode.kt) | `AppModel.scan` |
| Pair, join, recover, browse, delete, approve, revoke | [`LanrollClient`](src/commonMain/kotlin/app/lanroll/shared/LanrollClient.kt), one method per request | `AppModel` |
| Back up photos and videos | [`SyncEngine.sync`](src/commonMain/kotlin/app/lanroll/shared/SyncEngine.kt) | `SyncCoordinator` |
| Check that the app and the NAS fit together | `LanrollClient.nasInfo`, then [`NasInfo.compatibility`](src/commonMain/kotlin/app/lanroll/shared/NasInfo.kt) | `AppModel.checkNas` |
| Find photos the phone doesn't have | `missingOnPhone` | Not used yet (for "Restore all to this phone") |

## What each app supplies

| Interface | Job | Android | iPhone |
|---|---|---|---|
| `Transport` | TLS 1.3 with the pinned NAS key and the phone's certificate | `PinnedTransport` (OkHttp) | `PinnedTransport` (URLSession) |
| `ApprovalSigner` | Sign with the approval key after an unlock | `UserPresence` | `KeySigner` |
| `Sha256` | Hashing | `MessageDigest` | CryptoKit |
| `MediaSource` | Read, hash and make thumbnails of originals | `PhotoLibrary` | `FileMediaSource` |
| `SyncStore` | Remember how far each photo got | `FileSyncStore` | `FileSyncStore` |

## Business logic: the backup engine
Each photo moves through these states. They are saved at every step, so a stopped backup carries on where it was:

```
 (new) ─▶ Hashed ─▶ Uploading ─▶ Uploaded ─▶ Uploaded, thumbnails done
             │                      ▲
             ├── NAS already has it ┘
             └── deleted for good on the NAS ─▶ DeletedOnNas (never sent again)
```

| What happens | What the engine does |
|---|---|
| Connection lost | Stops the run; the next one resumes |
| The NAS has a different offset | Asks the NAS where it is and carries on from there |
| Hash doesn't match at the end | Forgets the item, so it starts over with a fresh hash |
| Phone removed on the NAS | Stops and tells the app |
| One item can't be read | Counts it as failed and goes on with the next |
| A thumbnail upload fails | Keeps the photo and tries the thumbnail next time |

## Design decisions
Why shared code at all: [ADR-0002](../../docs/adr/0002-native-apps-with-kmp.md).

| # | Decision | Why | Instead of |
|---|---|---|---|
| S1 | No keys or sockets here, only interfaces | Security-critical code uses each platform's own APIs | A cross-platform TLS or crypto library |
| S2 | JSON read field by field | A missing or wrong field is an error, never a silent default | Automatic mapping to classes |
| S3 | Codes and filenames never appear in `toString()` | They can't leak into logs | Remembering not to log them |
| S4 | State saved after every step | Resumes after the app is stopped at any point | Starting each file over |
| S5 | Platform failures come back as values, not exceptions | Kotlin exceptions don't cross into Swift safely | Throwing from native code |

Changing one of these? Update this table in the same pull request, and check both apps.
