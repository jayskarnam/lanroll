# ADR-0006: Several people share one NAS, each with a private library

- Status: Accepted
- Date: 2026-12-14

## Context
A household usually has one NAS but several people with phones. The maintainer decided: each phone belongs to one person, and other people can use the same NAS with their own keys.

## Decision
- The server has **users**. Each phone belongs to exactly one user. A user can have several phones (for example after an upgrade).
- Each user has a **private library**, their own **list of phones** and their own **recovery sheet**.
- The NAS owner adds a person from the admin page, which creates a first-pairing QR code for that person.
- Only a user's own phones can approve a new phone for that user. A recovery revokes only that user's phones.
- **Duplicate detection is per user.** The server never tells one user whether another user has the same file.
- The admin page can add people, revoke phones and remove a person, but has **no way to view anyone's photos**.
- Removing a person revokes all their phones. Their library is kept until the admin deletes it separately, with a confirmation.
- Libraries are strictly separate. Sharing albums between users is out of scope for now.

## Why
- Matches how households actually use a NAS.
- Per-user keys and recovery mean one person losing a phone never affects anyone else.
- De-duplicating across users would leak information ("does someone else have this exact photo?").

## Trade-offs
- The same photo backed up by two people is stored twice.
- The NAS admin (or anyone with root on the NAS) can still read the disk directly. That's out of scope in the threat model; disk encryption on the NAS helps.

## Alternatives considered
- **Single user:** simpler, but forces households to share one library and one recovery sheet.
- **Shared library with per-user phones:** less private, and one person's recovery could revoke everyone.
