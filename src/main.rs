//! Foco — terminal focus sprints, adaptive 9-criterion Weight Engine, Taste Curator, and AI DJ.
//!
//! Copyright (C) 2026 Lucas Oliveira. Licensed under GNU AGPL-3.0-only.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

mod app;
mod atualizar;
mod base;
mod curador;
mod dados;
mod dj;
mod i18n;
mod ia;
mod instalar;
mod musica;
mod plataforma;
mod progresso;
mod projetos;
mod sessoes;
mod tela;
mod vigia;

use std::io::IsTerminal;

use serde_json::{json, Value};

use app::{relogio_em_texto, App};
use base::Mapa;
use musica::NovaFaixa;
use sessoes::Loja;

const AJUDA: &str = "foco — focus sprints, adaptive Weight Engine, Taste Curator & AI DJ

  foco                          open interactive TUI (or attach to active sprint)
  foco --version                show version
  foco DURATION [GOAL]          start a sprint immediately, e.g. foco 45m \"ship v1\"
  foco repeat DURATION          reuse last sprint goal (aliases: repetir, -)
  foco extend DURATION          add time to current or last sprint (alias: estender)
  foco status [--json]          active sprint status (for bars and scripts)
  foco pause | resume | toggle | stop
                                (PT aliases: pausar | continuar | alternar | parar)
  foco toggle-music             pause/resume music in an open window (alias: alternar-musica)
  foco add <URL|PATH> [--name \"...\"] [--category \"...\"] [--subcategory \"...\"] [--artist \"...\"] [--trial]
                                add a URL (YouTube/yt-dlp) or local audio file to your library
  foco curator                  open Taste Curator onboarding & discovery (alias: curador)
  foco dj                       open TUI with AI DJ side drawer
  foco ai [use|model|models|test|off]
                                bring your own AI model to the DJ and the curator:
                                9Router, OpenRouter, Ollama, OpenAI... (alias: ia)
  foco trials                   open Trials queue to preview & approve tracks (alias: testes)
  foco player                   open standalone music player without starting a sprint
  foco download TRACK|URL...    download audio for instant offline playback (alias: baixar)
  foco lang list|install|set|status
                                manage on-demand i18n language packs (10 languages)
  foco history [N]              progress panel and last N sprints (alias: historico)
  foco summary [--agent]        progress panel; --agent writes daily summary (alias: resumo)
  foco install [--prefix DIR]   install binary into user prefix (alias: instalar)
  foco selftest                 verify Weight Engine, i18n & Personal Layer (alias: autoteste)

Shortcuts in TUI:
  M music selector (A add track, T Trials, R reorder) · C Taste Curator (countdown in sprint)
  J AI DJ drawer · H history · E extend · V About & Free Projects · ? shortcuts · Ctrl+Q detach";

fn linha_de_status(status: &Mapa) -> String {
    let estado = base::texto(status, "estado");
    if estado == "livre" {
        return "Free: no sprint in progress.".into();
    }
    let o_que = match base::texto(status, "motivo") {
        "" => "Sprint",
        motivo => motivo,
    };
    let restante = relogio_em_texto(base::numero(status, "restante").unwrap_or(0.0));
    if estado == "paused" {
        let por_que = match base::texto(status, "pausa_motivo") {
            "" => String::new(),
            motivo => format!(" ({motivo})"),
        };
        return format!("Paused{por_que}: {o_que} · {restante} remaining");
    }
    format!(
        "Focusing: {o_que} · {restante} remaining · ends {}",
        base::texto(status, "termina")
    )
}

fn ler_lancamento(args: &[String], loja: &Loja) -> Result<(i64, String), String> {
    let (valor, motivo) = if matches!(args[0].as_str(), "repeat" | "repetir" | "-") {
        if args.len() != 2 {
            return Err("Use: foco repeat DURATION.".into());
        }
        let historico = loja.historico();
        let Some(ultimo) = historico.first() else {
            return Err("No previous sprint to repeat yet.".into());
        };
        (args[1].as_str(), ultimo.texto("motivo").to_string())
    } else {
        let motivo: String = args[1..].join(" ").chars().take(180).collect();
        (args[0].as_str(), motivo.trim().to_string())
    };
    sessoes::ler_minutos(valor)
        .map(|minutos| (minutos, motivo))
        .map_err(|erro| erro.to_string())
}

fn mostrar_status(loja: &Loja) -> i32 {
    match loja.status(true) {
        Ok(status) => {
            println!("{}", linha_de_status(&status));
            0
        }
        Err(erro) => {
            eprintln!("{erro}");
            1
        }
    }
}

fn cli_add(args: &[String], loja: &Loja) -> i32 {
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help") {
        println!(
            "Use: foco add <URL|LOCAL_AUDIO_PATH> [--name \"...\"] [--category \"...\"] [--subcategory \"...\"] [--artist \"...\"] [--trial]"
        );
        return if args.is_empty() { 2 } else { 0 };
    }
    let mut entrada = NovaFaixa::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--name" | "--nome" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    entrada.nome = Some(v.clone());
                } else {
                    eprintln!("Missing value for --name");
                    return 2;
                }
            }
            "--category" | "--categoria" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    entrada.categoria = Some(v.clone());
                } else {
                    eprintln!("Missing value for --category");
                    return 2;
                }
            }
            "--subcategory" | "--subcategoria" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    entrada.subcategoria = Some(v.clone());
                } else {
                    eprintln!("Missing value for --subcategory");
                    return 2;
                }
            }
            "--artist" | "--artista" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    entrada.artista = Some(v.clone());
                } else {
                    eprintln!("Missing value for --artist");
                    return 2;
                }
            }
            "--trial" | "--teste" => entrada.teste = true,
            other if !other.starts_with('-') && entrada.fonte.is_empty() => {
                entrada.fonte = other.to_string();
            }
            other => {
                eprintln!("Unknown option: {other}");
                return 2;
            }
        }
        i += 1;
    }
    match musica::adicionar_faixa(&loja.raiz, entrada) {
        Ok(faixa) => {
            let destino = if faixa.teste {
                "Trials"
            } else {
                &faixa.categoria
            };
            println!("Added '{}' ({destino}) -> {}", faixa.nome, faixa.url);
            0
        }
        Err(err) => {
            eprintln!("{err}");
            2
        }
    }
}

