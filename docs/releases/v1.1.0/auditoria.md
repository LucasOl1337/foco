# Auditoria de Release — Foco v1.1.0

**Data:** 16/12/2026 (Brasília)  
**Repositório:** `LucasOl1337/foco` (`https://github.com/LucasOl1337/foco`)  
**Base oficial:** `v1.0.0` (`3dd6cb7`)  
**Branch de destino:** `main`  
**Pré-release integrado:** `origin/main` (`ee70f54`) + `ronda-noturna-20261210/foco-rust-hardening-perf` (`9f19ba8`) + interoperabilidade Combo/version bump (`v1.1.0`)

## Divisão do inventário (`si-release`)

- **Produto 1:** `LucasOl1337/foco` — sobe de `v1.0.0` para `v1.1.0` (binário Linux x86_64 + site `foco.symbiose.si` + GitHub Release).
- **Produto 2 (irmão interoperável):** `LucasOl1337/Combo` — já lançado e promovido em `v0.6.0` (`81c3d3c`, `https://github.com/LucasOl1337/Combo/releases/tag/v0.6.0`) pelo agente paralelo a partir do commit `f02badc` (que inclui o redesign Spotify, capas em lote, curador em Testes e Gemini 4 Live).
- **Satélites:** ajuste em `scripts/package.py` do Combo (`origin/main`) para incluir os stubs dos novos scripts embutidos no build `public-release`; cópia da chave Gemini Live no chaveiro local (`secret-tool` `service=gemini-live account=foco-dj`).
- **Alheio:** worktrees e alterações de outras frentes em `/home/lho/Projects/Combo` (intocadas).

## Matriz de evidências

| Entrega | Categoria | Comportamento anterior → atual | Commits | Destino |
| --- | --- | --- | --- | --- |
| Landing oficial `foco.symbiose.si` (caderno técnico + vídeo + apoio) | Novidades | Site inicial v1.0 → landing técnica com Weight Engine interativo, vídeo 46 s, Open Graph e apoio oficial | `3bb9f5d`, `c4a4a7c`, `b29d03b`, `ee70f54` | Notas + Arte |
| Interoperabilidade Camada Pessoal com Combo v0.6.0 | Novidades | Sem teste dedicado para campos companheiros → teste cobrindo `dj_voz`/`dj_idioma` em `preferencias.json` + coexistência de `capas/` + documentação | commit de release `v1.1.0` | Notas + Arte |
| Hardening zero `unwrap`/`expect` em produção + remoção `regex` | Correções / Melhorias | 13 `unwrap()` em produção + crate `regex` → 0 `unwrap`/`expect` + `#![deny(clippy::unwrap_used, clippy::expect_used)]` + trava estática | `f92a9da`, `d9f958e` | Notas + Arte |
| Otimização Weight Engine, biblioteca e TUI + micro-benchmarks | Melhorias | Alocações por célula e buscas lineares → O(1), arrays em pilha, inline cell storage e benchmarks reproduzíveis | `1859d00`, `87ba192` | Notas + Arte |
| Marcas combinantes em células largas e JSON do DJ | Correções | Acentos combinantes em células largas e cercas 4-crases falhavam → tratados com testes | `9f19ba8` | Notas + Arte |
| Marcador `/version.json` em `foco.symbiose.si` | Sistemas | Sem rota de revisão → `https://foco.symbiose.si/version.json` expõe versão e tag no ar | commit de release `v1.1.0` | Notas + Arte |

## Cobertura de agentes / sessões

- **Antigravity (AGY · sessão atual `0ff4b2cf-501c-4eca-a71f-f3f4b59f0e1a`):** encontrado — integração `main` + `ronda-noturna-20261210/foco-rust-hardening-perf`, teste de interoperabilidade Combo ↔ Foco, bump `v1.1.0`, arte clara, build/packaging Linux x86_64, GitHub Release e deploy `foco.symbiose.si`.
- **Ronda Noturna (`ronda-noturna-20261210/foco-rust-hardening-perf`):** encontrado no Git (`1859d00`..`9f19ba8`, autoria registrada via commits de hardening/perf).
- **Claude / Codex / Hermes / Grok / Orca / Pi:** consultados diretórios locais disponíveis (`~/.claude/projects/`, histórico Git); nenhuma outra sessão pendente para `LucasOl1337/foco` fora dos commits já integrados.

## Interoperabilidade verificada (quem dependia do que mudou)

- `Combo v0.6.0` lê e grava `~/.local/state/foco/{tracks.json,preferencias.json,dj.json,dj-pesos.json,musicas-aprovadas.json,musicas-excluidas.json,musicas/,capas/}`.
- Confirmado no código e por teste automatizado (`sessoes::testes::preserva_campos_de_apps_companheiros_como_combo_em_preferencias`) que `Foco v1.1.0` preserva integralmente campos extras como `dj_voz` e `dj_idioma` em `preferencias.json` e ignora `capas/` sem quebrar o uso 100% isolado.

## Validações executadas

- `cargo test --release` — **49 unitários + 5 integração passaram** (0 falhas, 1 benchmark ignorado por padrão).
- `cargo clippy --release --all-targets` — **0 avisos, 0 erros**.
- `cargo build --release --bin foco` — binário `foco 1.1.0` gerado e validado com `./foco --version` e `./foco autoteste` em estado limpo isolado.
- Arte clara gerada com `node ~/.agents/skills/release/scripts/arte-release.mjs` e inspecionada visualmente em tamanho real.

## Volta à versão anterior (rollback)

- **Git / binário:** `git checkout v1.0.0 && cargo build --release --bin foco` ou baixar `foco-v1.0.0-linux-x86_64.tar.gz` em `https://github.com/LucasOl1337/foco/releases/tag/v1.0.0`.
- **Site `foco.symbiose.si` (Hostinger):** backup da pasta anterior mantido em `/var/www/foco.antes-v1.1.0` (`ssh hostinger "rm -rf /var/www/foco && mv /var/www/foco.antes-v1.1.0 /var/www/foco"`).

## Observações / não confirmado em uso real

- Binários pré-compilados de macOS e Windows não foram cross-compilados neste host Linux; a página e as notas indicam compilação via `cargo install --path foco --locked` na tag `v1.1.0` (e mantêm referência aos pré-compilados da `v1.0.0` no GitHub Releases).
