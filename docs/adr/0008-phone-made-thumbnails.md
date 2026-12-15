# ADR-0008: Phones make thumbnails; the NAS never decodes images

- Status: Accepted
- Date: 2026-12-14

## Context
The app needs small previews to browse the library. They could be made on the NAS or on the phone.

## Decision
- The **phone** makes thumbnails (small ≈ 256 px and medium ≈ 1024 px, JPEG) using the OS's own image APIs and uploads them with each photo or video.
- The **server stores thumbnails as opaque bytes** and serves them back. It never decodes, resizes or inspects image or video content. It only checks size (≤ 512 KB) and that the first bytes are a JPEG header.
- If a thumbnail is missing (or a new size is introduced later), the app downloads the original, makes the thumbnail and uploads it.
- Thumbnails are served with `Content-Type: image/jpeg` and `X-Content-Type-Options: nosniff`.

## Why
- **Security:** image and video decoders (HEIC, RAW, video) are a classic source of serious vulnerabilities and are mostly C code. Keeping them off the server keeps its riskiest possible input path out entirely and fits `#![forbid(unsafe_code)]`.
- **Formats:** iOS and Android already decode every format their cameras produce.
- **Every NAS:** no decoder libraries for adapters to ship; no CPU load on weak NAS hardware.
- **Licensing:** no HEVC/HEIC decoder in the server.

## Trade-offs
- About 30–60 KB extra upload per item.
- New thumbnail sizes need the phone to regenerate them from originals.

## Alternatives considered
- **NAS-made thumbnails:** one source of truth and easy regeneration, but needs large C decoders, heavy CPU on small NAS boxes, and parsing untrusted media on the server.
