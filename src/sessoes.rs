//! Sprint state on disk: active session, history, attachments, preferences, and status signal.
//!
//! Preserves 100% compatibility with the Personal Layer formats (`sessoes/<id>.json`,
//! `historico.jsonl`, `anexos.jsonl`, `agora.json`, `preferencias.json`,
//! `musicas-aprovadas.json`, `musicas-excluidas.json`, `ordem-musicas.json`).

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, Duration, NaiveDate};
use chrono_tz::Tz;
use serde_json::{json, Value};

use crate::base::{self, agora, arredondar, hhmm, iso, numero, texto, Erro, Mapa, Res};
use crate::plataforma::{self, FileLock};

/// Interruptions shorter than this are not recorded in history.
pub const MIN_REGISTRO: f64 = 30.0;
/// Silence threshold beyond which the computer is assumed to have slept.
pub const SILENCIO: f64 = 45.0;
#[cfg(target_os = "linux")]
const SOM_FIM: &str = "/usr/share/sounds/freedesktop/stereo/complete.oga";

fn parse_minutos_str(valor: &str) -> Option<i64> {
    let s = valor.trim();
    if s.is_empty() || !s.is_ascii() {
        return None;
    }
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == 0 {
        return None;
    }
    let first: i64 = s[..i].parse().ok()?;
    let rest = s[i..].trim_start();
    if rest.is_empty() || rest.eq_ignore_ascii_case("m") || rest.eq_ignore_ascii_case("min") {
        return Some(first);
    }
    let after_h = rest.strip_prefix('h').or_else(|| rest.strip_prefix('H'))?;
    let after_h = after_h.trim_start();
    let base_mins = first.checked_mul(60)?;
    if after_h.is_empty() {
        return Some(base_mins);
    }
    let m_bytes = after_h.as_bytes();
    let mut j = 0;
    while j < m_bytes.len() && m_bytes[j].is_ascii_digit() {
        j += 1;
    }
    if j == 0 {
        return None;
    }
    let extra: i64 = after_h[..j].parse().ok()?;
    let tail = after_h[j..].trim_start();
    if tail.is_empty() || tail.eq_ignore_ascii_case("m") || tail.eq_ignore_ascii_case("min") {
        base_mins.checked_add(extra)
    } else {
        None
    }
}

/// Parses free minutes or hours: 60, 60m, 1h, 1h30, 1h30m.
pub fn ler_minutos(valor: &str) -> Res<i64> {
    match parse_minutos_str(valor) {
        Some(m) if (1..=1440).contains(&m) => Ok(m),
        _ => Err(Erro::valor("Use 1 to 1440 min: 60, 1h, or 1h30.")),
    }
}

/// Side effects outside state dir (watcher, DND, finish notification).
/// Disabled automatically when running against an isolated `FOCO_STATE_DIR` or test dir.
pub fn efeitos(raiz_propria: bool) -> BTreeSet<String> {
    if let Ok(escolha) = std::env::var("FOCO_EFEITOS") {
        return escolha
            .split(',')
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(String::from)
            .collect();
    }
    if raiz_propria || std::env::var_os("FOCO_STATE_DIR").is_some_and(|v| !v.is_empty()) {
        return BTreeSet::new();
    }
    ["vigia", "dnd", "aviso"].map(String::from).into()
}

/// Remaining seconds: derived from deadline while running, or stored remainder when paused.
pub fn restante(dados: &Mapa, quando: f64) -> f64 {
    if texto(dados, "estado") == "running" {
        (numero(dados, "prazo").unwrap_or(0.0) - quando).max(0.0)
    } else {
        numero(dados, "restante").unwrap_or(0.0).max(0.0)
    }
}

fn versao(dados: &Mapa) -> i64 {
    dados.get("versao").and_then(base::inteiro).unwrap_or(1)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub d: Mapa,
    pub inicio: DateTime<Tz>,
}

impl Item {
    pub fn id(&self) -> &str {
        texto(&self.d, "id")
    }
    pub fn focado(&self) -> i64 {
        self.inteiro("focado_s")
    }
    pub fn planejado(&self) -> i64 {
        self.inteiro("planejado_s")
    }
    pub fn inteiro(&self, chave: &str) -> i64 {
        self.d.get(chave).and_then(base::inteiro).unwrap_or(0)
    }
    pub fn texto(&self, chave: &str) -> &str {
        texto(&self.d, chave)
    }
    pub fn dia(&self) -> NaiveDate {
        self.inicio.date_naive()
    }
}

/// Cross-platform advisory lock guard.
pub struct Trava(pub FileLock);

impl Trava {
    pub fn fd(&self) -> i32 {
        self.0.fd()
    }
}

type Visto = (String, (i64, i64, u64), Option<Mapa>);

pub struct Loja {
    pub raiz: PathBuf,
    pub sessoes: PathBuf,
    pub efeitos: BTreeSet<String>,
    visto: RefCell<Option<Visto>>,
    pub vigias_pedidos: Cell<u32>,
    pub avisos: Cell<u32>,
}

impl Loja {
    pub fn padrao() -> Self {
        Self::montar(base::pasta_de_estado(), false)
    }

    pub fn em(raiz: impl Into<PathBuf>) -> Self {
        Self::montar(raiz.into(), true)
    }

