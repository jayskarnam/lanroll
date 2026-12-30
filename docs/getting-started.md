# Getting started

This guide takes you from a fresh download of Lanroll to a phone backing up to your NAS. It has four stages: get the code, build and test it, install the server on your NAS, then pair a phone and check everything works. If you haven't yet, read the [introduction](README.md) for what the [server](README.md#the-lanroll-server), [NAS support](README.md#nas-support) and [phone apps](README.md#the-phone-apps) each do.

## 1. Get the latest release

Always work from the latest release unless you are changing Lanroll itself. Releases are git tags named `vMAJOR.MINOR.PATCH` (see [`RELEASING.md`](../RELEASING.md)); `main` is where development happens and can be unfinished.

*On your computer:*

```sh
git clone https://github.com/jayskarnam/lanroll.git
cd lanroll
release="$(git tag --list 'v*' --sort=-v:refname | grep -v -- '-' | head -n 1)"
git checkout "${release:-main}"
```

The last two lines check out the newest release tag, skipping pre-releases such as `v0.2.0-rc.1`. Until the first release is published there is no tag, so they stay on `main`, and there are no ready-made files to download either: before stage 3, follow [Before the first release](nas/README.md#before-the-first-release). Each release's notes are on the repository's Releases page and in [`CHANGELOG.md`](../CHANGELOG.md). Contributors fork the repository and branch from `main` instead (see [`CONTRIBUTING.md`](../CONTRIBUTING.md)).

## 2. Build and test

The repository holds the server in `server/` (Rust) and the phone apps in `app/`. Read [`AGENTS.md`](../AGENTS.md) first if you'll change code: its security rules apply to every change, and breaking one is a bug even when the tests pass.

| To work on | Install | Then run, from the repository root |
|---|---|---|
| [The server](server.md) | Rust 1.85 or newer (`rustup`), `cmake`, `clang` | `cd server && cargo test --workspace` |
| Server coverage (must stay at 95% or more) | `cargo install cargo-llvm-cov` | `cd server && cargo llvm-cov --workspace --fail-under-lines 95` |
| [Shared phone code](apps/shared.md) | JDK 17 or newer | `cd app && ./gradlew :shared:jvmTest :shared:koverVerify` |
| [The iPhone app](apps/ios.md) (Mac only) | Xcode 26 or newer; XcodeGen installs itself with Homebrew | `app/ios/build.sh` (unit tests and coverage), `app/ios/screens.sh` (every screen) |
| [The Android app](apps/android.md) | JDK 17 or newer and the Android SDK (platform 36) | `cd app && ./gradlew :android:testDebugUnitTest :android:koverVerifyDebug :android:lintDebug` |

GitHub Actions runs the same checks on every pull request (`server.yml`, `app-shared.yml`, `app-ios.yml`, `app-android.yml`), and a pull request can't merge unless they pass. The tests run when code is built, never on the NAS; on the NAS the server checks its own setup each time it starts instead (see [step 7](#7-tests-and-the-servers-own-checks)).

### Try it without a NAS
- **Screens only:** launch the iPhone app with the `-demo` argument. It talks to a mock NAS built into debug builds ([iPhone app: demo mode](apps/ios.md#demo-mode)).
- **The real server on your computer:** follow [Linux with Docker](nas/linux.md) on any Linux machine or a Linux VM, and point the iPhone simulator at it.

## 3. Install the server on your NAS

Installation differs by NAS, so it has its own section: [NAS onboarding](nas/README.md). It explains how to open a terminal on the NAS, whether you need Docker (only on TrueNAS, Unraid and plain Linux), the settings file, and then one page per NAS:

| Your NAS | Page | Docker? |
|---|---|---|
| Synology DSM 7 or newer | [Synology](nas/synology.md) | No |
| QNAP QTS 5, QuTS hero | [QNAP](nas/qnap.md) | No |
| TrueNAS 24.10 or newer | [TrueNAS](nas/truenas.md) | Yes, built in |
| Unraid 6.12 or newer | [Unraid](nas/unraid.md) | Yes, built in |
| WD My Cloud EX2 Ultra, My Cloud OS 5 | [WD My Cloud](nas/wdmycloud.md) | No |
| Any other Linux machine | [Linux with Docker](nas/linux.md) | Yes, you install it |

Come back here when your NAS page says the server is running and you've written down the **NAS key fingerprint**.

## 4. First-time setup: add a person and pair a phone

The admin opens Lanroll's admin page from a computer on the home network, adds each person, and shows a pairing QR code that the person scans with the Lanroll app.

The admin page belongs to Lanroll, not to your NAS. The Lanroll server serves it on port 8444, so it looks and works the same on every NAS, and you won't find it inside DSM, QTS, TrueNAS or Unraid's own web pages.

Three roles are involved; often one person holds all three.

| Role | Needs | Does |
|---|---|---|
| NAS administrator | The NAS's own admin account | Installs Lanroll and edits its settings file |
| Lanroll admin | The admin name and password from Lanroll's settings file (not the NAS login) | Uses the admin page: adds people, shows pairing codes, removes phones, clears recovery lockouts |
| Person | Only the Lanroll app on their phone | Scans the pairing code, keeps the recovery sheet, backs up |

The admin page never shows anyone's photos.

1. On a computer on the home network, open `https://<NAS address>:8444/admin` (for example `https://192.168.1.10:8444/admin`). The browser warns that the connection isn't trusted, because the NAS key isn't signed by a public certificate authority. On your own home network that is expected: continue to the page.
2. Sign in with the admin name and password from the settings file. Five wrong passwords in 15 minutes lock that computer's address out for 15 minutes.
3. Under People, type the person's name and select **Add**.
4. Select **Pair phone** next to their name. The page shows a QR code and the same code as text, valid for 5 minutes.
5. On the person's phone, open Lanroll and select **Scan**. Check that the fingerprint the app shows matches the one you wrote down, then select **Pair**.
6. The app shows the recovery sheet once. Print it or save it somewhere other than the phone.
7. To add the same person's second phone, use **Add a phone** on their first phone instead of the admin page; they approve it there with Face ID or a fingerprint.

## 5. Who calls which API, and when

Only two programs call the server: the Lanroll phone app on port 8443 and the admin page in a browser on port 8444. There is no public API. Every request is listed in [`PROTOCOL.md`](PROTOCOL.md), and the [Interfaces](nas/interfaces.md) page summarises them.

The phone app calls the phone API at five moments:

| Moment | Calls | Needs Face ID? |
|---|---|---|
| Pairing (first phone, second phone, or recovery) | `POST /v1/pair`, or `/v1/pair/request` then `/v1/pair/status`, or `/v1/recover/check` then `/v1/recover` | No (approving a second phone from the first one does) |
| Backup: when the app opens, and when iOS or Android gives it background time on the home Wi-Fi | `POST /v1/uploads`, `PATCH` chunks, `/complete`, then `PUT` thumbnails | No |
| Browsing the library and the Trash | `GET /v1/assets`, thumbnails, originals, `GET /v1/trash`, restore | No |
| Deleting, emptying the Trash | `POST /v1/approval/nonce`, then `DELETE /v1/assets/{id}` or `POST /v1/trash/purge` | Yes |
| Managing phones | `GET /v1/devices`, `/v1/pair/requests`, approve or deny, remove a phone | Approving and removing: yes |

The admin page calls the admin API only while the admin is signed in: listing people, their phones, lockouts and the audit log when it opens; adding or removing a person; making a pairing code; removing a phone; clearing recovery lockouts.

## 6. Check that the setup is complete

The setup is complete when a phone on the home network backs up a photo and nothing outside it can connect. Tick these in order:

- [ ] Setup printed the NAS key fingerprint, and you wrote it down.
- [ ] The server's log shows it listening on ports 8443 and 8444, with no error about shares.
- [ ] The photo store is mode `drwx------`, owned by the server's account, and doesn't appear when you browse the NAS's shares from another computer.
- [ ] `https://<NAS address>:8444/admin` opens from a home computer and the admin sign-in works.
- [ ] A test person is added and their phone paired; the fingerprint on the phone matched.
- [ ] The recovery sheet is printed or saved somewhere other than the phone.
- [ ] **Back up now** uploads at least one photo, and it appears in the app's Library.
- [ ] Deleting that photo moves it to the Trash, and **Restore** brings it back.
- [ ] With Wi-Fi off (mobile data only), the app can't reach the NAS.
- [ ] A second test person's phone can't see the first person's photos.

If a step fails, the server's log says why. It never logs photo contents, filenames, keys or codes, so it is safe to share when asking for help.

## 7. Tests and the server's own checks

| When | What runs | If it fails |
|---|---|---|
| Every change, on your computer | `cargo test`, `cargo clippy`, coverage; the app tests | You fix it before pushing |
| Every pull request, in GitHub Actions | The same, plus a dependency audit and a Docker build; app tests on the JVM and the iOS simulator | The pull request can't merge |
| Every release | The full test suite again, then the release files are built ([`RELEASING.md`](../RELEASING.md)) | No release is published |
| Every server start, on the NAS | Settings read strictly; home network must be a private range; adapter chosen; photo store checked (not shared, owned by the server's account, mode 0700); NAS key and database opened | The server stops and says which check failed |
| Every hour, on the NAS | Trash older than 30 days purged; unfinished uploads older than 7 days discarded | Logged; the server keeps running |

The required security tests (an unpaired phone, a removed phone, a wrong NAS key, TLS 1.2, a reused recovery code, too many recovery tries, another person's IDs, secrets in logs) are listed in [`TESTING.md`](TESTING.md).

## Next steps
- Change or add an API, tune limits, or test on real hardware: [Extending and testing](nas/extending.md).
- Bring Lanroll to a NAS that isn't supported yet: [Adding a NAS brand](nas/extending.md#adding-a-nas-brand).
- Understand the design: [`DESIGN.md`](DESIGN.md) and [`THREAT_MODEL.md`](THREAT_MODEL.md).
