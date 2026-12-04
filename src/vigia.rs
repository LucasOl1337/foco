//! Background sprint watcher: runs outside the TUI for the lifetime of a sprint.

use std::path::PathBuf;

use serde_json::Value;

use crate::base::{self, agora, hhmm, numero, texto, Mapa};
use crate::progresso::{self, Amostras, Janela};
use crate::projetos::Projetos;
use crate::sessoes::{Loja, SILENCIO};

pub const FOLGA: f64 = 1.5;
const AMOSTRA_A_CADA: f64 = 20.0;
const LIMITE_DE_PAUSA: f64 = 12.0 * 3600.0;

pub struct Meio<'a> {
    pub tique: f64,
    pub dormir: &'a mut dyn FnMut(f64),
    pub janela: &'a mut dyn FnMut() -> Option<Janela>,
}

fn finalizar(loja: &Loja, sid: &str, amostras: &Amostras, pastas: &[PathBuf]) {
    let historico = loja.historico();
    let Some(linha) = historico.iter().find(|item| item.id() == sid) else {
        return;
    };
    let inicio = linha.inicio.timestamp() as f64;
    let fim = base::de_iso(linha.texto("fim"))
        .map(|f| f.timestamp() as f64)
        .unwrap_or_else(agora);
    let mut campos = amostras.campos();
    campos.extend(progresso::evidencias(pastas, inicio, fim));
    if !campos.is_empty() {
        let _ = loja.anexar(sid, campos);
    }
}

enum Fim {
    Concluiu,
    Segue(Mapa),
    Sumiu,
}

fn concluir(loja: &Loja, sid: &str, prazo: f64) -> Fim {
    match loja.encerrar(sid, "concluida", Some(prazo)) {
        Ok(Some(linha)) => {
            loja.anunciar(&linha);
            Fim::Concluiu
        }
        _ => match loja.ler(sid) {
            Some(dados) => Fim::Segue(dados),
            None => Fim::Sumiu,
        },
    }
}

pub fn rodar(sid: &str, loja: &Loja, projetos: Option<&Projetos>, meio: &mut Meio) -> &'static str {
    let mut trava = None;
    for _ in 0..20 {
        trava = loja.segurar(&format!("{sid}.vigia"));
        if trava.is_some() {
            break;
        }
        (meio.dormir)(0.05);
    }
    let Some(_trava) = trava else {
        return "another watcher already owns this sprint";
    };
    let batida = loja.sessoes.join(format!("{sid}.vigia"));
    let mut amostras = Amostras::abrir(loja.sessoes.join(format!("{sid}.amostras")));
    let mut pastas = Vec::new();
    let mut termos = Vec::new();
    let mut desfecho = "ended outside watcher";
    let mut dados = loja.ler(sid);
    let mut distracoes: Vec<String> = progresso::DISTRACOES.map(String::from).to_vec();
    if let Some(d) = &dados {
        let projeto = texto(d, "projeto");
        if !projeto.is_empty() {
            let padrao;
            let projetos = match projetos {
                Some(projetos) => projetos,
                None => {
                    padrao = Projetos::padrao();
                    &padrao
                }
            };
            termos = projetos.termos(projeto);
            pastas = projetos.pastas(projeto);
        }
        if let Some(Value::Array(lista)) = loja.prefs().get("distracoes") {
            let proprias: Vec<String> = lista
                .iter()
                .filter_map(|i| i.as_str().map(String::from))
                .collect();
            if !proprias.is_empty() {
                distracoes = proprias;
            }
        }
    }
    let mut ultimo_tique = agora();
    let mut ultima_amostra = ultimo_tique;
    let mut ultima_batida = 0.0;
    while let Some(d) = &dados {
        let quando = agora();
        if texto(d, "estado") == "running" {
            let prazo = numero(d, "prazo").unwrap_or(quando);
            if quando - ultimo_tique > SILENCIO {
                if prazo <= ultimo_tique + SILENCIO {
                    match concluir(loja, sid, prazo) {
                        Fim::Segue(novo) => {
                            dados = Some(novo);
                            continue;
                        }
                        Fim::Concluiu | Fim::Sumiu => {
                            desfecho = "completed while system slept";
                            break;
                        }
                    }
                }
                let motivo = format!("system slept at {}", hhmm(ultimo_tique));
                let _ = loja.pausar(sid, Some(ultimo_tique), &motivo);
                ultima_amostra = quando;
            } else if quando >= prazo + FOLGA {
                match concluir(loja, sid, prazo) {
                    Fim::Segue(novo) => {
                        dados = Some(novo);
                        continue;
                    }
                    Fim::Concluiu => {
                        desfecho = "completed by watcher";
                        break;
                    }
                    Fim::Sumiu => break,
                }
            } else if quando - ultima_amostra >= AMOSTRA_A_CADA {
                if let Some(vista) = (meio.janela)() {
                    let tipo = progresso::balde(&vista, &termos, &distracoes);
                    let segundos = (quando - ultima_amostra).min(AMOSTRA_A_CADA * 1.5);
                    amostras.somar(&vista, tipo, segundos);
                    amostras.salvar();
                }
                ultima_amostra = quando;
            }
        } else {
            ultima_amostra = quando;
            let pausado_em = numero(d, "pausado_em");
            if quando - pausado_em.unwrap_or(quando) > LIMITE_DE_PAUSA {
                let _ = loja.encerrar(sid, "interrompida", pausado_em);
                desfecho = "paused too long: ended";
                break;
            }
        }
        if quando - ultima_batida >= 10.0 {
            if let Ok(arquivo) = std::fs::File::options().write(true).open(&batida) {
                let _ = arquivo.set_modified(std::time::SystemTime::now());
            }
            ultima_batida = quando;
        }
        ultimo_tique = quando;
        (meio.dormir)(meio.tique);
        dados = loja.espiar(sid);
    }
    finalizar(loja, sid, &amostras, &pastas);
    drop(_trava);
    loja.varrer(sid);
    desfecho
}

pub fn principal(sid: &str) -> i32 {
    let loja = Loja::padrao();
    let mut meio = Meio {
        tique: 1.0,
        dormir: &mut base::dormir,
        janela: &mut progresso::janela_ativa,
    };
    println!("{}", rodar(sid, &loja, None, &mut meio));
    0
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::base::{adiantar, pasta_de_teste};
    use std::cell::Cell;

    #[test]
    fn conclui_e_avisa_no_prazo_sem_tela_aberta() {
        let raiz = pasta_de_teste("vigia-prazo");
        let loja = Loja::em(&raiz);
        let dados = loja.iniciar("Alpha", "Ship", 60.0, Mapa::new()).unwrap();
        let sid = texto(&dados, "id").to_string();
        let andou = Cell::new(0.0);
        let mut dormir = |s: f64| {
            andou.set(andou.get() + s);
            adiantar(s);
        };
        let mut sem_janela = || None;
        let projetos = Projetos::novo(raiz.clone(), vec![]);
        let mut meio = Meio {
            tique: 1.0,
            dormir: &mut dormir,
            janela: &mut sem_janela,
        };
        assert_eq!(
            rodar(&sid, &loja, Some(&projetos), &mut meio),
            "completed by watcher"
        );
        assert!(andou.get() < 60.0 + FOLGA + 2.0);
        assert_eq!(loja.avisos.get(), 1);
        assert_eq!(loja.historico().len(), 1);
    }
}
