# Foco

**Terminal focus sprints, an adaptive 9-criterion Weight Engine, a Taste Curator, and a free AI DJ — built in Rust for Linux, macOS, and Windows.**

[![License: AGPL-3.0](https://img.shields.io/badge/License-AGPL--3.0-blue.svg)](LICENSE)
[![Zero Tracking](https://img.shields.io/badge/Tracking-Zero-brightgreen.svg)](SECURITY.md)
[![Platforms](https://img.shields.io/badge/Platforms-Linux%20%7C%20macOS%20%7C%20Windows-informational.svg)](#installation)

Foco keeps one focus sprint on disk while pairing it with a headless music player (`mpv` + `yt-dlp`) driven by a transparent **100-point musical preference model**. Closing the terminal never stops your timer, and your library, taste weights, and sprint history stay 100% local in your **Personal Layer**.

### Launch Film (0:45 · 1080p)

[![Watch the 45-second Foco launch film](docs/media/foco-launch-github.jpg)](https://foco.symbiose.si/media/foco-launch-45s.mp4)

> **Real Foco v1.1.0 TUI in action** — 100-point Weight Engine, Taste Curator, Trials triage, live sprint + free AI DJ, and 100% local Personal Layer.  
> [Watch on foco.symbiose.si](https://foco.symbiose.si/#launch-film) · [Download 1080p MP4 (v1.1.0 release)](https://github.com/LucasOl1337/foco/releases/download/v1.1.0/foco-launch-45s.mp4)

---

## Key Features

- **100-Point Weight Engine (9 Criteria · 6 Listening Modes)**
  Instead of opaque black-box recommendations, Foco models your taste explicitly across **9 criteria** summing to 100 points — *Emotion, Vocals, Structure, Dynamics, Identity, Beat, Timbre, Style, and Genre* — and **6 listening modes** (*Spatial Immersion, Electronic Focus, Groove Rock, Cinematic Contemplative, Anthem Drive, Vocal & Dark Pop*) with anti-overfitting bounds.
- **Built-In Taste Curator (`C` / `foco curator`)**
  Starts from an empty library with zero bundled tracks. The Taste Curator explains the Weight Engine, asks for 2–5 seed songs, artists, or moods, suggests candidates via the Official AI Gateway, resolves them locally with `yt-dlp`, and drops them into **Trials** (`T`). Approving (`A A`) or rejecting (`X X`) a trial automatically recalibrates your 9 weights in `dj-pesos.json`. With your own model connected, the Curator also reads what you kept, what you refused and how long you listened, then explains which weights it moved and why.
- **Manual Track Addition (`A` / `foco add`)**
  Add any YouTube/streaming URL supported by `yt-dlp` or any local audio file directly into your personal `tracks.json`.
- **Free AI DJ Mode (`J` / `foco dj`)**
  Ask for a vibe in natural language ("vocal energy to ship this feature", "calm instrumental for deep reading", "volume down", "skip"). The DJ builds ordered queues strictly from your active library using the Official Free AI Gateway (`https://ia.symbiose.si`, zero API key required) — or [your own model](#bring-your-own-ai-model-optional), including 9Router. Offline or daily quota hit? Foco falls back seamlessly to the local deterministic Weight Engine.
- **Zero Tracking, By Design**
  The `foco` binary makes **zero** background network requests on startup, during sprints, or on exit. Network access happens only when you explicitly invoke the DJ, Taste Curator, `yt-dlp`, or `foco lang install`.
- **On-Demand i18n Language Packs**
  English is built into the binary. Install any of the **10 most spoken languages** (`zh`, `hi`, `es`, `fr`, `ar`, `bn`, `pt`, `ru`, `ur`, `id`) on demand with SHA-256 checksum verification — keeping the binary lean.
- **Personal Layer Compatibility & Optional Combo Integration**
  Foco runs 100% standalone, storing your state locally in `~/.local/state/foco/` (`tracks.json`, `perfil-musical.md`, `preferencias.json`, `dj.json`, `dj-pesos.json`, `musicas-aprovadas.json`, `musicas-excluidas.json`, `ordem-musicas.json`, `historico.jsonl`, `anexos.jsonl`, `agora.json`, `musicas/`). When used alongside [Combo](https://github.com/LucasOl1337/Combo) on TV, both apps share the exact same Personal Layer seamlessly (preserving companion preference keys such as `dj_voz`/`dj_idioma` and optional cover art in `capas/`) with zero migration friction.

---

## Installation

### Prerequisites
- **Rust toolchain** (1.75+) to build from source.
- **Optional (for music playback & discovery):** [`mpv`](https://mpv.io/) and [`yt-dlp`](https://github.com/yt-dlp/yt-dlp). Sprints, history, and status work without them.

### Linux
```bash
git clone https://github.com/lucasol1337/foco.git
cd foco
cargo build --release
./target/release/foco install
```
Default directories: `~/.local/state/foco`, `~/.config/foco`, `~/.cache/foco` (respects `FOCO_STATE_DIR`, `FOCO_CONFIG_DIR`, `FOCO_CACHE_DIR`, and `XDG_*`).

### macOS
```bash
brew install mpv yt-dlp
git clone https://github.com/lucasol1337/foco.git
cd foco
cargo install --path .
```
Default directories: `~/Library/Application Support/foco` and `~/Library/Caches/foco`.

### Windows
```powershell
winget install mpv.net yt-dlp.yt-dlp
git clone https://github.com/lucasol1337/foco.git
cd foco
cargo install --path .
```
Default directories: `%APPDATA%\foco` and `%LOCALAPPDATA%\foco`. Uses Windows Named Pipes (`\\.\pipe\foco-mpv-...`) for `mpv` IPC.

---

## Quick Start

```bash
foco                                         # Open interactive TUI (Setup / active sprint)
foco 45m "Finish API migration"              # Start a 45-minute focus sprint immediately
foco player                                  # Open standalone music player (no sprint timer)
foco add "https://youtu.be/..." --name "..." # Add a URL or local audio file to your library
foco curator                                 # Open the Taste Curator onboarding & discovery flow
foco dj                                      # Open the TUI with the AI DJ drawer active
foco trials                                  # Open the Trials triage queue (A A approve / X X reject)
foco status [--json]                         # Check active sprint status
foco pause | resume | toggle | stop          # Control active sprint from CLI
foco extend 15m                              # Extend current or just-finished sprint
foco history [20]                            # Show progress panel and recent sprints
```

> **Bilingual CLI aliases:** All Portuguese commands (`pausar`, `continuar`, `alternar`, `parar`, `estender`, `repetir`, `historico`, `resumo`, `baixar`, `testes`, `instalar`, `autoteste`, `curador`) continue to work alongside their English counterparts.

### TUI Shortcuts
| Key | Action |
| --- | --- |
| `Tab` / `Enter` | Move between goal, duration, music, and start |
| `M` | Open music selector (`A` add track, `T` Trials, `R` reorder, `A A` approve trial, `X X` exclude, `D D` download) |
| `C` | Open **Taste Curator** (on Home, Player, or Music selector; toggles countdown during sprint) |
| `J` | Open/close **AI DJ** side drawer (`/weights`, `/queue`, `/skip`, `/clear`, `/off`) |
| `H` | Open sprint history & progress panel |
| `V` | Open **About & Projects** (Cross-Showcase) |
| `Space` / `P` | Pause/resume sprint & music (`P` toggles music only) |
| `[` `]` / `Shift+←/→` | Previous/next track · seek with acceleration |
| `Q Q` / `Ctrl+Q` | End sprint and return to menu · detach TUI (timer keeps running) |

---

## Language Packs (i18n)

English (`en`) is built in. On-demand packs are available for 10 languages:
`zh` (中文), `hi` (हिन्दी), `es` (Español), `fr` (Français), `ar` (العربية), `bn` (বাংলা), `pt` (Português), `ru` (Русский), `ur` (اردو), `id` (Bahasa Indonesia).

```bash
foco lang list          # List available & installed language packs
foco lang install pt    # Download & verify SHA-256 pack into local state dir
foco lang set pt        # Switch UI and AI responses to Portuguese
foco lang status        # Show active language and pack directory
```

---

## Bring Your Own AI Model (Optional)

Out of the box, Foco uses the free **Official AI Gateway** (`https://ia.symbiose.si`, zero API key required, daily quota with local Weight Engine fallback). To think with your own model instead, connect any OpenAI-compatible provider. The DJ and the Taste Curator can use different models.

```bash
foco ai use 9router --model "cc/claude-opus-5-6(medium)"          # both roles, local 9Router
foco ai use 9router --url https://my-router.example/v1 \
  --url http://localhost:20128/v1 --model MODEL                   # the second URL takes over if the first is down
foco ai use openrouter --model MODEL --for curator                # only the Curator
foco ai test                                                      # one real call per role
foco ai off                                                       # back to the free gateway
```

Presets: `9router`, `openrouter`, `openai`, `anthropic`, `gemini`, `ollama`, `lmstudio`. Any other name works with `--url`. Inside the DJ or Curator panel, `/model` shows and switches the model and `/models` lists what the provider offers.

The choice lives in `~/.config/foco/ia.json`, which Combo also reads. Keys come from the provider's usual environment variable, `--key-env NAME`, `--key-command "CMD"` or `--key-stdin` (saved in a separate file only you can read). With your own model, prompts go straight to your provider and never to the Official AI Gateway. If it fails, the DJ says why and builds the queue with the local Weight Engine.

For a single shell, `FOCO_DJ_URL`, `FOCO_DJ_KEY` and `FOCO_DJ_MODEL` still win over the file. `FOCO_CURATOR_*` does the same for the Curator only.

---

## Documentation

- [Domain Glossary](GLOSSARY.md)
- [ADR-0001: AGPL-3.0 & Official AI Gateway](docs/adr/ADR-0001-agpl-and-official-gateway.md)
- [ADR-0002: Closed Gateway & Zero Tracking](docs/adr/ADR-0002-closed-gateway-zero-tracking.md)
- [ADR-0003: Zero Bundled Catalog & On-Demand i18n Packs](docs/adr/ADR-0003-zero-catalog-and-i18n-packs.md)
- [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md)

## License

Copyright (C) 2026 [Lucas Oliveira](https://lucas-ol.com). Licensed under **GNU AGPL-3.0-only** — see [LICENSE](LICENSE).
