# Shared code

The shared code is the part of the phone apps that is the same on iPhone and Android: the API client, the backup engine, and the formats of codes and QR codes. It is written once in Kotlin Multiplatform and contains no keys and no network code; each app supplies those natively. Code: [`app/shared/`](../../app/shared/). Overview: [introduction](../README.md#the-phone-apps).

This page is about building and testing. For the design, see [`app/shared/DESIGN.md`](../../app/shared/DESIGN.md).

**Status:** milestone M6, done (100% line coverage in its tests).

## What's in it

| File | What |
|---|---|
| `Codes.kt` | Pairing code, recovery code, NAS fingerprint, NAS address: parsing, normalising, printing. Codes never appear in `toString()` |
| `ScannedCode.kt` | The admin page's pairing QR code, the recovery sheet QR code, and the "Add a phone" QR code |
| `Platform.kt` | What each app supplies: `Transport` (TLS 1.3, client certificate, pinned NAS key), `ApprovalSigner` (approval key, Face ID or fingerprint every time), `Sha256` |
| `LanrollClient.kt` | One method per request in [`PROTOCOL.md`](../PROTOCOL.md). Dangerous calls get a nonce, are signed with the approval key and sent with the signature |
| `SyncEngine.kt` | Backup: hash, skip duplicates and items deleted for good, send in chunks, resume after drops, verify, then thumbnails. Never deletes anything |
| `Models.kt`, `Errors.kt`, `JsonFields.kt` | Answer types, server errors, strict JSON reading |

JSON is read field by field, so a missing or wrong-typed field is always an error, never a crash or a silent default. Platform failures come back as values (a failed response, a missing signature), not exceptions.

## Build and test

JDK 17 or newer:

```sh
cd app
./gradlew :shared:jvmTest :shared:koverVerify                 # tests and the 95% coverage gate
./gradlew :shared:iosSimulatorArm64Test                       # the same tests on the iOS simulator (Mac)
./gradlew :shared:assembleLanrollSharedReleaseXCFramework      # the framework the iPhone app uses (Mac)
```

Tests are in `src/commonTest`. `FakeNas` follows the server's upload rules, so the backup engine is tested against offsets, resumes, duplicates, dropped connections and hash mismatches. CI (`app-shared.yml`) runs them on the JVM and the iOS simulator.

## Rules it follows
- No private keys and no sockets: the apps implement `Transport` and `ApprovalSigner` natively.
- No home-made cryptography: SHA-256 and signatures come from the platform.
- Filenames, codes and recovery secrets never appear in `toString()`, so they can't leak into logs.
