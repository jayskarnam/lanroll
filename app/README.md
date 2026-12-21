# Lanroll phone apps

| Folder | What | Status |
|---|---|---|
| [`shared/`](shared/) | Kotlin Multiplatform: API client, sync engine, codes and QR formats | M6 |
| [`ios/`](ios/) | iPhone app (Swift, SwiftUI) | M7 |
| [`android/`](android/) | Android app (Kotlin, Jetpack Compose) | M8 |

Design: [`docs/MOBILE.md`](../docs/MOBILE.md). Screens: the mockups linked from the main README.

Build the shared module (JDK 17+):
```sh
cd app
./gradlew :shared:jvmTest :shared:koverVerify        # tests + 95% coverage gate
./gradlew :shared:assembleLanrollSharedReleaseXCFramework   # for the iPhone app (on a Mac)
```
