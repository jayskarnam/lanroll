# Phone apps

Lanroll has native apps for iPhone and Android. Security-sensitive work (keys, TLS, background sync) is native on each platform. Logic that doesn't depend on the platform is shared through Kotlin Multiplatform. Why: [ADR-0002](adr/0002-native-apps-with-kmp.md).

## Layout
```
app/
├── shared/     Kotlin Multiplatform: protocol models, sync engine, recovery-sheet parser, upload state machine
├── ios/        Swift + SwiftUI; uses shared/ as an XCFramework
└── android/    Kotlin + Jetpack Compose; uses shared/ directly
```

The shared module never touches keys or opens network connections itself. It calls a `Transport` interface (`expect`/`actual`) that each app implements natively, so the hardware-backed TLS stays in platform code.

Each app's use cases, starting points and design decisions, and what it doesn't do yet: [Android](../app/android/DESIGN.md), [iPhone](../app/ios/DESIGN.md), [shared code](../app/shared/DESIGN.md).

## Keys
Each phone makes two keys at pairing time ([ADR-0005](adr/0005-two-device-keys.md)). Both are ECDSA P-256, created inside the security chip, non-exportable and tied to this device (never included in backups or device transfers).

| | Connection key | Approval key |
|---|---|---|
| Used for | Client certificate in every TLS connection | Signing approvals: delete, purge, approve a new phone, revoke a phone |
| Needs Face ID / fingerprint / passcode | No: usable after the phone's first unlock since restart, so background sync works | **Yes, every time** |
| iOS | Secure Enclave, `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` | Secure Enclave, access control `.userPresence`, `WhenUnlockedThisDeviceOnly` |
| Android | Android Keystore, StrongBox if present (TEE otherwise), no user-auth requirement | Android Keystore, StrongBox if present, `setUserAuthenticationParameters(0, BIOMETRIC_STRONG or DEVICE_CREDENTIAL)` |

Opening the app's photo browser also asks for Face ID / fingerprint (an app lock), so someone holding an unlocked phone for a moment can't casually browse the NAS.

## TLS with hardware keys
- **iOS:** store the client certificate in the Keychain next to the Secure Enclave key so the system pairs them as a `SecIdentity`; answer `URLSession`'s client-certificate challenge with it; check the server's certificate against the pinned NAS fingerprint in the server-trust challenge (never the system CA store).
- **Android:** an `X509KeyManager` backed by the Android Keystore key supplies the client certificate to OkHttp's `SSLContext`; an `X509TrustManager` accepts only the pinned NAS fingerprint.
- Both: TLS 1.3 only.

## Background sync
| | iOS | Android |
|---|---|---|
| Notice new photos | `PHPhotoLibraryChangeObserver` | `WorkManager` request triggered by `MediaStore` changes |
| Notice arriving home | Location region monitoring around home + Wi-Fi check | `WorkManager` waits for unmetered Wi-Fi; only the pinned NAS key proves it's home |
| Run uploads | `BGProcessingTask` and background `URLSession` uploads | `WorkManager` with unmetered-network constraint |
| Limits | iOS decides when background work runs; sync is usually within minutes, not instant | More freedom; battery-optimization settings can still delay work |

Before uploading, the app always confirms the NAS by a successful TLS handshake against the pinned fingerprint. The Wi-Fi name alone is never trusted.

## Thumbnails
The app makes small (≈256 px) and medium (≈1024 px) JPEG thumbnails with the OS's own APIs (`PHImageManager` / `ContentResolver.loadThumbnail`) and uploads them with each item. If the server returns `404` for a thumbnail, the app downloads the original, regenerates it and uploads it. See [ADR-0008](adr/0008-phone-made-thumbnails.md).

## Users
Each phone belongs to one user. The app shows only that user's library. The first phone paired for a person receives that person's recovery sheet.

## What the apps must never do
- Export, copy or back up a private key.
- Trust any server certificate other than the pinned one.
- Delete photos from the phone automatically, or delete anything on the NAS without an approval signature.
- Log photo names, locations or anything from the recovery sheet.
