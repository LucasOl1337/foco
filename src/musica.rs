//! Headless local and streaming audio via `mpv` + `yt-dlp`, plus Personal Layer track management.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::base::{self, mono, num, Mapa};
use crate::plataforma::{self, ChildProcess, MediaControl, MpvIpc};

#[derive(Debug, Clone, PartialEq)]
pub struct Faixa {
    pub nome: String,
    pub url: String,
    pub inicio: f64,
    pub duracao: f64,
    pub categoria: String,
    /// `None` and `Some("")` are distinct ungrouped styles, matching Personal Layer JSON.
    pub estilo: Option<String>,
    pub artista: String,
    pub teste: bool,
}

impl Faixa {
    pub fn de(valor: &Value) -> Option<Faixa> {
        let d = valor.as_object()?;
        Some(Faixa {
            nome: d.get("name")?.as_str()?.to_string(),
            url: d.get("url")?.as_str()?.to_string(),
            inicio: base::numero(d, "start").unwrap_or(0.0),
            duracao: base::numero(d, "duration").unwrap_or(0.0),
            categoria: base::texto(d, "category").to_string(),
            estilo: d
                .get("subcategory")
                .and_then(Value::as_str)
                .map(String::from),
            artista: base::texto(d, "artist").to_string(),
            teste: d.get("trial").and_then(Value::as_bool).unwrap_or(false),
        })
    }

    pub fn para_json(&self) -> Value {
        let mut m = Mapa::new();
        m.insert("name".into(), json!(self.nome));
        m.insert("url".into(), json!(self.url));
        if self.inicio != 0.0 {
            m.insert("start".into(), json!(self.inicio));
        }
        if self.duracao > 0.0 {
            m.insert("duration".into(), json!(self.duracao));
        }
        if !self.categoria.is_empty() {
            m.insert("category".into(), json!(self.categoria));
        }
        if let Some(sub) = &self.estilo {
            if !sub.is_empty() {
                m.insert("subcategory".into(), json!(sub));
            }
        }
        if !self.artista.is_empty() {
            m.insert("artist".into(), json!(self.artista));
        }
        if self.teste {
            m.insert("trial".into(), json!(true));
        }
        Value::Object(m)
    }

    pub fn tem_estilo(&self) -> bool {
        self.estilo.as_deref().is_some_and(|e| !e.is_empty())
    }

    pub fn remota(&self) -> bool {
        self.url.starts_with("http://") || self.url.starts_with("https://")
    }
}

/// Loads tracks from the specified Personal Layer root (defaults to `[]` if absent).
pub fn catalogo_em(raiz: &Path) -> Vec<Faixa> {
    match crate::dados::catalogo_em(raiz, "tracks.json") {
        Value::Array(itens) => itens.iter().filter_map(Faixa::de).collect(),
        _ => Vec::new(),
    }
}

/// Loads tracks from the active Personal Layer (defaults to `[]`).
pub fn catalogo() -> Vec<Faixa> {
    match crate::dados::catalogo("tracks.json") {
        Value::Array(itens) => itens.iter().filter_map(Faixa::de).collect(),
        _ => Vec::new(),
    }
}

/// Input parameters for manually adding a track (CLI `foco add` or TUI `A`).
#[derive(Debug, Clone, Default)]
pub struct NovaFaixa {
    pub fonte: String,
    pub nome: Option<String>,
    pub categoria: Option<String>,
    pub subcategoria: Option<String>,
    pub artista: Option<String>,
    pub duracao: Option<f64>,
    pub inicio: Option<f64>,
    pub teste: bool,
}

fn derivar_nome(fonte: &str) -> String {
    if fonte.starts_with("http://") || fonte.starts_with("https://") {
        if let Some(seg) = fonte
            .split('?')
            .next()
            .and_then(|s| s.rsplit('/').find(|p| !p.is_empty()))
        {
            if seg != "watch" && seg.len() >= 2 {
                return seg.replace(['-', '_'], " ");
            }
        }
        if let Some(id) = fonte.split("v=").nth(1).and_then(|s| s.split('&').next()) {
            if !id.is_empty() {
                return format!("Track {id}");
            }
        }
        return "Web Track".to_string();
    }
    Path::new(fonte)
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.replace(['_', '-'], " "))
        .unwrap_or_else(|| "Local Track".to_string())
}

