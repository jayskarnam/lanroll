# Security Policy

NAS Syncer exists to protect private photos, so security reports are our top priority.

## Reporting a vulnerability
**Please don't open a public issue.** Report it privately through GitHub's **"Report a vulnerability"** button (Security tab → Advisories).

Please include what's affected, how to reproduce it, and how serious you think it is. We aim to reply within 72 hours.

## In scope
Anything that breaks a promise in [`docs/THREAT_MODEL.md`](docs/THREAT_MODEL.md), for example:
- reaching photos without a paired phone's key
- getting a phone paired, or recovering access, without the right one-time code or recovery sheet
- a revoked phone still getting in
- a phone accepting a fake server posing as the NAS
- getting a phone's private key out
- bypassing the trash so files are erased for good

## Out of scope
- An attacker with root or admin access to the NAS
- An attacker who has the phone unlocked in their hands
- Weaknesses in the NAS operating system or the phone OS themselves