fn baixar(pedidos: &[String]) -> i32 {
    if pedidos.is_empty() {
        eprintln!("Use: foco download TRACK|URL...");
        return 2;
    }
    let catalogo = musica::catalogo();
    let urls: Vec<String> = pedidos
        .iter()
        .map(|pedido| {
            let do_catalogo = catalogo.iter().find(|f| f.nome == *pedido);
            do_catalogo.map_or_else(|| pedido.clone(), |f| f.url.clone())
        })
        .collect();
    let mut baixadas = musica::Baixadas::padrao();
    let mut fila: std::collections::VecDeque<&String> = urls.iter().collect();
    loop {
        baixadas.consultar();
        while baixadas.rodando.len() < 2 {
            let Some(url) = fila.pop_front() else {
                break;
            };
            match baixadas.iniciar(url) {
                Ok(()) => {}
                Err(erro) if erro.kind() == std::io::ErrorKind::NotFound => {
                    eprintln!("Install yt-dlp to download tracks.");
                    return 1;
                }
                Err(erro) => eprintln!("Could not start download for {url}: {erro}"),
            }
        }
        let alheios = urls
            .iter()
            .any(|url| baixadas.situacao(url) == "downloading");
        if fila.is_empty() && baixadas.rodando.is_empty() && !alheios {
            break;
        }
        base::dormir(0.2);
    }
    let mut faltou = false;
    for (pedido, url) in pedidos.iter().zip(&urls) {
        let pronto = baixadas.arquivo(url).is_some();
        faltou |= !pronto;
        println!(
            "{}  {pedido}",
            if pronto { "downloaded" } else { "failed    " }
        );
    }
    faltou as i32
}

fn selftest() -> i32 {
    let base_sum: i64 = dj::pesos_base().values().filter_map(Value::as_i64).sum();
    let neutral_sum: i64 = dj::pesos_neutros().values().filter_map(Value::as_i64).sum();
    let modes_ok = dj::pesos_por_modo().values().all(|v| {
        v.as_object()
            .is_some_and(|m| m.values().filter_map(Value::as_i64).sum::<i64>() == 100)
    });
    let tracks_ok = dados::catalogo("tracks.json").is_array();
    let projects_ok = dados::catalogo("projetos.json").is_array();
    let i18n_ok = i18n::en_text("app.name") == Some("Foco");
    if base_sum == 100 && neutral_sum == 100 && modes_ok && tracks_ok && projects_ok && i18n_ok {
        0
    } else {
        1
    }
}