/// Validates and appends (or updates) a track in `<raiz>/tracks.json`.
pub fn adicionar_faixa(raiz: &Path, entrada: NovaFaixa) -> Result<Faixa, String> {
    let cru = entrada.fonte.trim();
    if cru.is_empty() {
        return Err("Provide a valid http(s) URL or local audio file path.".into());
    }
    let eh_url = cru.starts_with("http://") || cru.starts_with("https://");
    let url = if eh_url {
        cru.to_string()
    } else {
        let expandido = base::expandir(cru);
        let caminho = if expandido.is_absolute() {
            expandido
        } else {
            std::env::current_dir().unwrap_or_default().join(&expandido)
        };
        if !caminho.is_file() {
            return Err(format!("Local audio file not found: {}", caminho.display()));
        }
        caminho
            .canonicalize()
            .unwrap_or(caminho)
            .to_string_lossy()
            .into_owned()
    };

    let nome = entrada
        .nome
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| derivar_nome(&url));
    let categoria = entrada
        .categoria
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Custom".to_string());
    let estilo = entrada
        .subcategoria
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let artista = entrada
        .artista
        .map(|s| s.trim().to_string())
        .unwrap_or_default();

    let faixa = Faixa {
        nome,
        url,
        inicio: entrada.inicio.unwrap_or(0.0).max(0.0),
        duracao: entrada.duracao.unwrap_or(0.0).max(0.0),
        categoria,
        estilo,
        artista,
        teste: entrada.teste,
    };

    let mut itens: Vec<Value> = match crate::dados::catalogo_em(raiz, "tracks.json") {
        Value::Array(arr) => arr,
        _ => Vec::new(),
    };
    let existe = itens.iter().any(|v| {
        v.get("url").and_then(Value::as_str) == Some(faixa.url.as_str())
            || v.get("name")
                .and_then(Value::as_str)
                .is_some_and(|n| n.eq_ignore_ascii_case(&faixa.nome))
    });
    if !existe {
        itens.push(faixa.para_json());
        crate::dados::salvar_catalogo_em(raiz, "tracks.json", &itens).map_err(|e| e.to_string())?;
    }
    Ok(faixa)
}

#[derive(Debug, Clone, Default)]
pub struct Programas {
    pub mpv: Option<Option<PathBuf>>,
    pub ytdlp: Option<Option<PathBuf>>,
}

impl Programas {
    pub fn mpv(&self) -> Option<PathBuf> {
        self.mpv.clone().unwrap_or_else(|| base::which("mpv"))
    }
    pub fn ytdlp(&self) -> Option<PathBuf> {
        self.ytdlp.clone().unwrap_or_else(|| base::which("yt-dlp"))
    }
}

pub fn alternar_musica_ativa() -> bool {
    plataforma::send_media_toggle()
}

pub fn caminho_dos_links() -> PathBuf {
    base::pasta_de_cache().join("links.json")
}

pub type Processo = ChildProcess;

// ---------------------------------------------------------------- downloads

pub struct Baixadas {
    pub pasta: PathBuf,
    pub rodando: Vec<(String, Processo)>,
    pub falhas: Vec<String>,
    pub programas: Programas,
}

impl Baixadas {
    pub fn em(pasta: impl Into<PathBuf>) -> Self {
        Baixadas {
            pasta: pasta.into(),
            rodando: Vec::new(),
            falhas: Vec::new(),
            programas: Programas::default(),
        }
    }

    pub fn padrao() -> Self {
        Self::em(base::pasta_de_estado().join("musicas"))
    }

    pub fn destino(&self, url: &str) -> PathBuf {
        let chave: String = Sha256::digest(url.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        self.pasta.join(format!("{chave}.audio"))
    }

    pub fn arquivo(&self, url: &str) -> Option<PathBuf> {
        let caminho = self.destino(url);
        let meta = std::fs::metadata(&caminho).ok()?;
        (meta.is_file() && meta.len() > 0).then_some(caminho)
    }

    pub fn iniciar(&mut self, url: &str) -> std::io::Result<()> {
        self.consultar();
        let destino = self.destino(url);
        std::fs::create_dir_all(&self.pasta)?;
        let lock_path = destino.with_extension("lock");
        let Some(trava) = plataforma::try_lock(&lock_path) else {
            return Ok(());
        };
        if self.arquivo(url).is_some() {
            return Ok(());
        }
        let programa = self
            .programas
            .ytdlp()
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))?;
        let mut comando = Command::new(programa);
        comando
            .args(["--ignore-config", "--no-playlist", "-f", "bestaudio"])
            .args(["--abort-on-unavailable-fragments", "--socket-timeout", "15"])
            .args(["--retries", "2", "-P"])
            .arg(&self.pasta)
            .arg("-P")
            .arg(format!("temp:{}", self.pasta.join(".parciais").display()))
            .arg("-o")
            .arg(destino.file_name().unwrap_or_default())
            .args(["--", url]);
        let inherit = if trava.fd() >= 0 {
            vec![trava.fd()]
        } else {
            Vec::new()
        };
        plataforma::configure_isolated_child(&mut comando, inherit);
        let filho = comando.spawn()?;
        self.rodando
            .push((url.to_string(), Processo::from_child(filho)));
        self.falhas.retain(|u| u != url);
        Ok(())
    }

    pub fn situacao(&self, url: &str) -> &'static str {
        if self.arquivo(url).is_some() {
            return "downloaded";
        }
        if self.rodando.iter().any(|(u, _)| u == url)
            || plataforma::is_locked(&self.destino(url).with_extension("lock"))
        {
            return "downloading";
        }
        if self.falhas.iter().any(|u| u == url) {
            "failed"
        } else {
            ""
        }
    }

    pub fn consultar(&mut self) {
        let mut seguem = Vec::new();
        for (url, mut processo) in std::mem::take(&mut self.rodando) {
            if processo.poll().is_none() {
                seguem.push((url, processo));
            } else if self.arquivo(&url).is_none() && !self.falhas.contains(&url) {
                self.falhas.push(url);
            }
        }
        self.rodando = seguem;
    }
}

