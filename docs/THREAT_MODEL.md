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
| A4 | A thief with the **locked** phone | Lost or stolen phone | The key needs user presence; recovery revokes the phone |
| A5 | Someone who **finds the recovery sheet** | A printout left lying around | Only works from the home network; rate limits; single use; every paired phone is notified |
| A6 | A buggy or malicious client causing mass deletion | An app bug, a stolen unlocked phone | Delete goes to trash; 30-day retention; purging needs a second confirmation |
| A7 | Someone guessing pairing or recovery secrets | Brute force | 128-bit secrets; rate limits; pairing codes expire after 5 minutes |

## Out of scope
- Root or admin access to the NAS (they can read the disk directly; use the NAS's disk encryption as defense in depth).
- A thief holding an **unlocked** phone in the owner's active session (limited by the trash and by revocation from another device).
- Weaknesses in the phone OS or the security chip.
- Physically stealing the NAS (use encryption at rest on the NAS).

## Accepted risks
- Someone with **both** home-network access **and** the recovery sheet can take over the account. All paired phones are notified, and the owner can win it back through the admin page. Keep the sheet somewhere safe.
- Photos taken since the last sync are lost if the phone is lost.
