# Android app: instructions for AI coding agents

The [root `AGENTS.md`](../../AGENTS.md) applies here too, above all its security rules.

**Read [`DESIGN.md`](DESIGN.md) before changing anything here.** It has the use cases, where the code starts, the business logic, the design decisions (A1, A2, …) and the known gaps.

| Also read | Before |
|---|---|
| [`docs/apps/android.md`](../../docs/apps/android.md) | Building, testing, or using the simulated NAS |
| [`docs/MOBILE.md`](../../docs/MOBILE.md) | Touching keys, TLS or background backup |
| [`../shared/DESIGN.md`](../shared/DESIGN.md) | Touching backup or API calls |

- Logic goes in `kit/`, with tests. `ui/` and `platform/` stay thin.
- Don't reverse a decision in `DESIGN.md` without asking the maintainer.
- When behaviour, a use case, a starting point or a decision changes, update `DESIGN.md` in the same pull request.
- Every permission in the manifest needs a comment saying why.
- After changing `BackgroundBackup`, test with the app closed on an emulator: Wi-Fi off, add a photo, Wi-Fi on.