    fn montar(raiz: PathBuf, propria: bool) -> Self {
        Loja {
            sessoes: raiz.join("sessoes"),
            raiz,
            efeitos: efeitos(propria),
            visto: RefCell::new(None),
            vigias_pedidos: Cell::new(0),
            avisos: Cell::new(0),
        }
    }

    pub fn historico_caminho(&self) -> PathBuf {
        self.raiz.join("historico.jsonl")
    }
    pub fn anexos_caminho(&self) -> PathBuf {
        self.raiz.join("anexos.jsonl")
    }
    pub fn agora_caminho(&self) -> PathBuf {
        self.raiz.join("agora.json")
    }
    pub fn prefs_caminho(&self) -> PathBuf {
        self.raiz.join("preferencias.json")
    }
    fn excluidas_caminho(&self) -> PathBuf {
        self.raiz.join("musicas-excluidas.json")
    }
    fn aprovadas_caminho(&self) -> PathBuf {
        self.raiz.join("musicas-aprovadas.json")
    }
    fn ordem_caminho(&self) -> PathBuf {
        self.raiz.join("ordem-musicas.json")
    }

    // ------------------------------------------------------------ locks

    fn mutex(&self) -> std::io::Result<Trava> {
        Ok(Trava(plataforma::lock_blocking(
            &self.sessoes.join(".trava"),
        )?))
    }

    pub fn segurar(&self, nome: &str) -> Option<Trava> {
        plataforma::try_lock(&self.sessoes.join(nome)).map(Trava)
    }

    pub fn viva(&self, nome: &str) -> bool {
        plataforma::is_locked(&self.sessoes.join(nome))
    }

    pub fn dono_do_audio(&self, sid: &str) -> Option<Trava> {
        self.segurar(&format!("{sid}.lock"))
    }

    // ------------------------------------------------------------ reading

    fn caminho(&self, sid: &str) -> PathBuf {
        self.sessoes.join(format!("{sid}.json"))
    }

    pub fn ler(&self, sid: &str) -> Option<Mapa> {
        let Value::Object(mut dados) = base::ler_json(&self.caminho(sid))? else {
            return None;
        };
        let total = dados.get("total").and_then(numero_solto)?;
        dados.insert("total".into(), json!(total));
        let resto = match dados.get("restante") {
            None => 0.0,
            Some(valor) => numero_solto(valor)?,
        };
        dados.insert("restante".into(), json!(resto));
        if texto(&dados, "estado") == "running" && versao(&dados) >= 2 {
            let prazo = dados.get("prazo").and_then(numero_solto)?;
            dados.insert("prazo".into(), json!(prazo));
        }
        if !dados.get("id").is_some_and(Value::is_string) {
            dados.insert("id".into(), json!(sid));
        }
        Some(dados)
    }

    pub fn espiar(&self, sid: &str) -> Option<Mapa> {
        let Ok(meta) = std::fs::metadata(self.caminho(sid)) else {
            self.visto.replace(None);
            return None;
        };
        let carimbo = plataforma::file_stamp(&meta);
        if let Some((visto, marca, dados)) = &*self.visto.borrow() {
            if visto == sid && *marca == carimbo {
                return dados.clone();
            }
        }
        let dados = self.ler(sid);
        self.visto
            .replace(Some((sid.to_string(), carimbo, dados.clone())));
        dados
    }

    fn gravar(&self, dados: &mut Mapa) -> std::io::Result<()> {
        dados.insert("salvo_em".into(), json!(agora()));
        let sid = texto(dados, "id").to_string();
        base::gravar_json(&self.caminho(&sid), &Value::Object(dados.clone()))
    }

