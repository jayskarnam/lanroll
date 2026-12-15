# Unraid adapter

For **Unraid 6.12 and later**, running Lanroll as a Docker container from a Community Applications template.

## How it keeps the photo store private
On Unraid every top-level folder of the array or a pool is a *user share* (`/mnt/user/<share>`, also seen as `/mnt/disk1/<share>` or `/mnt/cache/<share>`). Each share's export settings live in `/boot/config/shares/<share>.cfg`. The container gets `/boot/config` **read-only**, and the adapter refuses the store when:
- its share is exported over SMB (`shareExport` isn't `-`) or NFS (`shareExportNFS` isn't `-`),
- the share has no settings file, or a setting is missing (it can't tell, so it says no),
- `smb-extra.conf` exposes the share, a parent, or all of `/mnt/user`,
- it's on an unassigned or remote disk (`/mnt/disks`, `/mnt/remotes`), which can't be checked.

The container runs as uid 10001 with a read-only root file system and no capabilities.

## Install
1. In **Shares**, open `appdata` (or the share you'll use) and set **SMB Export: No** and **NFS Export: No**.
2. Create `/mnt/user/appdata/lanroll/config/lanroll.toml` from `unraid.toml` and edit it (home network, server address, admin password hash). Make the folder owned by uid/gid 10001.
3. Add the container from `lanroll.xml` (Docker → Add Container → Template, or Community Applications once listed).
4. Open `https://<server>:8444/admin`.

## Known limits
- **Admin sign-in** uses Lanroll's own admin password, not your Unraid root login.
- Share settings are checked at start. Restart the container after changing shares.
- The container image (`ghcr.io/jayskarnam/lanroll`) isn't published yet; build it from `adapters/generic/package/Dockerfile`.
- **Conformance:** passes the suite on a simulated Unraid file system in CI. It still needs a run on a real Unraid server before it's marked supported.
