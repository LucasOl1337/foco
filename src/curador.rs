//! Taste Curator (`Curador de Gosto`): onboarding, 9-criterion Weight Engine calibration,
//! and local `yt-dlp` track discovery into the Trials (`Testes`) queue.
//!
//! Calls `POST https://ia.symbiose.si/v1/foco/curator` (zero API keys in binary),
//! resolves `suggested_queries` locally via `yt-dlp --dump-json --no-playlist "ytsearch1:<query>"`
//! in a background thread so the TUI never freezes, and falls back gracefully when
//! offline or when HTTP 429 daily quota is reached.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::base::{self, Mapa};
use crate::dj::{self, GatewayErro, Mensagem};
use crate::musica::{self, Faixa, NovaFaixa, Programas};

const PRAZO_HTTP: f64 = 25.0;
const PRAZO_YTDLP: f64 = 20.0;
const MAX_SUGESTOES_POR_TURNO: usize = 5;

/// Pluggable HTTP transport for `/v1/foco/curator` (used in tests and custom gateways).
pub type CuratorTransport = Arc<dyn Fn(&Value) -> Result<Value, GatewayErro> + Send + Sync>;

/// Result returned from a background Taste Curator turn.
#[derive(Debug, Clone)]
pub struct CuratorTurn {
    pub reply: String,
    pub stage: String,
    pub explanation: String,
    pub new_weights: Option<Mapa>,
    pub added_tracks: Vec<Faixa>,
    #[allow(dead_code)]
    pub fallback: bool,
}

#[derive(Default)]
struct Pending {
    seq: u64,
    busy: bool,
    result: Option<CuratorTurn>,
}

pub struct Curador {
    raiz: PathBuf,
    pub gateway: String,
    pub stage: String,
    pub seed_tracks: Vec<String>,
    pub mensagens: Vec<Mensagem>,
    pub programas: Programas,
    transport: Option<CuratorTransport>,
    pending: Arc<Mutex<Pending>>,
}

impl Curador {
    pub fn novo(raiz: impl Into<PathBuf>, transport: Option<CuratorTransport>) -> Self {
        Curador {
            raiz: raiz.into(),
            gateway: dj::gateway_url(),
            stage: "onboarding".to_string(),
            seed_tracks: Vec::new(),
            mensagens: Vec::new(),
            programas: Programas::default(),
            transport,
            pending: Arc::new(Mutex::new(Pending::default())),
        }
    }

    pub fn ocupado(&self) -> bool {
        self.pending.lock().map(|p| p.busy).unwrap_or(false)
    }

    pub fn dizer(&mut self, papel: &str, texto: &str) {
        let limpo = texto.trim();
        if limpo.is_empty() {
            return;
        }
        self.mensagens.push(Mensagem {
            papel: papel.into(),
            texto: limpo.into(),
            hora: base::hhmm(base::agora()),
        });
        if self.mensagens.len() > 40 {
            let excess = self.mensagens.len() - 40;
            self.mensagens.drain(..excess);
        }
    }

