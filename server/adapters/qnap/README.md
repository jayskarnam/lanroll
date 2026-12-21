# QNAP adapter

For **QNAP QTS 5 and QuTS hero**, installed as a QPKG.

## How it keeps the photo store private
On QNAP every top-level folder of a data volume (`/share/CACHEDEV1_DATA/Public`, ...) is a shared folder that File Station, SMB, NFS, AFP, WebDAV, FTP and QuMagie can expose. Folders starting with `.` (like `.qpkg`) are system folders and are never shares. So the store must be in `/share/<VOLUME>_DATA/.lanroll`, and the adapter refuses anything else. It also reads `/etc/config/smb.conf` and `/etc/exports` and refuses the store if any share overlaps it.

QTS starts package scripts as admin. `lanroll.sh` creates an unprivileged `lanroll` account and runs the server as that account.

## Install
1. Build the binary for your NAS's CPU, then the QPKG with [QDK](https://github.com/qnap-dev/QDK): put the binary in `bin/` and `lanroll.toml.in` next to `qpkg.cfg`, then `qbuild`.
2. App Center → Install manually.
3. Edit `/share/<VOLUME>_DATA/.lanroll/lanroll.toml`: your home network, the NAS address and an admin password hash (`<install path>/bin/lanroll-server hash-password`). Restart Lanroll in App Center.
4. Open `https://<nas>:8444/admin`.

## Known limits
- **Admin sign-in** uses Lanroll's own admin password, not your QTS account. Using QTS's login is an open item.
- The account creation in `lanroll.sh` uses BusyBox `adduser`; check it on your QTS version.
- `verify_not_shared` runs at start. Restart Lanroll after changing shares.
- **Conformance:** passes the suite on a simulated QTS file system in CI. It still needs a run on a real QNAP before it's marked supported.