fn comando(args: &[String]) -> Option<i32> {
    let nome = args[0].as_str();
    let tem = |opcao: &str| args.iter().any(|a| a == opcao);
    match nome {
        "--version" | "-V" => {
            println!("foco {}", env!("CARGO_PKG_VERSION"));
            return Some(0);
        }
        "toggle-music" | "alternar-musica" => {
            return Some(if musica::alternar_musica_ativa() {
                0
            } else {
                1
            });
        }
        "--help" | "-h" | "help" | "ajuda" => {
            println!("{AJUDA}");
            return Some(0);
        }
        "selftest" | "autoteste" => return Some(selftest()),
        "install" | "instalar" => return Some(instalar::principal(&args[1..])),
        "download" | "baixar" => return Some(baixar(&args[1..])),
        "watch" | "vigia" => {
            return Some(match args.get(1) {
                Some(sid) => vigia::principal(sid),
                None => {
                    eprintln!("Use: foco watch ID.");
                    2
                }
            });
        }
        _ => {}
    }
    let loja = Loja::padrao();
    let falha = |erro: base::Erro| {
        eprintln!("{erro}");
        Some(if erro.valor { 2 } else { 1 })
    };
    match nome {
        "add" | "adicionar" => Some(cli_add(&args[1..], &loja)),
        "ai" | "ia" => Some(ia::linha_de_comando(
            &args[1..],
            &i18n::I18n::detect_lang(&loja),
        )),
        "lang" | "idioma" => Some(i18n::cli_lang(&args[1..], &loja)),
        "history" | "historico" | "--historico" => {
            let limite = args
                .get(1)
                .filter(|a| !a.is_empty() && a.chars().all(|c| c.is_ascii_digit()));
            progresso::imprimir_historico(&loja, limite.and_then(|a| a.parse().ok()).unwrap_or(20));
            Some(0)
        }
        "status" => match loja.status(true) {
            Ok(status) if tem("--json") => {
                println!("{}", base::json_linha(&Value::Object(status)));
                Some(0)
            }
            Ok(status) => {
                println!("{}", linha_de_status(&status));
                Some(0)
            }
            Err(erro) => falha(erro),
        },
        "extend" | "estender" => {
            if args.len() != 2 {
                eprintln!("Use: foco extend DURATION.");
                return Some(2);
            }
            match loja.estender(&args[1], None) {
                Ok(_) => Some(mostrar_status(&loja)),
                Err(erro) => falha(erro),
            }
        }
        "pause" | "pausar" | "resume" | "continuar" | "toggle" | "alternar" | "stop" | "parar" => {
            let atual = match loja.ativo(true) {
                Ok(Some(atual)) => atual,
                Ok(None) => {
                    println!("No sprint in progress.");
                    return Some(1);
                }
                Err(erro) => return falha(erro),
            };
            let sid = base::texto(&atual, "id");
            if matches!(nome, "stop" | "parar") {
                return match loja.encerrar(sid, "interrompida", None) {
                    Ok(linha) => {
                        let focado = linha
                            .as_ref()
                            .and_then(|l| base::numero(l, "focado_s"))
                            .unwrap_or(0.0);
                        println!("Sprint stopped. {} focused.", base::duracao(focado));
                        Some(0)
                    }
                    Err(erro) => falha(erro),
                };
            }
            let rodando = base::texto(&atual, "estado") == "running";
            let mudanca = if matches!(nome, "pause" | "pausar")
                || (matches!(nome, "toggle" | "alternar") && rodando)
            {
                loja.pausar(sid, None, "")
            } else {
                loja.continuar(sid)
            };
            match mudanca {
                Ok(_) => Some(mostrar_status(&loja)),
                Err(erro) => falha(erro),
            }
        }
        "summary" | "resumo" => {
            if tem("--agent") || tem("--agente") {
                let mut agente =
                    |pedido: &str, pasta: &std::path::Path| progresso::rodar_agente(pedido, pasta);
                println!("{}", progresso::escrever_resumo(&loja, None, &mut agente));
                return Some(0);
            }
            let painel = progresso::painel(&loja.historico(), None);
            for linha in progresso::linhas_do_painel(&painel, None, false) {
                println!("{linha}");
            }
            if let Some((dia, texto)) = progresso::ultimo_resumo(&loja) {
                println!("\nSummary for {dia}:\n{texto}");
            }
            Some(0)
        }
        _ => None,
    }
}

#[derive(PartialEq)]
enum Entrada {
    Preparo,
    Testes,
    Dj,
    Curador,
    Player,
}

