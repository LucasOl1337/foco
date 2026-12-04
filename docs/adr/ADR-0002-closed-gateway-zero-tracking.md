# ADR-0002: Closed Multi-App AI Gateway and Zero Tracking in the Client Binary

- **Status:** Accepted
- **Date:** 2026-12-04
- **Author:** Lucas Oliveira

## Context

Providing free built-in AI features (DJ queue curation and Taste Curator onboarding) in an open-source CLI/TUI binary presents two opposing risks:
1. Embedding provider API keys or exposing an unrestricted proxy invites immediate abuse and quota exhaustion.
2. Adding client-side analytics or telemetry pings inside a terminal binary erodes open-source community trust and violates privacy expectations.

## Decision

1. **Closed multi-app Official AI Gateway (`https://ia.symbiose.si`):**
   - Exposes narrow, task-locked endpoints (`/v1/foco/dj` and `/v1/foco/curator`) backed by `cx/gpt-6-luna` with strict server-side system prompts, schema-validated JSON responses, and per-IP/instance + global daily quotas.
   - Zero API keys or private upstream endpoints are ever compiled into or committed to the Foco repository.
   - When the gateway is unreachable or returns HTTP `429` (daily quota reached), Foco gracefully falls back to its local deterministic Weight Engine without crashing or blocking playback.
2. **Zero tracking in the binary:**
   - The Foco binary makes **zero** background network requests on startup, during sprints, or on exit.
   - Network access occurs **only** on explicit user actions: invoking the DJ (`J` / `foco dj`), invoking the Taste Curator (`C` / `foco curator`), resolving/downloading tracks via local `yt-dlp`, or installing a language pack (`foco lang install`).
   - Aggregate product health is observed exclusively server-side on the gateway and via privacy-hardened, PII-free web analytics on public documentation pages (with explicit `?ref=foco` attribution when users choose to open a showcase link).

## Trade-offs & Consequences

- **Pros:** Strong open-source trust ("read the code, zero background calls"), zero leaked credentials, and predictable cost ceilings on the free AI tier.
- **Cons:** Offline-only usage metrics for users who never touch the AI endpoints or public website are intentionally not collected.
