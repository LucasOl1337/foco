# ADR-0003: Zero Distributed Music Catalog and On-Demand i18n Language Packs

- **Status:** Accepted
- **Date:** 2026-12-04
- **Author:** Lucas Oliveira

## Context

Earlier personal prototypes bundled a hardcoded list of commercial music links (`tracks.json`) and personal project mappings (`projetos.json`), and carried only Portuguese UI strings. For an international open-source release, distributing copyrighted track catalogs or personal metadata is legally and ethically unacceptable, while embedding 10+ full translations directly inside the compiled binary bloats release size and couples translation fixes to binary releases.

## Decision

1. **Zero bundled catalog:**
   - Foco ships with **zero** bundled music tracks and **zero** bundled personal project entries.
   - All library items live in the user's **Personal Layer** (`tracks.json` inside the platform state/data directory).
   - Existing users who already have a personal `tracks.json`, `perfil-musical.md`, `dj-pesos.json`, or `historico.jsonl` continue working seamlessly with 100% format compatibility.
   - New users start with a clean empty catalog and neutral, calibratable weights, guided directly to **Add track** (`A` / `foco add`) or the **Taste Curator** (`C` / `foco curator`).
2. **English built-in + On-Demand i18n Language Packs:**
   - English (`en`) is compiled directly into the binary as the default language and per-key fallback.
   - Language packs for the 10 most widely used languages (`zh`, `hi`, `es`, `fr`, `ar`, `bn`, `pt`, `ru`, `ur`, `id`) are published as standalone JSON files (`docs/i18n/<code>.json`) indexed by `manifest.json` with SHA-256 digests.
   - Users install packs on demand via `foco lang install <code>` and activate them with `foco lang set <code>`. Foco verifies the SHA-256 checksum against `manifest.json` before storing any pack locally.

## Trade-offs & Consequences

- **Pros:** Legally clean repository, compact single binary, independent translation updates, and instant multilingual support for both UI copy and AI DJ/Curator responses.
- **Cons:** First-time users must add at least one track (manually or via Taste Curator) before playing music, and non-English UI packs require one explicit `foco lang install <code>` command.
