//! Progress telemetry (strictly local): window samples, git commits, panel, and optional daily summary.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Timelike};
use chrono_tz::America::Sao_Paulo;
use chrono_tz::Tz;
use serde_json::{json, Value};

use crate::base::{self, arredondar, duracao, Mapa};
use crate::plataforma;
use crate::sessoes::{linha_do_historico, Item, Loja};

pub const DISTRACOES: [&str; 15] = [
    "whatsapp",
    "youtube",
    "instagram",
    " / x",
    "x.com",
    "twitter",
    "tiktok",
    "discord",
    "telegram",
    "netflix",
    "twitch",
    "reddit",
    "facebook",
    "prime video",
    "steam",
];
const MODELO_DO_AGENTE: &str = "claude-sonnet-5-5";
const ESFORCO_DO_AGENTE: &str = "high";

#[derive(Debug, Clone, PartialEq)]
pub struct Janela {
    pub classe: String,
    pub titulo: String,
}

/// Active window class and title on Linux/Hyprland (read-only); `None` on other platforms.
pub fn janela_ativa() -> Option<Janela> {
    #[cfg(target_os = "linux")]
    {
        base::which("hyprctl")?;
        let saida = base::rodar(&["hyprctl", "-j", "activewindow"], None, 2.0, None)?;
        let dados: Value = serde_json::from_str(&saida.out).ok()?;
        let dados = dados.as_object()?;
        let classe = match (
            base::texto(dados, "class"),
            base::texto(dados, "initialClass"),
        ) {
            ("", "") => "?",
            ("", inicial) => inicial,
            (classe, _) => classe,
        };
        Some(Janela {
            classe: classe.to_string(),
            titulo: base::texto(dados, "title").to_string(),
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

pub fn balde(janela: &Janela, termos: &[String], distracoes: &[String]) -> &'static str {
    let texto = format!("{} {}", janela.classe, janela.titulo).to_lowercase();
    if distracoes.iter().any(|t| texto.contains(t.as_str())) {
        "distracao"
    } else if termos
        .iter()
        .any(|t| !t.is_empty() && texto.contains(t.as_str()))
    {
        "projeto"
    } else {
        "outros"
    }
}

pub struct Amostras {
    caminho: PathBuf,
    apps: Mapa,
    baldes: Mapa,
    amostrado: i64,
}

fn soma(mapa: &mut Mapa, chave: &str, segundos: i64) {
    let atual = mapa.get(chave).and_then(base::inteiro).unwrap_or(0);
    mapa.insert(chave.to_string(), json!(atual + segundos));
}

impl Amostras {
    pub fn abrir(caminho: impl Into<PathBuf>) -> Self {
        let caminho = caminho.into();
        let lido = base::ler_json(&caminho);
        let parte =
            |chave: &str| -> Option<Mapa> { lido.as_ref()?.get(chave)?.as_object().cloned() };
        let amostrado = lido
            .as_ref()
            .and_then(|l| l.get("amostrado_s"))
            .and_then(base::inteiro);
        match (parte("apps"), parte("baldes"), amostrado) {
            (Some(apps), Some(baldes), Some(amostrado)) => Amostras {
                caminho,
                apps,
                baldes,
                amostrado,
            },
            _ => Amostras {
                caminho,
                apps: Mapa::new(),
                baldes: Mapa::new(),
                amostrado: 0,
            },
        }
    }

    pub fn somar(&mut self, janela: &Janela, balde: &str, segundos: f64) {
        let segundos = arredondar(segundos);
        soma(&mut self.apps, &janela.classe, segundos);
        soma(&mut self.baldes, balde, segundos);
        self.amostrado += segundos;
    }

    pub fn salvar(&self) {
        let dados =
            json!({"apps": self.apps, "baldes": self.baldes, "amostrado_s": self.amostrado});
        let _ = base::gravar_json(&self.caminho, &dados);
    }

    pub fn campos(&self) -> Mapa {
        let mut campos = Mapa::new();
        if self.amostrado == 0 {
            return campos;
        }
        let mut apps: Vec<(&String, i64)> = self
            .apps
            .iter()
            .map(|(nome, v)| (nome, base::inteiro(v).unwrap_or(0)))
            .collect();
        apps.sort_by_key(|(_, segundos)| -segundos);
        let apps: Mapa = apps
            .into_iter()
            .take(6)
            .map(|(nome, s)| (nome.clone(), json!(s)))
            .collect();
        let do_balde = |nome: &str| self.baldes.get(nome).and_then(base::inteiro).unwrap_or(0);
        campos.insert("apps".into(), Value::Object(apps));
        campos.insert("amostrado_s".into(), json!(self.amostrado));
        campos.insert("distracao_s".into(), json!(do_balde("distracao")));
        campos.insert("projeto_s".into(), json!(do_balde("projeto")));
        campos
    }
}

pub fn commits(pastas: &[PathBuf], inicio: f64, fim: f64) -> Vec<String> {
    let mut titulos: Vec<String> = Vec::new();
    for pasta in pastas {
        if !pasta.join(".git").exists() {
            continue;
        }
        let pasta_txt = pasta.to_string_lossy();
        let desde = format!("--since=@{} +0000", inicio as i64);
        let ate = format!("--until=@{} +0000", fim as i64);
        let args = [
            "git",
            "-C",
            pasta_txt.as_ref(),
            "log",
            "--all",
            "--no-merges",
            &desde,
            &ate,
            "--format=%s",
        ];
        let Some(saida) = base::rodar(&args, None, 5.0, None) else {
            continue;
        };
        for titulo in saida.out.lines() {
            if !titulo.is_empty() && !titulos.iter().any(|t| t == titulo) {
                titulos.push(titulo.to_string());
            }
        }
    }
    titulos
}

pub fn registros_de_agente() -> PathBuf {
    base::home().join(".claude").join("projects")
}

pub fn sessoes_de_agente(pastas: &[PathBuf], inicio: f64, fim: f64, registros: &Path) -> i64 {
    let marcas: Vec<String> = pastas
        .iter()
        .map(|p| p.to_string_lossy().replace(['/', '\\', '.', '_'], "-"))
        .collect();
    let Ok(lista) = std::fs::read_dir(registros) else {
        return 0;
    };
    let mut total = 0;
    for pasta in lista.flatten() {
        let nome = pasta.file_name().to_string_lossy().into_owned();
        if !pasta.path().is_dir() || !marcas.iter().any(|m| nome.starts_with(m.as_str())) {
            continue;
        }
        let Ok(conversas) = std::fs::read_dir(pasta.path()) else {
            continue;
        };
        for conversa in conversas.flatten() {
            if !conversa.file_name().to_string_lossy().ends_with(".jsonl") {
                continue;
            }
            if let Ok(meta) = conversa.metadata() {
                let mexida = plataforma::mtime_secs(&meta);
                if inicio <= mexida && mexida <= fim + 300.0 {
                    total += 1;
                }
            }
        }
    }
    total
}

pub fn evidencias(pastas: &[PathBuf], inicio: f64, fim: f64) -> Mapa {
    let mut campos = Mapa::new();
    if pastas.is_empty() {
        return campos;
    }
    let titulos = commits(pastas, inicio, fim);
    campos.insert("commits".into(), json!(titulos.len()));
    campos.insert(
        "commits_titulos".into(),
        json!(titulos.iter().take(5).collect::<Vec<_>>()),
    );
    campos.insert(
        "sessoes_agente".into(),
        json!(sessoes_de_agente(
            pastas,
            inicio,
            fim,
            &registros_de_agente()
        )),
    );
    campos
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Painel {
    pub hoje_s: i64,
    pub hoje_n: i64,
    pub semana_s: i64,
    pub semana_n: i64,
    pub planejado_s: i64,
    pub concluidas: i64,
    pub projetos: Vec<(String, i64)>,
    pub amostrado_s: i64,
    pub distracao_s: i64,
    pub commits: i64,
    pub resultados: Vec<(String, i64)>,
    pub horas: Vec<(u32, i64)>,
    pub sequencia: i64,
    pub melhor_hora: Option<u32>,
}

fn acumular<K: PartialEq>(lista: &mut Vec<(K, i64)>, chave: K, valor: i64) {
    match lista.iter_mut().find(|(c, _)| *c == chave) {
        Some((_, soma)) => *soma += valor,
        None => lista.push((chave, valor)),
    }
}

fn acumular_str(lista: &mut Vec<(String, i64)>, chave: &str, valor: i64) {
    match lista.iter_mut().find(|(c, _)| c == chave) {
        Some((_, soma)) => *soma += valor,
        None => lista.push((chave.to_string(), valor)),
    }
}

pub fn painel(itens: &[Item], quando: Option<DateTime<Tz>>) -> Painel {
    let hoje = quando.unwrap_or_else(base::agora_local).date_naive();
    let semana = hoje - Duration::days(6);
    let mut p = Painel::default();
    let mut dias: HashSet<NaiveDate> = HashSet::with_capacity(64);
    for item in itens {
        let dia = item.dia();
        dias.insert(dia);
        if dia == hoje {
            p.hoje_s += item.focado();
            p.hoje_n += 1;
        }
        if dia < semana {
            continue;
        }
        let focado = item.focado();
        p.semana_s += focado;
        p.semana_n += 1;
        p.planejado_s += item.planejado();
        p.concluidas += (item.texto("status") == "concluida") as i64;
        let projeto = item.texto("projeto");
        if !projeto.is_empty() {
            acumular_str(&mut p.projetos, projeto, focado);
        }
        p.amostrado_s += item.inteiro("amostrado_s");
        p.distracao_s += item.inteiro("distracao_s");
        p.commits += item.inteiro("commits");
        let resultado = item.texto("resultado");
        if !resultado.is_empty() {
            acumular_str(&mut p.resultados, resultado, 1);
        }
        acumular(&mut p.horas, item.inicio.hour(), focado);
    }
    p.projetos.sort_by_key(|(_, soma)| -soma);
    let mut dia = if dias.contains(&hoje) {
        hoje
    } else {
        hoje - Duration::days(1)
    };
    while dias.contains(&dia) {
        p.sequencia += 1;
        dia -= Duration::days(1);
    }
    let mut melhor: Option<(u32, i64)> = None;
    for (hora, soma) in &p.horas {
        if melhor.is_none_or(|(_, maior)| *soma > maior) {
            melhor = Some((*hora, *soma));
        }
    }
    p.melhor_hora = melhor.map(|(hora, _)| hora);
    p
}

pub fn caber(partes: &[String], separador: &str, largura: Option<usize>) -> String {
    let sep_len = separador.chars().count();
    let mut out = String::new();
    let mut used = 0usize;
    for (count, parte) in partes.iter().enumerate() {
        let part_len = parte.chars().count();
        let next_len = if count == 0 {
            part_len
        } else {
            used + sep_len + part_len
        };
        if let Some(lim) = largura {
            if count > 0 && next_len > lim {
                break;
            }
        }
        if count > 0 {
            out.push_str(separador);
        }
        out.push_str(parte);
        used = next_len;
    }
    out
}

pub fn linhas_do_painel(p: &Painel, largura: Option<usize>, com_projetos: bool) -> Vec<String> {
    let mut linhas = vec![format!(
        "Today {} in {} sessions · 7 days {} in {}",
        duracao(p.hoje_s as f64),
        p.hoje_n,
        duracao(p.semana_s as f64),
        p.semana_n
    )];
    if com_projetos && !p.projetos.is_empty() {
        let partes: Vec<String> = p
            .projetos
            .iter()
            .take(6)
            .map(|(nome, v)| format!("{nome} {}", duracao(*v as f64)))
            .collect();
        linhas.push(caber(&partes, "  ·  ", largura));
    }
    let mut fatos = Vec::new();
    if p.semana_n > 0 {
        fatos.push(format!("{}/{} completed", p.concluidas, p.semana_n));
    }
    if p.amostrado_s >= 300 {
        let parte = arredondar(100.0 * p.distracao_s as f64 / p.amostrado_s as f64);
        fatos.push(format!("{parte}% distraction"));
    }
    if p.commits > 0 {
        fatos.push(format!("{} commits", p.commits));
    }
    if let Some(hora) = p.melhor_hora {
        fatos.push(format!("peak at {hora}h"));
    }
    if p.sequencia > 1 {
        fatos.push(format!("{} day streak", p.sequencia));
    }
    if !fatos.is_empty() {
        linhas.push(caber(&fatos, " · ", largura));
    }
    let respondidas: i64 = p.resultados.iter().map(|(_, n)| n).sum();
    if respondidas > 0 {
        let sim = p
            .resultados
            .iter()
            .find(|(r, _)| r == "sim")
            .map_or(0, |(_, n)| *n);
        linhas.push(format!(
            "Finished planned goal in {sim} of {respondidas} rated"
        ));
    }
    linhas
}

pub fn marcas_da_linha(item: &Item) -> String {
    let mut marcas = Vec::new();
    match item.texto("resultado") {
        "" => {}
        "sim" => marcas.push("●".to_string()),
        "parte" => marcas.push("◑".to_string()),
        "nao" => marcas.push("○".to_string()),
        _ => {}
    }
    if item.inteiro("commits") > 0 {
        marcas.push(format!("{}c", item.inteiro("commits")));
    }
    let (amostrado, distracao) = (item.inteiro("amostrado_s"), item.inteiro("distracao_s"));
    if amostrado >= 120 && distracao as f64 / amostrado as f64 >= 0.1 {
        let parte = arredondar(100.0 * distracao as f64 / amostrado as f64);
        marcas.push(format!("{parte}% off"));
    }
    marcas.join(" ")
}

pub fn imprimir_painel(loja: &Loja, itens: &[Item]) {
    for linha in linhas_do_painel(&painel(itens, None), None, false) {
        println!("{linha}");
    }
    if let Some((dia, texto)) = ultimo_resumo(loja) {
        println!("\nSummary for {dia}:\n{texto}");
    }
}

pub fn imprimir_historico(loja: &Loja, limite: usize) {
    let itens = loja.historico();
    imprimir_painel(loja, &itens);
    if itens.is_empty() {
        println!("No sessions recorded yet.");
    } else {
        println!();
    }
    for item in itens.iter().take(limite) {
        let (quando, marca, quanto) = linha_do_historico(item);
        let marcas = marcas_da_linha(item);
        let motivo = match item.texto("motivo") {
            "" => "No goal",
            motivo => motivo,
        };
        println!("{quando}  {marca} {quanto:>11}  {marcas:<12} {motivo}");
    }
}

pub fn pasta_dos_resumos(loja: &Loja) -> PathBuf {
    loja.raiz.join("resumos")
}

pub fn ultimo_resumo(loja: &Loja) -> Option<(String, String)> {
    let mut dias: Vec<String> = std::fs::read_dir(pasta_dos_resumos(loja))
        .ok()?
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter_map(|n| n.strip_suffix(".md").map(String::from))
        .filter(|n| NaiveDate::parse_from_str(n, "%Y-%m-%d").is_ok() && n.len() == 10)
        .collect();
    dias.sort();
    let dia = dias.pop()?;
    let texto = std::fs::read_to_string(pasta_dos_resumos(loja).join(format!("{dia}.md"))).ok()?;
    Some((dia, texto.trim().to_string()))
}

pub fn resumo_devido(loja: &Loja, quando: DateTime<Tz>) -> Option<NaiveDate> {
    let itens = loja.historico();
    let hoje = quando.date_naive();
    let mut candidatos = Vec::new();
    if quando.hour() >= 18 {
        candidatos.push(hoje);
    }
    candidatos.push(hoje - Duration::days(1));
    candidatos.into_iter().find(|dia| {
        let pasta = pasta_dos_resumos(loja);
        let tentativas = std::fs::read_to_string(pasta.join(format!("{dia}.tentativas")))
            .map(|t| t.lines().count())
            .unwrap_or(0);
        !pasta.join(format!("{dia}.md")).exists()
            && tentativas < 2
            && itens.iter().any(|item| item.dia() == *dia)
    })
}

pub fn pedido_do_resumo(loja: &Loja, dia: NaiveDate) -> String {
    let itens = loja.historico();
    let chaves = [
        "inicio",
        "projeto",
        "motivo",
        "planejado_s",
        "focado_s",
        "status",
        "resultado",
        "amostrado_s",
        "distracao_s",
        "apps",
        "commits",
        "commits_titulos",
        "sessoes_agente",
    ];
    let mut sprints = Vec::new();
    for item in itens.iter().rev() {
        if item.dia() < dia - Duration::days(6) || item.dia() > dia {
            continue;
        }
        let mut linha = Mapa::new();
        for chave in chaves {
            match item.d.get(chave) {
                None | Some(Value::Null) => {}
                Some(Value::String(s)) if s.is_empty() => {}
                Some(Value::Array(a)) if a.is_empty() => {}
                Some(Value::Object(o)) if o.is_empty() => {}
                Some(valor) => {
                    linha.insert(chave.into(), valor.clone());
                }
            }
        }
        sprints.push(base::json_linha(&Value::Object(linha)));
    }
    let fim_do_dia = dia
        .and_hms_opt(23, 59, 59)
        .and_then(|dt| Sao_Paulo.from_local_datetime(&dt).earliest());
    let p = painel(&itens, fim_do_dia);
    let pares = |lista: &[(String, i64)]| -> Value {
        Value::Array(lista.iter().map(|(n, v)| json!([n, v])).collect())
    };
    let resultados: Mapa = p
        .resultados
        .iter()
        .map(|(r, n)| (r.clone(), json!(n)))
        .collect();
    let numeros = json!({
        "hoje_s": p.hoje_s, "hoje_n": p.hoje_n, "semana_s": p.semana_s, "semana_n": p.semana_n,
        "planejado_s": p.planejado_s, "concluidas": p.concluidas, "projetos": pares(&p.projetos),
        "amostrado_s": p.amostrado_s, "distracao_s": p.distracao_s, "commits": p.commits,
        "resultados": resultados, "sequencia": p.sequencia, "melhor_hora": p.melhor_hora,
    });
    format!(
        "Analyze Foco focus sprints for {:04}-{:02}-{:02} and the preceding 6 days.\n\
         Write a concise plain-text summary (no markdown, max 5 lines of <= 90 chars) \
         covering where focus time went, planned vs focused time, distraction share if present, \
         what commits shipped, and finish with ONE concrete suggestion starting with \"Suggestion:\".\n\n\
         7-DAY PANEL:\n{}\n\nSPRINTS:\n{}\n",
        dia.year(),
        dia.month(),
        dia.day(),
        base::json_linha(&numeros),
        sprints.join("\n")
    )
}

pub fn escrever_resumo(
    loja: &Loja,
    quando: Option<DateTime<Tz>>,
    agente: &mut dyn FnMut(&str, &Path) -> String,
) -> String {
    if !matches!(loja.ativo(false), Ok(None)) {
        return "sprint in progress: summary deferred".into();
    }
    let quando = quando.unwrap_or_else(base::agora_local);
    let Some(dia) = resumo_devido(loja, quando) else {
        return "nothing to summarize now".into();
    };
    let pasta = pasta_dos_resumos(loja);
    let _ = std::fs::create_dir_all(&pasta);
    if let Ok(mut arquivo) = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(pasta.join(format!("{dia}.tentativas")))
    {
        let _ = writeln!(arquivo, "{}", base::agora() as i64);
    }
    let texto = agente(&pedido_do_resumo(loja, dia), &pasta);
    let linhas: Vec<&str> = texto
        .trim()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(str::trim_end)
        .take(6)
        .collect();
    if linhas.is_empty() {
        return format!("agent did not reply for {dia}");
    }
    let _ = std::fs::write(pasta.join(format!("{dia}.md")), linhas.join("\n") + "\n");
    format!("summary for {dia} written")
}

pub fn rodar_agente(pedido: &str, pasta: &Path) -> String {
    let env = |nome: &str| std::env::var(nome).ok().filter(|v| !v.is_empty());
    let Some(binario) = env("FOCO_AGENTE")
        .map(PathBuf::from)
        .or_else(|| base::which("claude"))
    else {
        return String::new();
    };
    let modelo = env("FOCO_AGENTE_MODELO").unwrap_or_else(|| MODELO_DO_AGENTE.into());
    let esforco = env("FOCO_AGENTE_ESFORCO").unwrap_or_else(|| ESFORCO_DO_AGENTE.into());
    chamar_agente(&binario, &modelo, &esforco, pedido, pasta)
}

fn chamar_agente(
    binario: &Path,
    modelo: &str,
    esforco: &str,
    pedido: &str,
    pasta: &Path,
) -> String {
    let binario = binario.to_string_lossy().into_owned();
    let comando = [
        binario.as_str(),
        "-p",
        "--tools",
        "",
        "--strict-mcp-config",
        "--setting-sources",
        "",
        "--no-session-persistence",
        "--disable-slash-commands",
        "--model",
        modelo,
        "--effort",
        esforco,
    ];
    match base::rodar(&comando, Some(pedido), 240.0, Some(pasta)) {
        Some(saida) if saida.codigo == Some(0) => saida.out,
        Some(saida) => {
            let cauda: String = saida
                .err
                .chars()
                .rev()
                .take(2000)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            let _ = std::fs::write(pasta.join("erro.log"), cauda + "\n");
            String::new()
        }
        None => {
            let _ = std::fs::write(pasta.join("erro.log"), "agent timed out after 240s\n");
            String::new()
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::base::pasta_de_teste;

    fn janela(classe: &str, titulo: &str) -> Janela {
        Janela {
            classe: classe.into(),
            titulo: titulo.into(),
        }
    }

    #[test]
    fn distracao_vence_depois_projeto_depois_outros() {
        let termos = vec!["alpha".to_string(), "alpha-core".to_string()];
        let padrao = DISTRACOES.map(String::from).to_vec();
        assert_eq!(
            balde(
                &janela("browser", "YouTube - Alpha video"),
                &termos,
                &padrao
            ),
            "distracao"
        );
        assert_eq!(
            balde(
                &janela("foot", "nvim ~/Projects/Alpha/src"),
                &termos,
                &padrao
            ),
            "projeto"
        );
        assert_eq!(
            balde(&janela("files", "Downloads"), &termos, &padrao),
            "outros"
        );
    }

    #[test]
    fn amostras_guardam_so_classe_e_segundos() {
        let caminho = pasta_de_teste("amostras").join("a.amostras");
        let mut primeira = Amostras::abrir(&caminho);
        primeira.somar(&janela("foot", "secret title"), "projeto", 20.0);
        primeira.somar(&janela("browser", "WhatsApp"), "distracao", 20.0);
        primeira.salvar();
        let cru = std::fs::read_to_string(&caminho).unwrap();
        assert!(!cru.contains("secret"));
    }

    #[test]
    fn painel_e_marcas_funcionam() {
        let loja = Loja::em(pasta_de_teste("painel"));
        let linha = json!({
            "id": "a", "projeto": "Alpha", "motivo": "Ship", "planejado_s": 1500,
            "focado_s": 1500, "status": "concluida", "inicio": "2026-11-13T09:00:00-03:00",
            "amostrado_s": 1400, "distracao_s": 140, "commits": 2, "resultado": "sim"
        });
        std::fs::write(loja.historico_caminho(), format!("{linha}\n")).unwrap();
        let quando = base::de_iso("2026-11-13T20:00:00-03:00").unwrap();
        let itens = loja.historico();
        let p = painel(&itens, Some(quando));
        assert_eq!((p.hoje_s, p.hoje_n, p.commits), (1500, 1, 2));
        assert_eq!(marcas_da_linha(&itens[0]), "● 2c 10% off");
    }
}
