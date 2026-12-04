//! Foco — terminal focus sprints, adaptive 9-criterion Weight Engine, Taste Curator, and AI DJ.
//!
//! Copyright (C) 2026 Lucas Oliveira. Licensed under GNU AGPL-3.0-only.

mod app;
mod atualizar;
mod base;
mod curador;
mod dados;
mod dj;
mod i18n;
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