fn extrair_expire(link: &str) -> Option<i64> {
    let bytes = link.as_bytes();
    let needle = b"expire";
    if bytes.len() < 9 {
        return None;
    }
    for i in 0..=bytes.len() - 9 {
        if matches!(bytes[i], b'?' | b'&' | b'/')
            && &bytes[i + 1..i + 7] == needle
            && matches!(bytes[i + 7], b'=' | b'/')
        {
            let start = i + 8;
            let mut end = start;
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
            if end > start {
                if let Ok(ts) = link[start..end].parse::<i64>() {
                    return Some(ts);
                }
            }
        }
    }
    None
}

// ---------------------------------------------------------------- links

pub struct Links {
    caminho: PathBuf,
    fila: Vec<String>,
    pub rodando: Vec<(String, Child)>,
    conhecidos: Mapa,
    pub programas: Programas,
}

impl Links {
    const MARGEM: f64 = 2.0 * 3600.0;
    pub const LIMITE: usize = 3;

    pub fn em(caminho: impl Into<PathBuf>) -> Self {
        let caminho = caminho.into();
        let conhecidos = match base::ler_json(&caminho) {
            Some(Value::Object(mapa)) => mapa,
            _ => Mapa::new(),
        };
        Links {
            caminho,
            fila: Vec::new(),
            rodando: Vec::new(),
            conhecidos,
            programas: Programas::default(),
        }
    }

    pub fn padrao() -> Self {
        Self::em(caminho_dos_links())
    }

    pub fn pegar(&self, url: &str) -> Option<String> {
        let entrada = self.conhecidos.get(url)?.as_object()?;
        let ate = base::numero(entrada, "ate").unwrap_or(0.0);
        let link = base::texto(entrada, "link");
        (entrada.get("checked") == Some(&Value::Bool(true))
            && ate - base::agora() > Self::MARGEM
            && !link.is_empty())
        .then(|| link.to_string())
    }

    pub fn querer(&mut self, urls: &[String]) {
        if std::env::var("FOCO_LINKS").as_deref() == Ok("0") {
            return;
        }
        let mut novos: Vec<String> = Vec::new();
        for url in urls {
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                continue;
            }
            let rodando = self.rodando.iter().any(|(u, _)| u == url);
            if !novos.contains(url) && self.pegar(url).is_none() && !rodando {
                novos.push(url.clone());
            }
        }
        let resto: Vec<String> = std::mem::take(&mut self.fila)
            .into_iter()
            .filter(|u| !novos.contains(u))
            .collect();
        self.fila = novos;
        self.fila.extend(resto);
        self.consultar();
    }

    pub fn esquecer(&mut self, url: &str) {
        if self.conhecidos.shift_remove(url).is_some() {
            self.salvar();
        }
    }

    pub fn ocupado(&self) -> bool {
        !self.fila.is_empty() || !self.rodando.is_empty()
    }

    pub fn consultar(&mut self) {
        let mut seguem = Vec::new();
        for (url, mut filho) in std::mem::take(&mut self.rodando) {
            let codigo = match filho.try_wait() {
                Ok(None) => {
                    seguem.push((url, filho));
                    continue;
                }
                Ok(Some(estado)) => estado.code(),
                Err(_) => None,
            };
            let mut texto = String::new();
            if let Some(mut saida) = filho.stdout.take() {
                let mut bytes = Vec::new();
                let _ = saida.read_to_end(&mut bytes);
                texto = String::from_utf8_lossy(&bytes).into_owned();
            }
            let link = texto
                .lines()
                .find(|l| l.starts_with("http"))
                .map(str::trim)
                .unwrap_or("");
            if codigo == Some(0) && !link.is_empty() {
                let vence =
                    extrair_expire(link).unwrap_or(base::agora() as i64 + 3 * 3600);
                self.conhecidos
                    .insert(url, json!({"link": link, "ate": vence, "checked": true}));
                self.salvar();
            }
        }
        self.rodando = seguem;
        while !self.fila.is_empty() && self.rodando.len() < Self::LIMITE {
            let url = self.fila.remove(0);
            let Some(programa) = self.programas.ytdlp() else {
                self.fila.clear();
                return;
            };
            let mut comando = Command::new(programa);
            comando
                .args(["--no-warnings", "--no-playlist", "--check-formats"])
                .args(["-f", "bestaudio/best", "-g", "--socket-timeout", "15"])
                .args(["--retries", "1", "--", &url]);
            plataforma::configure_isolated_child(&mut comando, Vec::new());
            comando.stdout(Stdio::piped());
            match comando.spawn() {
                Ok(filho) => self.rodando.push((url, filho)),
                Err(_) => {
                    self.fila.clear();
                    return;
                }
            }
        }
    }

    fn salvar(&mut self) {
        let agora = base::agora();
        self.conhecidos.retain(|_, e| {
            e.as_object()
                .is_some_and(|e| base::numero(e, "ate").unwrap_or(0.0) > agora)
        });
        if let Some(pasta) = self.caminho.parent() {
            let _ = std::fs::create_dir_all(pasta);
        }
        let _ = base::gravar_json(&self.caminho, &Value::Object(self.conhecidos.clone()));
    }

    pub fn parar(&mut self) {
        self.fila.clear();
        for (_, mut filho) in std::mem::take(&mut self.rodando) {
            plataforma::terminate_child(&mut filho);
        }
    }
}

