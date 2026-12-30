# NAS adapters

Lanroll runs on any NAS. Everything that differs between NAS brands lives in an **adapter**: a separate Rust crate under `server/adapters/<name>/` that implements one trait. The core server never contains brand-specific code.

This page is the specification: the trait, the rules and the conformance suite. For installing on each NAS see [NAS onboarding](nas/README.md); for a step-by-step guide to writing an adapter see [Adding a NAS brand](nas/extending.md#adding-a-nas-brand).

## The interface
Defined in `server/crates/lanroll-adapter-api`.

```rust
pub trait NasAdapter: Send + Sync {
    /// Short, stable id: "generic", "synology", "qnap", "truenas", "unraid", ...
    fn id(&self) -> &'static str;

    /// True if the server is running on this kind of NAS.
    fn detect(&self) -> Result<bool, AdapterError>;

    /// Volumes/folders the user may choose for the photo store.
    fn storage_candidates(&self) -> Result<Vec<PathBuf>, AdapterError>;

    /// Create (or find) the dedicated, unprivileged account that owns the store.
    fn ensure_service_account(&self) -> Result<ServiceAccount, AdapterError>;

    /// Make `path` owned by the service account with permissions 0700.
    fn secure_store(&self, path: &Path, account: &ServiceAccount) -> Result<(), AdapterError>;

    /// Fail if `path`, or any folder above it, is exposed by SMB, NFS, AFP,
    /// WebDAV, FTP or the NAS's own file/photo apps.
    fn verify_not_shared(&self, path: &Path) -> Result<(), AdapterError>;

    /// How the admin page signs in: the NAS's own admin login where possible.
    fn admin_auth(&self) -> Box<dyn AdminAuthenticator>;

    /// The home network(s) the server should accept connections from.
    fn lan_subnets(&self) -> Result<Vec<IpNet>, AdapterError>;
}
```

### How adapters are chosen
- Each adapter is a cargo feature of `lanroll-server` (`--features synology`). Release builds include all of them.
- At start, the server asks every compiled-in adapter `detect()` and uses the first that says yes. `generic` always goes last.
- The user can force one with `--adapter <id>`.

### Shared building blocks
`lanroll_adapter_generic::kit` holds the pieces every adapter needs and none of them is brand-specific: reading smb.conf and exports files, the overlap check (resolving symlinks), making the store `0700`, password sign-in, subnet checks, and `CommonConfig` with `root` (so tests can point the adapter at a fake NAS file system) and `path_map` (for adapters that run in a container and must check the folder's path on the NAS, not inside the container). Its `testing` feature adds a fixture config and an smb.conf-writing conformance harness for adapter tests.

## Rules every adapter must follow
1. **No weakening of security.** An adapter may not open ports to the internet, change the TLS setup or skip a check. It only answers the questions in the trait.
2. **`verify_not_shared` must be real.** It has to look at the NAS's actual share configuration, not just assume. If it can't tell, it must return an error, never `Ok`.
3. **Least privilege.** The server runs as the service account. Root/admin rights are used only by the installer, never by the running server.
4. **No secrets in logs**, including the NAS admin credentials used by `admin_auth`.
5. **Pass the conformance suite** (below) on real hardware or an official VM image of that NAS, and include the test output in the PR.

## Conformance suite
`lanroll-adapter-api::conformance::run(adapter, harness, scratch_dir)` runs every check and returns the failures. Each adapter calls it from a test, with a `Harness` that knows how to create and remove a real share on that NAS (see `adapters/generic/src/tests.rs`). It checks that:
- `detect()` is true on the target NAS and false on a plain Linux host
- the store ends up owned by the service account with mode `0700`, and another local user can't read it
- after creating an SMB share (and NFS where available) over the store folder or a parent, `verify_not_shared()` **fails**
- `lan_subnets()` returns only private-range networks
- the admin login rejects a wrong password and a non-admin user

## Packaging
Each adapter owns its packaging in `server/adapters/<name>/package/`:

| Adapter | Package |
|---|---|
| `generic` | Docker image + `docker-compose.yml`, and a systemd unit for bare Linux |
| `synology` | DSM package (`.spk`) |
| `qnap` | QPKG |
| `truenas` | TrueNAS app |
| `unraid` | Community Applications template |
| `wdmycloud` | My Cloud OS 5 app (`.bin`) |

## Adding a new NAS, step by step
1. Copy `server/adapters/generic/` to `server/adapters/<your-nas>/` and rename the crate to `lanroll-adapter-<your-nas>`.
2. Add a cargo feature for it in `lanroll-server` and register it in the adapter list (before `generic`).
3. Implement the trait. Start from `generic` and change only what your NAS does differently: usually `detect`, `storage_candidates`, `verify_not_shared` and `admin_auth`.
4. Add packaging under `package/`.
5. Write `docs/nas/<your-nas>.md` modelled on the existing NAS pages (supported setup, how the adapter works, install, files, upgrade, troubleshooting, limits), and a short `README.md` in your adapter folder that links to it.
6. Run the conformance suite on the real NAS (or its official VM) and paste the output into your PR.
7. Add a row to the supported-NAS tables here and in [`nas/README.md`](nas/README.md), and a job in the release workflow that builds its package.

## Supported NAS
| NAS | Adapter | Status |
|---|---|---|
| Any Linux with Docker or systemd | `generic` | ✅ Available (passes the conformance suite) |
| Synology DSM 7+ | `synology` | 🧪 Beta: passes the suite on a simulated DSM file system; needs a real-hardware run |
| QNAP QTS 5 / QuTS hero | `qnap` | 🧪 Beta: passes the suite on a simulated file system; needs a real-hardware run |
| TrueNAS 24.10+ (SCALE) | `truenas` | 🧪 Beta: passes the suite on a simulated file system; needs a real-hardware run |
| Unraid 6.12+ | `unraid` | 🧪 Beta: passes the suite on a simulated file system; needs a real-hardware run |
| WD My Cloud OS 5 | `wdmycloud` | 🧪 Beta: passes the suite on a simulated file system; needs a real-hardware run |

### How each brand adapter decides a folder is private
| Adapter | Store location | Share sources it checks |
|---|---|---|
| `synology` | `/volumeN/@…` (the package uses `/volumeN/@appdata/lanroll`); any other folder on a volume is a DSM shared folder and is refused | `/etc/samba/smb.share.conf`, `/etc/samba/smb.conf`, `/etc/exports` |
| `qnap` | `/share/<VOL>_DATA/.…` (the package uses `.lanroll`); any other folder on a data volume is a shared folder and is refused | `/etc/config/smb.conf`, `/etc/exports` |
| `truenas` | Inside a pool dataset, `/mnt/<pool>/<dataset>/…` | A JSON snapshot of the middleware's SMB and NFS shares, written every 5 min by a root cron job into a root-owned folder the app mounts read-only; missing or >15 min old = refuse |
| `unraid` | Inside a user share whose `shareExport` and `shareExportNFS` are both `-` | `/boot/config/shares/<share>.cfg`, `/boot/config/smb-extra.conf`; unassigned/remote disks are refused |

All four brand adapters currently sign the admin in with Lanroll's own Argon2id password, like `generic`. Using each NAS's own admin login needs calls to the NAS's local web API and is an open item for the maintainer.
