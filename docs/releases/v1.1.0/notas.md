# Foco v1.1.0

**Data:** 16/12/2026

Consolida o novo site oficial em `foco.symbiose.si`, endurece o motor em Rust com zero `unwrap`/`expect` em produção, acelera o Weight Engine e o renderizador de terminal, e formaliza a interoperabilidade da Camada Pessoal com o Combo v0.6.0 mantendo o funcionamento 100% isolado.

## Novidades

- **Landing page oficial em `foco.symbiose.si`** — Página técnica em estilo caderno com demonstração interativa do Weight Engine, vídeo real de 46 s do TUI, botões de download com SHA-256, seletor PT/EN e link oficial de apoio no TUI e na documentação.
- **Interoperabilidade nativa com o Combo (100% opcional)** — A Camada Pessoal em `~/.local/state/foco/` é compartilhada sem migração com o Combo v0.6.0 (preservando chaves companheiras como `dj_voz` e `dj_idioma` em `preferencias.json` e o diretório opcional `capas/`), mantendo o Foco totalmente independente.

## Melhorias

- **Weight Engine e renderização de terminal mais rápidos** — Ranking do DJ, resolução de playlist, agrupamento da biblioteca e quadro de tela reescritos com lookups O(1), arrays em pilha e menos alocações por célula.
- **Binário mais enxuto sem dependência `regex`** — Removida a crate `regex` e eliminada a compilação repetida de expressões regulares por chamada.
- **Micro-benchmarks reproduzíveis** — Adicionados benchmarks de release cobrindo Weight Engine, biblioteca, histórico e renderização.

## Correções

- **Zero `unwrap()` / `expect()` em código de produção** — Todas as 13 chamadas em produção foram eliminadas e protegidas por `#![deny(clippy::unwrap_used, clippy::expect_used)]` mais trava estática nos testes.
- **Marcas combinantes e respostas JSON do DJ** — Corrige acentos combinantes anexados a células largas no TUI e aceita cercas JSON de 4 crases ou caixa variada na resposta do DJ.

## Sistemas e Instalação

- **Pacote pré-compilado Linux x86_64** — Inclui `foco-v1.1.0-linux-x86_64.tar.gz` e `foco-v1.1.0-linux-x86_64.tar.gz.sha256` (macOS e Windows compilam direto da tag `v1.1.0` via `cargo install --path foco --locked`; binários pré-compilados da `v1.0.0` seguem disponíveis no GitHub Releases).
- **Marcador de revisão no ar** — `https://foco.symbiose.si/version.json` expõe a versão e tag publicadas em produção.
- **Volta à versão anterior** — `git checkout v1.0.0` (ou baixar os assets da tag `v1.0.0` em https://github.com/LucasOl1337/foco/releases/tag/v1.0.0).

**Comparação completa:** `v1.0.0...v1.1.0` (https://github.com/LucasOl1337/foco/compare/v1.0.0...v1.1.0)
