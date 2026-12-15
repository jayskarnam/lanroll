# ADR-0009: Use the aws-lc-rs crypto provider, with post-quantum key exchange

- Status: Accepted
- Date: 2026-12-14

## Context
rustls supports two crypto providers: *ring* and *aws-lc-rs*. In current rustls releases the ring provider is deprecated because it has no post-quantum algorithms. Photos stay private for decades, so traffic recorded today shouldn't become readable if large quantum computers arrive later ("harvest now, decrypt later").

## Decision
- Use **aws-lc-rs** as the only crypto provider for TLS, certificates, SHA-256 and random numbers.
- TLS 1.3 key exchange prefers the post-quantum hybrid **X25519MLKEM768**, falling back to X25519 for phones that don't support it yet.
- Certificates and signatures stay ECDSA P-256, because that's what the Secure Enclave supports.

## Why
- Post-quantum protection for data in transit at no cost to phones that lack it.
- aws-lc-rs is the rustls default, actively maintained, and has a FIPS-validated mode if that's ever needed.
- One library for all crypto keeps the dependency list short.

## Trade-offs
- aws-lc-rs builds C code with cmake, which makes cross-compiling for older ARM NAS models a bit more work. CI handles release builds.

## Alternatives considered
- **ring:** pure Rust/assembly and easy to cross-compile, but deprecated in rustls and has no post-quantum key exchange.
