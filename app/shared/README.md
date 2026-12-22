# Shared module (Kotlin Multiplatform)

What the iPhone and Android apps share: API client, backup engine, code and QR formats. No keys, no network code. Guide: [`docs/apps/shared.md`](../../docs/apps/shared.md).

Use cases, where the code starts, business logic and design decisions: [`DESIGN.md`](DESIGN.md).

```sh
cd app
./gradlew :shared:jvmTest :shared:koverVerify                 # tests and the 95% coverage gate
./gradlew :shared:iosSimulatorArm64Test                       # on the iOS simulator (Mac)
./gradlew :shared:assembleLanrollSharedReleaseXCFramework      # framework for the iPhone app (Mac)
```
