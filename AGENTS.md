# AGENTS.md — instructions for AI coding agents

This file is for AI agents (Claude, Codex, Cursor and others) working in this repo. Humans should start with `README.md`.

## 1. Project in three sentences
NAS Syncer backs up a phone's photos and videos to a NAS on the home network automatically, as soon as the phone gets home. Only phones paired with keys locked in their security chip can reach the server. Nothing on the internet can, and neither can any other device on the home network. A lost phone can be replaced using a printed recovery sheet, which also revokes the lost phone.

## 2. Where things are
| Path | What | Read when |
|---|---|---|
| `README.md` | Overview and the user-facing promises | Always |
| `docs/DESIGN.md` | Full design: components, pairing, recovery, sync, delete | Before changing behavior |
| `docs/THREAT_MODEL.md` | Who we defend against, and what's out of scope | Before touching auth, crypto, networking, storage or delete |
| `SECURITY.md` | How to report a vulnerability | — |
| `server/` *(not created yet)* | NAS service | — |
| `app/` *(not created yet)* | Phone app | — |

**Current phase: design.** There's no code yet. Don't scaffold `server/` or `app/` until the open decisions in `docs/DESIGN.md#open-decisions` are settled. Ask the maintainer instead.

## 3. Security rules (MUST / MUST NOT)
These come from the threat model. Breaking any of them is a bug, even if the tests pass.

1. **MUST** use TLS 1.3 only, with mutual authentication. No TLS 1.2 fallback, no plain HTTP, and no endpoint that skips client authentication, apart from the recovery and pairing endpoints listed in `docs/DESIGN.md`.
2. **MUST** create phone keys in hardware (iOS Secure Enclave, Android StrongBox, or TEE-backed Keystore as a fallback), as non-exportable ECDSA P-256 keys that require user presence. **MUST NOT** write a phone private key to disk, logs, backups or the network.
3. **MUST** pin the NAS key's fingerprint on the phone. **MUST NOT** fall back to the system CA store or accept "trust on first use" outside the pairing flows.
4. **MUST NOT** invent, combine or adjust cryptographic primitives yourself. Use the platform's or a well-maintained library's implementation of standard ones (TLS 1.3, ECDSA P-256, SHA-256, Argon2id, a CSPRNG).
5. **MUST** store recovery secrets only as Argon2id hashes, compare them in constant time, rate-limit attempts (5 per hour, then a lockout that only the admin page can clear), and accept them only from the home network.
6. **MUST** make recovery sheets single-use and revoke the lost phone by default when recovery succeeds.
7. **MUST NOT** add internet exposure: no UPnP, no NAT-PMP, no cloud relay and no tunnels, unless a maintainer explicitly asks for one.
8. **MUST** keep the photo store out of the NAS's file shares (SMB, NFS, AFP, WebDAV). Its owner is the service account and its permissions are `0700`.
9. **MUST** route deletes through the trash (30-day retention). Removing something for good needs a separate, confirmed action. Deleting on the phone **MUST NOT** delete anything on the NAS.
10. **MUST NOT** log photo contents, file paths that could identify a person, keys, secrets or recovery codes.

When a request conflicts with these rules, stop and explain the conflict instead of working around it.

## 4. Working style
- Make small PRs, one milestone item each (see the README roadmap).
- Any change to auth, pairing, recovery or delete needs a matching **negative test**: an unpaired client, a revoked client, a wrong NAS key, a reused recovery code, too many attempts.
- Update `docs/DESIGN.md` in the same PR when behavior changes. The docs are the spec.
- Prefer the platform's own security APIs over third-party wrappers.
- Write commit messages in the imperative mood ("Add pairing endpoint").

## 5. Words used here
- **Paired phone:** a phone whose public key is on the NAS's list of paired phones.
- **NAS key:** the NAS server's long-term TLS identity key.
- **Recovery sheet:** the printable QR code plus written code that holds the NAS key's fingerprint and a single-use 128-bit recovery secret.
- **Home network:** the NAS's local subnet(s). The NAS only accepts connections from these.
- **Trash:** a holding area for deleted files, purged automatically after 30 days.
