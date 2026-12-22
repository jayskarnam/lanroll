# iPhone app: instructions for AI coding agents

The [root `AGENTS.md`](../../AGENTS.md) applies here too, above all its security rules.

**Read [`DESIGN.md`](DESIGN.md) before changing anything here.** It has the use cases, where the code starts, the business logic, the design decisions (I1, I2, …) and the known gaps.

| Also read | Before |
|---|---|
| [`docs/apps/ios.md`](../../docs/apps/ios.md) | Building, testing, or using demo mode |
| [`docs/MOBILE.md`](../../docs/MOBILE.md) | Touching keys, TLS or background backup |
| [`../shared/DESIGN.md`](../shared/DESIGN.md) | Touching backup or API calls |

- Logic goes in `Kit/`, with tests. `Views/` and `Platform/` stay thin.
- Don't reverse a decision in `DESIGN.md` without asking the maintainer.
- When behaviour, a use case, a starting point or a decision changes, update `DESIGN.md` in the same pull request. Remove a known gap when you close it.
