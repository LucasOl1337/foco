//! Live hot-reload on Unix when the installed binary changes on disk.
//!
//! On Windows and macOS without exec-handoff, hot-reload safely no-ops.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::base::{self, Mapa};
use crate::plataforma;

pub const ENV: &str = "FOCO_HANDOFF";
#[cfg(windows)]
pub const BINARIO: &str = "foco.exe";
#[cfg(not(windows))]
pub const BINARIO: &str = "foco";

pub type Assinatura = Vec<(String, u128, u64)>;

pub fn assinatura(pasta: &Path) -> Option<Assinatura> {
    let mut itens = Assinatura::new();
    for entrada in std::fs::read_dir(pasta).ok()? {
        let entrada = entrada.ok()?;
        let nome = entrada.file_name().to_string_lossy().into_owned();
        if nome.starts_with('.') || !(nome == BINARIO || nome.ends_with(".json")) {
            continue;
        }
        let info = std::fs::metadata(entrada.path()).ok()?;
        if !info.is_file() {
            continue;
        }
        let quando = info
            .modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?;
        itens.push((nome, quando.as_nanos(), info.len()));
    }
    itens.sort();
    itens
        .iter()
        .any(|(nome, _, _)| nome == BINARIO)
        .then_some(itens)
}

pub struct Observador {
    pub pasta: PathBuf,
    #[cfg_attr(not(unix), allow(dead_code))]
    pub intervalo: f64,
    #[cfg_attr(not(unix), allow(dead_code))]
    pub assenta: f64,
    #[cfg_attr(not(unix), allow(dead_code))]
    base: Option<Assinatura>,
    #[cfg_attr(not(unix), allow(dead_code))]
    visto: Option<Assinatura>,
    #[cfg_attr(not(unix), allow(dead_code))]
    mudou_em: Option<f64>,
    #[cfg_attr(not(unix), allow(dead_code))]
    rejeitada: Option<Assinatura>,
    #[cfg_attr(not(unix), allow(dead_code))]
    proxima: f64,
}

impl Observador {
    pub fn novo(pasta: impl Into<PathBuf>) -> Self {
        let pasta = pasta.into();
        let base = assinatura(&pasta);
        Observador {
            pasta,
            intervalo: 2.0,
            assenta: 1.5,
            visto: base.clone(),
            base,
            mudou_em: None,
            rejeitada: None,
            proxima: 0.0,
        }
    }

    pub fn pronta(&mut self) -> bool {
        #[cfg(not(unix))]
        {
            false
        }
        #[cfg(unix)]
        {
            let agora = base::mono();
            if agora >= self.proxima {
                self.proxima = agora + self.intervalo;
                let Some(atual) = assinatura(&self.pasta) else {
                    self.mudou_em = None;
                    return false;
                };
                if Some(&atual) != self.visto.as_ref() {
                    self.visto = Some(atual);
                    self.mudou_em = Some(agora);
                    return false;
                }
            }
            if self.visto == self.base || (self.rejeitada.is_some() && self.visto == self.rejeitada)
            {
                return false;
            }
            self.mudou_em
                .is_some_and(|mudou| agora - mudou >= self.assenta)
        }
    }

    pub fn rejeitar(&mut self) {
        self.rejeitada = self.visto.clone();
    }
}

pub fn abre(pasta: &Path) -> bool {
    let filho = Command::new(pasta.join(BINARIO))
        .arg("autoteste")
        .current_dir(pasta)
        .env("FOCO_LINKS", "0")
        .env_remove(ENV)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut filho) = filho else {
        return false;
    };
    let fim = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        match filho.try_wait() {
            Ok(Some(saida)) => return saida.success(),
            Ok(None) if std::time::Instant::now() < fim => {
                std::thread::sleep(std::time::Duration::from_millis(10))
            }
            _ => {
                let _ = filho.kill();
                let _ = filho.wait();
                return false;
            }
        }
    }
}

pub fn gravar(estado: &Value) -> std::io::Result<PathBuf> {
    let pasta = base::runtime().unwrap_or_else(std::env::temp_dir);
    let marca = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let caminho = pasta.join(format!(
        "foco-handoff-{}-{marca:x}.json",
        std::process::id()
    ));
    let mut arquivo = plataforma::create_new_private(&caminho)?;
    arquivo.write_all(estado.to_string().as_bytes())?;
    Ok(caminho)
}

pub fn ler() -> Option<Mapa> {
    let caminho = std::env::var_os(ENV).filter(|c| !c.is_empty())?;
    std::env::remove_var(ENV);
    let dados = base::ler_json(Path::new(&caminho));
    let _ = std::fs::remove_file(&caminho);
    match dados {
        Some(Value::Object(mapa)) => Some(mapa),
        _ => None,
    }
}

pub fn relancar(caminho: &Path, fds: &[i32], binario: &Path) -> std::io::Error {
    plataforma::exec_replace(ENV, caminho, fds, binario)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::base::pasta_de_teste;

    #[test]
    fn observador_espera_a_mudanca_assentar() {
        let pasta = pasta_de_teste("atualizar-obs");
        std::fs::write(pasta.join(BINARIO), "v1").unwrap();
        let mut o = Observador::novo(&pasta);
        assert!(!o.pronta());
        std::fs::write(pasta.join(BINARIO), "v2").unwrap();
        base::adiantar_mono(2.5);
        assert!(!o.pronta());
        base::adiantar_mono(2.0);
        #[cfg(unix)]
        assert!(o.pronta());
    }

    #[test]
    fn estado_gravado_e_lido_uma_unica_vez() {
        let caminho = gravar(&serde_json::json!({"ui": {"reason": "test"}})).unwrap();
        std::env::set_var(ENV, &caminho);
        let lido = ler().unwrap();
        assert_eq!(lido["ui"]["reason"], "test");
        assert!(!caminho.exists());
        assert!(ler().is_none());
    }
}
