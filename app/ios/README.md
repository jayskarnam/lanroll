# iPhone app

Swift and SwiftUI, iOS 17+. Uses the shared Kotlin module as `LanrollShared.xcframework`.

## Build and test
```sh
cd app && ./gradlew :shared:assembleLanrollSharedReleaseXCFramework   # once, or after shared/ changes
app/ios/build.sh      # generates the Xcode project, runs the tests on a simulator, checks coverage
```
`build.sh` installs [XcodeGen](https://github.com/yonaskolb/XcodeGen) with Homebrew if needed. To work in Xcode, run `xcodegen generate` in `app/ios` and open `Lanroll.xcodeproj`. To run on your own iPhone, pick your team under Signing & Capabilities.

`run-checks.command` (double-click in Finder) runs the shared module's iOS tests and then `build.sh`, writing the log to `build/logs/`.

## Demo mode (mock NAS)
Debug builds include `Lanroll/Demo/MockNas.swift`, a pretend NAS inside the app that speaks the same API as `lanroll-server` but keeps everything in memory: 42 photos and videos, 3 items in the Trash, an iPad, and a new phone waiting for approval. Launch with the `-demo` argument (Xcode: Product → Scheme → Edit Scheme → Run → Arguments) and the start screen offers demo codes instead of the camera. It skips TLS and approval checks, so it is for trying the screens only, and it is not compiled into release builds.

`screens.sh` runs the UI tests (`LanrollUITests`) against it: first-phone pairing and recovery sheet, backup, library, delete with approval, Trash, phones and approvals, add a phone, joining from another phone, and recovery. It saves a screenshot of every screen to `build/screens/`.

## Layout
| Folder | What | Tested |
|---|---|---|
| `Lanroll/Kit/` | App logic: Secure Enclave keys, pinned TLS 1.3 transport with the client identity, Face ID approval signing, sync records, photo files and thumbnails, the sync coordinator, app state | Unit tests, **≥ 95% lines** (gate in `build.sh`) |
| `Lanroll/Views/` | SwiftUI screens from the mockups | By hand |
| `Lanroll/Platform/` | PhotoKit export and `BGProcessingTask` scheduling: need a real photo library and iOS's scheduler | By hand |
| `Lanroll/Demo/` | Mock NAS and demo photos (debug builds only) | Drives the UI tests |
| `LanrollUITests/` | Walks every screen in demo mode, saves screenshots | `screens.sh` |

## Security rules this app follows
- Both keys are created in the Secure Enclave, non-exportable, this-device-only (ADR-0005). The connection key works after first unlock; the approval key asks for Face ID / passcode every time. Keys are made all-or-nothing and never fall back to software on a real iPhone. (The simulator has no Secure Enclave, so there, and only there, keys are software keychain keys without Face ID.)
- TLS 1.3 only. The NAS's key is checked against the fingerprint pinned at pairing; the system's trusted CAs are never used.
- The client certificate is stored next to the connection key so iOS pairs them into an identity for `URLSession`.
- Delete, purge, approving and removing a phone are signed with the approval key by the shared client.
- Nothing is deleted from the phone, and deleting on the phone never deletes on the NAS.
- Sync records hold hashes and NAS ids only, never filenames.