fn tela(lancamento: Option<(i64, String)>, entrada: Entrada) -> i32 {
    let passagem = atualizar::ler();
    let mut terminal = match tela::Terminal::abrir() {
        Ok(terminal) => terminal,
        Err(erro) => {
            eprintln!("Could not open Foco terminal UI: {erro}");
            return 1;
        }
    };
    let mut app = App::novo(Loja::padrao(), passagem, entrada == Entrada::Player);
    if let Some((minutos, motivo)) = lancamento {
        app.motivo = motivo;
        app.minutos = minutos.to_string();
        app.iniciar();
    }
    match entrada {
        Entrada::Preparo | Entrada::Player => {}
        Entrada::Testes => app.abrir_testes(),
        Entrada::Dj => app.abrir_dj(),
        Entrada::Curador => app.abrir_curador(),
    }
    while app.rodando && tela::sinal() == 0 {
        if !app.tique() {
            break;
        }
        let (h, w) = terminal.tamanho();
        app.desenhar(h, w);
        terminal.mostrar(&app.quadro, app.cursor_na_tela, app.reordenando);
        if std::mem::take(&mut app.bipe) {
            terminal.bipe();
        }
        let Some(teclas) = terminal.ler(app.espera()) else {
            break;
        };
        for tecla in teclas {
            app.tecla(tecla);
            if !app.rodando {
                break;
            }
        }
    }
    app.fechar();
    drop(terminal);
    if tela::sinal() != 0 {
        return 128 + tela::sinal();
    }
    if let Some(caminho) = app.recarga.clone() {
        let pasta = app
            .observador
            .as_ref()
            .map(|o| o.pasta.clone())
            .unwrap_or_else(dados::pasta_do_app);
        let erro = atualizar::relancar(
            &caminho,
            &app.fds_da_recarga,
            &pasta.join(atualizar::BINARIO),
        );
        app.tocador.parar();
        let _ = std::fs::remove_file(&caminho);
        eprintln!("Could not open updated Foco binary ({erro}); please run foco again.");
        return 1;
    }
    match &app.deixado {
        Some(deixado) if base::texto(deixado, "estado") == "running" => println!(
            "Sprint keeps running until {}. Run 'foco' to reattach or 'foco stop' to end.",
            base::hhmm(base::numero(deixado, "prazo").unwrap_or(0.0))
        ),
        Some(_) => println!("Sprint paused. Run 'foco' to reattach."),
        None => {}
    }
    0
}

fn principal() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let entrada = match args.as_slice() {
        [nome] if matches!(nome.as_str(), "trials" | "testes") => Entrada::Testes,
        [nome] if nome == "dj" => Entrada::Dj,
        [nome] if matches!(nome.as_str(), "curator" | "curador") => Entrada::Curador,
        [nome] if nome == "player" => Entrada::Player,
        _ => Entrada::Preparo,
    };
    let mut lancamento = None;
    if !args.is_empty() && entrada == Entrada::Preparo {
        if let Some(codigo) = comando(&args) {
            return codigo;
        }
        match ler_lancamento(&args, &Loja::padrao()) {
            Ok(lido) => lancamento = Some(lido),
            Err(erro) => {
                eprintln!("{erro}");
                return 2;
            }
        }
    }
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        let Some((minutos, motivo)) = lancamento else {
            eprintln!("Run foco in an interactive terminal, or use: foco DURATION [GOAL].");
            return 1;
        };
        let loja = Loja::padrao();
        let volume = loja.prefs().get("volume").cloned().unwrap_or(json!(50));
        let mut extra = Mapa::new();
        extra.insert("musica".into(), json!(""));
        extra.insert("musica_index".into(), json!(0));
        extra.insert("from_link".into(), json!(true));
        extra.insert("musica_posicao".into(), Value::Null);
        extra.insert("volume".into(), volume);
        if let Err(erro) = loja.iniciar("", &motivo, minutos as f64 * 60.0, extra) {
            eprintln!("{erro}");
            return 1;
        }
        return mostrar_status(&loja);
    }
    tela(lancamento, entrada)
}

fn main() {
    std::process::exit(principal());
}

#[cfg(test)]
mod hardening_tests {
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    use serde_json::json;

    use crate::{app, base, dj, musica::Faixa, progresso, projetos, sessoes, tela};

    fn make_faixa(
        nome: &str,
        categoria: &str,
        estilo: Option<&str>,
        duracao: f64,
        teste: bool,
    ) -> Faixa {
        Faixa {
            nome: nome.to_string(),
            categoria: categoria.to_string(),
            url: format!("https://example.com/{nome}"),
            duracao,
            estilo: estilo.map(str::to_string),
            teste,
            inicio: 0.0,
            artista: String::new(),
        }
    }

