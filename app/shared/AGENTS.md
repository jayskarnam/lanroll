# Shared code: instructions for AI coding agents

The [root `AGENTS.md`](../../AGENTS.md) applies here too, above all its security rules.

**Read [`DESIGN.md`](DESIGN.md) before changing anything here.** It has the use cases, what each app supplies, how the backup engine works and the design decisions (S1, S2, …).

| Also read | Before |
|---|---|
| [`docs/apps/shared.md`](../../docs/apps/shared.md) | Building or testing |
| [`docs/PROTOCOL.md`](../../docs/PROTOCOL.md) | Changing `LanrollClient` |

- Both apps use this code: check [`../android/`](../android/) and [`../ios/`](../ios/) after any change to a public name.
- No keys, sockets or platform APIs here. Add an interface and let each app supply it.
- When behaviour or a decision changes, update `DESIGN.md` in the same pull request.
