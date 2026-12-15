# Lanroll documentation

| Document | Read it to learn… |
|---|---|
| [`DESIGN.md`](DESIGN.md) | **The spec.** What Lanroll does: pairing, recovery, sync, delete, access rules |
| [`THREAT_MODEL.md`](THREAT_MODEL.md) | Who Lanroll defends against, and what's out of scope |
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | How the code is laid out, and which Rust crates it uses |
| [`PROTOCOL.md`](PROTOCOL.md) | The HTTP API between the phone and the NAS |
| [`NAS_ADAPTERS.md`](NAS_ADAPTERS.md) | How NAS support works, and how to add a new NAS |
| [`MOBILE.md`](MOBILE.md) | How the iPhone and Android apps handle keys, TLS and background sync |
| [`TESTING.md`](TESTING.md) | Test levels, required security tests, the 95% coverage rule |
| [`adr/`](adr/) | Why each major decision was made |

Suggested reading order for a new contributor: `../README.md` → `DESIGN.md` → `THREAT_MODEL.md` → whichever of the others matches what you're working on. AI agents: start with [`../AGENTS.md`](../AGENTS.md).
