//! Personal Layer catalog resolution — zero bundled music or project data.
//!
//! Foco ships with an empty catalog (`[]`). Existing personal catalogs stored in
//! the user's Personal Layer (`~/.local/state/foco/tracks.json` or
//! `~/.local/share/foco/tracks.json` on Linux, and platform equivalents on
//! macOS/Windows) are loaded automatically with 100% format compatibility.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::base;

/// Directory containing the running binary.
pub fn pasta_do_app() -> PathBuf {
    let proprio = base::proprio();
    let real = std::fs::canonicalize(&proprio).unwrap_or(proprio);
    real.parent().map(Into::into).unwrap_or_else(|| ".".into())
}

/// Candidate locations for a personal catalog file (first valid JSON array wins).
fn caminhos_do_catalogo(raiz: &Path, nome: &str) -> Vec<PathBuf> {
    let mut caminhos = vec![raiz.join(nome)];
    let isolado = std::env::var_os("FOCO_STATE_DIR").is_some_and(|v| !v.is_empty());
    let eh_padrao = !isolado && raiz == base::pasta_de_estado();
    if eh_padrao {
        let share = base::pasta_de_share().join(nome);
        if !caminhos.contains(&share) {
            caminhos.push(share);
        }
        let config = base::pasta_de_config().join(nome);
        if !caminhos.contains(&config) {
            caminhos.push(config);
        }
        let app = pasta_do_app().join(nome);
        if !caminhos.contains(&app) {
            caminhos.push(app);
        }
    }
    caminhos
}

/// Reads the first valid JSON array catalog from the given candidate paths (or `[]`).
pub fn catalogo_nas_pastas(caminhos: &[PathBuf]) -> Value {
    for caminho in caminhos {
        if let Some(valor) = base::ler_json(caminho) {
            if valor.is_array() {
                return valor;
            }
        }
    }
    Value::Array(Vec::new())
}

/// Reads a JSON array catalog from the specified state root (or defaults to `[]`).
pub fn catalogo_em(raiz: &Path, nome: &str) -> Value {
    catalogo_nas_pastas(&caminhos_do_catalogo(raiz, nome))
}

/// Reads a JSON array catalog from the active Personal Layer (or defaults to `[]`).
pub fn catalogo(nome: &str) -> Value {
    catalogo_em(&base::pasta_de_estado(), nome)
}

/// Saves a personal catalog JSON array into `<raiz>/<nome>` (pretty-printed for user editing).
pub fn salvar_catalogo_em(raiz: &Path, nome: &str, itens: &[Value]) -> std::io::Result<PathBuf> {
    let destino = raiz.join(nome);
    let texto = base::json_indentado(&Value::Array(itens.to_vec())) + "\n";
    base::gravar_texto(&destino, &texto)?;
    Ok(destino)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn empty_state_dir_starts_with_zero_bundled_tracks() {
        let dir = base::pasta_de_teste("dados-vazio");
        assert_eq!(catalogo_em(&dir, "tracks.json"), json!([]));
        assert_eq!(catalogo_em(&dir, "projetos.json"), json!([]));
    }

    #[test]
    fn personal_tracks_round_trip_in_state_dir() {
        let dir = base::pasta_de_teste("dados-pessoal");
        let items = vec![json!({
            "name": "Morning Focus",
            "url": "https://example.com/audio.ogg",
            "category": "Ambient",
            "duration": 240
        })];
        let saved = salvar_catalogo_em(&dir, "tracks.json", &items).unwrap();
        assert_eq!(saved, dir.join("tracks.json"));
        let loaded = catalogo_em(&dir, "tracks.json");
        assert_eq!(loaded.as_array().unwrap().len(), 1);
        assert_eq!(loaded[0]["name"], "Morning Focus");
    }
}