    fn ids(&self) -> Vec<String> {
        let Ok(pasta) = std::fs::read_dir(&self.sessoes) else {
            return Vec::new();
        };
        let mut ids: Vec<String> = pasta
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| !n.starts_with('.'))
            .filter_map(|n| n.strip_suffix(".json").map(String::from))
            .collect();
        ids.sort();
        ids
    }

    pub fn ativo(&self, recuperar: bool) -> Res<Option<Mapa>> {
        let mut achados = Vec::new();
        for sid in self.ids() {
            let Some(mut dados) = self.ler(&sid) else {
                continue;
            };
            if versao(&dados) < 2 {
                if self.viva(&format!("{sid}.lock")) {
                    continue;
                }
                match self.migrar(&sid)? {
                    Some(migrado) => dados = migrado,
                    None => continue,
                }
            }
            achados.push(dados);
        }
        if achados.is_empty() {
            return Ok(None);
        }
        achados.sort_by(|a, b| {
            let (a, b) = (numero(a, "inicio"), numero(b, "inicio"));
            b.unwrap_or(0.0).total_cmp(&a.unwrap_or(0.0))
        });
        for extra in &achados[1..] {
            self.encerrar(texto(extra, "id"), "interrompida", None)?;
        }
        let primeiro = achados.swap_remove(0);
        if recuperar {
            self.recuperar(primeiro)
        } else {
            Ok(Some(primeiro))
        }
    }

    fn migrar(&self, sid: &str) -> Res<Option<Mapa>> {
        let _trava = self.mutex()?;
        let Some(mut dados) = self.ler(sid) else {
            return Ok(None);
        };
        let salvo = numero(&dados, "salvo_em").unwrap_or_else(agora);
        dados.insert("versao".into(), json!(2));
        dados.insert("estado".into(), json!("paused"));
        dados.insert("prazo".into(), Value::Null);
        dados.insert("pausado_em".into(), json!(salvo));
        dados.insert("pausa_motivo".into(), json!("closed before finish"));
        self.gravar(&mut dados)?;
        Ok(Some(dados))
    }

    fn recuperar(&self, dados: Mapa) -> Res<Option<Mapa>> {
        let sid = texto(&dados, "id").to_string();
        if texto(&dados, "estado") != "running" || self.viva(&format!("{sid}.vigia")) {
            return Ok(Some(dados));
        }
        let mut visto = numero(&dados, "salvo_em").unwrap_or(0.0);
        if let Ok(meta) = std::fs::metadata(self.sessoes.join(format!("{sid}.vigia"))) {
            visto = visto.max(plataforma::mtime_secs(&meta));
        }
        let prazo = numero(&dados, "prazo").unwrap_or(0.0);
        let quando = agora();
        if quando - visto <= SILENCIO {
            if quando - visto > 3.0 {
                self.lancar_vigia(&sid);
            }
            return Ok(Some(dados));
        }
        if prazo <= visto + SILENCIO {
            self.encerrar(&sid, "concluida", Some(prazo))?;
            return Ok(None);
        }
        self.pausar(
            &sid,
            Some(visto),
            &format!("system slept or powered off at {}", hhmm(visto)),
        )
    }

    // ------------------------------------------------------------ mutations

    pub fn iniciar(&self, projeto: &str, motivo: &str, total: f64, extra: Mapa) -> Res<Mapa> {
        let dados = {
            let _trava = self.mutex()?;
            for sid in self.ids() {
                if let Some(antigo) = self.ler(&sid) {
                    if !(versao(&antigo) < 2 && self.viva(&format!("{sid}.lock"))) {
                        self.fechar(&antigo, "interrompida", agora())?;
                    }
                }
            }
            self.novo(projeto, motivo, total, extra)?
        };
        self.sinalizar();
        self.silenciar(true);
        self.lancar_vigia(texto(&dados, "id"));
        Ok(dados)
    }

    fn novo(&self, projeto: &str, motivo: &str, total: f64, extra: Mapa) -> Res<Mapa> {
        let quando = agora();
        let sorte = plataforma::random_bytes::<2>();
        let sid = format!(
            "{}{:02x}{:02x}",
            base::local(quando).format("%Y%m%d-%H%M%S-"),
            sorte[0],
            sorte[1]
        );
        let mut dados = extra;
        for (chave, valor) in [
            ("id", json!(sid)),
            ("versao", json!(2)),
            ("projeto", json!(projeto)),
            ("motivo", json!(motivo)),
            ("total", json!(total)),
            ("estado", json!("running")),
            ("prazo", json!(quando + total)),
            ("restante", json!(total)),
            ("inicio", json!(quando)),
        ] {
            dados.insert(chave.into(), valor);
        }
        self.gravar(&mut dados)?;
        Ok(dados)
    }

    pub fn estender(&self, minutos: &str, sid: Option<&str>) -> Res<Mapa> {
        let segundos = (ler_minutos(minutos)? * 60) as f64;
        let dados = {
            let _trava = self.mutex()?;
            let ativos: Vec<Mapa> = self.ids().iter().filter_map(|s| self.ler(s)).collect();
            let mut dados = match sid {
                Some(sid) => ativos.iter().find(|d| texto(d, "id") == sid).cloned(),
                None => ativos.first().cloned(),
            };
            if !ativos.is_empty() && dados.is_none() {
                return Err(Erro::valor("Another sprint is running. Open it to extend."));
            }
            if dados.as_ref().is_some_and(|d| versao(d) < 2) {
                return Err(Erro::valor("Reopen Foco before extending this sprint."));
            }
            let quando = agora();
            let mut alvo = sid.map(String::from);
            if let Some(d) = &dados {
                let prazo = numero(d, "prazo").unwrap_or(0.0);
                if texto(d, "estado") == "running" && prazo <= quando {
                    alvo = Some(texto(d, "id").to_string());
                    self.fechar(d, "concluida", prazo)?;
                    dados = None;
                }
            }
            match dados {
                Some(mut d) => {
                    let total = numero(&d, "total").unwrap_or(0.0) + segundos;
                    let resto = restante(&d, quando) + segundos;
                    d.insert("total".into(), json!(total));
                    d.insert("restante".into(), json!(resto));
                    if texto(&d, "estado") == "running" {
                        let prazo = numero(&d, "prazo").unwrap_or(quando) + segundos;
                        d.insert("prazo".into(), json!(prazo));
                    }
                    self.gravar(&mut d)?;
                    d
                }
                None => {
                    let historico = self.historico();
                    let ultimo = match &alvo {
                        Some(alvo) => historico.iter().find(|i| i.id() == alvo),
                        None => historico.first(),
                    };
                    let Some(ultimo) = ultimo else {
                        return Err(Erro::valor("No sprint to extend yet."));
                    };
                    let prefs = self.prefs();
                    let mut campos = Mapa::new();
                    campos.insert("continuacao_de".into(), json!(ultimo.id()));
                    for chave in [
                        "musica",
                        "musica_index",
                        "from_link",
                        "volume",
                        "musica_posicao",
                    ] {
                        let valor = ultimo.d.get(chave).or_else(|| prefs.get(chave));
                        campos.insert(chave.into(), valor.cloned().unwrap_or(Value::Null));
                    }
                    self.novo(
                        ultimo.texto("projeto"),
                        ultimo.texto("motivo"),
                        segundos,
                        campos,
                    )?
                }
            }
        };
        self.sinalizar();
        if texto(&dados, "estado") == "running" {
            self.silenciar(true);
            self.lancar_vigia(texto(&dados, "id"));
        }
        Ok(dados)
    }

    pub fn pausar(&self, sid: &str, em: Option<f64>, motivo: &str) -> Res<Option<Mapa>> {
        let dados = {
            let _trava = self.mutex()?;
            let Some(mut dados) = self.ler(sid) else {
                return Ok(None);
            };
            if texto(&dados, "estado") != "running" {
                return Ok(Some(dados));
            }
            let em = em.unwrap_or_else(agora);
            let resto = (numero(&dados, "prazo").unwrap_or(em) - em).max(0.0);
            dados.insert("estado".into(), json!("paused"));
            dados.insert("restante".into(), json!(resto));
            dados.insert("prazo".into(), Value::Null);
            dados.insert("pausado_em".into(), json!(em));
            dados.insert("pausa_motivo".into(), json!(motivo));
            self.gravar(&mut dados)?;
            dados
        };
        self.sinalizar();
        self.silenciar(false);
        Ok(Some(dados))
    }

    pub fn continuar(&self, sid: &str) -> Res<Option<Mapa>> {
        let dados = {
            let _trava = self.mutex()?;
            let Some(mut dados) = self.ler(sid) else {
                return Ok(None);
            };
            if texto(&dados, "estado") != "paused" {
                return Ok(Some(dados));
            }
            let resto = numero(&dados, "restante").unwrap_or(0.0);
            dados.insert("estado".into(), json!("running"));
            dados.insert("prazo".into(), json!(agora() + resto));
            dados.insert("pausado_em".into(), Value::Null);
            dados.insert("pausa_motivo".into(), json!(""));
            self.gravar(&mut dados)?;
            dados
        };
        self.sinalizar();
        self.silenciar(true);
        self.lancar_vigia(sid);
        Ok(Some(dados))
    }

    pub fn atualizar(&self, sid: &str, campos: &Mapa) -> Res<Option<Mapa>> {
        let _trava = self.mutex()?;
        let Some(mut dados) = self.ler(sid) else {
            return Ok(None);
        };
        for (chave, valor) in campos {
            dados.insert(chave.clone(), valor.clone());
        }
        self.gravar(&mut dados)?;
        Ok(Some(dados))
    }

    pub fn encerrar(&self, sid: &str, status: &str, em: Option<f64>) -> Res<Option<Mapa>> {
        let linha = {
            let _trava = self.mutex()?;
            let Some(dados) = self.ler(sid) else {
                return Ok(None);
            };
            if status == "concluida" {
                if let Some(em) = em {
                    let prazo = numero(&dados, "prazo");
                    if texto(&dados, "estado") != "running" || prazo != Some(em) {
                        return Ok(None);
                    }
                }
            }
            self.fechar(&dados, status, em.unwrap_or_else(agora))?
        };
        self.sinalizar();
        self.silenciar(false);
        Ok(Some(linha))
    }

    fn fechar(&self, dados: &Mapa, status: &str, em: f64) -> Res<Mapa> {
        let total = numero(dados, "total").unwrap_or(0.0);
        let focado = if status == "concluida" {
            total
        } else {
            total - restante(dados, em)
        };
        let linha = self.registrar(dados, status, focado, em)?;
        let sid = texto(dados, "id");
        for sufixo in [".json", ".lock"] {
            let _ = std::fs::remove_file(self.sessoes.join(format!("{sid}{sufixo}")));
        }
        if !self.viva(&format!("{sid}.vigia")) {
            self.varrer(sid);
        }
        Ok(linha)
    }

    pub fn varrer(&self, sid: &str) {
        for sufixo in [".vigia", ".amostras"] {
            let _ = std::fs::remove_file(self.sessoes.join(format!("{sid}{sufixo}")));
        }
    }

    fn registrar(&self, dados: &Mapa, status: &str, focado: f64, fim: f64) -> Res<Mapa> {
        let total = numero(dados, "total").unwrap_or(0.0);
        let focado = focado.clamp(0.0, total.max(0.0));
        let mut linha = Mapa::new();
        linha.insert("id".into(), json!(texto(dados, "id")));
        linha.insert(
            "projeto".into(),
            dados.get("projeto").cloned().unwrap_or(json!("")),
        );
        linha.insert("motivo".into(), json!(texto(dados, "motivo")));
        linha.insert("planejado_s".into(), json!(arredondar(total)));
        linha.insert("focado_s".into(), json!(arredondar(focado)));
        linha.insert("status".into(), json!(status));
        linha.insert(
            "inicio".into(),
            json!(iso(numero(dados, "inicio").unwrap_or(fim))),
        );
        linha.insert("fim".into(), json!(iso(fim)));
        linha.insert("musica".into(), json!(texto(dados, "musica")));
        let mut gravada = linha.clone();
        linha.insert("gravado".into(), json!(true));
        for chave in [
            "continuacao_de",
            "musica_index",
            "from_link",
            "musica_posicao",
            "volume",
        ] {
            if let Some(valor) = dados.get(chave) {
                linha.insert(chave.into(), valor.clone());
                gravada.insert(chave.into(), valor.clone());
            }
        }
        if status != "concluida" && focado < MIN_REGISTRO {
            linha.insert("gravado".into(), json!(false));
            return Ok(linha);
        }
        std::fs::create_dir_all(&self.raiz)?;
        let mut arquivo = OpenOptions::new()
            .append(true)
            .create(true)
            .open(self.historico_caminho())?;
        arquivo.write_all((base::json_linha(&Value::Object(gravada)) + "\n").as_bytes())?;
        Ok(linha)
    }

    // ------------------------------------------------------------ effects

    pub fn lancar_vigia(&self, sid: &str) {
        self.vigias_pedidos.set(self.vigias_pedidos.get() + 1);
        if !self.efeitos.contains("vigia") || self.viva(&format!("{sid}.vigia")) {
            return;
        }
        let proprio = base::proprio().to_string_lossy().into_owned();
        let comando = [proprio.as_str(), "vigia", sid];
        #[cfg(target_os = "linux")]
        if base::which("systemd-run").is_some() {
            let unidade = format!("foco-vigia-{sid}");
            let mut args: Vec<String> = ["systemd-run", "--user", "--collect", "--quiet"]
                .map(String::from)
                .to_vec();
            args.push(format!("--unit={unidade}"));
            for nome in [
                "FOCO_STATE_DIR",
                "FOCO_CONFIG_DIR",
                "FOCO_EFEITOS",
                "HYPRLAND_INSTANCE_SIGNATURE",
                "WAYLAND_DISPLAY",
                "DISPLAY",
            ] {
                if let Ok(valor) = std::env::var(nome) {
                    if !valor.is_empty() {
                        args.push(format!("--setenv={nome}={valor}"));
                    }
                }
            }
            args.extend(comando.iter().map(|s| s.to_string()));
            if let Some(saida) = base::rodar(&args, None, 5.0, None) {
                if saida.codigo == Some(0) {
                    return;
                }
                let ativa = base::rodar(
                    &["systemctl", "--user", "is-active", "--quiet", &unidade],
                    None,
                    5.0,
                    None,
                );
                if ativa.is_some_and(|s| s.codigo == Some(0)) {
                    return;
                }
            }
        }
        base::soltar(&comando, true);
    }

    pub fn silenciar(&self, ligar: bool) {
        #[cfg(target_os = "linux")]
        {
            let quer = self
                .prefs()
                .get("silenciar")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            if !self.efeitos.contains("dnd") || !quer || base::which("omarchy-shell").is_none() {
                return;
            }
            let marca = self.raiz.join("dnd-ligado-pelo-foco");
            if ligar && !marca.exists() {
                let estado =
                    base::rodar_quieto(&["omarchy-shell", "notifications", "dndState"], 2.0);
                if estado.trim() != "off" {
                    return;
                }
                base::rodar_quieto(&["omarchy-shell", "notifications", "setDnd", "on"], 2.0);
                let _ = std::fs::File::create(&marca);
            } else if !ligar && marca.exists() {
                base::rodar_quieto(&["omarchy-shell", "notifications", "setDnd", "off"], 2.0);
                let _ = std::fs::remove_file(&marca);
            } else {
                return;
            }
            base::rodar_quieto(
                &["omarchy-shell", "-q", "omarchy.indicators", "refresh"],
                2.0,
            );
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = ligar;
        }
    }

    pub fn anunciar(&self, linha: &Mapa) {
        self.avisos.set(self.avisos.get() + 1);
        if !self.efeitos.contains("aviso") {
            return;
        }
        let motivo = match texto(linha, "motivo") {
            "" => "Focus sprint completed.",
            motivo => motivo,
        };
        #[cfg(target_os = "linux")]
        {
            if base::which("notify-send").is_some() {
                base::soltar(
                    &["notify-send", "-a", "Foco", "Sprint completed", motivo],
                    false,
                );
            }
            let tocador = base::which("pw-play").or_else(|| base::which("paplay"));
            if let Some(tocador) = tocador {
                if Path::new(SOM_FIM).exists() {
                    base::soltar(&[tocador.to_string_lossy().as_ref(), SOM_FIM], true);
                }
            }
        }
        #[cfg(target_os = "macos")]
        {
            if base::which("osascript").is_some() {
                let escaped = motivo.replace('"', "\\\"");
                let script = format!(
                    "display notification \"{escaped}\" with title \"Foco\" subtitle \"Sprint completed\""
                );
                base::soltar(&["osascript", "-e", &script], false);
            }
        }
        #[cfg(windows)]
        {
            let _ = motivo;
        }
    }

    pub fn status(&self, recuperar: bool) -> Res<Mapa> {
        let dados = self.ativo(recuperar)?;
        let quando = agora();
        let mut s = Mapa::new();
        let Some(dados) = dados else {
            s.insert("em_foco".into(), json!(false));
            s.insert("estado".into(), json!("livre"));
            s.insert("atualizado_em".into(), json!(quando));
            return Ok(s);
        };
        let rodando = texto(&dados, "estado") == "running";
        let prazo = numero(&dados, "prazo");
        s.insert("em_foco".into(), json!(rodando));
        s.insert("estado".into(), json!(texto(&dados, "estado")));
        s.insert("id".into(), json!(texto(&dados, "id")));
        s.insert(
            "projeto".into(),
            dados.get("projeto").cloned().unwrap_or(json!("")),
        );
        s.insert("motivo".into(), json!(texto(&dados, "motivo")));
        s.insert("total".into(), json!(numero(&dados, "total")));
        s.insert("restante".into(), json!(restante(&dados, quando)));
        s.insert(
            "prazo".into(),
            if rodando { json!(prazo) } else { Value::Null },
        );
        let termina = match (rodando, prazo) {
            (true, Some(prazo)) => hhmm(prazo),
            _ => String::new(),
        };
        s.insert("termina".into(), json!(termina));
        s.insert(
            "inicio".into(),
            json!(iso(numero(&dados, "inicio").unwrap_or(quando))),
        );
        s.insert("pausa_motivo".into(), json!(texto(&dados, "pausa_motivo")));
        s.insert("atualizado_em".into(), json!(quando));
        Ok(s)
    }

    pub fn sinalizar(&self) {
        let Ok(status) = self.status(false) else {
            return;
        };
        if std::fs::create_dir_all(&self.raiz).is_ok() {
            let _ = base::gravar_json(&self.agora_caminho(), &Value::Object(status));
        }
    }

    // ------------------------------------------------------------ prefs, attachments, history

    pub fn prefs(&self) -> Mapa {
        match base::ler_json(&self.prefs_caminho()) {
            Some(Value::Object(mapa)) => mapa,
            _ => Mapa::new(),
        }
    }

    pub fn salvar_prefs(&self, campos: &[(&str, Value)]) {
        let mut dados = self.prefs();
        if campos.iter().all(|(c, v)| dados.get(*c) == Some(v)) {
            return;
        }
        for (chave, valor) in campos {
            dados.insert((*chave).into(), valor.clone());
        }
        if std::fs::create_dir_all(&self.raiz).is_ok() {
            let _ = base::gravar_json(&self.prefs_caminho(), &Value::Object(dados));
        }
    }

    fn nomes(&self, caminho: &Path, erro: &str) -> Res<Option<Vec<String>>> {
        let conteudo = match std::fs::read_to_string(caminho) {
            Ok(conteudo) => conteudo,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let nomes: Option<Vec<String>> = serde_json::from_str::<Value>(&conteudo)
            .ok()
            .and_then(|v| v.as_array().cloned())
            .and_then(|itens| itens.iter().map(|i| i.as_str().map(String::from)).collect());
        nomes.map(Some).ok_or_else(|| Erro::valor(erro))
    }

    pub fn ordem_das_faixas(&self) -> Res<Vec<String>> {
        Ok(self
            .nomes(&self.ordem_caminho(), "Invalid track order file.")?
            .unwrap_or_default())
    }

    pub fn mudar_ordem(
        &self,
        reordenar: impl FnOnce(Vec<String>) -> Vec<String>,
    ) -> Res<Vec<String>> {
        let _trava = self.mutex()?;
        let nomes = reordenar(self.ordem_das_faixas()?);
        base::gravar_json(&self.ordem_caminho(), &json!(nomes))?;
        Ok(nomes)
    }

    pub fn excluidas(&self) -> Res<BTreeSet<String>> {
        self.conjunto(&self.excluidas_caminho())
    }

    pub fn aprovadas(&self) -> Res<BTreeSet<String>> {
        self.conjunto(&self.aprovadas_caminho())
    }

    fn conjunto(&self, caminho: &Path) -> Res<BTreeSet<String>> {
        let nome = caminho.file_name().unwrap_or_default().to_string_lossy();
        let erro = format!("Invalid track list: {nome}");
        Ok(self
            .nomes(caminho, &erro)?
            .unwrap_or_default()
            .into_iter()
            .collect())
    }

    pub fn excluir_faixa(&self, nome: &str) -> Res<BTreeSet<String>> {
        let _trava = self.mutex()?;
        let mut nomes = self.excluidas()?;
        if nomes.insert(nome.to_string()) {
            base::gravar_json(&self.excluidas_caminho(), &json!(ordenadas(&nomes)))?;
        }
        Ok(nomes)
    }

    pub fn aprovar_faixa(&self, nome: &str) -> Res<BTreeSet<String>> {
        let _trava = self.mutex()?;
        if self.excluidas()?.contains(nome) {
            return Err(Erro::valor("Track was already excluded."));
        }
        let mut nomes = self.aprovadas()?;
        if nomes.insert(nome.to_string()) {
            base::gravar_json(&self.aprovadas_caminho(), &json!(ordenadas(&nomes)))?;
        }
        Ok(nomes)
    }

    pub fn decisoes_caminho(&self) -> PathBuf {
        self.raiz.join("decisoes-musicas.jsonl")
    }

    /// Logs each approval or exclusion with its time and the seconds heard, so the Taste
    /// Curator can learn what drives the choice. Stays on this machine and only reaches a
    /// model the user configured.
    pub fn registrar_decisao(&self, nome: &str, decisao: &str, teste: bool, ouviu_s: Option<f64>) {
        let mut linha = Mapa::new();
        linha.insert("em".into(), json!(iso(agora())));
        linha.insert("nome".into(), json!(nome));
        linha.insert("decisao".into(), json!(decisao));
        linha.insert("teste".into(), json!(teste));
        if let Some(s) = ouviu_s {
            linha.insert("ouviu_s".into(), json!(arredondar(s.max(0.0))));
        }
        let _ = std::fs::create_dir_all(&self.raiz).and_then(|_| {
            OpenOptions::new()
                .append(true)
                .create(true)
                .open(self.decisoes_caminho())?
                .write_all((base::json_linha(&Value::Object(linha)) + "\n").as_bytes())
        });
    }

    pub fn anexar(&self, sid: &str, campos: Mapa) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.raiz)?;
        let mut linha = campos;
        linha.insert("id".into(), json!(sid));
        let mut arquivo = OpenOptions::new()
            .append(true)
            .create(true)
            .open(self.anexos_caminho())?;
        arquivo.write_all((base::json_linha(&Value::Object(linha)) + "\n").as_bytes())
    }

    pub fn anexos(&self) -> std::collections::HashMap<String, Mapa> {
        let Ok(conteudo) = std::fs::read_to_string(self.anexos_caminho()) else {
            return std::collections::HashMap::new();
        };
        let mut juntos: std::collections::HashMap<String, Mapa> =
            std::collections::HashMap::with_capacity(conteudo.len() / 100);
        for linha in conteudo.lines() {
            let trimmed = linha.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(Value::Object(mut item)) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };
            let Some(Value::String(id)) = item.shift_remove("id") else {
                continue;
            };
            juntos.entry(id).or_default().extend(item);
        }
        juntos
    }

    pub fn historico(&self) -> Vec<Item> {
        let Ok(conteudo) = std::fs::read_to_string(self.historico_caminho()) else {
            return Vec::new();
        };
        let extra = self.anexos();
        let mut itens = Vec::with_capacity(conteudo.len() / 160);
        for linha in conteudo.lines() {
            let trimmed = linha.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(Value::Object(mut d)) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };
            let Some(inicio) = d
                .get("inicio")
                .and_then(Value::as_str)
                .and_then(base::de_iso)
            else {
                continue;
            };
            let (Some(focado), Some(planejado)) = (
                d.get("focado_s").and_then(base::inteiro),
                d.get("planejado_s").and_then(base::inteiro),
            ) else {
                continue;
            };
            if let Some(slot) = d.get_mut("focado_s") {
                if slot.as_i64() != Some(focado) {
                    *slot = json!(focado);
                }
            }
            if let Some(slot) = d.get_mut("planejado_s") {
                if slot.as_i64() != Some(planejado) {
                    *slot = json!(planejado);
                }
            }
            if !extra.is_empty() {
                if let Some(anexo) = d
                    .get("id")
                    .and_then(Value::as_str)
                    .and_then(|i| extra.get(i))
                {
                    for (k, v) in anexo {
                        d.insert(k.clone(), v.clone());
                    }
                }
            }
            itens.push(Item { d, inicio });
        }
        itens.reverse();
        itens
    }
}

