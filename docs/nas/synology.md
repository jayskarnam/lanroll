# Synology

On Synology, Lanroll is a DSM package: no Docker, no root, installed from Package Center. This page describes the supported setup, how the adapter keeps the photo store private, and how to install, upgrade and troubleshoot it. Preparation common to every NAS (the NAS address, SSH, the settings file) is in [NAS onboarding](README.md#before-you-start).

## Supported setup

| | |
|---|---|
| DSM | 7.0 or newer |
| Processor | Intel or AMD (`x86_64`). ARM models aren't built yet |
| Installed as | DSM package, `lanroll-<version>-x86_64.spk` |
| Runs as | The package's own unprivileged account, created by DSM (`"run-as": "package"`) |
| Adapter | `synology` (code: [`server/adapters/synology/`](../../server/adapters/synology/)) |
| Docker | Not used |
| Status | **Beta**: passes the conformance suite on a simulated DSM file system; not yet run on a real Synology |

## How the adapter works

On DSM every top-level folder of a volume (`/volume1/photo`, `/volume1/homes`, ...) is a shared folder, which File Station, SMB, AFP, NFS, WebDAV, FTP and Synology Photos can expose. So the adapter accepts a photo store only inside a system folder whose name starts with `@`. The package uses DSM 7's private package folder `/var/packages/lanroll/var` (that is `/volumeN/@appdata/lanroll`), which never appears as a share.

| Trait method | What the Synology adapter does |
|---|---|
| `detect` | Reads DSM's version and accepts DSM 7 or newer |
| `storage_candidates` | Only `@` system folders on each volume |
| `ensure_service_account`, `secure_store` | Uses the account DSM runs the package as; makes the store mode 0700 and checks it |
| `verify_not_shared` | Reads `/etc/samba/smb.share.conf`, `/etc/samba/smb.conf` and `/etc/exports`, and refuses the store if any share is on, inside or above it, even through a symlink |
| `admin_auth` | Lanroll's own admin password from the settings file |
| `lan_subnets` | `lan_subnets` from the settings file; private ranges only |

## Install

You need DSM's administrator account and SSH (see [Open a terminal on the NAS](README.md#open-a-terminal-on-the-nas)).

1. *On your computer*, download `lanroll-<version>-x86_64.spk` from the latest release on the repository's Releases page. If there is no release yet, [build it first](README.md#before-the-first-release).
2. *In DSM*: Package Center → Manual Install → Browse → choose the `.spk` → Next. DSM warns that the package isn't from Synology; continue. DSM installs it and creates the settings file `/var/packages/lanroll/var/lanroll.toml` with placeholder values.
3. *On the NAS*, as root (`sudo -i`), make the admin password hash ([how it works](README.md#making-the-admin-password-hash)):

   ```sh
   /var/packages/lanroll/target/bin/lanroll-server hash-password
   ```
4. *On the NAS*, open the settings file with `vi /var/packages/lanroll/var/lanroll.toml`. Press `i` to type. Change exactly these four lines, keeping the quotes and brackets, and leave the rest:

   ```toml
   phone_address = "<NAS address>:8443"
   lan_subnets = ["<home network>"]
   admin_user = "<a name for the Lanroll admin, such as admin>"
   admin_password_hash = "<the line from step 3>"
   ```

   Press Esc, type `:wq`, press Enter. What every line means: [The settings file](README.md#the-settings-file).
5. *In DSM*: Package Center → Installed → Lanroll → Stop, then Run.
6. *On the NAS*, read the NAS key fingerprint and write it down:

   ```sh
   grep "NAS key fingerprint" /var/packages/lanroll/var/lanroll.log
   ```
7. Continue with [first-time setup](../getting-started.md#4-first-time-setup-add-a-person-and-pair-a-phone).

## Files on the NAS

| What | Where |
|---|---|
| Server program | `/var/packages/lanroll/target/bin/lanroll-server` |
| Settings file | `/var/packages/lanroll/var/lanroll.toml` (mode 0600) |
| Photo store | `/var/packages/lanroll/var/store` (mode 0700) |
| Log | `/var/packages/lanroll/var/lanroll.log` |

Every start runs `init` (safe to repeat; it keeps the existing key and database), then `serve`.

## Upgrade, stop and uninstall
- **Upgrade:** Package Center → Manual Install with the newer `.spk`. The settings file and photo store are kept.
- **Stop or start:** Package Center → Installed → Lanroll → Stop or Run.
- **Uninstall:** copy the photo store somewhere safe first. Whether DSM keeps or deletes the package's private folder when Lanroll is uninstalled hasn't been checked yet.

## Troubleshooting

| Symptom | Check |
|---|---|
| Lanroll stops right after Run | `tail -n 30 /var/packages/lanroll/var/lanroll.log` names the failed check |
| The log says "the folder is exposed by a file share" | A shared folder or an NFS export covers the store (the message names it). Remove it, then restart Lanroll |
| The admin page doesn't open | Use `https://` and port 8444; check DSM's firewall allows 8443 and 8444 from the home network |
| A phone can't connect | `phone_address` must be the NAS address; the phone must be on the home network |

## Known limits
- The admin page uses Lanroll's own password, not your DSM account. Using DSM's sign-in is an open item.
- Settings are edited in a file; a Package Center setup wizard isn't written yet.
- Shares are checked at start, so restart Lanroll after changing shares.
- ARM models need an `aarch64` build, which isn't produced yet.

## For developers
- Build the package yourself: [Building from source](extending.md#building-from-source).
- Package files: [`server/adapters/synology/package/`](../../server/adapters/synology/package/) (`INFO.in`, `conf/privilege`, `scripts/start-stop-status`).
- Synology's documentation for package developers: [Synology DSM 7.2.2 Developer Guide](https://help.synology.com/developer-guide/).
