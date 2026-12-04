# Contributing to Foco

Thank you for your interest in contributing to **Foco**!

## Guiding Principles

1. **Cross-platform parity:** Keep OS-specific APIs isolated inside `src/plataforma.rs` behind `#[cfg(unix)]`, `#[cfg(target_os = "linux")]`, or `#[cfg(windows)]`.
2. **Zero tracking & zero bundled catalogs:** Never add background telemetry, API keys, private endpoints, or copyrighted track catalogs to the repository.
3. **Personal Layer compatibility:** Preserve backward compatibility with existing on-disk JSON/JSONL state files (`tracks.json`, `preferencias.json`, `dj.json`, `dj-pesos.json`, `historico.jsonl`, `anexos.jsonl`, `agora.json`, `musicas-aprovadas.json`, `musicas-excluidas.json`, `ordem-musicas.json`).
4. **Domain vocabulary:** Follow the canonical terms in [GLOSSARY.md](GLOSSARY.md).

## Development Setup

```bash
git clone https://github.com/lucasol1337/foco.git
cd foco
cargo test --release
cargo clippy --release --all-targets
cargo fmt --check
```

## Contributing Translations (i18n)

Language packs live in `docs/i18n/<code>.json` (not embedded in the binary). After updating any pack, ensure every key matches the English built-in catalog in `src/i18n.rs`, regenerate SHA-256 hashes in `docs/i18n/manifest.json`, and run `cargo test --release` to verify manifest integrity.

## License

By contributing to Foco, you agree that your contributions will be licensed under the **GNU AGPL-3.0-only** license (see [LICENSE](LICENSE)).