fn numero_solto(valor: &Value) -> Option<f64> {
    match valor {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        Value::Bool(b) => Some(*b as u8 as f64),
        _ => None,
    }
}

fn ordenadas(nomes: &BTreeSet<String>) -> Vec<&String> {
    nomes.iter().collect()
}

#[derive(Debug, Default, PartialEq)]
pub struct Resumo {
    pub hoje: i64,
    pub hoje_n: i64,
    pub semana: i64,
    pub projetos: Vec<(String, i64)>,
}

pub fn resumo(itens: &[Item], quando: Option<DateTime<Tz>>) -> Resumo {
    let hoje = quando.unwrap_or_else(base::agora_local).date_naive();
    let semana = hoje - Duration::days(6);
    let mut r = Resumo::default();
    for item in itens {
        let dia = item.dia();
        if dia == hoje {
            r.hoje += item.focado();
            r.hoje_n += 1;
        }
        if dia >= semana {
            r.semana += item.focado();
            let projeto = item.texto("projeto");
            if !projeto.is_empty() {
                match r.projetos.iter_mut().find(|(nome, _)| nome == projeto) {
                    Some((_, soma)) => *soma += item.focado(),
                    None => r.projetos.push((projeto.to_string(), item.focado())),
                }
            }
        }
    }
    r.projetos.sort_by_key(|(_, soma)| -soma);
    r
}

