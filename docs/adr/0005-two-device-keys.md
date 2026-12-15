# ADR-0005: Two hardware keys per phone

- Status: Accepted
- Date: 2026-12-14
- Replaces: the single "user-presence" phone key in the first draft

## Context
The first draft used one phone key that needed Face ID / fingerprint for every use. But that key signs every TLS connection, and background sync can't show a Face ID prompt. Syncing while the phone sits in your pocket would have been impossible.

## Decision
Each phone makes two non-exportable ECDSA P-256 keys in its security chip:

| Key | Used for | Needs Face ID / fingerprint |
|---|---|---|
| **Connection key** | Client certificate in every TLS connection | No (usable after first unlock since restart) |
| **Approval key** | Signing delete, purge, approve-a-phone and revoke requests | Yes, every time |

The server stores both public keys for each paired phone and requires an approval signature for the dangerous actions ([`../PROTOCOL.md`](../PROTOCOL.md#approval-signatures)).

## Why
- Background sync works.
- Anything that destroys data or changes who has access still needs a person present.
- A thief holding a phone they can't unlock can't run code on it to use the connection key, can't approve anything, and the phone can be revoked from another phone, the admin page or a recovery.

## Trade-offs
- Somewhat more complex pairing and server checks.
- Someone who can use the unlocked phone (and gets past the app lock) can read photos, but still can't delete or change access without Face ID / fingerprint.
