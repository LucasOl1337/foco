//! Bring your own AI model (`ia.json`): one brain for the DJ, one for the Taste Curator.
//!
//! Any OpenAI-compatible endpoint works: 9Router, OpenRouter, Ollama, LM Studio, OpenAI,
//! Anthropic, Gemini or a private gateway. Each provider holds an ordered list of
//! endpoints, so a second one takes over when the first is down. Keys stay out of the
//! file by default: they come from an environment variable, a command or a 0600 file.
//!
//! The Combo TV app reads and writes this same file.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde_json::{json, Value};

use crate::base::{self, Mapa};

pub const DJ: &str = "dj";
pub const CURADOR: &str = "curator";
/// Thinking models need more room than the hosted gateway.
pub const PRAZO: f64 = 75.0;

/// (id, default base URL, environment variable that usually holds the key).
const PROVEDORES: [(&str, &str, &str); 7] = [
    ("9router", "http://localhost:20128/v1", "NINEROUTER_KEY"),
    (
        "openrouter",
        "https://openrouter.ai/api/v1",
        "OPENROUTER_API_KEY",
    ),
    ("openai", "https://api.openai.com/v1", "OPENAI_API_KEY"),
    (
        "anthropic",
        "https://api.anthropic.com/v1",
        "ANTHROPIC_API_KEY",
    ),
    (
        "gemini",
        "https://generativelanguage.googleapis.com/v1beta/openai",
        "GEMINI_API_KEY",
    ),
    ("ollama", "http://localhost:11434/v1", ""),
    ("lmstudio", "http://localhost:1234/v1", ""),
];

#[derive(Debug, Clone)]
struct Endereco {
    nome: String,
    url: String,
    dados: Mapa,
}

/// The model answering for one role, with every endpoint that can serve it.
#[derive(Debug, Clone)]
pub struct Cerebro {
    pub provedor: String,
    pub modelo: String,
    esforco: String,
    enderecos: Vec<Endereco>,
}

pub fn caminho() -> PathBuf {
    #[cfg(test)]
    {
        std::env::temp_dir().join(format!("foco-ia-teste-{}/ia.json", std::process::id()))
    }
    #[cfg(not(test))]
    {
        base::pasta_de_config().join("ia.json")
    }
}

fn ler(arquivo: &Path) -> Mapa {
    match base::ler_json(arquivo) {
        Some(Value::Object(m)) => m,
        _ => Mapa::new(),
    }
}

fn gravar(arquivo: &Path, dados: &Mapa) -> Result<(), String> {
    if let Some(pai) = arquivo.parent() {
        std::fs::create_dir_all(pai).map_err(|e| e.to_string())?;
    }
    let texto = base::json_indentado(&Value::Object(dados.clone())) + "\n";
    base::gravar_texto(arquivo, &texto).map_err(|e| e.to_string())
}

fn env(nome: &str) -> String {
    std::env::var(nome).unwrap_or_default().trim().to_string()
}

fn filho<'a>(dados: &'a Mapa, chave: &str) -> Option<&'a Mapa> {
    dados.get(chave).and_then(Value::as_object)
}

/// `FOCO_CURATOR_*` / `FOCO_DJ_*` win over the file; the curator follows the DJ variables.
fn do_ambiente(papel: &str) -> Option<Cerebro> {
    let prefixos: &[&str] = if papel == CURADOR {
        &["FOCO_CURATOR", "FOCO_DJ"]
    } else {
        &["FOCO_DJ"]
    };
    let de = |sufixo: &str| {
        prefixos
            .iter()
            .map(|p| env(&format!("{p}_{sufixo}")))
            .find(|v| !v.is_empty())
            .unwrap_or_default()
    };
    let url = de("URL");
    if url.is_empty() {
        return None;
    }
    let mut dados = Mapa::new();
    dados.insert("key".into(), json!(de("KEY")));
    Some(Cerebro {
        provedor: "env".into(),
        modelo: match de("MODEL") {
            m if m.is_empty() => crate::dj::MODELO_PADRAO.to_string(),
            m => m,
        },
        esforco: de("EFFORT"),
        enderecos: vec![Endereco {
            nome: "custom".into(),
            url,
            dados,
        }],
    })
}

/// The user's own model for this role, or `None` to keep the app default.
pub fn cerebro(papel: &str) -> Option<Cerebro> {
    do_ambiente(papel).or_else(|| cerebro_em(&caminho(), papel))
}

