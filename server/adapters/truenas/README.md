# TrueNAS adapter

For **TrueNAS 24.10 and later** (SCALE / Community Edition), running Lanroll as a custom app.

## How it keeps the photo store private
TrueNAS keeps its shares in its middleware database, which an app can't read. So `package/lanroll-shares.sh` runs on the NAS as a **Cron Job** every 5 minutes, asks the middleware for every SMB and NFS share, and writes them to a JSON file in a root-owned folder that the app mounts read-only. The script and its output must never be in Lanroll's own dataset: the app can write there, so it could change what root runs. The adapter refuses to start when:
- that file is missing, unreadable, or more than 15 minutes old (so a broken cron job fails safe),
- any share, enabled or disabled, is on, inside or above the store,
- the store isn't inside a pool dataset (`/mnt/<pool>/<dataset>/...`).

The app runs as uid 10001 with a read-only root file system and no capabilities.

## Install
1. Create a dataset that is **not shared**, for example `tank/apps/lanroll`, owned by uid/gid 10001.
2. Create `/mnt/tank/apps/lanroll-shares` owned by root (mode 0755), copy `lanroll-shares.sh` into it, and add the Cron Job described at the top of the script (runs as root, every 5 minutes). Run it once by hand before step 4.
3. Copy `truenas.toml` to `/mnt/tank/apps/lanroll/config/lanroll.toml` and edit it (home network, NAS address, admin password hash, and `path_map.host` if your dataset is elsewhere).
4. Apps → Discover Apps → ⋮ → Install via YAML, and paste `docker-compose.yml`.
5. Open `https://<nas>:8444/admin`.

## Known limits
- **Admin sign-in** uses Lanroll's own admin password, not your TrueNAS account.
- A share created between snapshots is noticed at the next start. Restart Lanroll after changing shares.
- The container image (`ghcr.io/jayskarnam/lanroll`) isn't published yet; build it from `adapters/generic/package/Dockerfile`.
- **Conformance:** passes the suite on a simulated TrueNAS file system in CI. It still needs a run on a real TrueNAS before it's marked supported.