// ---------------------------------------------------------------- player

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Estado {
    Parado,
    Abrindo,
    Reconectando,
    Tocando,
    Ajustando,
    Pausado,
    Erro,
    Acabou,
}

#[cfg(test)]
#[derive(Debug, Clone, PartialEq)]
pub enum Chamada {
    Tocar(Option<String>, bool, bool, Option<f64>),
    Parar,
}

pub struct Tocador {
    pub saida_de_audio: Option<String>,
    pub links: Links,
    pub baixadas: Baixadas,
    pub programas: Programas,
    pub direto: bool,
    pub local: bool,
    pub processo: Option<Processo>,
    conexao: Option<MpvIpc>,
    controle: Option<MediaControl>,
    pub faixa: Option<Faixa>,
    pub volume: i64,
    pub pausa_do_usuario: bool,
    pub pausa_do_foco: bool,
    ignorar_pausa_do_foco: bool,
    pub estado: Estado,
    pub posicao: f64,
    pub duracao: f64,
    pub erro: String,
    pub carregada: bool,
    pub ajustando: bool,
    pub pausa_vista: bool,
    entrada: Vec<u8>,
    saida: Vec<u8>,
    ultimo_progresso: f64,
    pub retentou: bool,
    geracao: u64,
    repeticao: Option<(f64, f64, Option<f64>)>,
    pub alvo: Option<f64>,
    tecla_em: f64,
    enviado_em: f64,
    pendente: bool,
    #[cfg(test)]
    pub pedidos: Vec<Value>,
    #[cfg(test)]
    pub chamadas: Vec<Chamada>,
}

impl Tocador {
    const PRAZO_DE_ABERTURA: f64 = 25.0;
    const PRAZO_DE_TRAVA: f64 = 15.0;
    const DEMORA_DO_AVISO: f64 = 2.0;
    const CACHE_DE_STREAM: i64 = 120;
    const RETOMADA_DE_STREAM: f64 = 0.75;
    const TOQUE: f64 = 2.0;
    const PRIMEIRA_REPETICAO: f64 = 0.9;
    const INTERVALO_DE_REPETICAO: f64 = 0.18;
    const DEMORA_DA_RAMPA: f64 = 0.12;
    const TEMPO_DA_RAMPA: f64 = 2.0;
    const TAXA_INICIAL: f64 = 80.0;
    const TAXA_MAXIMA: f64 = 30.0 * 60.0;
    const INTERVALO_DE_ENVIO: f64 = 0.16;
    const ASSENTO_DE_STREAM: f64 = 0.14;
    const SALTO_DE_STREAM: f64 = 30.0;
    const TEMPO_NA_TELA: f64 = 1.2;

    pub fn novo(volume: i64, links: Links, baixadas: Baixadas) -> Self {
        Tocador {
            saida_de_audio: None,
            links,
            baixadas,
            programas: Programas::default(),
            direto: false,
            local: false,
            processo: None,
            conexao: None,
            controle: None,
            faixa: None,
            volume: volume.clamp(0, 100),
            pausa_do_usuario: false,
            pausa_do_foco: false,
            ignorar_pausa_do_foco: false,
            estado: Estado::Parado,
            posicao: 0.0,
            duracao: 0.0,
            erro: String::new(),
            carregada: false,
            ajustando: false,
            pausa_vista: false,
            entrada: Vec::new(),
            saida: Vec::new(),
            ultimo_progresso: 0.0,
            retentou: false,
            geracao: 0,
            repeticao: None,
            alvo: None,
            tecla_em: f64::NEG_INFINITY,
            enviado_em: f64::NEG_INFINITY,
            pendente: false,
            #[cfg(test)]
            pedidos: Vec::new(),
            #[cfg(test)]
            chamadas: Vec::new(),
        }
    }

    pub fn padrao(volume: i64) -> Self {
        Self::novo(volume, Links::padrao(), Baixadas::padrao())
    }

    pub fn pausado(&self) -> bool {
        self.pausa_do_usuario || (self.pausa_do_foco && !self.ignorar_pausa_do_foco)
    }

    pub fn tocar(
        &mut self,
        faixa: Option<&Faixa>,
        do_link: bool,
        pausa_do_foco: bool,
        posicao: Option<f64>,
    ) {
        self.retentou = false;
        #[cfg(test)]
        self.chamadas.push(Chamada::Tocar(
            faixa.map(|f| f.nome.clone()),
            do_link,
            pausa_do_foco,
            posicao,
        ));
        self.abrir(faixa.cloned(), do_link, pausa_do_foco, posicao, false);
    }

