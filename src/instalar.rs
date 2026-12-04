//! Self-installer for Foco (`foco install` / `foco instalar`).
//!
//! On Unix (Linux/macOS), installs the binary to `<prefix>/share/foco/foco`
//! with a symlink at `<prefix>/bin/foco`, backing up any prior installation
//! with a `reverter.sh` rollback script. On Linux, optionally installs a
//! systemd user timer for daily progress summaries. On Windows, runs a safe
//! copy/guidance no-op without Unix symlinks or systemd calls.

use std::path::{Path, PathBuf};

use crate::atualizar::BINARIO;
use crate::base;

#[cfg(target_os = "linux")]
const UNIDADES: [&str; 2] = ["foco-resumo.service", "foco-resumo.timer"];
#[cfg(target_os = "linux")]
const TIMER: &str = "[Unit]
Description=Foco: check twice per hour if a daily summary is due

[Timer]
OnCalendar=*:07,37
Persistent=true

[Install]
WantedBy=timers.target
";

#[cfg(target_os = "linux")]
fn servico(caminho: &str, binario: &Path) -> String {
    format!(
        "[Unit]
Description=Foco: optional daily sprint summary

[Service]
Type=oneshot
Environment=PATH={caminho}
ExecStart={} summary --agent
",
        binario.display()
    )
}

#[cfg(unix)]
fn carimbo() -> String {
    base::agora_local().format("%Y%m%d-%H%M%S-%6f").to_string()
}

#[cfg(unix)]
fn existe(caminho: &Path) -> bool {
    caminho.symlink_metadata().is_ok()
}

#[cfg(unix)]
fn erro(o_que: &str, caminho: &Path, causa: std::io::Error) -> String {
    format!("{o_que} {}: {causa}", caminho.display())
}

#[cfg(unix)]
fn aspas(caminho: &Path) -> String {
    format!("'{}'", caminho.to_string_lossy().replace('\'', "'\\''"))
}

pub struct Instalacao<'a> {
    pub prefixo: &'a Path,
    pub binario: &'a Path,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub extras: bool,
    #[cfg_attr(not(unix), allow(dead_code))]
    pub config: &'a Path,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub resumo: bool,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub systemctl: Option<PathBuf>,
}

#[cfg(target_os = "linux")]
pub fn instalar_timer(
    config: &Path,
    binario: &Path,
    systemctl: Option<&Path>,
    copia: Option<&Path>,
) -> Vec<String> {
    let Some(systemctl) = systemctl
        .map(Path::to_path_buf)
        .or_else(|| base::which("systemctl"))
    else {
        return vec!["Daily summary: no user systemd found, timer skipped.".into()];
    };
    let agente = base::which("claude");
    let mut pastas: Vec<String> = Vec::new();
    let candidatas = [
        binario.parent().map(Path::to_path_buf),
        agente
            .as_ref()
            .and_then(|a| a.parent().map(Path::to_path_buf)),
        Some("/usr/local/bin".into()),
        Some("/usr/bin".into()),
    ];
    for pasta in candidatas.into_iter().flatten() {
        let pasta = pasta.to_string_lossy().into_owned();
        if !pastas.contains(&pasta) {
            pastas.push(pasta);
        }
    }
    let unidades = config.join("systemd").join("user");
    let textos = [servico(&pastas.join(":"), binario), TIMER.to_string()];
    let igual = UNIDADES.iter().zip(&textos).all(|(nome, texto)| {
        std::fs::read_to_string(unidades.join(nome)).is_ok_and(|atual| atual == *texto)
    });
    if !igual {
        if let Err(causa) = std::fs::create_dir_all(&unidades) {
            return vec![format!(
                "Daily summary: could not create {} ({causa}).",
                unidades.display()
            )];
        }
        for (nome, texto) in UNIDADES.iter().zip(&textos) {
            let atual = unidades.join(nome);
            if let (Some(copia), true) = (copia, atual.is_file()) {
                let _ = std::fs::create_dir_all(copia.join("unidades"));
                let _ = std::fs::copy(&atual, copia.join("unidades").join(nome));
            }
            if let Err(causa) = std::fs::write(&atual, texto) {
                return vec![format!(
                    "Daily summary: could not write {} ({causa}).",
                    atual.display()
                )];
            }
        }
    }
    for comando in [
        vec!["daemon-reload"],
        vec!["enable", "--now", "foco-resumo.timer"],
    ] {
        let mut args = vec![systemctl.to_string_lossy().into_owned(), "--user".into()];
        args.extend(comando.iter().map(|c| c.to_string()));
        let feito = base::rodar(&args, None, 30.0, None);
        if !feito.as_ref().is_some_and(|saida| saida.codigo == Some(0)) {
            let motivo = feito
                .map(|saida| saida.err.trim().to_string())
                .unwrap_or_default();
            return vec![format!(
                "Daily summary: systemctl {} failed: {motivo}",
                comando.join(" ")
            )];
        }
    }
    vec!["Daily summary: timer foco-resumo.timer enabled.".into()]
}