pub fn cerebro_em(arquivo: &Path, papel: &str) -> Option<Cerebro> {
    let dados = ler(arquivo);
    let escolha = filho(&dados, papel)?;
    let provedor = base::texto(escolha, "provider").to_string();
    let modelo = base::texto(escolha, "model").to_string();
    if provedor.is_empty() || modelo.is_empty() {
        return None;
    }
    let enderecos = filho(&dados, "providers")
        .and_then(|p| filho(p, &provedor))
        .and_then(|p| p.get("endpoints"))
        .and_then(Value::as_array)
        .map(|lista| {
            lista
                .iter()
                .filter_map(Value::as_object)
                .filter(|e| !base::texto(e, "url").is_empty())
                .map(|e| {
                    let url = base::texto(e, "url").trim_end_matches('/').to_string();
                    let nome = match base::texto(e, "name") {
                        "" => host(&url),
                        nome => nome.to_string(),
                    };
                    Endereco {
                        nome,
                        url,
                        dados: e.clone(),
                    }
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    (!enderecos.is_empty()).then(|| Cerebro {
        esforco: base::texto(escolha, "effort").to_string(),
        provedor,
        modelo,
        enderecos,
    })
}

fn host(url: &str) -> String {
    let sem = url.split("://").nth(1).unwrap_or(url);
    sem.split(['/', ':']).next().unwrap_or(sem).to_string()
}

/// "cc/claude-opus-5-6(medium)" -> "Opus 5.6 · medium".
pub fn rotulo(modelo: &str) -> String {
    let cru = modelo.rsplit('/').next().unwrap_or(modelo);
    let (nome, esforco) = match cru.split_once('(') {
        Some((nome, resto)) => (nome, resto.trim_end_matches(')')),
        None => (cru, ""),
    };
    let numero = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '.');
    let mut saida = String::new();
    let mut anterior_numero = false;
    for parte in nome.trim_start_matches("claude-").split('-') {
        let eh_numero = numero(parte);
        if !saida.is_empty() {
            saida.push(if anterior_numero && eh_numero && parte.len() <= 2 {
                '.'
            } else {
                ' '
            });
        }
        if parte.eq_ignore_ascii_case("gpt") {
            saida.push_str("GPT");
        } else {
            let mut letras = parte.chars();
            if let Some(primeira) = letras.next() {
                saida.extend(primeira.to_uppercase());
                saida.push_str(letras.as_str());
            }
        }
        anterior_numero = eh_numero;
    }
    if !esforco.is_empty() {
        saida.push_str(" · ");
        saida.push_str(esforco);
    }
    saida
}

/// Short label of the brain in use for a panel header.
pub fn em_uso(papel: &str, padrao: &str) -> String {
    cerebro(papel).map_or_else(|| padrao.to_string(), |c| rotulo(&c.modelo))
}

// ------------------------------------------------------------ keys

fn cache_de_chaves() -> &'static Mutex<Vec<(String, String)>> {
    static CACHE: OnceLock<Mutex<Vec<(String, String)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(Vec::new()))
}

fn comando_da_chave(dados: &Mapa) -> Vec<String> {
    dados
        .get("key_command")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

fn chave(dados: &Mapa) -> Result<String, String> {
    let fixa = base::texto(dados, "key");
    if !fixa.is_empty() {
        return Ok(fixa.to_string());
    }
    let variavel = base::texto(dados, "key_env");
    if !variavel.is_empty() {
        let valor = env(variavel);
        return if valor.is_empty() {
            Err(format!("${variavel} is empty"))
        } else {
            Ok(valor)
        };
    }
    let arquivo = base::texto(dados, "key_file");
    if !arquivo.is_empty() {
        return std::fs::read_to_string(base::expandir(arquivo))
            .map(|t| t.trim().to_string())
            .map_err(|e| format!("key file: {e}"));
    }
    let comando = comando_da_chave(dados);
    if comando.is_empty() {
        return Ok(String::new());
    }
    let id = comando.join("\u{1f}");
    if let Ok(cache) = cache_de_chaves().lock() {
        if let Some((_, valor)) = cache.iter().find(|(n, _)| *n == id) {
            return Ok(valor.clone());
        }
    }
    let valor = match base::rodar(&comando, None, 10.0, None) {
        Some(s) if s.codigo == Some(0) => s.out.trim().to_string(),
        _ => String::new(),
    };
    if valor.is_empty() {
        return Err(format!("key command failed: {}", comando[0]));
    }
    if let Ok(mut cache) = cache_de_chaves().lock() {
        cache.push((id, valor.clone()));
    }
    Ok(valor)
}

/// A rotated key must not stay cached after the server refuses it.
fn esquecer_chave(dados: &Mapa) {
    let id = comando_da_chave(dados).join("\u{1f}");
    if let Ok(mut cache) = cache_de_chaves().lock() {
        cache.retain(|(n, _)| *n != id);
    }
}

// ------------------------------------------------------------ HTTP

fn pedir(e: &Endereco, rota: &str, corpo: Option<&str>, prazo: f64) -> Result<Value, String> {
    let chave = chave(&e.dados)?;
    let agente = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout(Duration::from_secs_f64(prazo))
        .try_proxy_from_env(true)
        .build();
    let url = format!("{}/{rota}", e.url.trim_end_matches('/'));
    let mut pedido = if corpo.is_some() {
        agente.post(&url)
    } else {
        agente.get(&url)
    }
    .set("Accept", "application/json")
    .set("User-Agent", concat!("foco/", env!("CARGO_PKG_VERSION")));
    if !chave.is_empty() {
        pedido = pedido.set("Authorization", &format!("Bearer {chave}"));
    }
    let resposta = match corpo {
        Some(corpo) => pedido
            .set("Content-Type", "application/json")
            .send_bytes(corpo.as_bytes()),
        None => pedido.call(),
    };
    match resposta {
        Ok(r) => {
            let texto = r.into_string().map_err(|e| e.to_string())?;
            serde_json::from_str(&texto).map_err(|_| "invalid JSON".to_string())
        }
        Err(ureq::Error::Status(codigo, r)) => {
            if matches!(codigo, 401 | 403) {
                esquecer_chave(&e.dados);
            }
            let mut cru = Vec::new();
            let _ = r.into_reader().take(8192).read_to_end(&mut cru);
            let detalhe = serde_json::from_slice::<Value>(&cru)
                .ok()
                .and_then(|v| {
                    v.pointer("/error/message")
                        .or_else(|| v.get("message"))
                        .and_then(Value::as_str)
                        .map(|s| s.chars().take(120).collect::<String>())
                })
                .unwrap_or_default();
            Err(format!("HTTP {codigo} {detalhe}").trim().to_string())
        }
        Err(ureq::Error::Transport(e)) => Err(e.kind().to_string()),
    }
}

fn em_cada_endereco<T>(
    c: &Cerebro,
    mut tentar: impl FnMut(&Endereco) -> Result<T, String>,
) -> Result<(T, String), String> {
    let mut erros = Vec::new();

    for e in &c.enderecos {
        match tentar(e) {
            Ok(valor) => return Ok((valor, e.nome.clone())),
            Err(texto) => erros.push(format!("{}: {texto}", e.nome)),
        }
    }
    Err(erros.join("; "))
}

/// Chat completion on the first endpoint that answers. Returns (text, endpoint name).
pub fn completar(c: &Cerebro, mensagens: &[Value], prazo: f64) -> Result<(String, String), String> {
    let mut corpo = json!({"model": c.modelo, "messages": mensagens, "stream": false});
    if !c.esforco.is_empty() {
        corpo["reasoning_effort"] = json!(c.esforco);
    }
    let corpo = corpo.to_string();
    em_cada_endereco(c, |e| {
        let dados = pedir(e, "chat/completions", Some(&corpo), prazo)?;
        let texto = match dados.pointer("/choices/0/message/content") {
            Some(Value::String(s)) => s.trim().to_string(),
            Some(Value::Array(partes)) => partes
                .iter()
                .filter_map(|p| p.get("text").and_then(Value::as_str))
                .collect::<String>()
                .trim()
                .to_string(),
            _ => String::new(),
        };
        if texto.is_empty() {
            Err("empty model response".to_string())
        } else {
            Ok(texto)
        }
    })
}

pub fn listar_modelos(c: &Cerebro) -> Result<Vec<String>, String> {
    em_cada_endereco(c, |e| {
        let dados = pedir(e, "models", None, 20.0)?;
        let lista = dados
            .get("data")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        Ok(lista
            .iter()
            .filter_map(|m| m.get("id").and_then(Value::as_str).map(String::from))
            .collect::<Vec<_>>())
    })
    .map(|(lista, _)| lista)
}

// ------------------------------------------------------------ changing the choice

/// Models already used, so the panels (and the TV) can switch between them.
fn opcoes(dados: &Mapa) -> Vec<(String, String)> {
    dados
        .get("choices")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .map(|o| {
            (
                base::texto(o, "provider").to_string(),
                base::texto(o, "model").to_string(),
            )
        })
        .filter(|(p, m)| !p.is_empty() && !m.is_empty())
        .collect()
}

pub fn definir_modelo_em(
    arquivo: &Path,
    papel: &str,
    provedor: &str,
    modelo: &str,
) -> Result<(), String> {
    let mut dados = ler(arquivo);
    let existe = filho(&dados, "providers").is_some_and(|p| p.contains_key(provedor));
    if !existe {
        return Err(format!("unknown provider: {provedor}"));
    }
    let mut escolha = filho(&dados, papel).cloned().unwrap_or_default();
    escolha.insert("provider".into(), json!(provedor));
    escolha.insert("model".into(), json!(modelo));
    dados.insert(papel.into(), Value::Object(escolha));
    if !opcoes(&dados).contains(&(provedor.to_string(), modelo.to_string())) {
        let lista = dados.entry("choices").or_insert_with(|| json!([]));
        if let Some(lista) = lista.as_array_mut() {
            lista.push(json!({"provider": provedor, "model": modelo}));
        }
    }
    gravar(arquivo, &dados)
}

/// What a chat panel does with `/model`, `/models` and their Portuguese aliases.
pub enum DoChat {
    Resposta(String),
    /// Needs the network: run [`texto_dos_modelos`] in the background.
    Listar,
}

pub fn comando_do_chat(papel: &str, texto: &str, lang: &str) -> Option<DoChat> {
    comando_do_chat_em(&caminho(), papel, texto, lang)
}

fn comando_do_chat_em(arquivo: &Path, papel: &str, texto: &str, lang: &str) -> Option<DoChat> {
    let pt = lang == "pt";
    let mut partes = texto.split_whitespace();
    let comando = partes.next()?.to_lowercase();
    let pedido = partes.collect::<Vec<_>>().join(" ");
    match comando.as_str() {
        "/models" | "/modelos" => return Some(DoChat::Listar),
        "/model" | "/modelo" | "/ai" | "/ia" => {}
        _ => return None,
    }
    if do_ambiente(papel).is_some() {
        return Some(DoChat::Resposta(if pt {
            "O modelo está fixado pelas variáveis FOCO_*_URL deste terminal.".into()
        } else {
            "The model is pinned by this terminal's FOCO_*_URL variables.".into()
        }));
    }
    let dados = ler(arquivo);
    let opcoes = opcoes(&dados);
    let atual = cerebro_em(arquivo, papel);
    if pedido.is_empty() {
        let Some(atual) = atual else {
            return Some(DoChat::Resposta(if pt {
                "Usando a IA padrão do Foco. Traga a sua no terminal: foco ai use 9router --model MODELO".into()
            } else {
                "Using Foco's default AI. Bring your own from a shell: foco ai use 9router --model MODEL".into()
            }));
        };
        let mut linhas = vec![format!("{} ({})", rotulo(&atual.modelo), atual.provedor)];
        for (i, (_, modelo)) in opcoes.iter().enumerate() {
            linhas.push(format!("{}. {}", i + 1, rotulo(modelo)));
        }
        linhas.push(
            if pt {
                "/modelo NÚMERO ou ID troca · /modelos lista todos"
            } else {
                "/model NUMBER or ID switches · /models lists all"
            }
            .into(),
        );
        return Some(DoChat::Resposta(linhas.join("\n")));
    }
    let numerada = pedido
        .parse::<usize>()
        .ok()
        .and_then(|n| n.checked_sub(1))
        .and_then(|n| opcoes.get(n).cloned());
    let escolhida = numerada.or_else(|| atual.map(|a| (a.provedor, pedido.clone())));
    let Some((provedor, modelo)) = escolhida else {
        return Some(DoChat::Resposta(if pt {
            "Configure primeiro no terminal: foco ai use 9router --model MODELO".into()
        } else {
            "Set it up from a shell first: foco ai use 9router --model MODEL".into()
        }));
    };
    Some(DoChat::Resposta(
        match definir_modelo_em(arquivo, papel, &provedor, &modelo) {
            Ok(()) if pt => format!("Agora penso com {}.", rotulo(&modelo)),
            Ok(()) => format!("Now thinking with {}.", rotulo(&modelo)),
            Err(erro) => erro,
        },
    ))
}

/// Blocking: call it from a background thread.
pub fn texto_dos_modelos(papel: &str, lang: &str) -> String {
    let pt = lang == "pt";
    let Some(c) = cerebro(papel) else {
        return if pt {
            "Nenhuma IA própria configurada. Use: foco ai use".into()
        } else {
            "No AI of your own configured. Use: foco ai use".into()
        };
    };
    match listar_modelos(&c) {
        Ok(lista) if !lista.is_empty() => lista.join("\n"),
        Ok(_) => format!("{}: 0", c.provedor),
        Err(erro) => erro,
    }
}

// ------------------------------------------------------------ `foco ai`

fn ajuda(pt: bool) -> &'static str {
    if pt {
        "Traga a sua IA para o DJ e para o consultor de músicas.

  foco ai                                    mostra o que cada um usa
  foco ai use PROVEDOR --model ID [opções]   liga a sua IA
  foco ai model ID [--for dj|curator]        troca só o modelo
  foco ai models                             lista os modelos do provedor
  foco ai test                               faz uma chamada de verdade em cada um
  foco ai off [--for dj|curator]             volta à IA padrão do Foco

Provedores: 9router, openrouter, openai, anthropic, gemini, ollama, lmstudio
ou qualquer nome com --url (API compatível com OpenAI).

Opções de use:
  --for dj|curator|both     quem usa (padrão: both)
  --url URL                 repita para ter um endereço reserva
  --key-env VAR             chave numa variável de ambiente
  --key-command \"CMD ARGS\"  chave impressa por um comando (cofre, chaveiro)
  --key-stdin               lê a chave da entrada e guarda em arquivo 0600
  --effort low|medium|high  esforço de raciocínio, se o modelo aceitar
As opções de chave valem para o último --url."
    } else {
        "Bring your own AI to the DJ and to the Taste Curator.

  foco ai                                    show what each one uses
  foco ai use PROVIDER --model ID [options]  connect your AI
  foco ai model ID [--for dj|curator]        switch only the model
  foco ai models                             list the provider's models
  foco ai test                               make one real call for each role
  foco ai off [--for dj|curator]             go back to Foco's default AI

Providers: 9router, openrouter, openai, anthropic, gemini, ollama, lmstudio
or any name with --url (OpenAI-compatible API).

Options for use:
  --for dj|curator|both     who uses it (default: both)
  --url URL                 repeat it to add a fallback endpoint
  --key-env VAR             key in an environment variable
  --key-command \"CMD ARGS\"  key printed by a command (vault, keyring)
  --key-stdin               read the key from stdin into a 0600 file
  --effort low|medium|high  reasoning effort, when the model supports it
Key options apply to the last --url."
    }
}

fn papeis(para: &str) -> Result<Vec<&'static str>, String> {
    match para {
        "" | "both" | "ambos" => Ok(vec![DJ, CURADOR]),
        "dj" => Ok(vec![DJ]),
        "curator" | "curador" | "consultor" => Ok(vec![CURADOR]),
        outro => Err(format!("--for {outro}: dj | curator | both")),
    }
}

