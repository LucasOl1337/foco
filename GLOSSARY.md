# Foco Domain Glossary

Canonical domain terminology for **Foco**. These terms govern the codebase, documentation, public gateway contracts, and user-facing copy. Original Portuguese domain names are noted in parentheses for continuity with the Personal Layer format.

## Weight Engine (*Motor de Pesos*)
A transparent, 100-point musical preference model distributed across **9 criteria** — *Emotion* (`emocao`), *Vocals* (`voz`), *Structure* (`estrutura`), *Dynamics* (`dinamica`), *Identity* (`identidade`), *Beat* (`batida`), *Timbre* (`timbre`), *Style* (`estilo`), and *Genre* (`genero`) — paired with **6 listening modes** (`imersao_espacial`, `foco_eletronico`, `rock_groove`, `cinematico`, `arrancada_hinos`, `pop_vocal`). Weights are calibrated from real user approvals and rejections while enforcing anti-overfitting bounds so no single acoustic metric overrides emotional or structural fit.

## Taste Curator (*Curador de Gosto*)
The built-in conversational discovery and onboarding agent (`C` in the TUI, `foco curator` in the CLI). It explains how the Weight Engine works, asks for 2–5 seed tracks/artists or target moods, calls the Official AI Gateway to obtain search queries and weight deltas, resolves those queries locally via `yt-dlp` into the **Trials** queue, and adaptively recalibrates the user's 9 criteria whenever trials are approved (`A A`) or rejected (`X X`).

## Trials (*Testes*)
A triage queue inside the music selector (`T` in the music selector, `foco trials` / `foco testes` in the CLI) where newly discovered or candidate tracks can be previewed before committing. Approving a track (`A A`) moves it into the active library and reinforces matching criteria; rejecting a track (`X X`) permanently excludes it and gently attenuates over-weighted criteria.

## DJ
The session-level curation and playback agent (`J` in the TUI, `foco dj` in the CLI). Given the user's natural-language request, active sprint context, current track, and 9-criterion weights, the DJ selects an ordered queue strictly from the user's active library (never inventing unavailable songs) and executes playback commands (play, queue, pause, resume, skip, seek, volume). Falls back deterministically to the local Weight Engine when offline or rate-limited.

## Personal Layer (*Camada Pessoal*)
All user-owned state stored exclusively on the user's device, completely separated from the distributed open-source binary: personal track catalog (`tracks.json`), musical profile (`perfil-musical.md`), weight overrides (`dj-pesos.json`), DJ state (`dj.json`), approvals (`musicas-aprovadas.json`), exclusions (`musicas-excluidas.json`), custom order (`ordem-musicas.json`), sprint history (`historico.jsonl`), sprint attachments (`anexos.jsonl`), live status signal (`agora.json`), preferences (`preferencias.json`), offline audio cache (`musicas/`), and installed language packs (`i18n/`).

## Official AI Gateway (*Gateway Oficial de IA*)
The closed, author-operated multi-app HTTPS service (`https://ia.symbiose.si`) that powers Foco's free built-in AI DJ and Taste Curator without embedding any provider API key in the client binary. Prompts and strict JSON output schemas are enforced server-side with per-instance and global daily quotas. Users who bring their own AI model bypass it entirely.

## Own AI Model (*IA Própria*)
A model chosen by the user for the DJ, the Taste Curator or both (`foco ai`), served by any OpenAI-compatible provider such as 9Router, OpenRouter or Ollama. Stored in `~/.config/foco/ia.json` and shared with Combo. The `FOCO_DJ_*` and `FOCO_CURATOR_*` environment variables override it for one shell.

## Cross-Showcase (*Vitrine Cruzada*)
A discreet, non-intrusive discovery entry point present in the Home/Player footer (`More free projects · About [V]`) and on the public landing page. Pressing `V` opens the "About & Projects" modal listing sibling free tools and portfolio links with `?ref=foco` attribution and zero background network calls.

## Metrics Panel (*Painel de Métricas*)
A private, author-side observability dashboard aggregating public website analytics (cookie-less, PII-free) and server-side Official AI Gateway health/quota telemetry. The Foco client binary itself performs **zero tracking** and sends no telemetry on launch or during focus sprints.
