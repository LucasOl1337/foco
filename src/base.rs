//! Common utilities: wall/monotonic clocks, timezone, Foco JSON formatting, paths, and commands.

use std::ffi::OsStr;
use std::fmt;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use chrono::{DateTime, TimeZone};
use chrono_tz::America::Sao_Paulo;
use chrono_tz::Tz;
use serde_json::Value;

use crate::plataforma;

pub type Mapa = serde_json::Map<String, Value>;

/// User-facing error. `valor` distinguishes invalid input from disk/IO errors.
#[derive(Debug, Clone)]
pub struct Erro {
    pub texto: String,
    pub valor: bool,
}

impl Erro {
    pub fn valor(texto: impl Into<String>) -> Self {
        Erro {
            texto: texto.into(),
            valor: true,
        }
    }
}

impl fmt::Display for Erro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.texto)
    }
}

impl From<io::Error> for Erro {
    fn from(erro: io::Error) -> Self {
        Erro {
            texto: erro.to_string(),
            valor: false,
        }
    }
}

pub type Res<T> = Result<T, Erro>;

// ---------------------------------------------------------------- clock

#[cfg(test)]
thread_local! {
    static DESVIO: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
    static FIXO: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub fn adiantar(segundos: f64) {
    DESVIO.with(|d| d.set(d.get() + segundos));
}

#[cfg(test)]
pub fn fixar(instante: Option<f64>) {
    FIXO.with(|f| f.set(instante));
}

/// Wall clock in Unix epoch seconds.
pub fn agora() -> f64 {
    let real = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    #[cfg(test)]
    let real = FIXO.with(|f| f.get()).unwrap_or(real) + DESVIO.with(|d| d.get());
    real
}

#[cfg(test)]
thread_local! {
    static DESVIO_MONO: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
}

#[cfg(test)]
pub fn adiantar_mono(segundos: f64) {
    DESVIO_MONO.with(|d| d.set(d.get() + segundos));
}

/// Monotonic clock in seconds for short UI/player windows.
pub fn mono() -> f64 {
    static INICIO: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let real = INICIO.get_or_init(Instant::now).elapsed().as_secs_f64() + 1000.0;
    #[cfg(test)]
    let real = real + DESVIO_MONO.with(|d| d.get());
    real
}

/// Number formatting matching mpv/CLI arguments: whole integer without `.0`.
pub fn num(valor: f64) -> String {
    if valor.fract() == 0.0 && valor.abs() < 1e15 {
        format!("{}", valor as i64)
    } else {
        format!("{valor}")
    }
}

pub fn dormir(segundos: f64) {
    std::thread::sleep(Duration::from_secs_f64(segundos.max(0.0)));
}

pub fn local(epoch: f64) -> DateTime<Tz> {
    let segundos = epoch.floor();
    let nanos = ((epoch - segundos) * 1e9) as u32;
    Sao_Paulo
        .timestamp_opt(segundos as i64, nanos.min(999_999_999))
        .single()
        .unwrap_or_else(|| DateTime::UNIX_EPOCH.with_timezone(&Sao_Paulo))
}

pub fn agora_local() -> DateTime<Tz> {
    local(agora())
}

pub fn iso(epoch: f64) -> String {
    local(epoch).format("%Y-%m-%dT%H:%M:%S%:z").to_string()
}

pub fn hhmm(epoch: f64) -> String {
    local(epoch).format("%H:%M").to_string()
}

/// Parses ISO timestamp; naive timestamps default to America/Sao_Paulo.
pub fn de_iso(texto: &str) -> Option<DateTime<Tz>> {
    if let Ok(data) = DateTime::parse_from_rfc3339(texto) {
        return Some(data.with_timezone(&Sao_Paulo));
    }
    for formato in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f"] {
        if let Ok(data) = chrono::NaiveDateTime::parse_from_str(texto, formato) {
            return Sao_Paulo.from_local_datetime(&data).earliest();
        }
    }
    None
}