fn guardar_chave(arquivo: &Path, provedor: &str, n: usize) -> Result<String, String> {
    let mut chave = String::new();
    std::io::stdin()
        .take(16_384)
        .read_to_string(&mut chave)
        .map_err(|e| e.to_string())?;
    let chave = chave.trim();
    if chave.is_empty() {
        return Err("--key-stdin: empty key".into());
    }
    let pasta = arquivo.with_file_name("keys");
    std::fs::create_dir_all(&pasta).map_err(|e| e.to_string())?;
    let destino = pasta.join(format!("{provedor}-{n}.key"));
    let _ = std::fs::remove_file(&destino);
    let mut opcoes = std::fs::OpenOptions::new();
    opcoes.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opcoes.mode(0o600);
    }
    let mut saida = opcoes.open(&destino).map_err(|e| e.to_string())?;
    std::io::Write::write_all(&mut saida, chave.as_bytes()).map_err(|e| e.to_string())?;
    Ok(destino.to_string_lossy().into_owned())
}

fn usar(arquivo: &Path, args: &[String]) -> Result<(), String> {
    let provedor = args
        .first()
        .filter(|a| !a.starts_with('-'))
        .ok_or("foco ai use PROVIDER --model ID")?
        .to_lowercase();
    if provedor
        .chars()
        .any(|c| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')))
    {
        return Err(format!("invalid provider name: {provedor}"));
    }
    let conhecido = PROVEDORES.iter().find(|(id, _, _)| *id == provedor);
    let mut novos: Vec<Mapa> = Vec::new();
    let (mut modelo, mut esforco, mut para) = (String::new(), None, String::new());
    let novo = |url: &str| -> Mapa {
        let mut m = Mapa::new();
        m.insert("name".into(), json!(host(url)));
        m.insert("url".into(), json!(url.trim_end_matches('/')));
        m
    };
    let mut resto = args[1..].iter();
    while let Some(opcao) = resto.next() {
        let mut valor = || {
            resto
                .next()
                .cloned()
                .ok_or_else(|| format!("{opcao}: missing value"))
        };
        match opcao.as_str() {
            "--model" => modelo = valor()?,
            "--effort" => esforco = Some(valor()?),
            "--for" => para = valor()?,
            "--url" => {
                let url = valor()?;
                if !(url.starts_with("http://") || url.starts_with("https://")) {
                    return Err(format!("--url {url}: use http(s)://"));
                }
                novos.push(novo(&url));
            }
            "--key-env" | "--key-command" | "--key-stdin" => {
                if novos.is_empty() {
                    let (_, url, _) = conhecido.ok_or("--url first")?;
                    novos.push(novo(url));
                }
                let n = novos.len();
                let (campo, conteudo) = match opcao.as_str() {
                    "--key-env" => ("key_env", json!(valor()?)),
                    "--key-command" => (
                        "key_command",
                        json!(valor()?.split_whitespace().collect::<Vec<_>>()),
                    ),
                    _ => ("key_file", json!(guardar_chave(arquivo, &provedor, n)?)),
                };
                novos[n - 1].insert(campo.into(), conteudo);
            }
            outra => return Err(format!("unknown option: {outra}")),
        }
    }
    let papeis = papeis(&para)?;
    let mut dados = ler(arquivo);
    let ja_existe = filho(&dados, "providers").is_some_and(|p| p.contains_key(&provedor));
    if novos.is_empty() && !ja_existe {
        let (_, url, variavel) = conhecido.ok_or("--url URL is required for this provider")?;
        let mut e = novo(url);
        if !variavel.is_empty() && !env(variavel).is_empty() {
            e.insert("key_env".into(), json!(variavel));
        }
        novos.push(e);
    }
    if modelo.is_empty() {
        modelo = papeis
            .iter()
            .filter_map(|p| filho(&dados, p))
            .find(|e| base::texto(e, "provider") == provedor)
            .map(|e| base::texto(e, "model").to_string())
            .ok_or("--model ID is required")?;
    }
    if !novos.is_empty() {
        let provedores = dados.entry("providers").or_insert_with(|| json!({}));
        if let Some(p) = provedores.as_object_mut() {
            p.insert(provedor.clone(), json!({"endpoints": novos}));
        }
    }
    for papel in &papeis {
        let escolha = dados.entry(*papel).or_insert_with(|| json!({}));
        if let Some(e) = escolha.as_object_mut() {
            e.remove("effort");
            if let Some(esforco) = &esforco {
                e.insert("effort".into(), json!(esforco));
            }
        }
    }
    gravar(arquivo, &dados)?;
    papeis
        .iter()
        .try_for_each(|p| definir_modelo_em(arquivo, p, &provedor, &modelo))
}

fn mostrar(pt: bool) {
    for (papel, nome) in [
        (DJ, "DJ"),
        (CURADOR, if pt { "Consultor" } else { "Curator" }),
    ] {
        match cerebro(papel) {
            Some(c) => {
                let enderecos: Vec<&str> = c.enderecos.iter().map(|e| e.nome.as_str()).collect();
                println!(
                    "{nome:<10} {} · {} ({})",
                    c.modelo,
                    c.provedor,
                    enderecos.join(" → ")
                );
            }
            None if pt => println!("{nome:<10} IA padrão do Foco"),
            None => println!("{nome:<10} Foco default AI"),
        }
    }
}

/// `foco ai ...` (alias `foco ia ...`).
pub fn linha_de_comando(args: &[String], lang: &str) -> i32 {
    let pt = lang == "pt";
    let arquivo = caminho();
    let verbo = args.first().map(String::as_str).unwrap_or("status");
    let depois = args.get(1..).unwrap_or_default();
    let para = depois
        .iter()
        .position(|a| a == "--for")
        .and_then(|i| depois.get(i + 1))
        .cloned()
        .unwrap_or_default();
    let feito = match verbo {
        "status" => Ok(()),
        "use" | "usar" => usar(&arquivo, depois),
        "model" | "modelo" => papeis(&para).and_then(|papeis| {
            let modelo = depois
                .first()
                .filter(|a| !a.starts_with('-'))
                .ok_or("foco ai model ID")?;
            papeis.iter().try_for_each(|p| {
                let atual = cerebro_em(&arquivo, p)
                    .or_else(|| cerebro_em(&arquivo, DJ))
                    .or_else(|| cerebro_em(&arquivo, CURADOR))
                    .ok_or("foco ai use PROVIDER --model ID")?;
                definir_modelo_em(&arquivo, p, &atual.provedor, modelo)
            })
        }),
        "off" | "desligar" => papeis(&para).and_then(|papeis| {
            let mut dados = ler(&arquivo);
            for papel in papeis {
                dados.remove(papel);
            }
            gravar(&arquivo, &dados)
        }),
        "models" | "modelos" => {
            println!(
                "{}",
                texto_dos_modelos(if para.is_empty() { DJ } else { &para }, lang)
            );
            return 0;
        }
        "test" | "testar" => return testar(pt),
        "help" | "ajuda" | "--help" | "-h" => {
            println!("{}", ajuda(pt));
            return 0;
        }
        outro => Err(format!("foco ai {outro}?\n\n{}", ajuda(pt))),
    };
    match feito {
        Ok(()) => {
            mostrar(pt);
            0
        }
        Err(erro) => {
            eprintln!("{erro}");
            2
        }
    }
}

fn testar(pt: bool) -> i32 {
    let mut falhou = false;
    for papel in [DJ, CURADOR] {
        let Some(c) = cerebro(papel) else {
            println!(
                "{papel}: {}",
                if pt {
                    "IA padrão do Foco"
                } else {
                    "Foco default AI"
                }
            );
            continue;
        };
        let antes = base::mono();
        let pergunta = [json!({"role": "user", "content": "Reply only with JSON: {\"ok\":true}"})];
        match completar(&c, &pergunta, PRAZO) {
            Ok((texto, rota)) if crate::dj::extrair_objeto(&texto).is_some() => println!(
                "{papel}: ok · {} · {rota} · {:.1} s",
                c.modelo,
                base::mono() - antes
            ),
            Ok((texto, rota)) => {
                falhou = true;
                println!("{papel}: {} · {rota} · not JSON: {texto:.80}", c.modelo);
            }
            Err(erro) => {
                falhou = true;
                println!("{papel}: {} · {}", c.modelo, erro);
            }
        }
    }
    i32::from(falhou)
}

#[cfg(test)]
pub(crate) mod testes {
    use super::*;
    use crate::base::pasta_de_teste;
    use std::io::Write;

    fn args(linha: &str) -> Vec<String> {
        linha.split_whitespace().map(String::from).collect()
    }

    /// Serves one canned answer per connection and returns the raw requests.
    pub(crate) fn servidor(
        respostas: Vec<(u16, &str)>,
    ) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let ouvinte = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let respostas: Vec<(u16, String)> = respostas
            .into_iter()
            .map(|(c, t)| (c, t.to_string()))
            .collect();
        let url = format!("http://{}/v1", ouvinte.local_addr().unwrap());
        let fio = std::thread::spawn(move || {
            let mut pedidos = Vec::new();
            for (codigo, corpo) in respostas {
                let (mut s, _) = ouvinte.accept().unwrap();
                let mut cru = Vec::new();
                let mut pedaco = [0u8; 4096];
                loop {
                    let n = s.read(&mut pedaco).unwrap();
                    cru.extend_from_slice(&pedaco[..n]);
                    let texto = String::from_utf8_lossy(&cru).into_owned();
                    if let Some(fim) = texto.find("\r\n\r\n") {
                        let tamanho = texto
                            .to_lowercase()
                            .split("content-length: ")
                            .nth(1)
                            .and_then(|r| r.split("\r\n").next().and_then(|n| n.parse().ok()))
                            .unwrap_or(0usize);
                        if cru.len() >= fim + 4 + tamanho || n == 0 {
                            break;
                        }
                    }
                }
                pedidos.push(String::from_utf8_lossy(&cru).into_owned());
                write!(
                    s,
                    "HTTP/1.1 {codigo} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{corpo}",
                    corpo.len()
                )
                .unwrap();
            }
            pedidos
        });
        (url, fio)
    }

    #[test]
    fn use_grava_os_dois_papeis_e_cada_um_troca_sozinho() {
        let arquivo = pasta_de_teste("ia-use").join("ia.json");
        assert!(cerebro_em(&arquivo, DJ).is_none());
        usar(
            &arquivo,
            &args("9router --url http://a:1/v1/ --key-env CHAVE_A --url http://b:2/v1 --model cc/claude-opus-5-6(medium)"),
        )
        .unwrap();
        let dj = cerebro_em(&arquivo, DJ).unwrap();
        assert_eq!(dj.enderecos.len(), 2);
        assert_eq!(dj.enderecos[0].url, "http://a:1/v1");
        assert_eq!(base::texto(&dj.enderecos[0].dados, "key_env"), "CHAVE_A");
        assert_eq!(cerebro_em(&arquivo, CURADOR).unwrap().modelo, dj.modelo);

        usar(&arquivo, &args("ollama --model llama --for curator")).unwrap();
        assert_eq!(cerebro_em(&arquivo, CURADOR).unwrap().provedor, "ollama");
        assert_eq!(cerebro_em(&arquivo, DJ).unwrap().provedor, "9router");
        assert_eq!(opcoes(&ler(&arquivo)).len(), 2);
        assert!(usar(&arquivo, &args("desconhecido --model x")).is_err());
        assert!(usar(&arquivo, &args("9router --url ftp://x --model x")).is_err());
    }

    #[test]
    fn segundo_endereco_assume_e_a_chave_vai_no_cabecalho() {
        let (ruim, um) = servidor(vec![(503, r#"{"error":{"message":"down"}}"#)]);
        let (bom, dois) = servidor(vec![(
            200,
            r#"{"choices":[{"message":{"content":" {\"ok\":true} "}}]}"#,
        )]);
        let arquivo = pasta_de_teste("ia-reserva").join("ia.json");
        std::fs::write(
            &arquivo,
            json!({
                "providers": {"x": {"endpoints": [
                    {"name": "um", "url": ruim},
                    {"name": "dois", "url": bom, "key": "segredo"}
                ]}},
                "dj": {"provider": "x", "model": "m", "effort": "high"}
            })
            .to_string(),
        )
        .unwrap();
        let c = cerebro_em(&arquivo, DJ).unwrap();
        let pergunta = [json!({"role": "user", "content": "oi"})];
        let (texto, rota) = completar(&c, &pergunta, 5.0).unwrap();
        assert_eq!((texto.as_str(), rota.as_str()), (r#"{"ok":true}"#, "dois"));
        assert!(!um.join().unwrap()[0].contains("Authorization"));
        let pedido = dois.join().unwrap().remove(0);
        assert!(pedido.contains("Authorization: Bearer segredo"));
        assert!(pedido.contains(r#""reasoning_effort":"high""#));
        assert!(pedido.contains(r#""stream":false"#));
    }

    #[test]
    fn falha_diz_o_motivo() {
        let (url, fio) = servidor(vec![
            (429, "{}"),
            (404, r#"{"error":{"message":"model not found"}}"#),
        ]);
        let arquivo = pasta_de_teste("ia-falha").join("ia.json");
        usar(&arquivo, &args(&format!("meu --url {url} --model m"))).unwrap();
        let c = cerebro_em(&arquivo, DJ).unwrap();
        assert!(completar(&c, &[], 5.0).unwrap_err().contains("HTTP 429"));
        let falha = completar(&c, &[], 5.0).unwrap_err();

        assert!(falha.contains("model not found"), "{falha}");
        fio.join().unwrap();
    }

    #[test]
    fn chat_mostra_e_troca_o_modelo_por_numero_ou_nome() {
        let arquivo = pasta_de_teste("ia-chat").join("ia.json");
        let dizer = |t: &str| match comando_do_chat_em(&arquivo, DJ, t, "pt") {
            Some(DoChat::Resposta(r)) => r,
            _ => panic!("sem resposta"),
        };
        assert!(comando_do_chat_em(&arquivo, DJ, "toca rock", "pt").is_none());
        assert!(dizer("/modelo").contains("foco ai use"));
        usar(
            &arquivo,
            &args("9router --model cc/claude-opus-5-6(medium)"),
        )
        .unwrap();
        assert_eq!(
            dizer("/modelo cx/gpt-6.3-astra-high"),
            "Agora penso com GPT 6.3 Astra High."
        );
        assert_eq!(
            cerebro_em(&arquivo, DJ).unwrap().modelo,
            "cx/gpt-6.3-astra-high"
        );
        assert_eq!(
            cerebro_em(&arquivo, CURADOR).unwrap().modelo,
            "cc/claude-opus-5-6(medium)"
        );
        assert_eq!(dizer("/modelo 1"), "Agora penso com Opus 5.6 · medium.");
        assert!(dizer("/modelo").contains("2. GPT 6.3 Astra High"));
        assert!(matches!(
            comando_do_chat_em(&arquivo, DJ, "/modelos", "pt"),
            Some(DoChat::Listar)
        ));
    }

    #[cfg(unix)]
    #[test]
    fn chave_vem_de_comando_ou_arquivo() {
        let dir = pasta_de_teste("ia-chave");
        std::fs::write(dir.join("k"), "do-arquivo\n").unwrap();
        let de = |v: Value| chave(v.as_object().unwrap());
        assert_eq!(
            de(json!({"key_file": dir.join("k")})).unwrap(),
            "do-arquivo"
        );
        assert_eq!(
            de(json!({"key_command": ["printf", "do-comando"]})).unwrap(),
            "do-comando"
        );
        assert!(de(json!({"key_command": ["false"]})).is_err());
        assert!(de(json!({"key_env": "FOCO_VARIAVEL_QUE_NAO_EXISTE"})).is_err());
        assert_eq!(de(json!({})).unwrap(), "");
    }
}
