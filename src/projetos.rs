//! User-configured projects (Personal Layer only — zero bundled personal projects).
//!
//! Reads optional entries from `<config_dir>/projetos.json`. The background
//! sprint watcher uses `pastas` (for git commits) and `apelidos` (for active
//! window classification on Linux/Hyprland).

use std::path::PathBuf;

use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

use crate::base::{self, Mapa};

pub fn slug(nome: &str) -> String {
    let mut out = String::with_capacity(nome.len());
    let mut pending_dash = false;
    for c in nome.nfkd() {
        if !c.is_ascii() {
            continue;
        }
        let b = (c as u8).to_ascii_lowercase();
        if b.is_ascii_lowercase() || b.is_ascii_digit() {
            if pending_dash && !out.is_empty() {
                out.push('-');
            }
            pending_dash = false;
            out.push(b as char);
        } else if !out.is_empty() {
            pending_dash = true;
        }
    }
    if out.is_empty() {
        "projeto".to_string()
    } else {
        out
    }
}

fn lista(valor: Option<Value>) -> Vec<Mapa> {
    let Some(Value::Array(itens)) = valor else {
        return Vec::new();
    };
    itens
        .into_iter()
        .filter_map(|item| match item {
            Value::Object(mapa) if !base::vazio(mapa.get("nome")) => Some(mapa),
            _ => None,
        })
        .collect()
}

