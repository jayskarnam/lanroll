# Unraid

On Unraid, Lanroll runs as a Docker container added from a template. The container reads Unraid's share settings, read-only, to prove its folder isn't exported. This page describes the supported setup and how to install, upgrade and troubleshoot it. Preparation common to every NAS is in [NAS onboarding](README.md#before-you-start).

## Supported setup

| | |
|---|---|
| Unraid | 6.12 or newer |
| Processor | Intel or AMD (`linux/amd64`) |
| Installed as | Docker container from the template `lanroll.xml`, image `ghcr.io/jayskarnam/lanroll` |
| Runs as | uid and gid 10001, read-only root file system, no Linux capabilities |
| Adapter | `unraid` (code: [`server/adapters/unraid/`](../../server/adapters/unraid/)) |
| Docker | Yes, Unraid's built-in Docker |
| Status | **Beta**: passes the conformance suite on a simulated Unraid file system; not yet run on a real Unraid server |

## How the adapter works

On Unraid every top-level folder of the array or a pool is a user share (`/mnt/user/<share>`), and each share's export settings are in `/boot/config/shares/<share>.cfg`. The container gets `/boot/config` read-only.

| Trait method | What the Unraid adapter does |
|---|---|
| `detect` | Finds Unraid's `/boot/config/ident.cfg` and share settings folder |
| `storage_candidates` | `/mnt/user/appdata/lanroll`, the usual choice; the folder is set in the template |
| `ensure_service_account`, `secure_store` | Uses uid 10001, which the container runs as; makes the store mode 0700 and checks it |
| `verify_not_shared` | Refuses the store when its share is exported over SMB or NFS, when the share's settings file or a setting is missing, when `smb-extra.conf` exposes it or a parent, or when it is on an unassigned or remote disk. Paths are compared as NAS paths using `path_map` |
| `admin_auth` | Lanroll's own admin password from the settings file |
| `lan_subnets` | `lan_subnets` from the settings file; private ranges only |

## Install

You need Unraid's `root` account.

1. Turn on Docker: Settings → Docker → Enable Docker: Yes → Apply.
2. *In Unraid*: Shares → `appdata` → set SMB Export to No and NFS Export to No → Apply.
3. *On your computer*, from the release you checked out ([Getting started, step 1](../getting-started.md#1-get-the-latest-release)), copy the starting settings file and the template to the NAS:

   ```sh
   cd server/adapters/unraid/package
   scp unraid.toml lanroll.xml root@<NAS address>:/root/
   ```
4. If there is no release yet, [build it first](README.md#before-the-first-release). Then, *on the NAS*, create the folder and make the admin password hash ([how it works](README.md#making-the-admin-password-hash)):

   ```sh
   mkdir -p /mnt/user/appdata/lanroll/config
   cp /root/unraid.toml /mnt/user/appdata/lanroll/config/lanroll.toml
   docker run --rm -i ghcr.io/jayskarnam/lanroll:latest hash-password
   ```
5. *On the NAS*, edit `nano /mnt/user/appdata/lanroll/config/lanroll.toml`. Change `phone_address`, `lan_subnets`, `admin_user` and `admin_password_hash` ([what they mean](README.md#the-settings-file)). Save with Ctrl+O, Enter, Ctrl+X.
6. *On the NAS*, give the folder to the container's account and install the template:

   ```sh
   chown -R 10001:10001 /mnt/user/appdata/lanroll
   chmod 0700 /mnt/user/appdata/lanroll
   cp /root/lanroll.xml /boot/config/plugins/dockerMan/templates-user/my-lanroll.xml
   ```
7. *In Unraid*: Docker → Add Container → Template: choose `lanroll` under User templates → Apply.
8. *On the NAS*, read the NAS key fingerprint and write it down:

   ```sh
   docker logs lanroll 2>&1 | grep "NAS key fingerprint"
   ```
9. Continue with [first-time setup](../getting-started.md#4-first-time-setup-add-a-person-and-pair-a-phone).

## Files on the NAS

| What | On the NAS | Inside the container |
|---|---|---|
| Settings file | `/mnt/user/appdata/lanroll/config/lanroll.toml` | `/data/config/lanroll.toml` |
| Photo store | `/mnt/user/appdata/lanroll/store` | `/data/store` |
| Share settings (read-only) | `/boot/config` | `/boot/config` |
| Log | Docker tab → lanroll icon → Logs | Standard output |

## Upgrade and uninstall
- **Upgrade:** Docker tab → check for updates → apply the update for `lanroll`. To upgrade only when you choose, edit the container and set the image tag to a release version, such as `0.2.0`, instead of `latest`.
- **Uninstall:** Docker tab → lanroll → Remove. `/mnt/user/appdata/lanroll`, with every photo, stays until you delete it yourself.

## Troubleshooting

| Symptom | Check |
|---|---|
| The log says "the folder is exposed by a file share" | The `appdata` share (or the one you chose) is exported over SMB or NFS, or `smb-extra.conf` exposes it |
| The log says "share `appdata` has no settings file" | Open the share in Shares and select Apply once, so Unraid writes its settings file |
| The log says "unsafe permissions" or can't read the settings file | Step 6 wasn't run |
| The admin page doesn't open | Use `https://` and port 8444; the template uses the host's network |

## Known limits
- The admin page uses Lanroll's own password, not your Unraid login.
- Share settings are checked at start. Restart the container after changing shares.
- The template isn't listed in Community Applications yet.

## For developers
- Package files: [`server/adapters/unraid/package/`](../../server/adapters/unraid/package/).
- Unraid's documentation: [Community Applications](https://docs.unraid.net/community-applications/) and [managing containers](https://docs.unraid.net/unraid-os/manual/docker-management/).