    fn abrir(
        &mut self,
        faixa: Option<Faixa>,
        do_link: bool,
        pausa_do_foco: bool,
        posicao: Option<f64>,
        pausa_do_usuario: bool,
    ) {
        self.desligar();
        self.faixa = faixa.clone();
        self.erro.clear();
        self.atualizar_pausa_do_foco(pausa_do_foco);
        self.pausa_do_usuario = pausa_do_usuario;
        let Some(faixa) = faixa else {
            return;
        };
        let arquivo = self.baixadas.arquivo(&faixa.url);
        self.local = arquivo.is_some() || !faixa.remota();
        let Some(mpv) = self.programas.mpv() else {
            self.estado = Estado::Erro;
            self.erro = if self.local {
                "Install mpv to play music.".into()
            } else {
                "Install mpv and yt-dlp to stream online.".into()
            };
            return;
        };
        if !self.local && self.programas.ytdlp().is_none() {
            self.estado = Estado::Erro;
            self.erro = "Install mpv and yt-dlp to stream online.".into();
            return;
        }
        self.posicao = posicao.unwrap_or(if do_link { faixa.inicio } else { 0.0 });
        self.duracao = faixa.duracao;
        self.geracao += 1;
        let Ok(setup) = MpvIpc::prepare(self.geracao) else {
            self.estado = Estado::Erro;
            self.erro = "Could not open audio player IPC.".into();
            return;
        };
        let mut comando = Command::new(mpv);
        comando
            .args([
                "--no-config",
                "--no-video",
                "--audio-display=no",
                "--no-terminal",
            ])
            .args([
                "--input-terminal=no",
                "--idle=yes",
                "--ytdl-format=bestaudio/best",
            ])
            .args(["--audio-stream-silence=yes", "--network-timeout=10"])
            .arg("--ytdl-raw-options=socket-timeout=10,retries=1")
            .arg(&setup.mpv_arg)
            .arg(format!("--volume={}", self.volume))
            .arg(format!("--start={}", num(self.posicao)))
            .arg(if self.pausado() {
                "--pause=yes"
            } else {
                "--pause=no"
            });
        if let Some(saida) = &self.saida_de_audio {
            comando.arg(format!("--ao={saida}"));
        }
        if self.local {
            comando.arg("--no-ytdl");
        } else {
            comando
                .arg(format!("--cache-secs={}", Self::CACHE_DE_STREAM))
                .arg("--cache-pause-initial=no")
                .arg(format!("--cache-pause-wait={}", Self::RETOMADA_DE_STREAM));
        }
        let link = if self.local || self.retentou {
            None
        } else {
            self.links.pegar(&faixa.url)
        };
        self.direto = link.is_some();
        let fonte = match (&arquivo, link) {
            (Some(arquivo), _) => arquivo.to_string_lossy().into_owned(),
            (None, Some(link)) => link,
            (None, None) => faixa.url.clone(),
        };
        comando.arg("--").arg(fonte);
        plataforma::configure_isolated_child(&mut comando, setup.inherit_fds.clone());
        let filho = match comando.spawn() {
            Ok(filho) => filho,
            Err(_) => {
                self.estado = Estado::Erro;
                self.erro = "Could not open mpv.".into();
                return;
            }
        };
        self.processo = Some(Processo::from_child(filho));
        self.conexao = Some(setup.ipc);
        self.ultimo_progresso = mono();
        self.estado = if self.retentou {
            Estado::Reconectando
        } else {
            Estado::Abrindo
        };
        self.controle = MediaControl::open((mono() * 1e9) as u128);
        for (ident, nome) in [
            "pause",
            "time-pos",
            "duration",
            "paused-for-cache",
            "volume",
        ]
        .iter()
        .enumerate()
        {
            self.comando(json!(["observe_property", ident + 1, nome]));
        }
    }

    fn comando(&mut self, comando: Value) {
        #[cfg(test)]
        self.pedidos.push(comando.clone());
        if self.conexao.is_some() {
            self.saida
                .extend_from_slice(json!({"command": comando}).to_string().as_bytes());
            self.saida.push(b'\n');
        }
    }

    pub fn alternar(&mut self) {
        self.pausar_pelo_usuario(!self.pausa_do_usuario);
    }

    pub fn pausar_pelo_usuario(&mut self, pausar: bool) {
        self.pausa_do_usuario = pausar;
        self.comando(json!(["set_property", "pause", self.pausado()]));
    }

    pub fn retomar_pelo_dj(&mut self) {
        self.ignorar_pausa_do_foco = self.pausa_do_foco;
        self.pausar_pelo_usuario(false);
    }

    fn atualizar_pausa_do_foco(&mut self, pausar: bool) {
        if self.pausa_do_foco != pausar {
            self.ignorar_pausa_do_foco = false;
        }
        self.pausa_do_foco = pausar;
    }

    pub fn pausar_pelo_foco(&mut self, pausar: bool) {
        self.atualizar_pausa_do_foco(pausar);
        self.comando(json!(["set_property", "pause", self.pausado()]));
    }

    pub fn mudar_volume(&mut self, delta: i64) {
        self.volume = (self.volume + delta).clamp(0, 100);
        self.comando(json!(["set_property", "volume", self.volume]));
    }

    pub fn pular(&mut self, segundos: f64) {
        if self.carregada {
            self.despachar_busca(mono(), true);
            self.alvo = None;
            self.comando(json!(["seek", segundos, "relative"]));
        }
    }

