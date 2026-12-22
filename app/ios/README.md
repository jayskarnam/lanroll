# iPhone app

Swift and SwiftUI, iOS 17 or newer. Guide, demo mode, code layout and security rules: [`docs/apps/ios.md`](../../docs/apps/ios.md).

Use cases, where the code starts, business logic and design decisions: [`DESIGN.md`](DESIGN.md).

```sh
cd app && ./gradlew :shared:assembleLanrollSharedReleaseXCFramework   # once, and after shared/ changes
app/ios/build.sh      # Xcode project, unit tests on a simulator, 95% coverage gate on Lanroll/Kit
app/ios/screens.sh    # UI tests against the mock NAS; screenshots in build/screens/
```

`run-checks.command` (double-click in Finder) runs all of it and writes logs to `build/logs/`.