    /// Sends a user message to the Taste Curator in a background thread (never blocks TUI).
    pub fn enviar(
        &mut self,
        texto: &str,
        lang: &str,
        weights: &Mapa,
        approved: &BTreeSet<String>,
        rejected: &BTreeSet<String>,
        existing_names: &[String],
    ) -> bool {
        let limpo = texto.trim();
        if limpo.is_empty() {
            return false;
        }
        if matches!(limpo.to_lowercase().as_str(), "/weights" | "/pesos") {
            let resumo = dj::CRITERIOS
                .iter()
                .map(|c| {
                    format!(
                        "{} {}",
                        dj::rotulo_do_criterio(c, lang),
                        dj::peso(weights, c) as i64
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            self.dizer("assistant", &format!("Weight Engine (100 pts): {resumo}"));
            return false;
        }

        self.dizer("user", limpo);
        if self.seed_tracks.len() < 8 {
            for part in limpo.split([',', ';', '\n']) {
                let s = part.trim();
                if s.len() >= 2 && !self.seed_tracks.iter().any(|x| x.eq_ignore_ascii_case(s)) {
                    self.seed_tracks.push(s.to_string());
                }
            }
            self.seed_tracks.truncate(8);
        }

        let history: Vec<Value> = self
            .mensagens
            .iter()
            .rev()
            .take(10)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|m| json!({"role": m.papel, "content": m.texto}))
            .collect();

        // Exact contract for POST https://ia.symbiose.si/v1/foco/curator
        let payload = json!({
            "lang": if lang.is_empty() { "en" } else { lang },
            "stage": self.stage,
            "message": limpo,
            "seed_tracks": self.seed_tracks,
            "weights": weights,
            "feedback": {
                "approved": approved.iter().take(25).cloned().collect::<Vec<_>>(),
                "rejected": rejected.iter().take(25).cloned().collect::<Vec<_>>(),
            },
            "existing_names": existing_names.iter().take(100).cloned().collect::<Vec<_>>(),
            "history": history,
        });

        let seq = {
            let mut p = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            p.seq += 1;
            p.busy = true;
            p.result = None;
            p.seq
        };

        let pending = Arc::clone(&self.pending);
        let transport = self.transport.clone();
        let gateway = self.gateway.clone();
        let raiz = self.raiz.clone();
        let programas = self.programas.clone();
        let weights_now = weights.clone();
        let lang_owned = lang.to_string();
        let msg_owned = limpo.to_string();

        let spawned = std::thread::Builder::new()
            .name(format!("foco-curator-{seq}"))
            .spawn(move || {
                let turn = executar_turno(
                    &raiz,
                    &gateway,
                    &payload,
                    &msg_owned,
                    &lang_owned,
                    &weights_now,
                    &programas,
                    transport.as_ref(),
                );
                let mut p = pending.lock().unwrap_or_else(|e| e.into_inner());
                if p.seq == seq {
                    p.result = Some(turn);
                    p.busy = false;
                }
            });

        if spawned.is_err() {
            let mut p = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            p.busy = false;
            return false;
        }
        true
    }

    /// Polls the background thread without blocking.
    pub fn consultar(&mut self) -> Option<CuratorTurn> {
        let turn = self.pending.try_lock().ok()?.result.take()?;
        if !turn.stage.is_empty() {
            self.stage = turn.stage.clone();
        }
        let mut msg = turn.reply.clone();
        if !turn.explanation.is_empty() && !msg.contains(&turn.explanation) {
            msg.push('\n');
            msg.push_str(&turn.explanation);
        }
        if !turn.added_tracks.is_empty() {
            let names: Vec<&str> = turn.added_tracks.iter().map(|t| t.nome.as_str()).collect();
            msg.push_str(&format!("\n+ Trials: {}", names.join(", ")));
        }
        self.dizer("assistant", &msg);
        Some(turn)
    }
}

pub fn chamar_gateway_curator(
    base_url: &str,
    payload: &Value,
    prazo: f64,
) -> Result<Value, GatewayErro> {
    let url = format!("{}/v1/foco/curator", base_url.trim_end_matches('/'));
    let agente = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs_f64(prazo))
        .try_proxy_from_env(true)
        .build();
    let corpo = payload.to_string();
    match agente
        .post(&url)
        .set("Content-Type", "application/json")
        .set("Accept", "application/json")
        .set("User-Agent", &format!("foco/{}", env!("CARGO_PKG_VERSION")))
        .send_bytes(corpo.as_bytes())
    {
        Ok(resp) => {
            let txt = resp
                .into_string()
                .map_err(|e| GatewayErro::Indisponivel(e.to_string()))?;
            serde_json::from_str(&txt)
                .map_err(|e| GatewayErro::Indisponivel(format!("invalid JSON: {e}")))
        }
        Err(ureq::Error::Status(429, _)) => Err(GatewayErro::QuotaExcedida),
        Err(ureq::Error::Status(code, _)) => Err(GatewayErro::Indisponivel(format!("HTTP {code}"))),
        Err(ureq::Error::Transport(e)) => Err(GatewayErro::Indisponivel(e.kind().to_string())),
    }
}

/// Resolves a single search query locally via `yt-dlp --dump-json --no-playlist "ytsearch1:<query>"`.
pub fn resolver_query_ytdlp(query: &str, programas: &Programas) -> Option<NovaFaixa> {
    let clean = query.trim();
    if clean.is_empty() {
        return None;
    }
    let ytdlp = programas.ytdlp()?;
    let search = format!("ytsearch1:{clean}");
    let args = [
        ytdlp.to_string_lossy().into_owned(),
        "--dump-json".into(),
        "--no-playlist".into(),
        "--no-warnings".into(),
        "--socket-timeout".into(),
        "12".into(),
        "--".into(),
        search,
    ];
    let saida = base::rodar(&args, None, PRAZO_YTDLP, None)?;
    if saida.codigo != Some(0) {
        return None;
    }
    let line = saida
        .out
        .lines()
        .find(|l| l.trim_start().starts_with('{'))?;
    let obj: Value = serde_json::from_str(line).ok()?;
    let map = obj.as_object()?;
    let url = map
        .get("webpage_url")
        .or_else(|| map.get("original_url"))
        .or_else(|| map.get("url"))
        .and_then(Value::as_str)?
        .trim()
        .to_string();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return None;
    }
    let nome = map
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(clean)
        .to_string();
    let artista = map
        .get("artist")
        .or_else(|| map.get("uploader"))
        .or_else(|| map.get("channel"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let duracao = map.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
    let categoria = inferir_categoria_da_query(clean);
    Some(NovaFaixa {
        fonte: url,
        nome: Some(nome),
        categoria: Some(categoria.into()),
        subcategoria: None,
        artista: Some(artista),
        duracao: Some(duracao),
        inicio: Some(0.0),
        teste: true,
    })
}

fn inferir_categoria_da_query(query: &str) -> &'static str {
    let q = query.to_lowercase();
    if q.contains("ambient") || q.contains("space") || q.contains("drone") || q.contains("meditat")
    {
        "Ambient"
    } else if q.contains("synth")
        || q.contains("electronic")
        || q.contains("techno")
        || q.contains("trance")
        || q.contains("lofi")
        || q.contains("lo-fi")
    {
        "Electronic"
    } else if q.contains("soundtrack")
        || q.contains("zimmer")
        || q.contains("orchestr")
        || q.contains("ost")
    {
        "Cinematic"
    } else if q.contains("pop") || q.contains("r&b") {
        "Pop"
    } else if q.contains("rock") || q.contains("metal") || q.contains("blues") {
        "Rock"
    } else {
        "Discovery"
    }
}

#[allow(clippy::too_many_arguments)]
fn executar_turno(
    raiz: &Path,
    gateway: &str,
    payload: &Value,
    message: &str,
    lang: &str,
    weights_now: &Mapa,
    programas: &Programas,
    transport: Option<&CuratorTransport>,
) -> CuratorTurn {
    let resp = match transport {
        Some(t) => t(payload),
        None => chamar_gateway_curator(gateway, payload, PRAZO_HTTP),
    };

    match resp {
        Ok(val) => {
            let obj = val.as_object();
            let reply = obj
                .and_then(|o| o.get("reply"))
                .and_then(Value::as_str)
                .unwrap_or("Curated suggestions for your Trials queue.")
                .trim()
                .to_string();
            let stage = obj
                .and_then(|o| o.get("stage"))
                .and_then(Value::as_str)
                .unwrap_or("refining")
                .trim()
                .to_string();
            let explanation = obj
                .and_then(|o| o.get("explanation"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();

            let new_weights = obj
                .and_then(|o| o.get("weight_deltas"))
                .and_then(Value::as_object)
                .filter(|d| !d.is_empty())
                .map(|deltas| {
                    let updated = dj::aplicar_deltas(weights_now, deltas);
                    let _ = dj::salvar_pesos_base(raiz, &updated);
                    updated
                });

            let queries: Vec<String> = obj
                .and_then(|o| o.get("suggested_queries"))
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(str::trim))
                        .filter(|s| !s.is_empty())
                        .take(MAX_SUGESTOES_POR_TURNO)
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();

            let mut added_tracks = Vec::new();
            for query in &queries {
                if let Some(nova) = resolver_query_ytdlp(query, programas) {
                    if let Ok(faixa) = musica::adicionar_faixa(raiz, nova) {
                        added_tracks.push(faixa);
                    }
                }
            }

            CuratorTurn {
                reply,
                stage,
                explanation,
                new_weights,
                added_tracks,
                fallback: false,
            }
        }
        Err(erro) => fallback_local_curator(raiz, message, lang, weights_now, erro),
    }
}

fn fallback_local_curator(
    raiz: &Path,
    message: &str,
    lang: &str,
    weights_now: &Mapa,
    erro: GatewayErro,
) -> CuratorTurn {
    // Deterministic local weight nudge based on user mood keywords
    let (modo, _) = dj::inferir(message, "foco_eletronico");
    let modos = dj::pesos_por_modo();
    let mut deltas = Mapa::new();
    if let Some(target) = modos.get(modo).and_then(Value::as_object) {
        for c in dj::CRITERIOS {
            let diff = ((dj::peso(target, c) - dj::peso(weights_now, c)) * 0.25).round();
            if diff != 0.0 {
                deltas.insert(c.to_string(), json!(diff));
            }
        }
    }
    let updated = dj::aplicar_deltas(weights_now, &deltas);
    let _ = dj::salvar_pesos_base(raiz, &updated);

    let quota = matches!(erro, GatewayErro::QuotaExcedida);
    let reply = if quota {
        if lang == "pt" {
            "Cota diária do Gateway Oficial atingida — calibrei seus pesos localmente. Você pode adicionar faixas manualmente com A ou 'foco add'."
        } else {
            "Daily Official Gateway quota reached — calibrated your weights locally. You can still add tracks manually with A or 'foco add'."
        }
    } else if lang == "pt" {
        "Gateway offline — calibrei seus pesos localmente pelo Motor de Pesos. Use A ou 'foco add' para adicionar faixas."
    } else {
        "Gateway offline — calibrated your weights locally with the Weight Engine. Use A or 'foco add' to add tracks."
    };

    CuratorTurn {
        reply: reply.to_string(),
        stage: "refining".to_string(),
        explanation: format!(
            "Local preset hint: {} ({})",
            dj::rotulo_do_modo(modo).unwrap_or(modo),
            dj::pesos_em_resumo(&updated, 4)
        ),
        new_weights: Some(updated),
        added_tracks: Vec::new(),
        fallback: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::base::pasta_de_teste;
    use std::io::{Read, Write};

    fn wait_turn(c: &mut Curador) -> CuratorTurn {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if let Some(turn) = c.consultar() {
                return turn;
            }
            assert!(std::time::Instant::now() < deadline, "Curator timed out");
            base::dormir(0.02);
        }
    }

    #[cfg(unix)]
    fn fake_ytdlp(dir: &Path) -> PathBuf {
        let path = dir.join("yt-dlp");
        std::fs::write(
            &path,
            "#!/bin/sh\n\
             q=\"\"\n\
             for a in \"$@\"; do q=\"$a\"; done\n\
             clean=$(printf '%s' \"$q\" | sed 's/^ytsearch1://')\n\
             printf '{\"title\":\"%s\",\"webpage_url\":\"https://youtu.be/test123\",\"duration\":245,\"uploader\":\"Mock Artist\"}\\n' \"$clean\"\n",
        )
        .unwrap();
        crate::plataforma::set_executable_mode(&path).unwrap();
        path
    }

    #[test]
    fn mock_http_curator_resolves_ytdlp_into_trials_and_updates_weights() {
        let escuta = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let porta = escuta.local_addr().unwrap().port();
        let resp_body = json!({
            "reply": "Great seeds! Adding two atmospheric tracks to your Trials.",
            "stage": "refining",
            "suggested_queries": ["Solar Fields - Sol", "Hammock - Silencia"],
            "weight_deltas": {"emocao": 4, "timbre": 5, "voz": -3},
            "explanation": "Raised Emotion and Timbre for immersive focus."
        })
        .to_string();

        let server = std::thread::spawn(move || {
            let (mut conn, _) = escuta.accept().unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            let (hdr, body) = loop {
                let n = conn.read(&mut chunk).unwrap();
                buf.extend_from_slice(&chunk[..n]);
                let txt = String::from_utf8_lossy(&buf).into_owned();
                if let Some(end) = txt.find("\r\n\r\n") {
                    let h = txt[..end].to_string();
                    let cl: usize = h
                        .lines()
                        .find_map(|l| {
                            l.to_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|v| v.trim().parse().ok())
                        })
                        .unwrap_or(0);
                    if buf.len() >= end + 4 + cl {
                        break (h, buf[end + 4..end + 4 + cl].to_vec());
                    }
                }
            };
            let out = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                resp_body.len()
            );
            conn.write_all(out.as_bytes()).unwrap();
            (hdr, serde_json::from_slice::<Value>(&body).unwrap())
        });

        let dir = pasta_de_teste("curator-http");
        let mut curador = Curador::novo(&dir, None);
        curador.gateway = format!("http://127.0.0.1:{porta}");
        #[cfg(unix)]
        {
            curador.programas = Programas {
                mpv: None,
                ytdlp: Some(Some(fake_ytdlp(&dir))),
            };
        }

        let weights = dj::pesos_neutros();
        assert!(curador.enviar(
            "Solar Fields, Boards of Canada, deep ambient",
            "en",
            &weights,
            &BTreeSet::new(),
            &BTreeSet::new(),
            &[],
        ));
        let turn = wait_turn(&mut curador);
        assert!(!turn.fallback);
        assert_eq!(turn.stage, "refining");
        let new_w = turn.new_weights.expect("updated weights");
        let sum: i64 = new_w.values().filter_map(Value::as_i64).sum();
        assert_eq!(sum, 100);
        // Saved to dj-pesos.json
        assert!(dir.join("dj-pesos.json").is_file());

        #[cfg(unix)]
        {
            assert!(!turn.added_tracks.is_empty());
            assert!(turn.added_tracks[0].teste);
            let saved = musica::catalogo_em(&dir);
            assert!(saved
                .iter()
                .any(|t| t.teste && t.nome == "Solar Fields - Sol"));
        }

        let (hdr, req_json) = server.join().unwrap();
        assert!(hdr.starts_with("POST /v1/foco/curator HTTP/1.1"), "{hdr}");
        assert_eq!(req_json["lang"], json!("en"));
        assert_eq!(req_json["stage"], json!("onboarding"));
        assert!(req_json["seed_tracks"].is_array());
        assert!(req_json["feedback"]["approved"].is_array());
    }

    #[test]
    fn curator_fallback_em_429_e_offline_recalibra_localmente() {
        let dir = pasta_de_teste("curator-429");
        let transport: CuratorTransport = Arc::new(|_| Err(GatewayErro::QuotaExcedida));
        let mut curador = Curador::novo(&dir, Some(transport));
        let weights = dj::pesos_neutros();
        curador.enviar(
            "calm spatial ambient",
            "en",
            &weights,
            &BTreeSet::new(),
            &BTreeSet::new(),
            &[],
        );
        let turn = wait_turn(&mut curador);
        assert!(turn.fallback);
        assert!(turn.reply.contains("quota"));
        let new_w = turn.new_weights.unwrap();
        let sum: i64 = new_w.values().filter_map(Value::as_i64).sum();
        assert_eq!(sum, 100);
    }
}
