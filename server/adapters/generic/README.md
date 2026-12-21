# Generic adapter

The `generic` adapter runs Lanroll on any Linux machine, with Docker or systemd. It also holds `kit`, the shared building blocks every brand adapter uses (share-file parsing, the 0700 check, password sign-in, path mapping for containers).

Supported setup, install, upgrade and troubleshooting: [`docs/nas/linux.md`](../../../docs/nas/linux.md).

```sh
cargo test -p lanroll-adapter-generic   # unit tests and the conformance suite
```