pub fn linha_do_historico(item: &Item) -> (String, &'static str, String) {
    let quando = format!(
        "{:02}/{:02} {}",
        item.inicio.day(),
        item.inicio.month(),
        item.inicio.format("%H:%M")
    );
    let marca = if item.texto("status") == "concluida" {
        "✓"
    } else {
        "◐"
    };
    let quanto = format!("{}/{} min", item.focado() / 60, item.planejado() / 60);
    (quando, marca, quanto)
}

#[cfg(test)]
pub mod testes {
    use super::*;
    use crate::base::{fixar, pasta_de_teste};

    pub fn deslocar(raiz: &Path, segundos: f64, campos: &[(&str, Value)]) {
        let pasta = raiz.join("sessoes");
        let caminho = std::fs::read_dir(&pasta)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .find(|p| {
                p.extension().is_some_and(|e| e == "json")
                    && !p.file_name().unwrap().to_string_lossy().starts_with('.')
            })
            .unwrap();
        let Value::Object(mut dados) = base::ler_json(&caminho).unwrap() else {
            panic!()
        };
        if let Some(prazo) = numero(&dados, "prazo") {
            dados.insert("prazo".into(), json!(prazo - segundos));
        }
        for (chave, valor) in campos {
            dados.insert(chave.to_string(), valor.clone());
        }
        std::fs::write(&caminho, base::json_linha(&Value::Object(dados))).unwrap();
    }

