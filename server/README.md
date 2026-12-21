# Lanroll server

The NAS side of Lanroll, in Rust. Full guide: [`docs/server.md`](../docs/server.md). Running it on a NAS: [`docs/nas/`](../docs/nas/README.md).

```sh
cargo build --release
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo llvm-cov --workspace --fail-under-lines 95 \
  --ignore-filename-regex '(crates/lanroll-server/src/main\.rs|/tests/|/tests\.rs)'
```

| Folder | What |
|---|---|
| `crates/` | The server program, core, TLS, phone API, admin API, adapter trait, test kit |
| `adapters/` | One adapter per NAS brand, each with its packaging in `package/` |
| `config.example.toml` | Starting settings file for the generic adapter |

Specs: [`PROTOCOL.md`](../docs/PROTOCOL.md), [`ARCHITECTURE.md`](../docs/ARCHITECTURE.md), [`NAS_ADAPTERS.md`](../docs/NAS_ADAPTERS.md).
