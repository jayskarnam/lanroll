# TrueNAS

On TrueNAS, Lanroll runs as a custom app: a Docker container managed by TrueNAS's Apps. A small script, run by a root cron job, gives the app the list of shares it can't read itself. This page describes the supported setup and how to install, upgrade and troubleshoot it. Preparation common to every NAS is in [NAS onboarding](README.md#before-you-start).

## Supported setup

| | |
|---|---|
| TrueNAS | 24.10 or newer (SCALE / Community Edition) |
| Processor | Intel or AMD (`linux/amd64`) or 64-bit ARM (`linux/arm64`) |
| Installed as | Custom app from YAML, image `ghcr.io/jayskarnam/lanroll` |
| Runs as | uid and gid 10001, read-only root file system, no Linux capabilities |
| Adapter | `truenas` (code: [`server/adapters/truenas/`](../../server/adapters/truenas/)) |
| Docker | Yes, TrueNAS's built-in Apps |
| Status | **Beta**: passes the conformance suite on a simulated TrueNAS file system; not yet run on a real TrueNAS |

## How the adapter works

TrueNAS keeps its shares in its middleware database, which an app can't read. So `lanroll-shares.sh` runs on the NAS as a root cron job every 5 minutes, asks the middleware for every SMB and NFS share, and writes them to `shares.json`. Both the script and that file live in a folder only root can write, which the app sees read-only at `/shares`. They must never be inside the app's own dataset: the app can write there, so it could change what root runs.

| Trait method | What the TrueNAS adapter does |
|---|---|
| `detect` | Finds the share snapshot file |
| `storage_candidates` | Folders inside a pool dataset (`/mnt/<pool>/<dataset>/...`) |
| `ensure_service_account`, `secure_store` | Uses uid 10001, which the container runs as; makes the store mode 0700 and checks it |
| `verify_not_shared` | Refuses to start if the snapshot is missing, unreadable or more than 15 minutes old, or if any share, enabled or not, is on, inside or above the store. Paths are compared as NAS paths using `path_map` |
| `admin_auth` | Lanroll's own admin password from the settings file |
| `lan_subnets` | `lan_subnets` from the settings file; private ranges only |

## Install

These steps assume your pool is called `tank`. If it isn't, replace `tank` in every command, in the app's YAML, in the cron job and in the settings file. You need TrueNAS's admin account.

1. Turn on Apps (Apps → choose a pool → Save) and open a terminal: System → Shell, or SSH ([how](README.md#open-a-terminal-on-the-nas)).
2. *In TrueNAS*: Datasets → select `tank` → Add Dataset → Name `apps` → Save (skip if it exists). Select `apps` → Add Dataset → Name `lanroll` → Save. Don't add an SMB or NFS share to it, or to anything above it.
3. *On your computer*, from the release you checked out ([Getting started, step 1](../getting-started.md#1-get-the-latest-release)), copy two files to your home folder on the NAS:

   ```sh
   cd server/adapters/truenas/package
   scp lanroll-shares.sh truenas.toml <NAS account>@<NAS address>:~/
   ```
4. If there is no release yet, [build it first](README.md#before-the-first-release). Then, *on the NAS*, in your home folder, create the folders, install the script as root's, and make the admin password hash ([how it works](README.md#making-the-admin-password-hash)):

   ```sh
   sudo mkdir -p /mnt/tank/apps/lanroll/config /mnt/tank/apps/lanroll-shares
   sudo cp truenas.toml /mnt/tank/apps/lanroll/config/lanroll.toml
   sudo cp lanroll-shares.sh /mnt/tank/apps/lanroll-shares/
   sudo chown -R root:root /mnt/tank/apps/lanroll-shares
   sudo chmod 0755 /mnt/tank/apps/lanroll-shares /mnt/tank/apps/lanroll-shares/lanroll-shares.sh
   sudo docker run --rm -i ghcr.io/jayskarnam/lanroll:latest hash-password
   ```
5. *On the NAS*, edit the settings file with `sudo nano /mnt/tank/apps/lanroll/config/lanroll.toml`. Change `phone_address`, `lan_subnets`, `admin_user` and `admin_password_hash` ([what they mean](README.md#the-settings-file)), and `host` under `[truenas.path_map]` if your pool isn't `tank`. Save with Ctrl+O, Enter, Ctrl+X.
6. *On the NAS*, give the app's dataset to the account the container runs as:

   ```sh
   sudo chown -R 10001:10001 /mnt/tank/apps/lanroll
   sudo chmod 0700 /mnt/tank/apps/lanroll
   ```
7. *In TrueNAS*: System → Advanced Settings → Cron Jobs → Add.

   | Field | Value |
   |---|---|
   | Description | `Lanroll share list` |
   | Command | `/mnt/tank/apps/lanroll-shares/lanroll-shares.sh /mnt/tank/apps/lanroll-shares/shares.json` |
   | Run As User | `root` |
   | Schedule | Custom: `*/5 * * * *` (every 5 minutes) |
8. *On the NAS*, run it once now and check that `shares.json` appeared:

   ```sh
   sudo /mnt/tank/apps/lanroll-shares/lanroll-shares.sh /mnt/tank/apps/lanroll-shares/shares.json
   ls -l /mnt/tank/apps/lanroll-shares
   ```
9. *In TrueNAS*: Apps → Discover Apps → ⋮ (top right) → Install via YAML. Name: `lanroll`. Paste the contents of [`server/adapters/truenas/package/docker-compose.yml`](../../server/adapters/truenas/package/docker-compose.yml). Save. The app runs `start`: first-time setup, then the server.
10. *On the NAS*, read the NAS key fingerprint and write it down:

    ```sh
    sudo docker logs $(sudo docker ps -qf name=lanroll) 2>&1 | grep "NAS key fingerprint"
    ```
11. Continue with [first-time setup](../getting-started.md#4-first-time-setup-add-a-person-and-pair-a-phone).

## Files on the NAS

| What | On the NAS | Inside the container |
|---|---|---|
| Settings file | `/mnt/tank/apps/lanroll/config/lanroll.toml` | `/data/config/lanroll.toml` |
| Photo store | `/mnt/tank/apps/lanroll/store` | `/data/store` |
| Share-list script and snapshot (root only) | `/mnt/tank/apps/lanroll-shares/` | `/shares/` (read-only) |
| Log | Apps → lanroll → logs, or `docker logs` | Standard output |

## Upgrade and uninstall
- **Upgrade:** the YAML uses the image tag `latest`. To move to a new release, open the app (Apps → lanroll) and update it, or edit the YAML and set the tag to the release version, such as `0.2.0`, to upgrade only when you choose.
- **Uninstall:** delete the app in Apps. The dataset `tank/apps/lanroll`, with every photo, stays until you delete it yourself. Remove the cron job too.

## Troubleshooting

| Symptom | Check |
|---|---|
| The log says "no share snapshot; set up the lanroll-shares cron job", or that the snapshot is too old | The cron job isn't running or writes somewhere else: run step 8 again and check the paths |
| The log says "the folder is exposed by a file share" | An SMB or NFS share covers the dataset or a parent (the message names it). Remove it, then restart the app |
| The log says "unsafe permissions" or can't read the settings file | Step 6 wasn't run |
| The admin page doesn't open | Use `https://` and port 8444; the app uses the host's network |

## Known limits
- The admin page uses Lanroll's own password, not your TrueNAS account.
- A share created between snapshots is noticed at the next start. Restart the app after changing shares.

## For developers
- Package files: [`server/adapters/truenas/package/`](../../server/adapters/truenas/package/).
- TrueNAS's documentation for custom apps: [Installing custom apps](https://apps.truenas.com/managing-apps/installing-custom-apps/index.html).
