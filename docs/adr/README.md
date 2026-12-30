# Architecture Decision Records

Each file records one design decision: the context, what was decided, why, and what else was considered. Once accepted, an ADR isn't edited. To change a decision, add a new ADR that replaces it and mark the old one "Superseded by ADR-XXXX".

| # | Decision | Status |
|---|---|---|
| [0001](0001-rust-server.md) | Write the server in Rust | Accepted |
| [0002](0002-native-apps-with-kmp.md) | Native iOS/Android apps with shared Kotlin Multiplatform logic | Accepted |
| [0003](0003-nas-adapter-modules.md) | NAS support through adapter modules | Accepted |
| [0004](0004-mpl-license.md) | License under MPL-2.0 | Accepted |
| [0005](0005-two-device-keys.md) | Two hardware keys per phone (connection + approval) | Accepted |
| [0006](0006-multi-user.md) | Several people per NAS, each with a private library | Accepted |
| [0007](0007-home-network-only.md) | Home network only, no remote access | Accepted |
| [0008](0008-phone-made-thumbnails.md) | Phones make thumbnails; the NAS never decodes images | Accepted |
| [0009](0009-aws-lc-rs-post-quantum.md) | aws-lc-rs crypto provider with post-quantum key exchange | Accepted |
| [0010](0010-nas-info.md) | The NAS tells the app its version and features | Accepted |

## Template
```markdown
# ADR-NNNN: <decision in a few words>

- Status: Proposed | Accepted | Superseded by ADR-XXXX
- Date: YYYY-MM-DD

## Context
## Decision
## Why
## Trade-offs
## Alternatives considered
```
