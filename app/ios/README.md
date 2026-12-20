# iPhone app

Swift and SwiftUI, iOS 17+. Uses the shared Kotlin module as `LanrollShared.xcframework`.

## Build and test
```sh
cd app && ./gradlew :shared:assembleLanrollSharedReleaseXCFramework   # once, or after shared/ changes
app/ios/build.sh      # generates the Xcode project, runs the tests on a simulator, checks coverage
```
`build.sh` installs [XcodeGen](https://github.com/yonaskolb/XcodeGen) with Homebrew if needed. To work in Xcode, run `xcodegen generate` in `app/ios` and open `Lanroll.xcodeproj`. To run on your own iPhone, pick your team under Signing & Capabilities.

`run-checks.command` (double-click in Finder) runs the shared module's iOS tests and then `build.sh`, writing the log to `build/logs/`.

## Layout
| Folder | What | Tested |
|---|---|---|
| `Lanroll/Kit/` | App logic: Secure Enclave keys, pinned TLS 1.3 transport with the client identity, Face ID approval signing, sync records, photo files and thumbnails, the sync coordinator, app state | Unit tests, **≥ 95% lines** (gate in `build.sh`) |
| `Lanroll/Views/` | SwiftUI screens from the mockups | By hand |
| `Lanroll/Platform/` | PhotoKit export and `BGProcessingTask` scheduling: need a real photo library and iOS's scheduler | By hand |

## Security rules this app follows
- Both keys are created in the Secure Enclave, non-exportable, this-device-only (ADR-0005). The connection key works after first unlock; the approval key asks for Face ID / passcode every time. Keys are made all-or-nothing and never fall back to software on a real iPhone. (The simulator has no Secure Enclave, so there, and only there, keys are software keychain keys without Face ID.)
- TLS 1.3 only. The NAS's key is checked against the fingerprint pinned at pairing; the system's trusted CAs are never used.
- The client certificate is stored next to the connection key so iOS pairs them into an identity for `URLSession`.
- Delete, purge, approving and removing a phone are signed with the approval key by the shared client.
- Nothing is deleted from the phone, and deleting on the phone never deletes on the NAS.
- Sync records hold hashes and NAS ids only, never filenames.
