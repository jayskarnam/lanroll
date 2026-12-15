# Synology adapter

For **Synology DSM 7.0 and later**, installed as a DSM package (`.spk`).

## How it keeps the photo store private
On DSM every top-level folder of a volume (`/volume1/photo`, `/volume1/homes`, ...) is a *shared folder*, which File Station, SMB, AFP, NFS, WebDAV, FTP and Synology Photos can expose. So the adapter only accepts a store inside a system folder whose name starts with `@`. The package uses DSM 7's private package folder `/var/packages/lanroll/var` (that is `/volumeN/@appdata/lanroll`), which never appears as a share. As a second check it reads `/etc/samba/smb.share.conf`, `/etc/samba/smb.conf` and `/etc/exports`, and refuses the store if any share overlaps it, even through a symlink.

The package runs as its own unprivileged user (`"run-as": "package"`), never as root.

## Install
1. Build the binary for your NAS's CPU and the package:
   ```sh
   cargo build --release -p lanroll-server --target x86_64-unknown-linux-musl
   adapters/synology/package/build.sh target/x86_64-unknown-linux-musl/release/lanroll-server 0.1.0 x86_64
   ```
2. Package Center → Manual Install → choose `lanroll-0.1.0-x86_64.spk`.
3. Edit `/var/packages/lanroll/var/lanroll.toml` over SSH: your home network, the NAS address and an admin password hash (`sudo /var/packages/lanroll/target/bin/lanroll-server hash-password`). Restart the package.
4. Open `https://<nas>:8444/admin`.

## Known limits
- **Admin sign-in** uses Lanroll's own admin password, not your DSM account. Using DSM's login is an open item.
- Settings are edited in a file; a Package Center setup wizard is not written yet.
- `verify_not_shared` runs at start. Restart Lanroll after changing shares.
- **Conformance:** passes the suite on a simulated DSM file system in CI. It still needs a run on a real DSM 7 NAS (or the official VM) before it's marked supported.
