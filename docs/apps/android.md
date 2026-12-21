# Android app

The Android app will do what the [iPhone app](ios.md) does: pair with the NAS, keep the phone's two keys in hardware, back up new photos and videos when the phone is home, and ask for a fingerprint or face unlock before anything dangerous. It will be written in Kotlin with Jetpack Compose for Android 10 (API 29) or newer, and will use the [shared code](shared.md) directly. Code: [`app/android/`](../../app/android/). Overview: [introduction](../README.md#the-phone-apps).

**Status:** milestone M8, not started. It begins once the iPhone app is merged.

## Planned design

| Part | Android piece |
|---|---|
| Keys | Android Keystore, StrongBox when the phone has it, otherwise a TEE-backed key; non-exportable P-256. The approval key requires user authentication on every use |
| Connections | OkHttp with TLS 1.3 only, the client certificate, and the pinned NAS key; no system certificate authorities |
| Photos | MediaStore for reading photos and videos; thumbnails made on the phone |
| Background backup | WorkManager, constrained to an unmetered network, running when the phone is on the home Wi-Fi |
| Screens | The same screens as the iPhone app, with a mock NAS for demo mode and UI tests |

The same security rules apply as on iPhone ([`AGENTS.md`](../../AGENTS.md), rules 2 and 3). Platform details: [`MOBILE.md`](../MOBILE.md).

## Build and test (once it exists)
The app will be a Gradle module next to `app/shared`, with unit tests for its logic (95% of lines or more), UI tests against a mock NAS, and a CI workflow like the iPhone one.
