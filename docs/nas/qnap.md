# QNAP

On QNAP, Lanroll is a QPKG package installed from App Center, with no Docker. The adapter and the package's service script are written, but the package can't yet be built with one command, so QNAP is for developers until that is done. This page describes the supported setup and how the package behaves once built. Preparation common to every NAS is in [NAS onboarding](README.md#before-you-start).

## Supported setup

| | |
|---|---|
| Operating system | QTS 5.0 or newer, QuTS hero |
| Processor | Intel or AMD (`x86_64`) or 64-bit ARM (`arm_64`), once packages are built |
| Installed as | QPKG |
| Runs as | An unprivileged `lanroll` account that the start script creates |
| Adapter | `qnap` (code: [`server/adapters/qnap/`](../../server/adapters/qnap/)) |
| Docker | Not used |
| Status | **Beta, developers only**: passes the conformance suite on a simulated QTS file system; no release package and no real-hardware run yet |

## How the adapter works

On QNAP every top-level folder of a data volume (`/share/CACHEDEV1_DATA/Public`, ...) is a shared folder that File Station, SMB, NFS, AFP, WebDAV, FTP and QuMagie can expose. Folders whose names start with `.` (like `.qpkg`) are system folders and are never shares. So the photo store must be in `/share/<volume>_DATA/.lanroll`, and the adapter refuses anything else.

| Trait method | What the QNAP adapter does |
|---|---|
| `detect` | Finds QTS's system settings file, `/etc/config/uLinux.conf` |
| `storage_candidates` | Only hidden (`.`) folders on each data volume |
| `ensure_service_account`, `secure_store` | Uses the `lanroll` account the start script runs it as; makes the store mode 0700 and checks it |
| `verify_not_shared` | Reads `/etc/config/smb.conf` and `/etc/exports`; refuses the store if any share overlaps it |
| `admin_auth` | Lanroll's own admin password from the settings file |
| `lan_subnets` | `lan_subnets` from the settings file; private ranges only |

## What the package does

- **Install:** App Center → Install manually → choose the `.qpkg`.
- **Start:** QTS runs the service script as admin. The script creates the `lanroll` account if it is missing, creates `/share/<volume>_DATA/.lanroll` (mode 0700) and, on first start, a settings file from the template. It then runs `init` and `serve` as `lanroll`, never as admin.
- **Settings:** `/share/<volume>_DATA/.lanroll/lanroll.toml`, for example `/share/CACHEDEV1_DATA/.lanroll/lanroll.toml`. Change the same four lines as on Synology (`phone_address`, `lan_subnets`, `admin_user`, `admin_password_hash`; see [The settings file](README.md#the-settings-file)). Make the hash with `<install folder>/bin/lanroll-server hash-password`, then restart Lanroll in App Center.
- **Fingerprint and log:** `grep "NAS key fingerprint" /share/<volume>_DATA/.lanroll/lanroll.log`.

| What | Where |
|---|---|
| Server program | `<install folder>/bin/lanroll-server`, where QTS installs packages (`/share/<volume>_DATA/.qpkg/Lanroll`) |
| Settings file | `/share/<volume>_DATA/.lanroll/lanroll.toml` (mode 0600) |
| Photo store | `/share/<volume>_DATA/.lanroll/store` |
| Log | `/share/<volume>_DATA/.lanroll/lanroll.log` |

## What's missing before QNAP is supported
1. A `build.sh` that produces the `.qpkg` with QNAP's QDK, like Synology's, and a release job that runs it.
2. A check that the start script's account creation (BusyBox `adduser`) works on current QTS and QuTS hero.
3. A conformance-suite run on a real QNAP.
4. Signing in with the QTS admin account instead of Lanroll's own password (open item).

## For developers
- Package files: [`server/adapters/qnap/package/`](../../server/adapters/qnap/package/) (`qpkg.cfg`, `lanroll.sh`, `lanroll.toml.in`).
- QNAP's package build kit: [QDK on GitHub](https://github.com/qnap-dev/QDK).
- How adapters are tested: [Extending and testing](extending.md#testing).