fn textos(entrada: &Mapa, chave: &str) -> Vec<String> {
    entrada
        .get(chave)
        .and_then(Value::as_array)
        .map(|itens| {
            itens
                .iter()
                .filter_map(|i| i.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

pub struct Projetos {
    raizes: Vec<PathBuf>,
    entradas: Vec<(String, Mapa)>,
}

impl Projetos {
    pub fn padrao() -> Self {
        Self::com_base(
            crate::dados::catalogo("projetos.json"),
            base::pasta_de_config(),
            vec![base::home().join("Projects")],
        )
    }

    #[cfg(test)]
    pub fn novo(config: PathBuf, raizes: Vec<PathBuf>) -> Self {
        Self::com_base(Value::Array(Vec::new()), config, raizes)
    }

    /// Merges a base `projetos.json` catalog (e.g. from `state_dir`/`share_dir`)
    /// with optional per-user overrides in `<config>/projetos.json`.
    pub fn com_base(base_catalogo: Value, config: PathBuf, raizes: Vec<PathBuf>) -> Self {
        let mut entradas: Vec<(String, Mapa)> = Vec::new();
        let fontes = [
            lista(Some(base_catalogo)),
            lista(base::ler_json(&config.join("projetos.json"))),
        ];
        for entrada in fontes.into_iter().flatten() {
            let chave = base::texto(&entrada, "nome").to_lowercase();
            match entradas.iter_mut().find(|(c, _)| *c == chave) {
                Some((_, atual)) => {
                    for (campo, valor) in entrada {
                        if campo != "nome" {
                            atual.insert(campo, valor);
                        }
                    }
                }
                None => entradas.push((chave, entrada)),
            }
        }
        entradas.retain(|(_, e)| base::vazio(e.get("oculto")));
        Projetos { raizes, entradas }
    }

    fn entrada(&self, nome: &str) -> Option<&Mapa> {
        let chave = nome.to_lowercase();
        self.entradas
            .iter()
            .find(|(c, _)| *c == chave)
            .map(|(_, e)| e)
    }

    fn varrer(&self) -> Vec<PathBuf> {
        let mut achadas = Vec::new();
        for raiz in &self.raizes {
            let Ok(pasta) = std::fs::read_dir(raiz) else {
                continue;
            };
            let mut nomes: Vec<String> = pasta
                .flatten()
                .filter(|e| e.path().is_dir())
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| {
                    !(n.starts_with('.')
                        || n.starts_with('_')
                        || n.ends_with("-wt")
                        || n.ends_with(".git")
                        || n.contains("-wt-"))
                })
                .collect();
            nomes.sort_by_key(|n| n.to_lowercase());
            achadas.extend(nomes.into_iter().map(|n| raiz.join(n)));
        }
        achadas
    }

    pub fn pastas(&self, nome: &str) -> Vec<PathBuf> {
        let entrada = self.entrada(nome);
        if let Some(entrada) = entrada {
            let declaradas: Vec<PathBuf> = textos(entrada, "pastas")
                .iter()
                .map(|p| base::expandir(p))
                .filter(|p| p.is_dir())
                .collect();
            if !declaradas.is_empty() || entrada.get("pastas").is_some_and(|p| !p.is_null()) {
                return declaradas;
            }
        }
        let procurados = [nome.to_lowercase(), slug(nome)];
        self.varrer()
            .into_iter()
            .filter(|caminho| {
                let pasta = caminho.file_name().unwrap_or_default().to_string_lossy();
                procurados.contains(&pasta.to_lowercase()) || procurados.contains(&slug(&pasta))
            })
            .collect()
    }

    pub fn termos(&self, nome: &str) -> Vec<String> {
        let mut palavras = vec![nome.to_string()];
        if let Some(entrada) = self.entrada(nome) {
            palavras.extend(textos(entrada, "apelidos"));
        }
        for pasta in self.pastas(nome) {
            if let Some(nome) = pasta.file_name() {
                palavras.push(nome.to_string_lossy().into_owned());
            }
        }
        let mut termos: Vec<String> = palavras
            .iter()
            .filter(|p| p.chars().count() >= 3)
            .map(|p| p.to_lowercase())
            .collect();
        termos.sort();
        termos.dedup();
        termos
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::base::pasta_de_teste;

    #[test]
    fn slug_sem_acento() {
        assert_eq!(slug("Café Express"), "cafe-express");
        assert_eq!(slug("Focus-App"), "focus-app");
        assert_eq!(slug("!!!"), "projeto");
    }

    #[test]
    fn arquivo_do_usuario_soma_e_sobrescreve() {
        let config = pasta_de_teste("projetos-config");
        let raiz = pasta_de_teste("projetos-raiz");
        for pasta in ["Experiment", "Experiment-wt-1", ".hidden", "Other"] {
            std::fs::create_dir_all(raiz.join(pasta)).unwrap();
        }
        std::fs::write(
            config.join("projetos.json"),
            r#"[{"nome": "aurora", "apelidos": ["aur"], "pastas": []},
                {"nome": "Shadow Lab", "apelidos": ["shadow"]}, {"nome": "HiddenProj", "oculto": true}]"#,
        )
        .unwrap();
        let p = Projetos::novo(config, vec![raiz.clone()]);
        assert_eq!(p.termos("Aurora"), ["aur", "aurora"]);
        assert!(p.pastas("Aurora").is_empty());
        assert_eq!(p.termos("Shadow Lab"), ["shadow", "shadow lab"]);
        assert!(p.entrada("HiddenProj").is_none());
        assert_eq!(p.pastas("experiment"), [raiz.join("Experiment")]);
        assert_eq!(p.termos("Experiment"), ["experiment"]);
        assert!(p.pastas("Missing").is_empty());
    }

    #[test]
    fn carrega_projetos_json_a_partir_de_share_dir_com_override_em_config() {
        let state = pasta_de_teste("projetos-state");
        let share = pasta_de_teste("projetos-share");
        let config = pasta_de_teste("projetos-cfg");
        let raiz = pasta_de_teste("projetos-root");
        std::fs::write(
            share.join("projetos.json"),
            r#"[{"nome": "Orion", "apelidos": ["ori"], "pastas": []},
                {"nome": "Vega", "apelidos": ["vg"], "pastas": []}]"#,
        )
        .unwrap();
        std::fs::write(
            config.join("projetos.json"),
            r#"[{"nome": "Vega", "apelidos": ["vega-override"], "pastas": []}]"#,
        )
        .unwrap();
        let base_catalogo = crate::dados::catalogo_nas_pastas(&[
            state.join("projetos.json"),
            share.join("projetos.json"),
            config.join("projetos.json"),
        ]);
        let p = Projetos::com_base(base_catalogo, config, vec![raiz]);
        assert_eq!(p.termos("Orion"), ["ori", "orion"]);
        assert_eq!(p.termos("Vega"), ["vega", "vega-override"]);
    }
}