    fn sinal(raiz: &Path) -> Mapa {
        match base::ler_json(&raiz.join("agora.json")).unwrap() {
            Value::Object(m) => m,
            _ => panic!(),
        }
    }

    fn perto(a: f64, b: f64) -> bool {
        (a - b).abs() <= 2.0
    }

    #[test]
    fn tempo_digitado() {
        for (texto, minutos) in [
            ("60", 60),
            ("60m", 60),
            ("25 min", 25),
            ("1h", 60),
            ("1h30", 90),
            ("1H30M", 90),
            (" 2h 5 min ", 125),
            ("1440", 1440),
        ] {
            assert_eq!(ler_minutos(texto).unwrap(), minutos, "{texto}");
        }
        for texto in [
            "",
            "0",
            "25h",
            "1441",
            "-5",
            "abc",
            "1h60000000000000000000",
        ] {
            let erro = ler_minutos(texto).unwrap_err();
            assert!(erro.valor);
        }
    }

    #[test]
    fn iniciar_pausar_continuar_e_encerrar_preservam_formato_legado() {
        let raiz = pasta_de_teste("sessoes-ciclo");
        let loja = Loja::em(&raiz);
        let antes = agora();
        let dados = loja
            .iniciar("Alpha", "Ship v1", 1500.0, Mapa::new())
            .unwrap();
        assert!(perto(numero(&dados, "prazo").unwrap(), antes + 1500.0));
        let s = sinal(&raiz);
        assert_eq!(s["em_foco"], json!(true));
        assert_eq!(s["projeto"], json!("Alpha"));
        assert_eq!(s["estado"], json!("running"));
        let sid = texto(&dados, "id").to_string();
        deslocar(&raiz, 100.0, &[]);
        let pausado = loja.pausar(&sid, None, "").unwrap().unwrap();
        assert_eq!(texto(&pausado, "estado"), "paused");
        assert!(perto(numero(&pausado, "restante").unwrap(), 1400.0));
        let voltou = loja.continuar(&sid).unwrap().unwrap();
        assert_eq!(texto(&voltou, "estado"), "running");
        let primeiro = Loja::em(&raiz).encerrar(&sid, "concluida", None).unwrap();
        let segundo = Loja::em(&raiz).encerrar(&sid, "concluida", None).unwrap();
        assert_eq!(texto(&primeiro.unwrap(), "status"), "concluida");
        assert!(segundo.is_none());
        assert_eq!(loja.historico().len(), 1);
    }

