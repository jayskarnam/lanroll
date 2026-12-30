# Changelog

All notable changes to Lanroll are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/) as described in [`RELEASING.md`](RELEASING.md).

## [Unreleased]

### Added
- Server (M1–M3): TLS 1.3 with mutual authentication and post-quantum hybrid key exchange; people, pairing codes and phone certificates; resumable uploads with per-person duplicate detection; library, downloads, delete to Trash, restore and purge with approval signatures; admin API and audit log.
- Server (M4): approving a new phone from a paired one, removing phones, recovery sheets with lockouts, admin page with pairing QR codes.
- NAS adapters (M5): Synology, QNAP, TrueNAS and Unraid (beta), with packaging; shared adapter kit and conformance suite.
- Shared phone code (M6): Kotlin Multiplatform API client, backup engine, code and QR formats.
- iPhone app (M7): pairing, backup, library, Trash, phones and approvals, joining and recovery; mock NAS for demo mode and UI tests.
- Android app (M8): pairing, automatic backup, library with saving originals, Trash, phones and approvals, joining and recovery.
- The app asks the NAS for its version and features (`GET /v1/info`). If the two are too far apart, it pauses backups and says what to update.
- A design document for each app, in its folder.
- `dev/sim-nas.sh`: a simulated NAS (the real server with throwaway storage) for trying the apps.
- Documentation: introduction, getting started, NAS onboarding with a page per NAS, interfaces, extending and testing, release process.
- WD My Cloud OS 5 (beta, EX2 Ultra): adapter, app package and install guide, with a CI build for 32-bit ARM.
- `lanroll-server start --run-as <id>`: drops root before starting, for NAS that run app scripts as root.

### Fixed
- Install guides: how to install before the first release is published, and how to build and test the Android app.

### Security
- TrueNAS: the root cron job's script and its share list now live in a root-owned folder the app mounts read-only, so the app can't change what root runs.
- Docker (Linux): the photo store is mounted at the same path inside and outside the container, so the share check compares the real path.
