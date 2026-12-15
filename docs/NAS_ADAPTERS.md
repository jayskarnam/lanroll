# NAS adapters

Lanroll runs on any NAS. Everything that differs between NAS brands lives in an **adapter**: a separate Rust crate under `server/adapters/<name>/` that implements one trait. The core server never contains brand-specific code.

Want Lanroll on a NAS that isn't supported yet? Write an adapter. This page explains how.

## The interface
Defined in `server/crates/lanroll-adapter-api`. *(Planned; names may still change before M1.)*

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

## Adding a new NAS, step by step
1. Copy `server/adapters/generic/` to `server/adapters/<your-nas>/` and rename the crate to `lanroll-adapter-<your-nas>`.
2. Add a cargo feature for it in `lanroll-server` and register it in the adapter list (before `generic`).
3. Implement the trait. Start from `generic` and change only what your NAS does differently: usually `detect`, `storage_candidates`, `verify_not_shared` and `admin_auth`.
4. Add packaging under `package/`.
5. Write `README.md` in your adapter folder: supported models and OS versions, how to install, known limits.
6. Run the conformance suite on the real NAS (or its official VM) and paste the output into your PR.
7. Add a row to the supported-NAS table in the main README.

## Supported NAS
| NAS | Adapter | Status |
|---|---|---|
| Any Linux with Docker or systemd | `generic` | ✅ Available (passes the conformance suite) |
| Synology DSM 7+ | `synology` | Planned |
| QNAP QTS / QuTS hero | `qnap` | Planned |
| TrueNAS SCALE | `truenas` | Planned |
| Unraid | `unraid` | Planned |
