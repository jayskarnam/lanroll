# Linux with Docker

Any Linux machine that runs Docker can host Lanroll with the generic adapter: a home server, a NAS whose brand has no adapter yet, or a virtual machine for development. This page describes the supported setup and how to install, upgrade and troubleshoot it, plus running without Docker under systemd. Preparation common to every NAS is in [NAS onboarding](README.md#before-you-start).

## Supported setup

| | |
|---|---|
| Operating system | Any Linux with Docker Engine and the Compose plugin |
| Processor | Intel or AMD (`linux/amd64`) or 64-bit ARM (`linux/arm64`) |
| Installed as | Docker Compose service, image `ghcr.io/jayskarnam/lanroll`; or a systemd service |
| Runs as | uid and gid 10001 (Docker) or a `lanroll` account (systemd), read-only root file system, no Linux capabilities |
| Adapter | `generic` (code: [`server/adapters/generic/`](../../server/adapters/generic/)) |
| Status | **Available**: passes the conformance suite |

## How the adapter works

The generic adapter can't know every service a Linux machine runs, so it checks the standard share settings and refuses anything it is told is exposed.

| Trait method | What the generic adapter does |
|---|---|
| `detect` | Always yes; the server tries it last, after every brand adapter |
| `storage_candidates` | Existing folders listed in `storage_roots` |
| `ensure_service_account`, `secure_store` | Uses the account the server runs as; makes the store mode 0700 and checks it |
| `verify_not_shared` | Reads Samba's `smb.conf` and NFS's `exports`, plus every folder in `extra_shared_paths`; refuses the store if any of them is on, inside or above it, even through a symlink. A file that doesn't exist counts as no shares; a file it can't read stops the server |
| `admin_auth` | Lanroll's own admin password from the settings file |
| `lan_subnets` | `lan_subnets` from the settings file; private ranges only |

Lines only the generic adapter has, in its `[generic]` section:

| Line | Meaning | Default |
|---|---|---|
| `storage_roots` | Folders the store may be inside | `["/srv"]` |
| `smb_conf` | Samba's settings file | `/etc/samba/smb.conf` |
| `nfs_exports` | NFS's exports file | `/etc/exports` |
| `extra_shared_paths` | Folders exposed by anything else: a web file manager, FTP, WebDAV, a media server | `[]` |

## Install with Docker

1. Install Docker Engine and its Compose plugin ([Docker's install guide](https://docs.docker.com/engine/install/)).
2. *On your computer*, from the release you checked out ([Getting started, step 1](../getting-started.md#1-get-the-latest-release)), copy the two files you need to a new folder on the machine:

   ```sh
   ssh <account>@<NAS address> mkdir -p lanroll/config
   scp server/adapters/generic/package/docker-compose.yml <account>@<NAS address>:lanroll/
   scp server/config.example.toml <account>@<NAS address>:lanroll/config/lanroll.toml
   ```

   Every command below runs *on the machine*, in that `lanroll` folder (`cd ~/lanroll`).
3. Download the release image (if there is no release yet, [build it first](README.md#before-the-first-release) and skip the `pull` line) and make the admin password hash ([how it works](README.md#making-the-admin-password-hash)):

   ```sh
   sudo docker compose pull
   sudo docker compose run --rm lanroll hash-password
   ```
4. Edit `nano config/lanroll.toml`. Change `phone_address`, and in `[generic]` change `lan_subnets`, `admin_user` and `admin_password_hash` ([what they mean](README.md#the-settings-file)). List in `extra_shared_paths` any folder a web file manager, FTP, WebDAV or media server exposes. Leave `store = "/srv/lanroll"` unless you also change the folder in step 5 and both halves of the store line in `docker-compose.yml`: the path must be the same inside and outside the container, because the share check compares it with the machine's share settings.
5. Create the photo store, and make sure the share files the container reads exist (Docker would otherwise create them as empty folders, and the server would refuse to start):

   ```sh
   sudo mkdir -p /srv/lanroll
   sudo chown 10001:10001 /srv/lanroll
   sudo chmod 0700 /srv/lanroll
   sudo mkdir -p /etc/samba
   sudo touch /etc/exports
   ```
6. Run first-time setup. It checks the store, creates the NAS key and the database, and prints the NAS key fingerprint. Write it down.

   ```sh
   sudo docker compose run --rm lanroll init --config /config/lanroll.toml
   ```

   `/config/lanroll.toml` is where the container sees `config/lanroll.toml`.
7. Start it, and follow its log (Ctrl+C stops following, not the server):

   ```sh
   sudo docker compose up -d
   sudo docker compose logs -f
   ```
8. Continue with [first-time setup](../getting-started.md#4-first-time-setup-add-a-person-and-pair-a-phone).

## Install without Docker (systemd)

1. Download `lanroll-server-<version>-x86_64-linux-musl` from the latest release (if there is no release yet, [build it first](README.md#before-the-first-release)) and install it: `sudo install -m 0755 lanroll-server-<version>-x86_64-linux-musl /usr/local/bin/lanroll-server`.
2. Create the account and folders:

   ```sh
   sudo useradd --system --home-dir /nonexistent --shell /usr/sbin/nologin lanroll
   sudo mkdir -p /etc/lanroll /srv/lanroll
   sudo chown lanroll:lanroll /srv/lanroll
   sudo chmod 0700 /srv/lanroll
   ```
3. Copy `server/config.example.toml` to `/etc/lanroll/lanroll.toml`, make the hash with `lanroll-server hash-password`, and edit the same lines as in step 4 above. Then `sudo chown root:lanroll /etc/lanroll/lanroll.toml` and `sudo chmod 0640 /etc/lanroll/lanroll.toml`.
4. Run setup as the account and write down the fingerprint: `sudo -u lanroll lanroll-server init --config /etc/lanroll/lanroll.toml`.
5. Install and start the service from [`server/adapters/generic/package/lanroll.service`](../../server/adapters/generic/package/lanroll.service):

   ```sh
   sudo cp lanroll.service /etc/systemd/system/
   sudo systemctl daemon-reload
   sudo systemctl enable --now lanroll
   journalctl -u lanroll -f
   ```

## Files on the machine

| What | Docker | systemd |
|---|---|---|
| Settings file | `~/lanroll/config/lanroll.toml` (`/config/lanroll.toml` inside) | `/etc/lanroll/lanroll.toml` |
| Photo store | `/srv/lanroll` | `/srv/lanroll` |
| Log | `docker compose logs` | `journalctl -u lanroll` |

## Upgrade and uninstall
- **Upgrade (Docker):** `sudo docker compose pull && sudo docker compose up -d`. To stay on one release, change `latest` in `docker-compose.yml` to its version, such as `0.2.0`.
- **Upgrade (systemd):** install the new binary over the old one, then `sudo systemctl restart lanroll`.
- **Uninstall:** `sudo docker compose down` (or `sudo systemctl disable --now lanroll`). `/srv/lanroll`, with every photo, stays until you delete it yourself.

## Troubleshooting

| Symptom | Check |
|---|---|
| The log says "the folder is exposed by a file share" | A Samba share, an NFS export or an `extra_shared_paths` entry covers the store (the message names it) |
| The log says it couldn't verify `/etc/exports` or `/etc/samba` | Step 5 wasn't run, so Docker created a folder where a file was expected. Remove it and run step 5 |
| The log says "unsafe permissions" | The store isn't owned by 10001 (Docker) or `lanroll` (systemd), or isn't mode 0700 |
| The log says "lan_subnets must list your home network" | Add your home network to `lan_subnets` |
| The admin page doesn't open | Use `https://` and port 8444; check the machine's firewall allows 8443 and 8444 from the home network |

## Known limits
- The generic adapter only knows Samba, NFS and the folders you list. If your machine exposes files any other way, list those folders in `extra_shared_paths`, or write an adapter for it ([Adding a NAS brand](extending.md#adding-a-nas-brand)).
