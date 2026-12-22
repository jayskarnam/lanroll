# iPhone app

The iPhone app pairs with the NAS, keeps the phone's two keys in the Secure Enclave, backs up new photos and videos when the phone is home, and asks for Face ID before anything dangerous. It is written in Swift and SwiftUI for iOS 17 or newer and uses the [shared code](shared.md) as a framework. Code: [`app/ios/`](../../app/ios/). Overview: [introduction](../README.md#the-phone-apps).

This page is about building and testing. For the design, see [`app/ios/DESIGN.md`](../../app/ios/DESIGN.md).

**Status:** milestone M7, in review. Not yet tested on a real iPhone or published to the App Store.

## What it does

| Screen | What the person can do |
|---|---|
| Welcome and pairing | Scan the admin page's QR code, check the NAS fingerprint, pair; see and save the recovery sheet |
| Home | See when the phone last backed up and how much is left; back up now |
| Library | Browse photos and videos stored on the NAS; delete (Face ID) |
| Trash | Restore, or empty it for good (Face ID) |
| Phones | See this person's phones; approve a new phone (Face ID) or remove one (Face ID); show the "Add a phone" code |
| Join and recover | Ask to join from a new phone and wait for approval; recover with a recovery sheet |

## Build and test

On a Mac with Xcode 26 or newer:

```sh
cd app && ./gradlew :shared:assembleLanrollSharedReleaseXCFramework   # once, and after shared/ changes
app/ios/build.sh      # generates the Xcode project, runs unit tests on a simulator, checks coverage
app/ios/screens.sh    # runs the UI tests against the mock NAS and saves a screenshot of every screen
```

`build.sh` installs [XcodeGen](https://github.com/yonaskolb/XcodeGen) with Homebrew if needed. To work in Xcode, run `xcodegen generate` in `app/ios` and open `Lanroll.xcodeproj`. To run on your own iPhone, choose your team under Signing & Capabilities. `run-checks.command` (double-click in Finder) runs everything and writes logs to `app/ios/build/logs/`.

CI (`app-ios.yml`) runs `build.sh` and `screens.sh` on macOS for every pull request.

## Demo mode

Debug builds include a mock NAS (`Lanroll/Demo/MockNas.swift`) that speaks the same API as the server but keeps everything in memory: 42 photos and videos, 3 items in the Trash, an iPad, and a new phone waiting for approval. Launch with the `-demo` argument (Xcode: Product → Scheme → Edit Scheme → Run → Arguments) and the start screen offers demo codes instead of the camera. It skips TLS and approval checks, so it is only for trying the screens, and it isn't compiled into release builds.

## Code layout

| Folder | What | Tested by |
|---|---|---|
| `Lanroll/Kit/` | App logic: Secure Enclave keys, pinned TLS 1.3 transport, Face ID signing, sync records, photo files and thumbnails, the sync coordinator, app state | Unit tests, 95% of lines or more (gate in `build.sh`) |
| `Lanroll/Views/` | SwiftUI screens | UI tests in demo mode |
| `Lanroll/Platform/` | PhotoKit export and background scheduling (`BGProcessingTask`) | By hand on a device |
| `Lanroll/Demo/` | Mock NAS and demo photos, debug builds only | Drives the UI tests |
| `LanrollUITests/` | Walks every screen and saves screenshots | `screens.sh` |

## Security rules it follows
- Both keys are created in the Secure Enclave, can't be exported and stay on this device ([ADR-0005](../adr/0005-two-device-keys.md)). The connection key works after first unlock; the approval key asks for Face ID or the passcode every time. Keys never fall back to software on a real iPhone. The simulator has no Secure Enclave, so there, and only there, keys are software keys.
- TLS 1.3 only, and the NAS key must match the fingerprint pinned at pairing; the system's trusted certificate authorities are never used.
- Delete, purge, approving and removing a phone are signed with the approval key.
- Nothing is ever deleted from the phone, and deleting on the phone never deletes on the NAS.
- Sync records hold hashes and NAS IDs only, never filenames.

Platform details: [`MOBILE.md`](../MOBILE.md).
