# ADR-0001: Write the server in Rust

- Status: Accepted
- Date: 2026-12-14

## Context
The server runs on home NAS boxes with very different hardware (x86-64, ARM64 and older 32-bit ARM), guards private photos, and parses data from the network. Candidates were Go, Rust and Node/Python.

## Decision
Write the server in Rust, using the rustls / tokio / RustCrypto ecosystem.

## Why
- **Memory safety without a garbage collector**, plus `#![forbid(unsafe_code)]` in our own crates. That matters for a security-first service that parses network input.
- **rustls** gives TLS 1.3-only, mutual-TLS configuration with a custom client-certificate verifier, which is exactly what our paired-phone list needs.
- **Small, static binaries** (musl) for x86-64, ARM64 and ARMv7, with no runtime to install on the NAS.
- The type system makes it easier to enforce rules like "secrets are wiped on drop" and "no unverified client reaches this route".

## Trade-offs
- Steeper learning curve for contributors than Go. We reduce this with a small adapter trait, a `generic` adapter to copy, and a conformance suite.
- Cross-compiling to ARMv7 takes more setup. CI handles release builds.

## Alternatives considered
- **Go:** simpler for contributors and easy cross-compiling, but garbage-collected and with fewer compile-time guarantees. A close second.
- **Node / Python:** need a runtime on the NAS and pull in large dependency trees.
