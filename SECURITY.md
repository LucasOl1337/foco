# Security Policy

## Privacy & Network Guarantees

- **Zero background tracking:** The `foco` binary never makes network requests on launch, during sprint timers, or on exit.
- **Explicit network actions only:** Network connections occur solely when the user explicitly triggers the AI DJ (`J` / `foco dj`), Taste Curator (`C` / `foco curator`), audio streaming/downloading via local `yt-dlp`/`mpv`, or installing a language pack (`foco lang install <code>`).
- **Checksum verification:** Language packs downloaded by `foco lang install` are verified against SHA-256 digests in `manifest.json` before being written to disk.
- **No embedded secrets:** The Official AI Gateway requires no client-side API keys. Self-hosted credentials passed via `FOCO_DJ_KEY` are never written to disk or error messages.

## Reporting a Vulnerability

If you discover a security vulnerability in Foco or in the Official AI Gateway, please report it privately rather than opening a public issue:

- Contact: [https://lucas-ol.com](https://lucas-ol.com) or security contact `lucas@lucas-ol.com`.
- Please include reproduction steps, affected platform/version, and potential impact.

We will acknowledge reports promptly and coordinate a fix before public disclosure.