pub fn duracao(segundos: f64) -> String {
    let minutos = (segundos as i64).div_euclid(60);
    if minutos >= 60 {
        format!("{}h {:02}m", minutos / 60, minutos % 60)
    } else {
        format!("{minutos} min")
    }
}

pub fn arredondar(valor: f64) -> i64 {
    valor.round_ties_even() as i64
}

// ---------------------------------------------------------------- JSON

/// Single-line JSON with `, ` and `: ` preserving UTF-8 characters (Personal Layer format).
pub fn json_linha(valor: &Value) -> String {
    fn escreve(v: &Value, saida: &mut String) {
        match v {
            Value::Array(itens) => {
                saida.push('[');
                for (i, item) in itens.iter().enumerate() {
                    if i > 0 {
                        saida.push_str(", ");
                    }
                    escreve(item, saida);
                }
                saida.push(']');
            }
            Value::Object(mapa) => {
                saida.push('{');
                for (i, (chave, item)) in mapa.iter().enumerate() {
                    if i > 0 {
                        saida.push_str(", ");
                    }
                    saida.push_str(&Value::String(chave.clone()).to_string());
                    saida.push_str(": ");
                    escreve(item, saida);
                }
                saida.push('}');
            }
            outro => saida.push_str(&outro.to_string()),
        }
    }
    let mut saida = String::new();
    escreve(valor, &mut saida);
    saida
}

pub fn json_indentado(valor: &Value) -> String {
    serde_json::to_string_pretty(valor).unwrap_or_else(|_| "null".into())
}

pub fn ler_json(caminho: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(caminho).ok()?).ok()
}

/// Atomic write via sibling temp file + rename.
pub fn gravar_texto(caminho: &Path, texto: &str) -> io::Result<()> {
    if let Some(pai) = caminho.parent() {
        std::fs::create_dir_all(pai)?;
    }
    let nome = caminho
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = caminho.with_file_name(format!(".{nome}.tmp"));
    std::fs::write(&tmp, texto)?;
    #[cfg(windows)]
    {
        if caminho.exists() {
            let _ = std::fs::remove_file(caminho);
        }
    }
    std::fs::rename(&tmp, caminho)
}

pub fn gravar_json(caminho: &Path, valor: &Value) -> io::Result<()> {
    gravar_texto(caminho, &json_linha(valor))
}

pub fn texto<'a>(mapa: &'a Mapa, chave: &str) -> &'a str {
    mapa.get(chave).and_then(Value::as_str).unwrap_or("")
}

pub fn numero(mapa: &Mapa, chave: &str) -> Option<f64> {
    mapa.get(chave).and_then(Value::as_f64)
}

pub fn inteiro(valor: &Value) -> Option<i64> {
    match valor {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f.trunc() as i64)),
        Value::String(s) => s.trim().parse().ok(),
        Value::Bool(b) => Some(*b as i64),
        _ => None,
    }
}

pub fn vazio(valor: Option<&Value>) -> bool {
    match valor {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.is_empty(),
        Some(Value::Bool(b)) => !b,
        Some(Value::Number(n)) => n.as_f64() == Some(0.0),
        Some(Value::Array(a)) => a.is_empty(),
        Some(Value::Object(o)) => o.is_empty(),
    }
}

// ---------------------------------------------------------------- paths

pub fn home() -> PathBuf {
    plataforma::home()
}

pub fn pasta_de_estado() -> PathBuf {
    plataforma::state_dir()
}

pub fn pasta_de_config() -> PathBuf {
    plataforma::config_dir()
}

pub fn pasta_de_cache() -> PathBuf {
    plataforma::cache_dir()
}

pub fn pasta_de_share() -> PathBuf {
    plataforma::share_dir()
}

pub fn runtime() -> Option<PathBuf> {
    plataforma::runtime_dir()
}

pub fn expandir(caminho: &str) -> PathBuf {
    if caminho == "~" {
        home()
    } else if let Some(resto) = caminho
        .strip_prefix("~/")
        .or_else(|| caminho.strip_prefix("~\\"))
    {
        home().join(resto)
    } else {
        PathBuf::from(caminho)
    }
}