    fn limpar_busca(&mut self) {
        self.soltar_repeticao();
        self.alvo = None;
        self.tecla_em = f64::NEG_INFINITY;
        self.enviado_em = f64::NEG_INFINITY;
        self.pendente = false;
    }

    pub fn soltar_repeticao(&mut self) {
        self.repeticao = None;
    }

    pub fn buscar(&mut self, direcao: f64, quando: f64) {
        if !self.carregada {
            return;
        }
        let mut segundos = Self::TOQUE;
        let mut repete_desde = None;
        if let Some((anterior, em, repetia)) = self.repeticao {
            let vao = quando - em;
            let limite = if repetia.is_none() {
                Self::PRIMEIRA_REPETICAO
            } else {
                Self::INTERVALO_DE_REPETICAO
            };
            if direcao == anterior && vao <= limite {
                let desde = repetia.unwrap_or(quando);
                repete_desde = Some(desde);
                let decorrido = quando - desde - Self::DEMORA_DA_RAMPA;
                if decorrido > 0.0 {
                    let rampa = (decorrido / Self::TEMPO_DA_RAMPA).min(1.0);
                    let taxa =
                        Self::TAXA_INICIAL * (Self::TAXA_MAXIMA / Self::TAXA_INICIAL).powf(rampa);
                    segundos = taxa.min(Self::TAXA_MAXIMA) * vao;
                }
            }
        }
        self.repeticao = Some((direcao, quando, repete_desde));
        let mut posicao = self.posicao;
        if let Some(alvo) = self.alvo {
            if self.pendente || quando - self.tecla_em <= Self::INTERVALO_DE_REPETICAO {
                posicao = alvo;
            }
        }
        let mut alvo = (posicao + direcao * segundos).max(0.0);
        if self.duracao > 0.0 {
            alvo = alvo.min((self.duracao - 0.1).max(0.0));
        }
        self.pendente = self.pendente || alvo != posicao;
        self.alvo = Some(alvo);
        self.tecla_em = quando;
    }

    pub fn posicao_da_busca(&self) -> Option<f64> {
        if mono() - self.tecla_em <= Self::TEMPO_NA_TELA {
            self.alvo
        } else {
            None
        }
    }

    pub fn despachar_busca(&mut self, quando: f64, forcar: bool) {
        if !self.pendente {
            return;
        }
        if !forcar {
            if quando - self.enviado_em < Self::INTERVALO_DE_ENVIO {
                return;
            }
            let repetindo = self.repeticao.is_some_and(|(_, _, desde)| desde.is_some());
            if !self.local && repetindo && quando - self.tecla_em < Self::ASSENTO_DE_STREAM {
                return;
            }
        }
        let alvo = self.alvo.unwrap_or(self.posicao);
        let salto_grande = !self.local && (alvo - self.posicao).abs() >= Self::SALTO_DE_STREAM;
        let modo = if salto_grande {
            "absolute+keyframes"
        } else {
            "absolute+exact"
        };
        self.comando(json!(["seek", alvo, modo]));
        self.enviado_em = quando;
        self.pendente = false;
    }

