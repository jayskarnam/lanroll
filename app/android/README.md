# Android app

Kotlin and Jetpack Compose, Android 10 (API 29) or newer, using the shared module directly. Guide: [`docs/apps/android.md`](../../docs/apps/android.md).

Use cases, where the code starts, business logic and design decisions: [`DESIGN.md`](DESIGN.md).

```sh
cd app && ./gradlew :android:assembleDebug        # needs ANDROID_HOME
../dev/sim-nas.sh                                  # a simulated NAS to try it with
```
