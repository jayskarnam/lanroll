# Interfaces

Lanroll has two kinds of interface. The **server's APIs** are what it offers: one to phones and one to the admin page. The **adapter interface** is what each NAS brand implements so the same server can run safely on it. This page is the overview; the exact requests, answers and errors are in [`PROTOCOL.md`](../PROTOCOL.md), and the exact trait and its rules are in [`NAS_ADAPTERS.md`](../NAS_ADAPTERS.md).

```
  Phone app ──── phone API, port 8443 ────┐
                                          ▼
  Browser ───── admin API, port 8444 ──▶ Lanroll server core ──▶ NAS adapter ──▶ the NAS
                                          (same on every NAS)    (one per brand)  (shares, accounts,
                                                                                   network settings)
```

## What the server provides

### Phone API (port 8443)
TLS 1.3 only, and the phone must present the client certificate it got when it paired. The server answers only for the calling phone's person: another person's IDs behave as if they don't exist.

| Group | What it does | Requests |
|---|---|---|
| The NAS itself | Its version, API versions and optional features, so the app can adapt or say what to update | `GET /v1/info` |
| Pairing and recovery | Pair a first phone with a pairing code; ask to join from a new phone; approve or deny that request from a paired phone; recover with a recovery sheet | `POST /v1/pair`, `/v1/pair/request`, `GET /v1/pair/status`, `GET /v1/pair/requests`, `POST /v1/pair/approve`, `/v1/pair/deny`, `/v1/recover/check`, `/v1/recover` |
| Approvals | Hand out a single-use nonce for an approval signature | `POST /v1/approval/nonce` |
| Phones | List the person's phones, remove one, see recent security events | `GET /v1/devices`, `DELETE /v1/devices/{id}`, `GET /v1/activity` |
| Uploads | Start, send in chunks, resume, and finish an upload; duplicates are detected by SHA-256 | `POST /v1/uploads`, `PATCH`/`HEAD /v1/uploads/{id}`, `POST /v1/uploads/{id}/complete` |
| Library | Browse newest first, read details, download originals, store and read thumbnails, delete to the Trash | `GET /v1/assets`, `GET /v1/assets/{id}`, `/original`, `PUT`/`GET /thumbnail/{size}` (`s` or `m`), `DELETE /v1/assets/{id}` |
| Trash | List, restore, purge for good | `GET /v1/trash`, `POST /v1/trash/{id}/restore`, `POST /v1/trash/purge` |

Five requests work without a client certificate, because the phone doesn't have one yet: `pair`, `pair/request`, `pair/status`, `recover/check` and `recover`. They are rate-limited and, for recovery, locked out after 5 tries an hour.

Deleting, purging, approving a phone and removing a phone also need an **approval signature**: the phone signs the method, path, body hash and a fresh nonce with its approval key, which needs Face ID or a fingerprint each time.

### Admin API (port 8444)
TLS 1.3 with the NAS's certificate and a Basic sign-in with Lanroll's admin name and password. It is used by the admin page served at `/admin` on the same port.

| What | Requests |
|---|---|
| People | `GET`, `POST /admin/v1/users`, `DELETE /admin/v1/users/{id}` |
| Pairing codes | `POST /admin/v1/users/{id}/pairing-code` (returns the code and its QR image) |
| Phones | `GET /admin/v1/users/{id}/devices`, `DELETE /admin/v1/users/{id}/devices/{device_id}` |
| Recovery lockouts | `GET`, `DELETE /admin/v1/lockouts` |
| Audit log | `GET /admin/v1/audit` |

The admin API never returns photos, filenames, keys or codes other than the pairing code it was asked to make.

## What a NAS adapter implements

Every adapter implements the trait `NasAdapter` in `server/crates/lanroll-adapter-api`. The server calls it at start; if any answer can't be proven, the server refuses to run.

| Method | Question it answers | Example: Synology |
|---|---|---|
| `id()` | Which adapter is this? | `"synology"` |
| `detect()` | Is the server running on this kind of NAS? | DSM 7 or newer is found |
| `storage_candidates()` | Where may the photo store live? | Only DSM's private system folders (`/volumeN/@...`) |
| `ensure_service_account()` | Which unprivileged account owns the store? | The account the package runs as, which DSM creates for it |
| `secure_store(path, account)` | Make the store owned by that account, mode 0700 | Sets the owner and mode 0700, then checks both |
| `verify_not_shared(path)` | Is the store, or anything above it, exposed by SMB, NFS, AFP, WebDAV, FTP or the NAS's own apps? | Reads DSM's Samba and NFS settings; any overlap is refused |
| `admin_auth()` | How does the admin page sign people in? | Lanroll's own admin password (DSM sign-in is an open item) |
| `lan_subnets()` | Which networks may connect? | `lan_subnets` from the settings file, private ranges only |

Rules every adapter follows (from [`NAS_ADAPTERS.md`](../NAS_ADAPTERS.md) and [`AGENTS.md`](../../AGENTS.md)):
1. It never weakens security: no ports opened to the internet, no change to TLS, no skipped check.
2. `verify_not_shared` reads the NAS's real share settings. If it can't tell, it returns an error, never "fine".
3. The running server never has root or admin rights; only the installer does.
4. No secrets in logs.
5. It passes the conformance suite, first on a simulated file system in CI, then on real hardware.

Each NAS page lists how its adapter answers these: [Synology](synology.md#how-the-adapter-works), [QNAP](qnap.md#how-the-adapter-works), [TrueNAS](truenas.md#how-the-adapter-works), [Unraid](unraid.md#how-the-adapter-works), [Linux](linux.md#how-the-adapter-works).

## Versioning of the interfaces
- The phone API is versioned in its path (`/v1/`). Adding a field or a new request is backwards compatible; removing or changing one needs `/v2/` and a decision record in [`docs/adr/`](../adr/README.md).
- The adapter trait is internal to the server, so it can change in any release, but every adapter in the repository must be updated in the same pull request.
- How to add a request: [Extending and testing: adding an API](extending.md#adding-an-api).