    #[test]
    fn base_local_handles_non_finite_and_extreme_epochs_without_panic() {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e20, -1e20] {
            let dt = base::local(bad);
            assert_eq!(
                dt.timestamp(),
                0,
                "expected Unix epoch fallback for {bad:?}"
            );
        }
        let valid = base::local(1_700_000_000.5);
        assert_eq!(valid.timestamp(), 1_700_000_000);
    }

    #[test]
    fn sessoes_ler_minutos_edge_cases() {
        assert_eq!(sessoes::ler_minutos("1").unwrap(), 1);
        assert_eq!(sessoes::ler_minutos("1440").unwrap(), 1440);
        assert_eq!(sessoes::ler_minutos("24h").unwrap(), 1440);
        assert_eq!(sessoes::ler_minutos("24h0m").unwrap(), 1440);
        assert_eq!(sessoes::ler_minutos("1h 30min").unwrap(), 90);
        assert_eq!(sessoes::ler_minutos(" 1H  15M ").unwrap(), 75);
        assert_eq!(sessoes::ler_minutos("45m").unwrap(), 45);
        assert_eq!(sessoes::ler_minutos("45min").unwrap(), 45);

        for invalid in [
            "",
            "0",
            "0m",
            "0h",
            "0h0m",
            "1441",
            "24h1m",
            "25h",
            "999999999999999999999999",
            "1h abc",
            "1h30s",
            "-15",
            "abc",
        ] {
            assert!(
                sessoes::ler_minutos(invalid).is_err(),
                "expected error for invalid duration {invalid:?}"
            );
        }
    }

    #[test]
    fn projetos_slug_edge_cases() {
        assert_eq!(projetos::slug("Café & Açúcar"), "cafe-acucar");
        assert_eq!(projetos::slug("São Paulo 2026 — Dev"), "sao-paulo-2026-dev");
        assert_eq!(projetos::slug("---foo---"), "foo");
        assert_eq!(projetos::slug("!!!"), "projeto");
        assert_eq!(projetos::slug(""), "projeto");
    }

    #[test]
    fn dj_extrair_objeto_and_perfil_edge_cases() {
        let multi_fence = "Intro {not json}\n```text\n{also not json}\n```\n```JSON\n{\"mode\":\"cinematico\",\"n\":2}\n```\nOutro {lixo}\n";
        let obj = dj::extrair_objeto(multi_fence).expect("must extract second JSON fence");
        assert_eq!(base::texto(&obj, "mode"), "cinematico");

        let four_fence = "Prefix {broken}\n````JSON\n{\"mode\":\"calmo\",\"ticks\":\"```\"}\n````\nSuffix {broken}";
        let obj4 = dj::extrair_objeto(four_fence).expect("must extract 4-backtick JSON fence");
        assert_eq!(base::texto(&obj4, "mode"), "calmo");
        assert_eq!(base::texto(&obj4, "ticks"), "```");

        let raw_braces = "prefix {\"ok\":true} suffix";
        let obj = dj::extrair_objeto(raw_braces).expect("must extract raw JSON object");
        assert_eq!(obj.get("ok"), Some(&json!(true)));

        assert!(dj::extrair_objeto("```json\n{\"unclosed\":1").is_none());
        assert!(dj::extrair_objeto("no braces here").is_none());
        assert!(dj::extrair_objeto("{malformed json}").is_none());

        let dir = base::pasta_de_teste("hardening-perfil");
        std::fs::write(
            dir.join("perfil-musical.md"),
            "# Perfil\nLinha de resumo.\n\n\
             | Critério | Posição | Peso |\n\
             | Emoção | 1 | **30** |\n\
             | Voz | 2 | **20** |\n\
             | Estrutura | 3 | **15** |\n\
             | Dinâmica | 4 | **15** |\n\
             | Identidade | 5 | **10** |\n\
             | Batida | 6 | **4** |\n\
             | Timbre | 7 | **3** |\n\
             | Estilo | 8 | **2** |\n\
             | Gênero | 9 | **1** |\n\
             - Evitar faixas com queda brusca\n",
        )
        .unwrap();
        let (pesos, modos, resumo) = dj::carregar_perfil(&dir);
        let soma: i64 = dj::CRITERIOS
            .iter()
            .map(|c| pesos.get(*c).and_then(|v| v.as_i64()).unwrap_or(0))
            .sum();
        assert_eq!(soma, 100);
        assert_eq!(pesos.get("emocao").and_then(|v| v.as_i64()), Some(30));
        assert!(!modos.is_empty());
        assert!(resumo.contains("Evitar faixas"));
    }

    #[test]
    fn dj_classificar_and_resolver_playlist_edge_cases() {
        let tracks = vec![
            make_faixa("Épico — Tema", "Cinematic", None, 200.0, false),
            make_faixa("Alpha — Beat", "Electronic", Some("Synth"), 210.0, false),
            make_faixa("alpha — beat", "Electronic", Some("Synth"), 210.0, false),
            make_faixa("Deep Long Ambient", "Ambient", None, 900.0, false),
        ];
        let aprovadas: BTreeSet<String> = ["Épico — Tema".to_string()].into_iter().collect();
        let medicoes = vec![(
            "Épico — Tema".to_string(),
            dj::Medicao {
                graves: 50.0,
                medios: 45.0,
                agudos: 20.0,
                dinamica: 12.0,
                bpm: 118,
            },
        )];
        let recentes = vec!["Deep Long Ambient".to_string()];
        let pesos = dj::pesos_base();
        let crit = dj::Criterio {
            modo: "cinematico",
            pesos: &pesos,
            aprovadas: &aprovadas,
            medicoes: &medicoes,
            recentes: &recentes,
            duracao: "normal",
        };
        let ranked = dj::classificar(&tracks, &crit);
        assert_eq!(ranked.len(), tracks.len());
        assert_eq!(ranked[0].1.nome, "Épico — Tema");

        // Exact match wins; case-insensitive fallback picks last matching duplicate (both paths).
        let pedidos = vec![
            json!("  épico — tema "),
            json!("ALPHA — BEAT"),
            json!("nonexistent"),
            json!(123),
        ];
        let resolved_small = dj::resolver_playlist(&pedidos, &tracks, &ranked, 3, 4);
        assert_eq!(resolved_small[0], "Épico — Tema");
        assert_eq!(resolved_small[1], "alpha — beat");
        assert_eq!(resolved_small.len(), 4);

        // Exercise the >= 32 requests HashMap path as well on >= 64 active tracks.
        let big_tracks: Vec<Faixa> = (0..80)
            .map(|i| {
                let name = if i == 10 {
                    "Dup — Track".to_string()
                } else if i == 70 {
                    "dup — track".to_string()
                } else {
                    format!("Track #{i:03} — Épico")
                };
                make_faixa(&name, "Electronic", None, 200.0, false)
            })
            .collect();
        let big_ranked = dj::classificar(&big_tracks, &crit);
        let mut big_pedidos: Vec<serde_json::Value> = (0..35)
            .map(|i| json!(format!("track #{i:03} — épico")))
            .collect();
        big_pedidos.push(json!("DUP — TRACK"));
        let resolved_big = dj::resolver_playlist(&big_pedidos, &big_tracks, &big_ranked, 4, 6);
        assert!(resolved_big.iter().any(|s| s == "Track #000 — Épico"));
        assert!(resolved_big.iter().any(|s| s == "dup — track"));
        assert!(!resolved_big.iter().any(|s| s == "Dup — Track"));
    }

    #[test]
    fn tela_quadro_combining_wide_and_links_edge_cases() {
        let mut q = tela::Quadro::novo(6, 20);
        let style = tela::tinta(tela::FG).sobre(tela::PANEL);
        // Combining acute accent attaches to preceding cell without consuming width.
        q.texto(1, 1, "cafe\u{0301}", style, None);
        assert!(q.linha(1).contains("cafe\u{0301}"));

        // Wide CJK glyph occupies 2 columns and clips cleanly when only 1 column remains.
        q.texto(2, 1, "音A", style, Some(3));
        assert!(q.linha(2).contains("音A"));
        q.texto(3, 1, "音音", style, Some(3));
        let l3 = q.linha(3);
        assert_eq!(l3.matches('音').count(), 1);

        // Link cell overwritten with plain text must drop the old hyperlink.
        q.link(
            4,
            1,
            "click",
            "https://foco.symbiose.si/?ref=foco",
            style,
            None,
        );
        assert_eq!(q.links(), vec!["https://foco.symbiose.si/?ref=foco"]);
        q.texto(4, 1, "plain", style, None);
        assert!(q.links().is_empty());

        // limpar same-size reuse and resize both reset cleanly.
        q.caixa(0, 0, 10, 5, true, tela::PANEL);
        q.limpar(6, 20);
        assert!(q.linha(0).trim().is_empty());
        q.limpar(3, 10);
        assert_eq!((q.h, q.w), (3, 10));
    }

    #[test]
    fn app_grupos_de_musica_and_quebrar_and_caber_edge_cases() {
        let tracks = vec![
            make_faixa("Excluded First", "Ambient", None, 200.0, false),
            make_faixa("Rock Track", "Rock", None, 200.0, false),
            make_faixa("Ambient Second", "Ambient", None, 200.0, false),
            make_faixa("Unapproved Trial", "League", None, 200.0, true),
            make_faixa("Approved Trial", "League", None, 200.0, true),
            make_faixa("No Category", "", None, 200.0, false),
        ];
        let excluidas: BTreeSet<String> = ["Excluded First".to_string()].into_iter().collect();
        let aprovadas: BTreeSet<String> = ["Approved Trial".to_string()].into_iter().collect();
        let ordem = vec!["Excluded First".to_string(), "Rock Track".to_string()];

        let grupos = app::grupos_de_musica(&tracks, &excluidas, &ordem, &aprovadas);
        let cats: Vec<&str> = grupos.iter().map(|(c, _)| c.as_str()).collect();
        // Excluded First established Ambient first in saved order, followed by Rock, League, Other.
        assert_eq!(cats, vec!["Ambient", "Rock", "League", "Other"]);
        let all_indices: Vec<usize> = grupos
            .iter()
            .flat_map(|(_, est)| est.iter().flat_map(|(_, ids)| ids.iter().copied()))
            .collect();
        assert!(!all_indices.contains(&1), "excluded track must be omitted");
        assert!(
            !all_indices.contains(&4),
            "unapproved trial must be omitted"
        );
        assert!(all_indices.contains(&5), "approved trial must be included");

        assert!(app::quebrar("", 10, None, "…").is_empty());
        let wrapped = app::quebrar("supercalifragilistic", 6, Some(1), "…");
        assert_eq!(wrapped.len(), 1);
        assert!(wrapped[0].chars().count() <= 6);

        let parts = vec!["αβγ".into(), "δεζ".into(), "ηθι".into()];
        assert_eq!(progresso::caber(&parts, " · ", Some(9)), "αβγ · δεζ");
        assert_eq!(progresso::caber(&parts, " · ", Some(2)), "αβγ");
        assert_eq!(progresso::caber(&[], " · ", Some(10)), "");
    }

    fn strip_comments_and_strings(text: &str) -> Vec<(usize, String)> {
        let bytes = text.as_bytes();
        let n = bytes.len();
        let mut i = 0;
        let mut lineno = 1usize;
        let mut line = String::new();
        let mut out = Vec::new();
        let mut block_depth = 0usize;

        while i < n {
            let b = bytes[i];
            if block_depth > 0 {
                if b == b'/' && i + 1 < n && bytes[i + 1] == b'*' {
                    block_depth += 1;
                    i += 2;
                } else if b == b'*' && i + 1 < n && bytes[i + 1] == b'/' {
                    block_depth -= 1;
                    i += 2;
                } else if b == b'\n' {
                    out.push((lineno, std::mem::take(&mut line)));
                    lineno += 1;
                    i += 1;
                } else {
                    i += 1;
                }
                continue;
            }
            if b == b'/' && i + 1 < n && bytes[i + 1] == b'/' {
                while i < n && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            if b == b'/' && i + 1 < n && bytes[i + 1] == b'*' {
                block_depth = 1;
                i += 2;
                continue;
            }
            if matches!(b, b'r' | b'b' | b'c') {
                let prev_ident =
                    i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
                let mut j = i;
                if matches!(b, b'b' | b'c') && j + 1 < n && bytes[j + 1] == b'r' {
                    j += 1;
                }
                if !prev_ident && bytes[j] == b'r' {
                    let mut k = j + 1;
                    while k < n && bytes[k] == b'#' {
                        k += 1;
                    }
                    let hashes = k - (j + 1);
                    if k < n && bytes[k] == b'"' {
                        line.push_str("\"\"");
                        i = k + 1;
                        while i < n {
                            if bytes[i] == b'"'
                                && i + 1 + hashes <= n
                                && bytes[i + 1..i + 1 + hashes].iter().all(|&c| c == b'#')
                            {
                                i += 1 + hashes;
                                break;
                            }
                            if bytes[i] == b'\n' {
                                out.push((lineno, std::mem::take(&mut line)));
                                lineno += 1;
                            }
                            i += 1;
                        }
                        continue;
                    }
                }
            }
            if b == b'"' {
                line.push_str("\"\"");
                i += 1;
                while i < n {
                    if bytes[i] == b'\\' && i + 1 < n {
                        if bytes[i + 1] == b'\n' {
                            out.push((lineno, std::mem::take(&mut line)));
                            lineno += 1;
                        }
                        i += 2;
                        continue;
                    }
                    if bytes[i] == b'"' {
                        i += 1;
                        break;
                    }
                    if bytes[i] == b'\n' {
                        out.push((lineno, std::mem::take(&mut line)));
                        lineno += 1;
                    }
                    i += 1;
                }
                continue;
            }
            if b == b'\'' {
                if i + 2 < n && bytes[i + 1] != b'\\' && bytes[i + 2] == b'\'' {
                    line.push_str("''");
                    i += 3;
                    continue;
                }
                if i + 1 < n && bytes[i + 1] == b'\\' {
                    let mut k = i + 2;
                    while k < n && bytes[k] != b'\'' && bytes[k] != b'\n' {
                        k += 1;
                    }
                    if k < n && bytes[k] == b'\'' {
                        line.push_str("''");
                        i = k + 1;
                        continue;
                    }
                }
            }
            if b == b'\n' {
                out.push((lineno, std::mem::take(&mut line)));
                lineno += 1;
                i += 1;
                continue;
            }
            line.push(b as char);
            i += 1;
        }
        if !line.is_empty() {
            out.push((lineno, line));
        }
        out
    }

    fn is_positive_cfg_test(code: &str) -> bool {
        let mut rest = code;
        while let Some(pos) = rest.find("#[") {
            let after = &rest[pos + 2..];
            let Some(end) = after.find(']') else {
                break;
            };
            let attr = &after[..end];
            if let Some(cfg_pos) = attr.find("cfg") {
                let tail = &attr[cfg_pos + 3..];
                if let Some(open) = tail.find('(') {
                    let inner = &tail[open + 1..];
                    let mut cleaned = String::with_capacity(inner.len());
                    let mut s = inner;
                    while let Some(np) = s.find("not(") {
                        cleaned.push_str(&s[..np]);
                        if let Some(close) = s[np + 4..].find(')') {
                            s = &s[np + 4 + close + 1..];
                        } else {
                            s = "";
                            break;
                        }
                    }
                    cleaned.push_str(s);
                    let has_test_word = cleaned
                        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                        .any(|tok| tok == "test");
                    if has_test_word {
                        return true;
                    }
                }
            }
            rest = &after[end + 1..];
        }
        false
    }

    fn has_forbidden_call(code: &str) -> Option<&'static str> {
        let compact: String = code.chars().filter(|c| !c.is_ascii_whitespace()).collect();
        for (pat, label) in [
            (".unwrap(", ".unwrap()"),
            (".unwrap_err(", ".unwrap_err()"),
            (".unwrap_unchecked(", ".unwrap_unchecked()"),
            (".expect(", ".expect()"),
        ] {
            if compact.contains(pat) {
                return Some(label);
            }
        }
        None
    }

    fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_rs_files(&path, out);
            } else if path.extension().and_then(|s| s.to_str()) == Some("rs")
                && path.file_name().and_then(|s| s.to_str()) != Some("tests.rs")
            {
                out.push(path);
            }
        }
    }

    /// Ratchet preventing new `.unwrap()` / `.expect()` / `lock().unwrap()` calls in
    /// production code across ALL platforms and custom types (including `LocalResult::unwrap()`
    /// and `#[cfg(windows)]` code not compiled on Linux by Clippy).
    #[test]
    fn no_production_unwrap_or_expect_ratchet() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let mut files = Vec::new();
        collect_rs_files(&manifest_dir.join("src"), &mut files);
        let build_rs = manifest_dir.join("build.rs");
        if build_rs.is_file() {
            files.push(build_rs);
        }
        files.sort();

        let mut violations = Vec::new();
        for path in files {
            let text = std::fs::read_to_string(&path).expect("read source file");
            let mut pending_cfg_test = false;
            let mut cfg_test_depth: Option<i32> = None;
            let mut brace_depth = 0i32;

            for (lineno, code) in strip_comments_and_strings(&text) {
                let trimmed = code.trim();
                if is_positive_cfg_test(&code) {
                    pending_cfg_test = true;
                    if let Some(after_attr) = trimmed.rsplit(']').next().map(str::trim) {
                        if !after_attr.is_empty() {
                            if after_attr.contains('{') {
                                cfg_test_depth = Some(brace_depth);
                                pending_cfg_test = false;
                            } else if after_attr.contains(';') || after_attr.ends_with(',') {
                                pending_cfg_test = false;
                            }
                        }
                    }
                    brace_depth +=
                        code.matches('{').count() as i32 - code.matches('}').count() as i32;
                    if cfg_test_depth.is_some_and(|d| brace_depth <= d) {
                        cfg_test_depth = None;
                    }
                    continue;
                }

                let mut single_line_test_item = false;
                if cfg_test_depth.is_none() && pending_cfg_test {
                    if trimmed.is_empty() || trimmed.starts_with("#[") {
                        // wait for the annotated item
                    } else if trimmed.contains('{') {
                        cfg_test_depth = Some(brace_depth);
                        pending_cfg_test = false;
                    } else if trimmed.contains(';') || trimmed.ends_with(',') {
                        single_line_test_item = true;
                        pending_cfg_test = false;
                    }
                }

                let in_test = cfg_test_depth.is_some() || single_line_test_item;
                if !in_test {
                    if let Some(kind) = has_forbidden_call(&code) {
                        let rel = path.strip_prefix(&manifest_dir).unwrap_or(&path);
                        violations
                            .push(format!("{}:{lineno} uses {kind}: {trimmed}", rel.display()));
                    }
                }

                brace_depth += code.matches('{').count() as i32 - code.matches('}').count() as i32;
                if cfg_test_depth.is_some_and(|d| brace_depth <= d) {
                    cfg_test_depth = None;
                }
            }
        }

        assert!(
            violations.is_empty(),
            "Found forbidden production unwrap/expect calls:\n{}",
            violations.join("\n")
        );
    }
}
