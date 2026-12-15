# Shared module (Kotlin Multiplatform)

Everything the iPhone and Android apps share that doesn't touch keys or the network.

| File | What |
|---|---|
| `Codes.kt` | Pairing code, recovery code, NAS fingerprint, NAS address: parsing, normalising, printing. Codes never appear in `toString()`. |
| `ScannedCode.kt` | The admin page's pairing QR and the recovery sheet QR. |
| `Platform.kt` | What each app provides: `Transport` (TLS 1.3 + client certificate + pinned NAS key), `ApprovalSigner` (approval key, Face ID / fingerprint every time), `Sha256`. |
| `LanrollClient.kt` | One method per endpoint in [`PROTOCOL.md`](../../docs/PROTOCOL.md). Dangerous calls get a nonce, are signed with the approval key and sent with the signature. |
| `SyncEngine.kt` | Backs up photos and videos: hash, skip duplicates and items deleted for good on the NAS, send in chunks, resume after drops, verify, then thumbnails. Never deletes anything. |
| `Models.kt`, `Errors.kt`, `JsonFields.kt` | Response types, server errors, and strict JSON field reading. |

Rules it follows (from `AGENTS.md` and `docs/MOBILE.md`):
- No private keys, no sockets: the apps implement `Transport` and `ApprovalSigner` natively.
- No home-made crypto: SHA-256 and signatures come from the platform.
- Filenames, codes and recovery secrets never appear in `toString()` output, so they can't leak into logs.

JSON is read with kotlinx.serialization's parser into `JsonElement`s and mapped field by field, so a missing or wrong-typed field is always a `FormatException`, never a crash or a silent default.

Tests are in `src/commonTest` and run on the JVM and the iOS simulator in CI. `FakeNas` follows the server's upload rules, so the sync engine is tested against offsets, resumes, duplicates, dropped connections and hash mismatches.