pub fn proprio() -> PathBuf {
    let caminho = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("foco"));
    let texto = caminho.to_string_lossy();
    match texto.strip_suffix(" (deleted)") {
        Some(limpo) => PathBuf::from(limpo),
        None => caminho,
    }
}

// ---------------------------------------------------------------- commands

pub fn which(nome: &str) -> Option<PathBuf> {
    plataforma::which(nome)
}

pub struct Saida {
    pub codigo: Option<i32>,
    pub out: String,
    pub err: String,
}

/// Runs a command with a timeout and no shell. Returns `None` if spawn fails or times out.
pub fn rodar<S: AsRef<OsStr>>(
    args: &[S],
    entrada: Option<&str>,
    prazo: f64,
    pasta: Option<&Path>,
) -> Option<Saida> {
    let mut comando = Command::new(&args[0]);
    comando
        .args(&args[1..])
        .stdin(if entrada.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(pasta) = pasta {
        comando.current_dir(pasta);
    }
    let mut filho = comando.spawn().ok()?;
    if let (Some(texto), Some(mut stdin)) = (entrada, filho.stdin.take()) {
        let texto = texto.to_string();
        std::thread::spawn(move || {
            let _ = stdin.write_all(texto.as_bytes());
        });
    }
    let mut saida = filho.stdout.take()?;
    let mut erro = filho.stderr.take()?;
    let le_saida = std::thread::spawn(move || {
        let mut texto = Vec::new();
        let _ = saida.read_to_end(&mut texto);
        texto
    });
    let le_erro = std::thread::spawn(move || {
        let mut texto = Vec::new();
        let _ = erro.read_to_end(&mut texto);
        texto
    });
    let fim = Instant::now() + Duration::from_secs_f64(prazo);
    let estado = loop {
        match filho.try_wait() {
            Ok(Some(estado)) => break estado,
            Ok(None) if Instant::now() < fim => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = filho.kill();
                let _ = filho.wait();
                return None;
            }
        }
    };
    Some(Saida {
        codigo: estado.code(),
        out: String::from_utf8_lossy(&le_saida.join().unwrap_or_default()).into_owned(),
        err: String::from_utf8_lossy(&le_erro.join().unwrap_or_default()).into_owned(),
    })
}

pub fn rodar_quieto<S: AsRef<OsStr>>(args: &[S], prazo: f64) -> String {
    rodar(args, None, prazo, None)
        .map(|s| s.out)
        .unwrap_or_default()
}

pub fn soltar<S: AsRef<OsStr>>(args: &[S], sessao_nova: bool) -> bool {
    plataforma::spawn_detached(args, sessao_nova)
}

#[cfg(test)]
pub fn pasta_de_teste(nome: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let pasta = std::env::temp_dir().join(format!(
        "foco-teste-{}-{}-{nome}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&pasta);
    std::fs::create_dir_all(&pasta).unwrap();
    pasta
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    #[test]
    fn json_tem_o_formato_de_sempre() {
        let valor = json!({"motivo": "ação", "total": 1500.0, "lista": [1, "a"], "prazo": null});
        assert_eq!(
            json_linha(&valor),
            r#"{"motivo": "ação", "total": 1500.0, "lista": [1, "a"], "prazo": null}"#
        );
    }

    #[test]
    fn horas_no_fuso_de_sao_paulo() {
        assert_eq!(iso(1_796_334_805.0), "2026-12-03T18:53:25-03:00");
        assert_eq!(hhmm(1_796_334_805.0), "18:53");
        let lido = de_iso("2026-12-03T18:53:25-03:00").unwrap();
        assert_eq!(lido.timestamp(), 1_796_334_805);
        assert_eq!(
            de_iso("2026-12-03T21:53:25+00:00").unwrap().timestamp(),
            1_796_334_805
        );
    }

    #[test]
    fn duracao_em_minutos_e_horas() {
        assert_eq!(duracao(59.0), "0 min");
        assert_eq!(duracao(1500.0), "25 min");
        assert_eq!(duracao(5400.0), "1h 30m");
    }
}