#[cfg(unix)]
fn roteiro_de_volta(i: &Instalacao, destino: &Path, comando: &Path) -> String {
    let unidades = i.config.join("systemd").join("user");
    format!(
        "#!/bin/sh
# Roll back this Foco installation (never touches Personal Layer state).
set -eu
aqui=$(cd \"$(dirname \"$0\")\" && pwd)
destino={destino}
comando={comando}
agora=$(date +%Y%m%d-%H%M%S)
if [ -e \"$destino\" ] || [ -L \"$destino\" ]; then mv \"$destino\" \"$aqui/replaced-$agora-app\"; fi
if [ -e \"$comando\" ] || [ -L \"$comando\" ]; then mv \"$comando\" \"$aqui/replaced-$agora-bin\"; fi
if [ -e \"$aqui/app\" ] || [ -L \"$aqui/app\" ]; then cp -a \"$aqui/app\" \"$destino\"; fi
if [ -e \"$aqui/comando\" ] || [ -L \"$aqui/comando\" ]; then cp -a \"$aqui/comando\" \"$comando\"; fi
if [ -d \"$aqui/unidades\" ]; then
  cp -a \"$aqui/unidades/.\" {unidades}/
  systemctl --user daemon-reload || true
fi
echo \"Foco restored from $aqui\"
",
        destino = aspas(destino),
        comando = aspas(comando),
        unidades = aspas(&unidades),
    )
}

#[cfg(unix)]
pub fn instalar(i: &Instalacao) -> Result<Vec<String>, String> {
    let partes = i.prefixo.join("share");
    let destino = partes.join("foco");
    let comando = i.prefixo.join("bin").join("foco");
    let pasta_do_comando = i.prefixo.join("bin");
    std::fs::create_dir_all(&partes).map_err(|e| erro("could not create", &partes, e))?;
    std::fs::create_dir_all(&pasta_do_comando)
        .map_err(|e| erro("could not create", &pasta_do_comando, e))?;
    let palco = partes.join(format!(".foco-install-{}", carimbo()));
    let montado = (|| -> std::io::Result<()> {
        std::fs::create_dir(&palco)?;
        let binario = palco.join(BINARIO);
        std::fs::copy(i.binario, &binario)?;
        crate::plataforma::set_executable_mode(&binario)?;
        Ok(())
    })();
    if let Err(causa) = montado {
        let _ = std::fs::remove_dir_all(&palco);
        return Err(erro("failed preparing install in", &palco, causa));
    }
    if !crate::atualizar::abre(&palco) {
        let _ = std::fs::remove_dir_all(&palco);
        return Err("new binary failed selftest; existing installation unchanged".into());
    }
    let mut copia = None;
    let trocado = (|| -> std::io::Result<()> {
        if existe(&destino) || existe(&comando) {
            let pasta = i
                .prefixo
                .join("state")
                .join("foco")
                .join("backups")
                .join(carimbo());
            std::fs::create_dir_all(&pasta)?;
            copia = Some(pasta.clone());
            if existe(&destino) {
                std::fs::rename(&destino, pasta.join("app"))?;
            }
            if existe(&comando) {
                std::fs::rename(&comando, pasta.join("comando"))?;
            }
        }
        std::fs::rename(&palco, &destino)?;
        if let Err(causa) = std::os::unix::fs::symlink(destino.join(BINARIO), &comando) {
            let _ = std::fs::remove_dir_all(&destino);
            return Err(causa);
        }
        Ok(())
    })();
    if let Err(causa) = trocado {
        if let Some(pasta) = &copia {
            if existe(&pasta.join("app")) && !existe(&destino) {
                let _ = std::fs::rename(pasta.join("app"), &destino);
            }
            if existe(&pasta.join("comando")) && !existe(&comando) {
                let _ = std::fs::rename(pasta.join("comando"), &comando);
            }
        }
        let _ = std::fs::remove_dir_all(&palco);
        return Err(format!(
            "failed installing into {}: {causa}",
            destino.display()
        ));
    }
    let mut linhas = Vec::new();
    let faltam: Vec<&str> = ["mpv", "yt-dlp"]
        .into_iter()
        .filter(|nome| base::which(nome).is_none())
        .collect();
    if !faltam.is_empty() {
        linhas.push(format!(
            "Optional music playback requires: {}",
            faltam.join(", ")
        ));
    }
    linhas.push(format!("Command: {}", comando.display()));
    linhas.push(format!("App dir: {}", destino.display()));
    if let Some(pasta) = &copia {
        linhas.push(format!("Backup: {}", pasta.display()));
    }
    let no_path = std::env::var("PATH")
        .unwrap_or_default()
        .split(':')
        .any(|p| Path::new(p) == pasta_do_comando);
    if !no_path {
        linhas.push(format!(
            "Add {} to your PATH to run 'foco' anywhere.",
            pasta_do_comando.display()
        ));
    }
    #[cfg(target_os = "linux")]
    if i.extras && i.resumo {
        linhas.extend(instalar_timer(
            i.config,
            &comando,
            i.systemctl.as_deref(),
            copia.as_deref(),
        ));
    }
    if let Some(pasta) = &copia {
        let roteiro = pasta.join("reverter.sh");
        let gravado = std::fs::write(&roteiro, roteiro_de_volta(i, &destino, &comando))
            .and_then(|_| crate::plataforma::set_executable_mode(&roteiro));
        if gravado.is_ok() {
            linhas.push(format!("Rollback script: {}", roteiro.display()));
        }
    }
    Ok(linhas)
}

#[cfg(windows)]
pub fn instalar(i: &Instalacao) -> Result<Vec<String>, String> {
    let bin_dir = i.prefixo.join("bin");
    std::fs::create_dir_all(&bin_dir)
        .map_err(|e| format!("could not create {}: {e}", bin_dir.display()))?;
    let dest = bin_dir.join(BINARIO);
    if i.binario != dest {
        std::fs::copy(i.binario, &dest)
            .map_err(|e| format!("could not copy {}: {e}", dest.display()))?;
    }
    Ok(vec![
        format!("Installed: {}", dest.display()),
        format!("Add {} to your PATH to run 'foco'.", bin_dir.display()),
    ])
}

const USO: &str = "Install Foco into your user prefix (preserving any prior installation).

  foco install [--prefix DIR] [--app-only] [--no-summary]

  --prefix DIR     Installation prefix (default: ~/.local on Unix)
  --app-only       Skip desktop/timer extras
  --no-summary     Skip optional daily summary systemd timer (Linux)";

pub fn principal(args: &[String]) -> i32 {
    let padrao = base::home().join(".local");
    let mut prefixo = padrao.clone();
    let (mut so_app, mut sem_resumo) = (false, false);
    let mut resto = args.iter();
    while let Some(arg) = resto.next() {
        match arg.as_str() {
            "--prefix" => match resto.next() {
                Some(valor) => prefixo = base::expandir(valor),
                None => {
                    eprintln!("{USO}");
                    return 2;
                }
            },
            "--so-app" | "--app-only" => so_app = true,
            "--sem-resumo" | "--no-summary" => sem_resumo = true,
            "-h" | "--help" => {
                println!("{USO}");
                return 0;
            }
            outro => match outro.strip_prefix("--prefix=") {
                Some(valor) => prefixo = base::expandir(valor),
                None => {
                    eprintln!("{USO}");
                    return 2;
                }
            },
        }
    }
    if prefixo.is_relative() {
        prefixo = std::env::current_dir().unwrap_or_default().join(prefixo);
    }
    let real = |caminho: &Path| {
        caminho
            .canonicalize()
            .unwrap_or_else(|_| caminho.to_path_buf())
    };
    let _ = std::fs::create_dir_all(&prefixo);
    let prefixo = real(&prefixo);
    let binario = base::proprio();
    if real(&binario) == real(&prefixo.join("share").join("foco").join(BINARIO)) {
        eprintln!(
            "This is already the installed Foco binary. Run install from a freshly built binary."
        );
        return 2;
    }
    let config = base::pasta_de_config()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| base::home().join(".config"));
    let instalacao = Instalacao {
        prefixo: &prefixo,
        binario: &binario,
        extras: !so_app && prefixo == real(&padrao),
        config: &config,
        resumo: !sem_resumo,
        systemctl: std::env::var_os("FOCO_SYSTEMCTL")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from),
    };
    match instalar(&instalacao) {
        Ok(linhas) => {
            for linha in linhas {
                println!("{linha}");
            }
            0
        }
        Err(causa) => {
            eprintln!("Foco not installed: {causa}");
            1
        }
    }
}
