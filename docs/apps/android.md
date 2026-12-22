# Android app

The Android app pairs with the NAS, keeps the phone's two keys in the Android Keystore, backs up new photos and videos when the phone is home, and asks for a fingerprint, face or PIN before anything dangerous. It is written in Kotlin and Jetpack Compose for Android 10 (API 29) or newer and uses the [shared code](shared.md) directly. Code: [`app/android/`](../../app/android/). Overview: [introduction](../README.md#the-phone-apps).

This page is about building and testing. For the design, see [`app/android/DESIGN.md`](../../app/android/DESIGN.md).

**Status:** milestone M8, in review. Tested on an emulator against the real server; not yet on a real phone or published to Google Play.

## What it does

| Screen | What the person can do |
|---|---|
| Welcome and pairing | Scan or paste the admin page's code, check the NAS fingerprint, pair; see and print the recovery sheet |
| Backup | See what's backed up and how much is left; back up now or pause |
| Library | Unlock, browse photos and videos on the NAS, save an original to the phone, delete (fingerprint, face or PIN) |
| Trash | Unlock, restore, or delete for good (fingerprint, face or PIN) |
| Phones | See this person's phones; approve a new phone or remove one (fingerprint, face or PIN); show the "Add a phone" code |
| Join and recover | Ask to join from a new phone and wait for approval; recover with a recovery sheet |

## Build

JDK 17 or newer and the Android SDK (platform 36). Android Studio brings both; on a Mac:

```sh
export JAVA_HOME="/Applications/Android Studio.app/Contents/jbr/Contents/Home"
export ANDROID_HOME="$HOME/Library/Android/sdk"
cd app && ./gradlew :android:assembleDebug
# app/android/build/outputs/apk/debug/android-debug.apk
```

Without an Android SDK, Gradle skips this module, so the shared code and the iPhone app build as before. The debug build installs as a separate app (`app.lanroll.android.debug`).

## Try it with a simulated NAS

[`dev/sim-nas.sh`](../../dev/sim-nas.sh) runs the real Lanroll server on your computer with throwaway keys and storage, in Docker if it's running or otherwise with Rust. Start an emulator that has a screen lock (the approval key needs one: `adb shell locksettings set-pin 1234`), then:

```sh
dev/sim-nas.sh start      # the simulated NAS
dev/sim-nas.sh install    # the debug APK
dev/sim-nas.sh photos     # 6 sample photos
dev/sim-nas.sh pair       # opens the pairing screen; tap "Pair this phone"
```

Use Android 11 (API 30) or newer in the emulator: on Android 10 the approval key accepts only a fingerprint or face, not the PIN.

For a real phone on the same Wi-Fi, give the computer's address: `LANROLL_SIM_ADDR=192.168.1.20 dev/sim-nas.sh start`. The simulated NAS accepts any private network address, so use it for development only and keep no real photos on it.

`dev/sim-nas.sh pair` hands the code to the app with an intent that only debug builds read, because an emulator has no real camera. The person still confirms the pairing.

## Test

```sh
cd app
./gradlew :android:testDebugUnitTest :android:koverVerifyDebug :android:lintDebug
# The same logic against the running simulated NAS, over real TLS:
LANROLL_SIM_QR="$(../dev/sim-nas.sh code --new)" ./gradlew :android:testDebugUnitTest --tests '*SimulatedNasTest'
```

CI (`app-android.yml`) runs all of these for every pull request.

## Code layout

| Folder | What | Tested by |
|---|---|---|
| `kit/` | App logic with no Android classes: pinned TLS 1.3 transport, sync records, the sync coordinator, app state | Unit tests, 95% of lines or more, and `SimulatedNasTest` |
| `platform/` | Keystore keys, the unlock prompt, MediaStore, WorkManager | By hand on an emulator or phone |
| `ui/` | Compose screens | By hand on an emulator or phone |

## Security rules it follows
- Both keys are created in StrongBox, or the TEE if the phone has no StrongBox, and can't be exported ([ADR-0005](../adr/0005-two-device-keys.md)). A phone whose keys would be software keys is refused. The one exception is an emulator running a debug build.
- The approval key asks for a fingerprint, face or PIN for every signature. Android 10 can't combine that with a PIN, so there it takes a fingerprint or face only.
- TLS 1.3 only, and the NAS key must match the fingerprint pinned at pairing; the system's trusted certificate authorities are never used.
- Library and Trash stay locked until the person unlocks, and lock again when they leave the app.
- Nothing is ever deleted from the phone, and deleting on the phone never deletes on the NAS.
- App data is left out of Android's cloud backup and phone-to-phone transfer. Sync records hold hashes and NAS IDs only, never filenames. The app writes no logs.
- The recovery sheet can't be captured in a screenshot or shown in recent apps.

## Good to know
- Backup starts by itself, even with the app closed, when the phone joins home Wi-Fi or a photo is added at home. Android's WorkManager does the waiting, so there is no service that stays running and no permanent notification. It usually starts within a minute or two; a check every 15 minutes picks up anything missed.
- It needs unmetered Wi-Fi that Android considers working, which normally means it has internet. If someone force-stops the app in Settings, Android runs nothing until it's opened again.
- Android can stop a background run after about 10 minutes; the next run carries on where it stopped. For a big first backup, keep the app open.
- Android hides a photo's location from apps by default. The app asks for the location permission so that what it backs up is the untouched original.

Platform details: [`MOBILE.md`](../MOBILE.md).