    #[test]
    fn estender_rodando_e_apos_fim() {
        let raiz = pasta_de_teste("sessoes-estender");
        let loja = Loja::em(&raiz);
        fixar(Some(1000.0));
        let original = loja.iniciar("Alpha", "Task", 600.0, Mapa::new()).unwrap();
        let sid = texto(&original, "id").to_string();
        fixar(Some(1120.0));
        let maior = loja.estender("1h", Some(&sid)).unwrap();
        assert_eq!(numero(&maior, "prazo"), Some(5200.0));
        loja.encerrar(&sid, "concluida", Some(5200.0)).unwrap();
        fixar(Some(5300.0));
        let cont = loja.estender("15m", Some(&sid)).unwrap();
        assert_eq!(texto(&cont, "continuacao_de"), sid);
        assert_eq!(numero(&cont, "total"), Some(900.0));
        fixar(None);
    }

    #[test]
    fn leitura_de_arquivos_legados_compatibilidade() {
        let raiz = pasta_de_teste("sessoes-legado");
        let loja = Loja::em(&raiz);
        std::fs::write(
            loja.prefs_caminho(),
            r#"{"musica": "Ambient Drift", "volume": 65, "from_link": true, "mostrar_countdown": false}"#,
        )
        .unwrap();
        std::fs::write(
            loja.historico_caminho(),
            "{\"id\": \"20261201-090000-aa11\", \"projeto\": \"Alpha\", \"motivo\": \"Refactor\", \"planejado_s\": 1500, \"focado_s\": 1500, \"status\": \"concluida\", \"inicio\": \"2026-12-01T09:00:00-03:00\", \"fim\": \"2026-12-01T09:25:00-03:00\", \"musica\": \"Ambient Drift\"}\n",
        )
        .unwrap();
        std::fs::write(
            loja.anexos_caminho(),
            "{\"id\": \"20261201-090000-aa11\", \"commits\": 3, \"resultado\": \"sim\"}\n",
        )
        .unwrap();
        assert_eq!(loja.prefs()["volume"], json!(65));
        let hist = loja.historico();
        assert_eq!(hist.len(), 1);
        assert_eq!(hist[0].inteiro("commits"), 3);
        assert_eq!(hist[0].texto("resultado"), "sim");
    }

    #[test]
    fn preserva_campos_de_apps_companheiros_como_combo_em_preferencias() {
        let raiz = pasta_de_teste("sessoes-interoperabilidade-combo");
        let loja = Loja::em(&raiz);
        std::fs::create_dir_all(raiz.join("capas/modos")).unwrap();
        std::fs::create_dir_all(raiz.join("capas/faixas")).unwrap();
        std::fs::write(
            loja.prefs_caminho(),
            r#"{"musica": "Interstellar Void", "volume": 40, "dj_voz": true, "dj_idioma": "pt"}"#,
        )
        .unwrap();

        loja.salvar_prefs(&[("volume", json!(55))]);
        let prefs = loja.prefs();
        assert_eq!(prefs["volume"], json!(55));
        assert_eq!(prefs["musica"], json!("Interstellar Void"));
        assert_eq!(prefs["dj_voz"], json!(true));
        assert_eq!(prefs["dj_idioma"], json!("pt"));
    }
}
