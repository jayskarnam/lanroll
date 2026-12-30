# WD My Cloud

On WD My Cloud OS 5, Lanroll is an app installed from the dashboard's Apps page, with no Docker. This page describes the supported setup and how to install, upgrade and troubleshoot it. Preparation common to every NAS is in [NAS onboarding](README.md#before-you-start).

## Supported setup

| | |
|---|---|
| Model | My Cloud EX2 Ultra. Other 32-bit ARM models need their own package (`build.sh` takes the model name) and are untested |
| Operating system | My Cloud OS 5 |
| Processor | 32-bit ARM (`armv7l`) |
| Installed as | My Cloud app, `MyCloudEX2Ultra_lanroll_<version>.bin` |
| Runs as | An unprivileged id, 10001. My Cloud starts apps as root; the server drops root before it does anything else and refuses to run as root through this package |
| Adapter | `wdmycloud` (code: [`server/adapters/wdmycloud/`](../../server/adapters/wdmycloud/)) |
| Docker | Not used |
| Status | **Beta**: passes the conformance suite on a simulated file system; not yet run on a real My Cloud |

## How the adapter works

On My Cloud every top-level folder of a data volume (`/mnt/HD/HD_a2/Public`, ...) can be a share. Share names can't start with a dot, so the photo store must be in `/mnt/HD/<volume>/.lanroll`, and the adapter refuses anything else.

| Trait method | What the My Cloud adapter does |
|---|---|
| `detect` | Finds My Cloud's settings folder, `/etc/NAS_CFG`, and `/mnt/HD` |
| `storage_candidates` | `.lanroll` on each data volume |
| `ensure_service_account`, `secure_store` | Uses the id the server runs as; makes the store mode 0700 and checks it |
| `verify_not_shared` | Reads `/etc/samba/smb.conf` with every file it includes, and `/etc/exports`; refuses the store if any share overlaps it, or if it can't read the Samba settings |
| `admin_auth` | Lanroll's own admin password from the settings file |
| `lan_subnets` | `lan_subnets` from the settings file; private ranges only |

## Install

1. *In the My Cloud dashboard*: Apps → install an app manually → choose the `.bin` file.
2. *In the dashboard*: Settings → Network → turn SSH on and choose its password. The account name is `sshd`.
3. *On your computer*, run the setup. It asks for a password for Lanroll's admin page, finds the NAS's address and home network, starts the server and prints the NAS key fingerprint. Write the fingerprint down.

   ```sh
   ssh -t sshd@<NAS address> sh /mnt/HD/HD_a2/Nas_Prog/lanroll/setup.sh
   ```
4. Turn SSH off again.
5. Continue with [first-time setup](../getting-started.md#4-first-time-setup-add-a-person-and-pair-a-phone).

## Files on the NAS

| What | Where |
|---|---|
| App | `/mnt/HD/HD_a2/Nas_Prog/lanroll` |
| Settings file | `/mnt/HD/HD_a2/.lanroll/lanroll.toml` (mode 0600) |
| Photo store | `/mnt/HD/HD_a2/.lanroll/store` (mode 0700) |
| Log | `/mnt/HD/HD_a2/.lanroll/lanroll.log`, and the previous run's in `lanroll.log.old` |

## Upgrade and uninstall
- **Upgrade:** install the newer `.bin` the same way. The settings and photos are kept.
- **Change the admin password, or the NAS's address changed:** run step 3 again.
- **Uninstall:** Apps → Lanroll → remove. `/mnt/HD/HD_a2/.lanroll`, with every photo, stays until you delete it yourself.

## Troubleshooting

| Symptom | Check |
|---|---|
| Setup says "Lanroll didn't start" | The lines below it name the failed check |
| "the folder is exposed by a file share" | A share covers the whole volume. Remove it, then run setup again |
| "cannot verify" with `/etc/samba/smb.conf` | The limited account can't read the Samba settings, so Lanroll won't start. Please report it |

## For developers

To build the package you need an x86_64 Linux computer, the 32-bit ARM server (the `armv7` job in [`server.yml`](../../.github/workflows/server.yml) shows how) and `mksapkg-OS5`, the packing tool in [WDCommunity/wdpksrc](https://github.com/WDCommunity/wdpksrc). It is a prebuilt program with no source, so run it without root and check its SHA-256: `62340b1d0eb0433fffa7ceb1a5b6d4886e69b93e6e60297b2f984f5f3557e67a`.

```sh
server/adapters/wdmycloud/package/build.sh <lanroll-server> <version> <mksapkg-OS5>
```
