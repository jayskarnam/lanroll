# Threat Model

## What we protect
1. The photos and videos on the NAS: their **confidentiality** (no unauthorized viewing) and **integrity and availability** (no unauthorized deletion).
2. The owner's ability to **get back in** after losing a phone.

## Who we defend against
| # | Adversary | Example | Defense |
|---|---|---|---|
| A1 | Anyone on the internet | Scanners, botnets | No internet exposure; the server only accepts home-network addresses |
| A2 | Another device on the home network | Guest phone, a compromised smart TV, a housemate's laptop | mTLS handshake rejects keys that aren't paired; photo store kept out of SMB/NFS |
| A3 | A fake server posing as the NAS | A rogue access point using the home Wi-Fi name | The phone pins the NAS key's fingerprint and never trusts the system CA store |
| A4 | A thief with the **locked** phone | Lost or stolen phone | Keys can't leave the security chip, and a locked phone won't run the thief's code; approvals need Face ID / fingerprint; the phone can be revoked from another phone, the admin page or a recovery |
| A5 | Someone who **finds the recovery sheet** | A printout left lying around | Only works from the home network; rate limits; single use; every paired phone is notified |
| A6 | A buggy or malicious client causing mass deletion | An app bug, a stolen unlocked phone | Every delete and purge needs an approval-key signature (Face ID / fingerprint); delete goes to trash; 30-day retention |
| A8 | A careless or malicious NAS adapter | A contributed adapter that leaves the store on a file share or runs as root | Adapters can only answer the questions in the adapter interface; required conformance suite (share check, permissions, admin login); review of every adapter PR; no runtime-loaded plugins |
| A10 | Another person using the same NAS | A housemate with their own paired phone | Every request is scoped to the caller's user; other users' IDs look like missing IDs; per-user de-duplication; per-user approvals and recovery |
| A11 | A malicious image or video file | A crafted HEIC sent to exploit a decoder | The NAS never decodes media; thumbnails are opaque bytes made on the phone ([ADR-0008](adr/0008-phone-made-thumbnails.md)) |
| A9 | Replay of a captured approval | Re-sending an earlier signed delete | Single-use nonces that expire after 60 seconds; signature covers method, path and body hash |
| A7 | Someone guessing pairing or recovery secrets | Brute force | 128-bit secrets; rate limits; pairing codes expire after 5 minutes |

## Out of scope
- Root access to the NAS (they can read the disk directly; the admin *page* has no way to view photos, but the NAS root user can; use the NAS's disk encryption as defense in depth).
- A thief holding an **unlocked** phone in the owner's active session who also gets past the app lock: they can view photos, but can't delete or change access without Face ID / fingerprint (see [ADR-0005](adr/0005-two-device-keys.md)).
- Weaknesses in the phone OS or the security chip.
- Physically stealing the NAS (use encryption at rest on the NAS).

## Accepted risks
- Someone with **both** home-network access **and** the recovery sheet can take over the account. All paired phones are notified, and the owner can win it back through the admin page. Keep the sheet somewhere safe.
- Photos taken since the last sync are lost if the phone is lost.
