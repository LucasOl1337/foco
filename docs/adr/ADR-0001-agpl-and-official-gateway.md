# ADR-0001: AGPL-3.0 Public Codebase and Private Official AI Gateway

- **Status:** Accepted
- **Date:** 2026-12-04
- **Author:** Lucas Oliveira

## Context

Foco combines a cross-platform Rust terminal application (sprint timer, headless `mpv`/`yt-dlp` audio controller, TUI, adaptive 9-criterion Weight Engine, Taste Curator, and DJ client) with an optional hosted AI backend that lets anyone use the DJ and Taste Curator out of the box for free without configuring API keys.

We need a licensing and operating model that:
1. Keeps Foco genuinely open source, auditable, and self-hostable on Linux, macOS, and Windows.
2. Protects the Weight Engine and application code from being wrapped into closed commercial SaaS products without contributing improvements back.
3. Preserves the copyright holder's ability to offer commercial licenses, partnerships, or freemium hosted tiers around the Official AI Gateway.

## Decision

1. License the public Foco application, Weight Engine, TUI/CLI, and documentation under **GNU AGPL-3.0-only** (`Copyright (C) 2026 Lucas Oliveira`).
2. Operate the **Official AI Gateway** (`https://ia.symbiose.si`) as a separate, closed service maintained by the author.
3. Keep the client binary 100% open and self-hostable: users can run Foco completely offline with the local deterministic Weight Engine, or point it to their own OpenAI-compatible endpoint via `foco ai use` (or `FOCO_DJ_URL` / `FOCO_DJ_KEY` / `FOCO_DJ_MODEL` for one shell).

## Trade-offs & Consequences

- **Compared to MIT/Apache-2.0:** AGPL-3.0 introduces copyleft obligations for network-hosted derivatives, which slightly lowers frictionless corporate absorption in exchange for strong protection of the Weight Engine and sustainable commercial dual-licensing.
- **User freedom preserved:** Every individual user can inspect, build, modify, and self-host Foco freely without vendor lock-in.
- **Operational boundary:** Changes to gateway prompts, rate limits, or upstream models do not require shipping credentials in the public repository.