    pub fn evento(&mut self, mensagem: &Value) {
        match mensagem.get("event").and_then(Value::as_str) {
            Some("file-loaded") => {
                self.carregada = true;
                self.ultimo_progresso = mono();
            }
            Some("end-file") => match mensagem.get("reason").and_then(Value::as_str) {
                Some("eof") => {
                    self.desligar();
                    self.estado = Estado::Acabou;
                }
                Some("error") => self.falhar("Could not play track."),
                _ => {}
            },
            Some("property-change") => {
                let nome = mensagem.get("name").and_then(Value::as_str).unwrap_or("");
                match (nome, mensagem.get("data")) {
                    ("pause", Some(Value::Bool(valor))) => self.pausa_vista = *valor,
                    ("paused-for-cache", Some(Value::Bool(valor))) => self.ajustando = *valor,
                    (nome, Some(Value::Number(valor))) => {
                        let valor = valor.as_f64().unwrap_or(0.0);
                        match nome {
                            "time-pos" if valor != self.posicao => {
                                self.posicao = valor.max(0.0);
                                self.ultimo_progresso = mono();
                            }
                            "duration" => self.duracao = valor.max(0.0),
                            "volume" => self.volume = base::arredondar(valor.clamp(0.0, 100.0)),
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    pub fn adiantar(&mut self, faixas: &[&Faixa]) {
        let urls: Vec<String> = faixas
            .iter()
            .filter(|f| f.remota() && self.baixadas.arquivo(&f.url).is_none())
            .map(|f| f.url.clone())
            .collect();
        self.links.querer(&urls);
    }

    pub fn ocupado(&self) -> bool {
        self.processo.is_some() || self.links.ocupado()
    }

    pub fn consultar(&mut self) {
        self.baixadas.consultar();
        self.links.consultar();
        if self.processo.is_none() || self.conexao.is_none() {
            return;
        }
        if self
            .controle
            .as_ref()
            .is_some_and(MediaControl::poll_toggle)
        {
            self.alternar();
        }
        let geracao = self.geracao;
        if self.pendente {
            self.despachar_busca(mono(), false);
        }
        if !self.saida.is_empty() {
            let enviado = self.conexao.as_mut().map(|c| c.try_write(&self.saida));
            match enviado {
                Some(Ok(n)) => {
                    self.saida.drain(..n);
                }
                Some(Err(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                _ => {
                    self.falhar("Audio disconnected.");
                    return;
                }
            }
        }
        let mut pedaco = [0u8; 65536];
        loop {
            let lido = match self.conexao.as_mut() {
                Some(conexao) => conexao.try_read(&mut pedaco),
                None => return,
            };
            match lido {
                Ok(0) => {
                    self.falhar("Audio disconnected.");
                    return;
                }
                Ok(n) => {
                    self.entrada.extend_from_slice(&pedaco[..n]);
                    while let Some(fim) = self.entrada.iter().position(|b| *b == b'\n') {
                        let linha: Vec<u8> = self.entrada.drain(..=fim).collect();
                        let Ok(mensagem) = serde_json::from_slice::<Value>(&linha[..fim]) else {
                            continue;
                        };
                        self.evento(&mensagem);
                        if self.geracao != geracao {
                            return;
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => {
                    self.falhar("Audio disconnected.");
                    return;
                }
            }
        }
        let quando = mono();
        let terminou = self.processo.as_mut().is_some_and(|p| p.poll().is_some());
        if terminou {
            self.falhar("Could not play track.");
        } else if !self.carregada {
            if quando - self.ultimo_progresso >= Self::PRAZO_DE_ABERTURA {
                self.falhar("Track took too long to open.");
            }
        } else if self.pausado() || self.pausa_vista {
            self.ultimo_progresso = quando;
            self.estado = Estado::Pausado;
        } else if quando - self.ultimo_progresso >= Self::PRAZO_DE_TRAVA {
            self.falhar("Audio stopped responding.");
        } else {
            let travado = self.ajustando && quando - self.ultimo_progresso >= Self::DEMORA_DO_AVISO;
            self.estado = if travado {
                Estado::Ajustando
            } else {
                Estado::Tocando
            };
        }
    }

    pub fn falhar(&mut self, mensagem: &str) {
        if let Some(faixa) = self.faixa.clone() {
            if !self.local && !self.retentou && faixa.remota() {
                if self.direto {
                    self.links.esquecer(&faixa.url);
                }
                self.retentou = true;
                let (foco, posicao, usuario) =
                    (self.pausa_do_foco, self.posicao, self.pausa_do_usuario);
                self.abrir(Some(faixa), true, foco, Some(posicao), usuario);
                return;
            }
        }
        self.desligar();
        self.estado = Estado::Erro;
        self.erro = mensagem.to_string();
    }

    pub fn passagem(&mut self) -> Option<Mapa> {
        if self.processo.as_mut()?.poll().is_some() {
            return None;
        }
        let fd = self.conexao.as_mut()?.flush_blocking(&mut self.saida)?;
        let (control_fd, control_dir) = self
            .controle
            .as_ref()
            .map(MediaControl::handoff_info)
            .unwrap_or((None, None));
        let mut estado = Mapa::new();
        estado.insert("volume".into(), json!(self.volume));
        estado.insert("user_paused".into(), json!(self.pausa_do_usuario));
        estado.insert("focus_paused".into(), json!(self.pausa_do_foco));
        estado.insert(
            "ignore_focus_pause".into(),
            json!(self.ignorar_pausa_do_foco),
        );
        estado.insert("position".into(), json!(self.posicao));
        estado.insert("duration".into(), json!(self.duracao));
        estado.insert("loaded".into(), json!(self.carregada));
        estado.insert("buffering".into(), json!(self.ajustando));
        estado.insert("observed_pause".into(), json!(self.pausa_vista));
        estado.insert("direct".into(), json!(self.direto));
        estado.insert("local".into(), json!(self.local));
        estado.insert("retried".into(), json!(self.retentou));
        estado.insert("pid".into(), json!(self.processo.as_ref()?.pid));
        estado.insert("fd".into(), json!(fd));
        estado.insert("track".into(), json!(self.faixa.as_ref()?.nome));
        estado.insert("control_fd".into(), json!(control_fd));
        estado.insert("control_dir".into(), json!(control_dir));
        Some(estado)
    }

    pub fn adotar(&mut self, faixa: &Faixa, estado: &Mapa) -> bool {
        let (Some(pid), Some(fd)) = (
            estado.get("pid").and_then(Value::as_i64),
            estado.get("fd").and_then(Value::as_i64),
        ) else {
            return false;
        };
        let Some(conexao) = MpvIpc::adopt_fd(fd as i32) else {
            return false;
        };
        let mut processo = Processo::adopt(pid as i32);
        if processo.poll().is_some() {
            return false;
        }
        self.desligar();
        self.faixa = Some(faixa.clone());
        self.processo = Some(processo);
        self.conexao = Some(conexao);
        self.geracao += 1;
        let logico = |chave: &str| estado.get(chave).and_then(Value::as_bool);
        let numero = |chave: &str| base::numero(estado, chave);
        self.volume = estado
            .get("volume")
            .and_then(Value::as_i64)
            .unwrap_or(self.volume);
        self.pausa_do_usuario = logico("user_paused").unwrap_or(false);
        self.pausa_do_foco = logico("focus_paused").unwrap_or(false);
        self.ignorar_pausa_do_foco = logico("ignore_focus_pause").unwrap_or(false);
        self.posicao = numero("position").unwrap_or(0.0);
        self.duracao = numero("duration").unwrap_or(0.0);
        self.carregada = logico("loaded").unwrap_or(false);
        self.ajustando = logico("buffering").unwrap_or(false);
        self.pausa_vista = logico("observed_pause").unwrap_or(false);
        self.direto = logico("direct").unwrap_or(false);
        self.local = logico("local").unwrap_or(false);
        self.retentou = logico("retried").unwrap_or(false);
        self.comando(json!(["set_property", "options/idle", "yes"]));
        self.comando(json!(["set_property", "loop-file", "no"]));
        if let Some(cfd) = estado.get("control_fd").and_then(Value::as_i64) {
            let dir = estado
                .get("control_dir")
                .and_then(Value::as_str)
                .map(PathBuf::from);
            self.controle = MediaControl::adopt(cfd as i32, dir);
        }
        self.erro.clear();
        self.ultimo_progresso = mono();
        self.estado = if self.pausado() {
            Estado::Pausado
        } else if self.carregada {
            Estado::Tocando
        } else {
            Estado::Abrindo
        };
        true
    }

    pub fn parar(&mut self) {
        #[cfg(test)]
        self.chamadas.push(Chamada::Parar);
        self.ignorar_pausa_do_foco = false;
        self.desligar();
    }

    fn desligar(&mut self) {
        self.limpar_busca();
        self.controle = None;
        self.conexao = None;
        self.geracao += 1;
        if let Some(mut processo) = self.processo.take() {
            processo.terminate();
        }
        self.estado = Estado::Parado;
        self.carregada = false;
        self.ajustando = false;
        self.pausa_vista = false;
        self.entrada.clear();
        self.saida.clear();
    }
}

impl Drop for Tocador {
    fn drop(&mut self) {
        self.desligar();
    }
}

pub fn largar_passagem(estado: &Mapa) {
    for chave in ["fd", "control_fd"] {
        if let Some(fd) = estado.get(chave).and_then(Value::as_i64) {
            plataforma::close_raw_fd(fd as i32);
        }
    }
    if let Some(pid) = estado.get("pid").and_then(Value::as_i64) {
        plataforma::kill_group(pid as i32, false);
        Processo::adopt(pid as i32).wait_timeout(1.0);
    }
    if let Some(pasta) = estado.get("control_dir").and_then(Value::as_str) {
        if Path::new(pasta)
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("foco-media-"))
        {
            let _ = std::fs::remove_dir_all(pasta);
        }
    }
}

#[cfg(test)]
pub mod testes {
    use super::*;
    use crate::base::pasta_de_teste;

    #[test]
    fn adicionar_url_e_arquivo_local_no_catalogo_pessoal() {
        let dir = pasta_de_teste("musica-add");
        let audio = dir.join("deep-focus-rain.wav");
        std::fs::write(&audio, b"RIFF0000WAVE").unwrap();

        let added_url = adicionar_faixa(
            &dir,
            NovaFaixa {
                fonte: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".into(),
                nome: Some("Focus Anthem".into()),
                categoria: Some("Electronic".into()),
                subcategoria: Some("Synthwave".into()),
                teste: false,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(added_url.nome, "Focus Anthem");
        assert_eq!(added_url.categoria, "Electronic");

        let added_local = adicionar_faixa(
            &dir,
            NovaFaixa {
                fonte: audio.to_string_lossy().into_owned(),
                teste: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(added_local.nome, "deep focus rain");
        assert!(added_local.teste);
        assert!(!added_local.remota());

        let loaded = catalogo_em(&dir);
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].nome, "Focus Anthem");
        assert_eq!(loaded[1].nome, "deep focus rain");
        assert!(loaded[1].teste);
    }

    #[test]
    fn adicionar_arquivo_inexistente_retorna_erro() {
        let dir = pasta_de_teste("musica-add-err");
        let err = adicionar_faixa(
            &dir,
            NovaFaixa {
                fonte: dir.join("missing.mp3").to_string_lossy().into_owned(),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(err.contains("not found"), "{err}");
    }

    #[test]
    fn extrair_expire_edge_cases() {
        assert_eq!(
            extrair_expire("https://cdn.example.com/audio?foo=1&expire=1760000000&bar=2"),
            Some(1_760_000_000)
        );
        assert_eq!(
            extrair_expire("https://cdn.example.com/audio?expire=1760000123"),
            Some(1_760_000_123)
        );
        assert_eq!(
            extrair_expire("https://cdn.example.com/v/expire/1760000999/stream.opus"),
            Some(1_760_000_999)
        );
        assert_eq!(extrair_expire("https://cdn.example.com/noexpire=123"), None);
        assert_eq!(extrair_expire("https://cdn.example.com/?expire=abc"), None);
        assert_eq!(
            extrair_expire("https://cdn.example.com/?expire=99999999999999999999999"),
            None
        );
        assert_eq!(extrair_expire("https://cdn.example.com/"), None);
    }
}
