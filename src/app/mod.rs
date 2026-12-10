//! Foco TUI state machine: sprint setup, active sprint, standalone player, music selector,
//! Add Track modal, Taste Curator, AI DJ drawer, History, and Cross-Showcase ("About & Projects").

mod desenho;
mod musica;

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

use serde_json::{json, Value};

use crate::atualizar::{self, Observador};
use crate::base::{self, Mapa};
use crate::curador::Curador;
use crate::dj::Dj;
use crate::i18n::I18n;
use crate::musica::{Estado, Faixa, Processo, Tocador};
use crate::plataforma;
use crate::progresso;
use crate::sessoes::{self, Item, Loja, Resumo, Trava};
use crate::tela::{n, Gesto, Quadro, Tecla};

pub const MOTIVO: usize = 0;
pub const TEMPO: usize = 1;
pub const MUSICA: usize = 2;
pub const INICIAR: usize = 3;
pub const TESTES: &str = "Trials";
const JANELA_DO_ATALHO: f64 = 1.0;
const JANELA_DE_SAIDA: f64 = 1.0;

pub const RESULTADOS: [(char, &str, &str); 3] = [
    ('s', "sim", "sprint.outcome_yes"),
    ('p', "parte", "sprint.outcome_part"),
    ('x', "nao", "sprint.outcome_no"),
];

pub const VITRINE_PROJETOS: [(&str, &str, &str); 5] = [
    (
        "RamDog",
        "RAM & process watchdog for your desktop",
        "https://ramdog.symbiose.si/?ref=foco",
    ),
    (
        "Sussurro",
        "Fast voice dictation right at your cursor",
        "https://sussurro.symbiose.si/?ref=foco",
    ),
    (
        "Ponte",
        "Lightweight terminal bridge & remote companion",
        "https://ponte.symbiose.si/?ref=foco",
    ),
    (
        "lucas-ol.com",
        "Portfolio, Weight Engine case study & contact",
        "https://lucas-ol.com/?ref=foco",
    ),
    (
        "Foco",
        "Official page, docs & i18n language packs",
        "https://foco.symbiose.si/?ref=foco",
    ),
];

pub const DEFAULT_SUPPORT_URL: &str = "https://ia.symbiose.si/support?ref=foco";

pub fn support_url() -> Option<String> {
    match std::env::var("FOCO_SUPPORT_URL") {
        Ok(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty()
                || trimmed.eq_ignore_ascii_case("off")
                || trimmed.eq_ignore_ascii_case("none")
                || trimmed == "0"
            {
                None
            } else if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
                Some(trimmed.to_string())
            } else {
                None
            }
        }
        Err(_) => Some(DEFAULT_SUPPORT_URL.to_string()),
    }
}

pub type Estilos = Vec<(Option<String>, Vec<usize>)>;
pub type Grupos = Vec<(String, Estilos)>;

pub fn categoria_da(faixa: &Faixa) -> String {
    if faixa.categoria.is_empty() {
        "Other".into()
    } else {
        faixa.categoria.clone()
    }
}

pub fn grupos_de_musica(
    faixas: &[Faixa],
    excluidas: &BTreeSet<String>,
    ordem: &[String],
    aprovadas: &BTreeSet<String>,
) -> Grupos {
    let mut postos: HashMap<&str, usize> = HashMap::with_capacity(ordem.len());
    for (i, nome) in ordem.iter().enumerate() {
        postos.insert(nome.as_str(), i);
    }
    let default_pos = postos.len();
    let genero_rank = |cat: &str| -> usize {
        match cat {
            "League" => 0,
            "Rock" => 1,
            "Naruto" => 2,
            "Eletrônica" => 3,
            "Electronic" => 4,
            "Ambient" => 5,
            "Meditação" => 6,
            "Cinematic" => 7,
            _ => 8,
        }
    };
    let mut ordenadas: Vec<(usize, usize, usize)> = Vec::with_capacity(faixas.len());
    for (i, f) in faixas.iter().enumerate() {
        if f.teste && (aprovadas.is_empty() || !aprovadas.contains(&f.nome)) {
            continue;
        }
        let pos = if postos.is_empty() {
            default_pos
        } else {
            postos.get(f.nome.as_str()).copied().unwrap_or(default_pos)
        };
        ordenadas.push((pos, genero_rank(&f.categoria), i));
    }
    ordenadas.sort_unstable_by_key(|&(p, g, i)| (p, g, i));

    let mut grupos: Grupos = Vec::with_capacity(9);
    for (_, _, raw_i) in ordenadas {
        let faixa = &faixas[raw_i];
        let indice = raw_i + 1;
        let cat_str = if faixa.categoria.is_empty() {
            "Other"
        } else {
            faixa.categoria.as_str()
        };
        let posicao = match grupos.iter().position(|(c, _)| c == cat_str) {
            Some(p) => p,
            None => {
                grupos.push((cat_str.to_string(), Vec::new()));
                grupos.len() - 1
            }
        };
        let estilos = &mut grupos[posicao].1;
        let estilo_key = faixa.estilo.as_deref();
        let do_estilo = match estilos
            .iter()
            .position(|(e, _)| e.as_deref() == estilo_key)
        {
            Some(p) => p,
            None => {
                estilos.push((faixa.estilo.clone(), Vec::new()));
                estilos.len() - 1
            }
        };
        if excluidas.is_empty() || !excluidas.contains(&faixa.nome) {
            estilos[do_estilo].1.push(indice);
        }
    }
    for (_, estilos) in &mut grupos {
        estilos.retain(|(_, indices)| !indices.is_empty());
    }
    grupos.retain(|(_, estilos)| !estilos.is_empty());
    grupos
}

pub fn indice_da_faixa(faixas: &[Faixa], nome: &str, indice: Option<&Value>) -> usize {
    if !nome.is_empty() {
        return faixas
            .iter()
            .position(|f| f.nome == nome)
            .map_or(0, |p| p + 1);
    }
    match indice.and_then(Value::as_u64) {
        Some(indice) if indice as usize <= faixas.len() => indice as usize,
        _ => 0,
    }
}

pub fn relogio_em_texto(segundos: f64) -> String {
    let valor = segundos.ceil().max(0.0) as i64;
    if valor >= 3600 {
        format!(
            "{:02}:{:02}:{:02}",
            valor / 3600,
            valor % 3600 / 60,
            valor % 60
        )
    } else {
        format!("{:02}:{:02}", valor / 60, valor % 60)
    }
}

pub fn quebrar(
    texto: &str,
    largura: usize,
    maximo: Option<usize>,
    reticencias: &str,
) -> Vec<String> {
    let largura = largura.max(1);
    let letra = |c: char| c.is_alphabetic() || c == '_';
    let mut pedacos: Vec<Vec<char>> = Vec::new();
    let limpo: Vec<char> = texto
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .collect();
    let mut i = 0;
    while i < limpo.len() {
        let espaco = limpo[i] == ' ';
        let mut fim = i;
        while fim < limpo.len() && (limpo[fim] == ' ') == espaco {
            fim += 1;
            let hifen = !espaco
                && limpo[fim - 1] == '-'
                && fim >= i + 3
                && letra(limpo[fim - 2])
                && letra(limpo[fim - 3])
                && fim + 1 < limpo.len()
                && letra(limpo[fim])
                && letra(limpo[fim + 1]);
            if hifen {
                break;
            }
        }
        pedacos.push(limpo[i..fim].to_vec());
        i = fim;
    }
    pedacos.reverse();
    let branco = |p: &Vec<char>| p.iter().all(|c| *c == ' ');
    let tamanho = reticencias.chars().count();
    let mut linhas: Vec<String> = Vec::new();
    while !pedacos.is_empty() {
        let mut linha: Vec<Vec<char>> = Vec::new();
        let mut usado = 0;
        if !linhas.is_empty() && pedacos.last().is_some_and(branco) {
            pedacos.pop();
        }
        while let Some(pedaco) = pedacos.pop_if(|p| usado + p.len() <= largura) {
            usado += pedaco.len();
            linha.push(pedaco);
        }
        if let Some(pedaco) = pedacos.pop_if(|p| p.len() > largura) {
            let sobra = (largura - usado).max(1);
            let mut fim = sobra.min(pedaco.len());
            if pedaco.len() > sobra {
                let hifen = pedaco[..sobra].iter().rposition(|c| *c == '-');
                if let Some(hifen) =
                    hifen.filter(|h| *h > 0 && pedaco[..*h].iter().any(|c| *c != '-'))
                {
                    fim = hifen + 1;
                }
            }
            linha.push(pedaco[..fim].to_vec());
            if fim < pedaco.len() {
                pedacos.push(pedaco[fim..].to_vec());
            }
            usado = linha.iter().map(Vec::len).sum();
        }
        if let Some(ultimo) = linha.pop_if(|p| branco(p)) {
            usado -= ultimo.len();
        }
        if linha.is_empty() {
            continue;
        }
        let junta = |linha: &[Vec<char>]| linha.iter().flatten().collect::<String>();
        let acabou = pedacos.is_empty() || (pedacos.len() == 1 && branco(&pedacos[0]));
        if maximo.is_none_or(|m| linhas.len() + 1 < m) || (acabou && usado <= largura) {
            linhas.push(junta(&linha));
            continue;
        }
        loop {
            match linha.last() {
                Some(ultimo) if !branco(ultimo) && usado + tamanho <= largura => {
                    linhas.push(junta(&linha) + reticencias);
                    break;
                }
                Some(ultimo) => {
                    usado -= ultimo.len();
                    linha.pop();
                }
                None => {
                    if let Some(anterior) = linhas.last_mut() {
                        let aparada = anterior.trim_end().to_string();
                        if aparada.chars().count() + tamanho <= largura {
                            *anterior = aparada + reticencias;
                            break;
                        }
                    }
                    linhas.push(reticencias.trim_start().to_string());
                    break;
                }
            }
        }
        break;
    }
    linhas
}

pub fn fatia(texto: &str, de: usize, ate: usize) -> String {
    texto
        .chars()
        .skip(de)
        .take(ate.saturating_sub(de))
        .collect()
}

pub fn inserir(texto: &mut String, posicao: usize, c: char) {
    *texto = fatia(texto, 0, posicao) + &c.to_string() + &fatia(texto, posicao, usize::MAX);
}

pub fn remover(texto: &mut String, posicao: usize) {
    *texto = fatia(texto, 0, posicao) + &fatia(texto, posicao + 1, usize::MAX);
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fase {
    Preparo,
    Rodando,
    Pausado,
    Fim,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Relogio {
    pub fase: Fase,
    pub restante: f64,
    pub total: f64,
    pub prazo: f64,
}

impl Relogio {
    pub fn novo() -> Self {
        Relogio {
            fase: Fase::Preparo,
            restante: 0.0,
            total: 0.0,
            prazo: 0.0,
        }
    }

    pub fn carregar(&mut self, dados: &Mapa, agora: f64) {
        self.total = base::numero(dados, "total").unwrap_or(0.0);
        if base::texto(dados, "estado") == "running" {
            self.prazo = base::numero(dados, "prazo").unwrap_or(agora);
            self.restante = (self.prazo - agora).max(0.0);
            self.fase = Fase::Rodando;
        } else {
            self.restante = base::numero(dados, "restante").unwrap_or(0.0).max(0.0);
            self.fase = Fase::Pausado;
        }
    }

    pub fn atualizar(&mut self, agora: f64) -> bool {
        if self.fase == Fase::Rodando {
            self.restante = (self.prazo - agora).max(0.0);
            if self.restante == 0.0 {
                self.fase = Fase::Fim;
                return true;
            }
        }
        false
    }

    pub fn em_sprint(&self) -> bool {
        matches!(self.fase, Fase::Rodando | Fase::Pausado)
    }

    fn nome(&self) -> &'static str {
        match self.fase {
            Fase::Preparo => "setup",
            Fase::Rodando => "running",
            Fase::Pausado => "paused",
            Fase::Fim => "done",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Linha {
    Faixa(usize),
    Categoria(String),
    Estilo(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Acao {
    Foco(usize),
    Iniciar,
    FecharPlayer,
    AlternarMusica,
    Passo(i64),
    Repetir,
    Estender,
    ConfirmarExtensao,
    Resultado(&'static str),
    Musica,
    AdicionarFaixa,
    Reordenar,
    LinhaDeReordenar(Linha),
    Grupo(Linha),
    Previa(usize),
    Escolha(usize),
    Origem,
    Volume(i64),
    Dj,
    FecharDj,
    FilaDoDj(usize),
    Curador,
    FecharCurador,
    AbrirTestes,
    Sobre,
    FecharSobre,
    Historico,
    ItemDoHistorico(usize),
    FecharHistorico,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Toque {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
    pub acao: Acao,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Visao {
    Principal,
    Historico,
}

pub struct App {
    pub quadro: Quadro,
    pub i18n: I18n,
    passagem: Mapa,
    pub observador: Option<Observador>,
    pub recarga: Option<PathBuf>,
    pub fds_da_recarga: Vec<i32>,
    pub ultima_entrada: f64,
    sair_ate: f64,
    erro_ao_encerrar: bool,
    pub loja: Loja,
    pub sprint: Option<Mapa>,
    pub audio: Option<Trava>,
    pub feito: Option<Mapa>,
    pub extensao: Option<Mapa>,
    pub mais_tempo: String,
    pub erro_da_extensao: String,
    pub resultado: String,
    pub ajuda: bool,
    pub sobre_aberto: bool,
    pub mostrar_contagem: bool,
    ultimo_salvo: f64,
    ultima_varredura: f64,
    pub deixado: Option<Mapa>,
    pub visao: Visao,
    pub itens: Vec<Item>,
    pub indice_do_historico: usize,
    resumo_do_agente: Option<(String, String)>,
    pub relogio: Relogio,
    pub tocador: Tocador,
    pub faixas: Vec<Faixa>,
    pub excluidas: BTreeSet<String>,
    pub aprovadas: BTreeSet<String>,
    pub ordem_salva: Vec<String>,
    pub grupos: Grupos,
    pub ordem: Vec<usize>,
    pub testes: Vec<usize>,
    pub categoria: Option<String>,
    pub estilo: Option<String>,
    pub cursor_da_musica: Linha,
    pub musica: usize,
    pub menu_de_musica: bool,
    pub reordenando: bool,
    pub pego: Option<Linha>,
    pub alvo: Option<Linha>,
    pub primeira: usize,
    pub atalho: Option<(char, f64, usize)>,
    pub aviso_da_musica: String,
    pub previa: Option<usize>,
    retomar_em: Option<f64>,
    pub do_link: bool,
    // Manual Add Track modal
    pub adicionando: bool,
    pub add_campo: usize,
    pub add_url: String,
    pub add_nome: String,
    pub add_categoria: String,
    pub add_erro: String,
    // DJ Mode
    pub dj: Dj,
    pub dj_aberto: bool,
    pub dj_texto: String,
    pub dj_cursor: usize,
    pub dj_rolagem: i64,
    // Taste Curator
    pub curador: Curador,
    pub curador_aberto: bool,
    pub curador_texto: String,
    pub curador_cursor: usize,
    pub curador_rolagem: i64,
    pub player_avulso: bool,
    pub hoje: Resumo,
    pub foco: usize,
    pub motivo: String,
    pub minutos: String,
    pub cursor: usize,
    pub mensagem: String,
    pub toques: Vec<Toque>,
    pub cursor_na_tela: Option<(i64, i64)>,
    pub rodando: bool,
    pub bipe: bool,
}

fn verdade(mapa: &Mapa, chave: &str, padrao: bool) -> bool {
    mapa.get(chave).map_or(padrao, |v| !base::vazio(Some(v)))
}

impl App {
    pub fn novo(loja: Loja, passagem: Option<Mapa>, abrir_player: bool) -> Self {
        let volume = loja
            .prefs()
            .get("volume")
            .and_then(base::inteiro)
            .unwrap_or(50);
        let observador = Observador::novo(crate::dados::pasta_do_app());
        Self::com(
            loja,
            passagem,
            Some(observador),
            Tocador::padrao(volume),
            abrir_player,
        )
    }

    pub fn com(
        loja: Loja,
        passagem: Option<Mapa>,
        observador: Option<Observador>,
        tocador: Tocador,
        abrir_player: bool,
    ) -> Self {
        let prefs = loja.prefs();
        let i18n = I18n::from_store(&loja);
        let dj = Dj::novo(&loja.raiz, None);
        let curador = Curador::novo(&loja.raiz, None);
        let faixas = crate::musica::catalogo_em(&loja.raiz);
        let mut app = App {
            quadro: Quadro::novo(0, 0),
            i18n,
            passagem: passagem.unwrap_or_default(),
            observador,
            recarga: None,
            fds_da_recarga: Vec::new(),
            ultima_entrada: 0.0,
            sair_ate: 0.0,
            erro_ao_encerrar: false,
            sprint: None,
            audio: None,
            feito: None,
            extensao: None,
            mais_tempo: String::new(),
            erro_da_extensao: String::new(),
            resultado: String::new(),
            ajuda: false,
            sobre_aberto: false,
            mostrar_contagem: verdade(&prefs, "mostrar_countdown", true),
            ultimo_salvo: 0.0,
            ultima_varredura: 0.0,
            deixado: None,
            visao: Visao::Principal,
            itens: Vec::new(),
            indice_do_historico: 0,
            resumo_do_agente: None,
            relogio: Relogio::novo(),
            tocador,
            faixas,
            excluidas: BTreeSet::new(),
            aprovadas: BTreeSet::new(),
            ordem_salva: Vec::new(),
            grupos: Vec::new(),
            ordem: vec![0],
            testes: Vec::new(),
            categoria: None,
            estilo: None,
            cursor_da_musica: Linha::Faixa(0),
            musica: 0,
            menu_de_musica: false,
            reordenando: false,
            pego: None,
            alvo: None,
            primeira: 0,
            atalho: None,
            aviso_da_musica: String::new(),
            previa: None,
            retomar_em: None,
            do_link: verdade(&prefs, "from_link", true),
            adicionando: false,
            add_campo: 0,
            add_url: String::new(),
            add_nome: String::new(),
            add_categoria: String::new(),
            add_erro: String::new(),
            dj,
            dj_aberto: false,
            dj_texto: String::new(),
            dj_cursor: 0,
            dj_rolagem: 0,
            curador,
            curador_aberto: false,
            curador_texto: String::new(),
            curador_cursor: 0,
            curador_rolagem: 0,
            player_avulso: false,
            hoje: Resumo::default(),
            foco: MOTIVO,
            motivo: String::new(),
            minutos: String::new(),
            cursor: 0,
            mensagem: String::new(),
            toques: Vec::new(),
            cursor_na_tela: None,
            rodando: true,
            bipe: false,
            loja,
        };
        if let Some(Value::Object(baixando)) = app.passagem.get("downloads") {
            for (url, pid) in baixando {
                if let Some(pid) = pid.as_i64() {
                    app.tocador
                        .baixadas
                        .rodando
                        .push((url.clone(), Processo::adopt(pid as i32)));
                }
            }
        }
        app.excluidas = app.loja.excluidas().unwrap_or_default();
        app.aprovadas = app.loja.aprovadas().unwrap_or_default();
        app.ordem_salva = app.loja.ordem_das_faixas().unwrap_or_default();
        app.carregar_grupos();
        app.musica = app.faixa_salva(base::texto(&prefs, "musica"), prefs.get("musica_index"));
        if app.musica > 0 && app.musica <= app.faixas.len() {
            // Note: zero network calls on startup (Q11 zero tracking / zero surprise network).
            // Pre-resolution happens only when the user opens the music selector or starts playback.
        }
        let ativas = app.nomes_ativos();
        app.dj.podar_fila(&ativas);
        app.atualizar_hoje();
        if let Some(Value::Object(ui)) = app.passagem.get("ui").cloned() {
            app.restaurar(&ui);
        }
        if app.player_avulso {
            if let Some(faixa) = app.faixa(app.musica).cloned() {
                if !app.adotar_player(&faixa) {
                    app.tocar_selecao();
                }
            }
        } else if abrir_player {
            app.abrir_player();
        } else if let Ok(Some(atual)) = app.loja.ativo(true) {
            app.assumir(atual);
        }
        app.largar_passagem();
        app
    }

    pub fn recarregar_faixas(&mut self) {
        self.faixas = crate::musica::catalogo_em(&self.loja.raiz);
        self.carregar_grupos();
        let ativas = self.nomes_ativos();
        self.dj.podar_fila(&ativas);
    }

    pub fn atualizar_hoje(&mut self) {
        self.hoje = sessoes::resumo(&self.loja.historico(), None);
    }

    fn toque(&mut self, x: i64, y: i64, w: i64, h: i64, acao: Acao) {
        self.toques.push(Toque { x, y, w, h, acao });
    }

    pub fn focar(&mut self, campo: i64) {
        self.foco = campo.rem_euclid(4) as usize;
        self.mensagem.clear();
    }

    pub fn soltar_audio(&mut self) {
        self.audio = None;
    }

    pub fn faixa(&self, indice: usize) -> Option<&Faixa> {
        indice.checked_sub(1).and_then(|i| self.faixas.get(i))
    }

    fn id_do_sprint(&self) -> String {
        self.sprint
            .as_ref()
            .map(|s| base::texto(s, "id").to_string())
            .unwrap_or_default()
    }

    fn aviso_de_pausa(dados: &Mapa) -> String {
        match base::texto(dados, "pausa_motivo") {
            "" => String::new(),
            motivo => format!("Paused: {motivo}"),
        }
    }

    pub fn assumir(&mut self, dados: Mapa) {
        if self.player_avulso {
            self.tocador.parar();
            self.player_avulso = false;
            self.previa = None;
        }
        self.sair_ate = 0.0;
        self.erro_ao_encerrar = false;
        self.feito = None;
        self.resultado.clear();
        self.visao = Visao::Principal;
        self.motivo = base::texto(&dados, "motivo").to_string();
        self.cursor = n(&self.motivo) as usize;
        self.minutos.clear();
        self.relogio.carregar(&dados, base::agora());
        self.musica = self.faixa_salva(base::texto(&dados, "musica"), dados.get("musica_index"));
        self.do_link = verdade(&dados, "from_link", true);
        self.mensagem = Self::aviso_de_pausa(&dados);
        self.soltar_audio();
        let sid = base::texto(&dados, "id").to_string();
        let mesmo = self
            .passagem
            .get("audio")
            .is_some_and(|a| a.get("sprint").and_then(Value::as_str) == Some(&sid));
        #[cfg(unix)]
        let herdado = self
            .passagem
            .get("audio")
            .and_then(|a| a.get("fd"))
            .and_then(Value::as_i64);
        #[cfg(unix)]
        {
            self.audio = match herdado {
                Some(fd) if mesmo => {
                    if let Some(Value::Object(audio)) = self.passagem.get_mut("audio") {
                        audio.remove("fd");
                    }
                    Some(Trava(unsafe {
                        plataforma::FileLock::from_raw_fd(fd as i32)
                    }))
                }
                _ => self.loja.dono_do_audio(&sid),
            };
        }
        #[cfg(not(unix))]
        {
            self.audio = self.loja.dono_do_audio(&sid);
        }
        let posicao = base::numero(&dados, "musica_posicao");
        self.sprint = Some(dados);
        if self.audio.is_none() || self.musica == 0 || self.relogio.restante <= 0.0 {
            return;
        }
        let faixa = self.faixas[self.musica - 1].clone();
        if mesmo && self.adotar_player(&faixa) {
            return;
        }
        let pausado = self.relogio.fase == Fase::Pausado;
        self.tocador
            .tocar(Some(&faixa), self.do_link, pausado, posicao);
    }

    fn adotar_player(&mut self, faixa: &Faixa) -> bool {
        let Some(Value::Object(guardado)) = self.passagem.get("player") else {
            return false;
        };
        if base::texto(guardado, "track") != faixa.nome || !self.tocador.adotar(faixa, guardado) {
            return false;
        }
        self.passagem.remove("player");
        true
    }

    fn restaurar(&mut self, ui: &Mapa) {
        let texto_de = |chave: &str| match ui.get(chave) {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Null) | None => String::new(),
            Some(outro) => outro.to_string(),
        };
        let inteiro = |chave: &str| ui.get(chave).and_then(base::inteiro);
        self.motivo = fatia(&texto_de("reason"), 0, 180);
        let fim = n(&self.motivo) as usize;
        self.cursor = inteiro("cursor")
            .map_or(fim, |c| c.max(0) as usize)
            .min(fim);
        self.minutos = texto_de("minutes");
        self.foco = inteiro("focus").unwrap_or(0).rem_euclid(4) as usize;
        self.musica = self.faixa_salva(base::texto(ui, "music"), None);
        self.do_link = verdade(ui, "from_link", self.do_link);
        self.player_avulso = verdade(ui, "player_only", false);
        if base::texto(ui, "timer") == "done" {
            if let Some(Value::Object(feito)) = ui.get("done") {
                self.relogio.fase = Fase::Fim;
                self.relogio.restante = 0.0;
                self.feito = Some(feito.clone());
                self.resultado = texto_de("outcome");
            }
        }
        self.mensagem = texto_de("message");
        self.dj_aberto = verdade(ui, "dj_open", false);
        self.dj_texto = fatia(&texto_de("dj_input"), 0, 240);
        let fim = n(&self.dj_texto) as usize;
        self.dj_cursor = inteiro("dj_cursor")
            .map_or(fim, |c| c.max(0) as usize)
            .min(fim);
        self.restaurar_seletor(ui);
    }

    fn cursor_da_musica_em_json(&self) -> Value {
        match &self.cursor_da_musica {
            Linha::Faixa(indice) => {
                json!(["faixa", self.faixa(*indice).map_or("", |f| f.nome.as_str())])
            }
            Linha::Categoria(nome) => json!(["categoria", nome]),
            Linha::Estilo(nome) => json!(["estilo", nome]),
        }
    }

    fn restaurar_seletor(&mut self, ui: &Mapa) {
        if !verdade(ui, "music_menu", false) {
            return;
        }
        self.menu_de_musica = true;
        let grupos = self.grupos_do_seletor();
        self.categoria = ui
            .get("music_category")
            .and_then(Value::as_str)
            .filter(|c| grupos.iter().any(|(nome, _)| nome == c))
            .map(String::from);
        let estilos = self.estilos_de(self.categoria.as_deref());
        let estilo = ui
            .get("music_style")
            .and_then(Value::as_str)
            .map(String::from);
        self.estilo = estilo.filter(|e| estilos.iter().any(|(nome, _)| nome.as_ref() == Some(e)));
        let linhas = self.linhas();
        self.cursor_da_musica = linhas.first().cloned().unwrap_or(Linha::Faixa(0));
        let primeira = ui
            .get("music_first")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            .max(0) as usize;
        self.primeira = primeira.min(linhas.len().saturating_sub(1));
    }

    fn largar_passagem(&mut self) {
        if let Some(fd) = self
            .passagem
            .get("audio")
            .and_then(|a| a.get("fd"))
            .and_then(Value::as_i64)
        {
            plataforma::close_raw_fd(fd as i32);
        }
        if let Some(Value::Object(guardado)) = self.passagem.get("player") {
            crate::musica::largar_passagem(guardado);
        }
        self.passagem = Mapa::new();
    }

    pub fn quieta(&self) -> bool {
        let agora = base::mono();
        let atalho_ativo = self.atalho.is_some_and(|(_, ate, _)| agora < ate);
        let dj_em_uso = self.dj.ocupado() || (self.dj_aberto && !self.dj_texto.trim().is_empty());
        let curador_em_uso = self.curador.ocupado() || self.curador_aberto;
        self.visao == Visao::Principal
            && !self.reordenando
            && !self.adicionando
            && !self.sobre_aberto
            && !atalho_ativo
            && !dj_em_uso
            && !curador_em_uso
            && self.previa.is_none()
            && self.extensao.is_none()
            && !self.ajuda
            && agora - self.ultima_entrada >= 3.0
    }

    pub fn preparar_recarga(&mut self) -> bool {
        let ui = json!({
            "reason": self.motivo, "cursor": self.cursor, "minutes": self.minutos, "focus": self.foco,
            "music": self.nome_da_musica(), "from_link": self.do_link, "timer": self.relogio.nome(),
            "done": if self.relogio.fase == Fase::Fim { json!(self.feito) } else { Value::Null },
            "outcome": self.resultado, "message": self.mensagem, "music_menu": self.menu_de_musica,
            "player_only": self.player_avulso,
            "music_category": self.categoria, "music_style": self.estilo,
            "music_cursor": self.cursor_da_musica_em_json(), "music_first": self.primeira,
            "dj_open": self.dj_aberto, "dj_input": self.dj_texto, "dj_cursor": self.dj_cursor,
        });
        let baixando: Mapa = self
            .tocador
            .baixadas
            .rodando
            .iter()
            .map(|(url, processo)| (url.clone(), json!(processo.pid)))
            .collect();
        let mut estado = json!({"ui": ui, "downloads": baixando});
        let mut fds = Vec::new();
        if let (Some(sprint), Some(audio)) = (&self.sprint, &self.audio) {
            if audio.fd() >= 0 {
                estado["audio"] = json!({"sprint": base::texto(sprint, "id"), "fd": audio.fd()});
                fds.push(audio.fd());
            }
        }
        if self.audio.is_some() || self.player_avulso {
            if let Some(guardado) = self.tocador.passagem() {
                for chave in ["fd", "control_fd"] {
                    fds.extend(
                        guardado
                            .get(chave)
                            .and_then(Value::as_i64)
                            .map(|fd| fd as i32),
                    );
                }
                estado["player"] = Value::Object(guardado);
            }
        }
        match atualizar::gravar(&estado) {
            Ok(caminho) => {
                self.recarga = Some(caminho);
                self.fds_da_recarga = fds;
                true
            }
            Err(_) => false,
        }
    }

    // ------------------------------------------------------------ sprint

    pub fn iniciar(&mut self) {
        if self.minutos.trim().is_empty() {
            self.abrir_player();
            return;
        }
        let minutos = match sessoes::ler_minutos(&self.minutos) {
            Ok(minutos) => minutos,
            Err(erro) => {
                self.foco = TEMPO;
                self.mensagem = erro.to_string();
                return;
            }
        };
        self.mensagem.clear();
        self.player_avulso = false;
        self.tocador.parar();
        self.soltar_audio();
        let mut campos = self.campos_da_musica();
        campos.insert("musica_posicao".into(), Value::Null);
        let total = minutos as f64 * 60.0;
        let motivo = self.motivo.trim().to_string();
        let dados = match self.loja.iniciar("", &motivo, total, campos.clone()) {
            Ok(dados) => dados,
            Err(erro) if erro.valor => {
                self.mensagem = erro.to_string();
                return;
            }
            Err(_) => {
                let pasta =
                    std::env::temp_dir().join(format!("foco-sem-disco-{}", std::process::id()));
                self.loja = Loja::em(pasta);
                self.mensagem = "In-memory sprint only (state dir not writable).".into();
                match self.loja.iniciar("", &motivo, total, campos.clone()) {
                    Ok(dados) => dados,
                    Err(_) => {
                        self.mensagem = "Could not start sprint.".into();
                        return;
                    }
                }
            }
        };
        self.loja.salvar_prefs(&[
            ("musica", json!(self.nome_da_musica())),
            ("musica_index", json!(self.musica)),
            ("from_link", json!(self.do_link)),
            ("volume", campos["volume"].clone()),
        ]);
        self.motivo = base::texto(&dados, "motivo").to_string();
        self.cursor = n(&self.motivo) as usize;
        self.minutos.clear();
        self.sair_ate = 0.0;
        self.erro_ao_encerrar = false;
        self.feito = None;
        self.resultado.clear();
        self.ajuda = false;
        self.relogio.carregar(&dados, base::agora());
        self.audio = self.loja.dono_do_audio(base::texto(&dados, "id"));
        self.sprint = Some(dados);
        self.tocar_selecao();
        self.ultimo_salvo = base::mono();
    }

    pub fn nome_da_musica(&self) -> String {
        self.faixa(self.musica)
            .map(|f| f.nome.clone())
            .unwrap_or_default()
    }

    fn campos_da_musica(&self) -> Mapa {
        let posicao = if self.musica > 0 {
            json!(base::arredondar(self.tocador.posicao))
        } else {
            Value::Null
        };
        let mut campos = Mapa::new();
        campos.insert("musica".into(), json!(self.nome_da_musica()));
        campos.insert("musica_index".into(), json!(self.musica));
        campos.insert("from_link".into(), json!(self.do_link));
        campos.insert("musica_posicao".into(), posicao);
        campos.insert("volume".into(), json!(self.tocador.volume));
        campos
    }

    pub fn guardar(&mut self) {
        self.ultimo_salvo = base::mono();
        let campos = self.campos_da_musica();
        self.loja
            .salvar_prefs(&[("volume", campos["volume"].clone())]);
        if self.previa.is_some() {
            return;
        }
        if self.sprint.is_none() || self.audio.is_none() || !self.relogio.em_sprint() {
            return;
        }
        let _ = self.loja.atualizar(&self.id_do_sprint(), &campos);
    }

    pub fn sincronizar(&mut self) {
        let agora = base::agora();
        let varrer = agora - self.ultima_varredura >= 1.0;
        if varrer {
            self.ultima_varredura = agora;
            let excluidas = self
                .loja
                .excluidas()
                .unwrap_or_else(|_| self.excluidas.clone());
            let ordem = self
                .loja
                .ordem_das_faixas()
                .unwrap_or_else(|_| self.ordem_salva.clone());
            let aprovadas = self
                .loja
                .aprovadas()
                .unwrap_or_else(|_| self.aprovadas.clone());
            self.renovar_musicas(excluidas, Some(ordem), Some(aprovadas));
        }
        if let Some(sprint) = &self.sprint {
            match self.loja.espiar(base::texto(sprint, "id")) {
                None => self.encerrado_fora(),
                Some(dados) if dados != *sprint => {
                    let mudou = ["estado", "prazo", "total", "restante"]
                        .iter()
                        .any(|chave| dados.get(*chave) != sprint.get(*chave));
                    if mudou {
                        self.relogio.carregar(&dados, agora);
                        self.tocador
                            .pausar_pelo_foco(self.relogio.fase == Fase::Pausado);
                        self.mensagem = Self::aviso_de_pausa(&dados);
                    }
                    self.sprint = Some(dados);
                }
                Some(_) => {}
            }
        } else if varrer && !self.player_avulso {
            if let Ok(Some(atual)) = self.loja.ativo(false) {
                self.assumir(atual);
            }
        }
    }

    fn linha_do_historico(&self, sid: &str) -> Option<Mapa> {
        self.loja
            .historico()
            .into_iter()
            .find(|item| item.id() == sid)
            .map(|item| item.d)
    }

    fn encerrado_fora(&mut self) {
        let sid = self.id_do_sprint();
        self.tocador.parar();
        self.soltar_audio();
        self.sprint = None;
        let linha = self.linha_do_historico(&sid);
        self.atualizar_hoje();
        match linha {
            Some(linha) if base::texto(&linha, "status") == "concluida" => {
                self.relogio.fase = Fase::Fim;
                self.relogio.restante = 0.0;
                self.feito = Some(linha);
            }
            _ => {
                self.relogio.fase = Fase::Preparo;
                self.foco = MOTIVO;
                self.motivo.clear();
                self.minutos.clear();
                self.cursor = 0;
                self.mensagem = "Sprint ended outside this window.".into();
            }
        }
    }

    pub fn concluir(&mut self) {
        self.tocador.parar();
        self.previa = None;
        self.relogio.fase = Fase::Fim;
        self.relogio.restante = 0.0;
        let sprint = self.sprint.take();
        self.soltar_audio();
        let mut linha = None;
        if let Some(sprint) = sprint {
            let sid = base::texto(&sprint, "id");
            linha = self
                .loja
                .encerrar(sid, "concluida", base::numero(&sprint, "prazo"))
                .unwrap_or(None);
            if let Some(linha) = &linha {
                self.loja.anunciar(linha);
                self.bipe = true;
            } else if let Some(atual) = self.loja.ler(sid) {
                self.assumir(atual);
                return;
            } else {
                linha = self.linha_do_historico(sid);
            }
        }
        self.feito = linha;
        self.resultado.clear();
        self.atualizar_hoje();
    }

    pub fn alternar_pausa(&mut self) {
        if self.sprint.is_none() {
            return;
        }
        if self.relogio.fase == Fase::Rodando && self.relogio.atualizar(base::agora()) {
            self.concluir();
            return;
        }
        let sid = self.id_do_sprint();
        let mudanca = if self.relogio.fase == Fase::Rodando {
            self.loja.pausar(&sid, None, "")
        } else {
            self.loja.continuar(&sid)
        };
        let Ok(Some(dados)) = mudanca else {
            self.sincronizar();
            return;
        };
        self.relogio.carregar(&dados, base::agora());
        self.sprint = Some(dados);
        self.mensagem.clear();
        self.tocador
            .pausar_pelo_foco(self.relogio.fase == Fase::Pausado);
        self.guardar();
    }

    pub fn recomecar(&mut self) {
        if self.sprint.is_some() {
            if self
                .loja
                .encerrar(&self.id_do_sprint(), "interrompida", None)
                .is_err()
            {
                self.sair_ate = 0.0;
                self.erro_ao_encerrar = true;
                return;
            }
            self.sprint = None;
        }
        self.tocador.parar();
        self.soltar_audio();
        self.relogio.fase = Fase::Preparo;
        self.feito = None;
        self.visao = Visao::Principal;
        self.extensao = None;
        self.reordenar(false);
        self.menu_de_musica = false;
        self.adicionando = false;
        self.sobre_aberto = false;
        self.curador_aberto = false;
        self.player_avulso = false;
        self.previa = None;
        self.retomar_em = None;
        self.foco = MOTIVO;
        self.motivo.clear();
        self.minutos.clear();
        self.cursor = 0;
        self.mensagem.clear();
        self.erro_ao_encerrar = false;
        self.ajuda = false;
        self.atualizar_hoje();
    }

    pub fn repetir(&mut self) {
        let motivo = match &self.feito {
            Some(feito) => base::texto(feito, "motivo").to_string(),
            None => self.motivo.clone(),
        };
        self.reusar(&motivo);
    }

    fn reusar(&mut self, motivo: &str) {
        self.relogio.fase = Fase::Preparo;
        self.feito = None;
        self.motivo = fatia(motivo, 0, 180);
        self.cursor = n(&self.motivo) as usize;
        self.minutos.clear();
        self.visao = Visao::Principal;
        self.focar(TEMPO as i64);
    }

    fn feito_gravado(&self) -> bool {
        self.feito
            .as_ref()
            .is_some_and(|f| verdade(f, "gravado", true))
    }

    pub fn responder(&mut self, valor: &'static str) {
        let Some(feito) = self
            .feito
            .as_ref()
            .filter(|f| !base::texto(f, "id").is_empty())
        else {
            return;
        };
        if !verdade(feito, "gravado", true) {
            return;
        }
        let sid = base::texto(feito, "id").to_string();
        self.resultado = valor.to_string();
        let mut campos = Mapa::new();
        campos.insert("resultado".into(), json!(valor));
        let _ = self.loja.anexar(&sid, campos);
    }

    pub fn abrir_extensao(&mut self, item: Option<Mapa>) {
        let alvo = item
            .or_else(|| self.sprint.clone())
            .or_else(|| self.feito.clone())
            .or_else(|| self.loja.historico().into_iter().next().map(|item| item.d));
        match alvo {
            Some(alvo) => {
                self.extensao = Some(alvo);
                self.mais_tempo.clear();
                self.erro_da_extensao.clear();
            }
            None => self.mensagem = "No sprint to extend yet.".into(),
        }
    }

    pub fn confirmar_extensao(&mut self) {
        let Some(alvo) = &self.extensao else {
            return;
        };
        let dados = match self
            .loja
            .estender(&self.mais_tempo, Some(base::texto(alvo, "id")))
        {
            Ok(dados) => dados,
            Err(erro) => {
                self.erro_da_extensao = erro.to_string();
                return;
            }
        };
        self.extensao = None;
        if self.sprint.is_some() && base::texto(&dados, "id") == self.id_do_sprint() {
            self.sincronizar();
        } else {
            self.tocador.parar();
            self.assumir(dados);
        }
        self.atualizar_hoje();
    }

    fn tecla_da_extensao(&mut self, tecla: Tecla) {
        match tecla {
            Tecla::Esc => self.extensao = None,
            Tecla::Enter => self.confirmar_extensao(),
            Tecla::Apagar => {
                self.mais_tempo.pop();
                self.erro_da_extensao.clear();
            }
            Tecla::Limpar => {
                self.mais_tempo.clear();
                self.erro_da_extensao.clear();
            }
            Tecla::Letra(c) if !c.is_control() => {
                self.mais_tempo.push(c);
                self.mais_tempo = fatia(&self.mais_tempo, 0, 10);
                self.erro_da_extensao.clear();
            }
            _ => {}
        }
    }

    pub fn alternar_contagem(&mut self) {
        self.mostrar_contagem = !self.mostrar_contagem;
        self.loja
            .salvar_prefs(&[("mostrar_countdown", json!(self.mostrar_contagem))]);
    }

    // ------------------------------------------------------------ About & Projects (Cross-Showcase)

    pub fn abrir_sobre(&mut self) {
        self.sobre_aberto = true;
        self.ajuda = false;
        self.dj_aberto = false;
        self.curador_aberto = false;
    }

    // ------------------------------------------------------------ history

    pub fn abrir_historico(&mut self) {
        self.itens = self.loja.historico();
        self.resumo_do_agente = progresso::ultimo_resumo(&self.loja);
        self.indice_do_historico = 0;
        self.visao = Visao::Historico;
    }

    fn tecla_do_historico(&mut self, tecla: Tecla) {
        let total = self.itens.len();
        if matches!(tecla, Tecla::Esc | Tecla::Letra('h' | 'H' | 'q' | 'Q')) {
            self.visao = Visao::Principal;
            return;
        }
        if total == 0 {
            return;
        }
        let i = self.indice_do_historico;
        match tecla {
            Tecla::Cima => self.indice_do_historico = i.saturating_sub(1),
            Tecla::Baixo => self.indice_do_historico = (i + 1).min(total - 1),
            Tecla::PgCima => self.indice_do_historico = i.saturating_sub(10),
            Tecla::PgBaixo => self.indice_do_historico = (i + 10).min(total - 1),
            Tecla::Letra('e' | 'E') if self.sprint.is_none() => {
                self.abrir_extensao(Some(self.itens[i].d.clone()))
            }
            Tecla::Enter if self.sprint.is_none() => {
                let motivo = self.itens[i].texto("motivo").to_string();
                self.reusar(&motivo);
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ input

    fn rato(&mut self, x: i64, y: i64, gesto: Gesto) {
        let roda = matches!(gesto, Gesto::RodaCima | Gesto::RodaBaixo);
        if self.dj_aberto && roda {
            let passo = if gesto == Gesto::RodaCima { 3 } else { -3 };
            self.dj_rolagem = (self.dj_rolagem + passo).max(0);
            return;
        }
        if self.curador_aberto && roda {
            let passo = if gesto == Gesto::RodaCima { 3 } else { -3 };
            self.curador_rolagem = (self.curador_rolagem + passo).max(0);
            return;
        }
        if self.menu_de_musica && self.reordenando && !self.dj_aberto {
            self.rato_ao_reordenar(x, y, gesto);
            return;
        }
        if gesto != Gesto::Apertou {
            return;
        }
        if self.menu_de_musica {
            self.atalho = None;
            self.aviso_da_musica.clear();
        }
        let tocado = self
            .toques
            .iter()
            .find(|t| t.x <= x && x < t.x + t.w && t.y <= y && y < t.y + t.h)
            .map(|t| t.acao.clone());
        let Some(acao) = tocado else {
            return;
        };
        match acao {
            Acao::Foco(campo) => self.focar(campo as i64),
            Acao::Iniciar => self.iniciar(),
            Acao::FecharPlayer => self.fechar_player(),
            Acao::AlternarMusica => self.alternar_musica(),
            Acao::Passo(delta) => self.proxima_faixa(delta),
            Acao::Repetir => self.repetir(),
            Acao::Estender => self.abrir_extensao(None),
            Acao::ConfirmarExtensao => self.confirmar_extensao(),
            Acao::Resultado(valor) => self.responder(valor),
            Acao::Musica => self.abrir_musica(),
            Acao::AdicionarFaixa => self.abrir_adicionar(),
            Acao::Reordenar => self.reordenar(true),
            Acao::Grupo(linha) => self.alternar_grupo(linha),
            Acao::Previa(indice) => {
                self.cursor_da_musica = Linha::Faixa(indice);
                if self.previa == Some(indice) {
                    self.parar_previa();
                } else {
                    self.ouvir(indice);
                }
            }
            Acao::Escolha(indice) => self.escolher_musica(indice),
            Acao::Origem => self.do_link = !self.do_link,
            Acao::Volume(delta) => self.tocador.mudar_volume(delta),
            Acao::Dj => self.alternar_dj(),
            Acao::FecharDj => self.dj_aberto = false,
            Acao::FilaDoDj(posicao) => self.tocar_fila_do_dj(posicao),
            Acao::Curador => self.abrir_curador(),
            Acao::FecharCurador => self.curador_aberto = false,
            Acao::AbrirTestes => {
                self.curador_aberto = false;
                self.abrir_testes();
            }
            Acao::Sobre => self.abrir_sobre(),
            Acao::FecharSobre => self.sobre_aberto = false,
            Acao::Historico => self.abrir_historico(),
            Acao::ItemDoHistorico(indice) => {
                if self.indice_do_historico == indice {
                    let motivo = self.itens[indice].texto("motivo").to_string();
                    self.reusar(&motivo);
                } else {
                    self.indice_do_historico = indice;
                }
            }
            Acao::FecharHistorico => self.visao = Visao::Principal,
            Acao::LinhaDeReordenar(_) => {}
        }
    }

    pub fn tecla(&mut self, tecla: Tecla) {
        if tecla == Tecla::Redimensionou {
            return;
        }
        self.ultima_entrada = base::mono();
        let busca = match tecla {
            Tecla::ShiftEsquerda => Some(-1.0),
            Tecla::ShiftDireita => Some(1.0),
            _ => None,
        };
        if busca.is_none() {
            self.tocador.soltar_repeticao();
        }
        self.erro_ao_encerrar = false;
        if tecla == Tecla::Sair {
            self.rodando = false;
            return;
        }
        if let Tecla::Rato { x, y, gesto } = tecla {
            self.rato(x, y, gesto);
            return;
        }
        if self.sobre_aberto {
            if matches!(tecla, Tecla::Esc | Tecla::Letra('v' | 'V' | 'q' | 'Q')) {
                self.sobre_aberto = false;
            }
            return;
        }
        if self.curador_aberto {
            self.sair_ate = 0.0;
            self.tecla_do_curador(tecla);
            return;
        }
        if self.dj_aberto {
            self.sair_ate = 0.0;
            self.tecla_do_dj(tecla);
            return;
        }
        if self.adicionando {
            self.tecla_do_adicionar(tecla);
            return;
        }
        let q = matches!(tecla, Tecla::Letra('q' | 'Q'));
        if q {
            let confirma = self.ultima_entrada < self.sair_ate;
            if self.sprint.is_some() || confirma {
                self.sair_ate = self.ultima_entrada + JANELA_DE_SAIDA;
                self.atalho = None;
                if confirma && (self.sprint.is_some() || self.relogio.fase == Fase::Fim) {
                    self.recomecar();
                }
                return;
            }
        }
        self.sair_ate = 0.0;
        if self.extensao.is_some() {
            self.tecla_da_extensao(tecla);
            return;
        }
        if let Some(direcao) = busca {
            if !self.reordenando
                && (self.menu_de_musica || self.sprint.is_some() || self.player_avulso)
            {
                self.atalho = None;
                self.tocador.buscar(direcao, self.ultima_entrada);
                return;
            }
        }
        if self.menu_de_musica {
            self.tecla_da_musica(tecla);
            return;
        }
        if self.visao == Visao::Historico {
            self.tecla_do_historico(tecla);
            return;
        }
        if self.relogio.fase == Fase::Fim && !self.player_avulso {
            match tecla {
                Tecla::Letra('q' | 'Q') => self.rodando = false,
                Tecla::Letra('e' | 'E') => self.abrir_extensao(None),
                Tecla::Enter => self.repetir(),
                Tecla::Letra('n' | 'N') | Tecla::Esc => self.recomecar(),
                Tecla::Letra('h' | 'H') => self.abrir_historico(),
                Tecla::Letra('j' | 'J') => self.alternar_dj(),
                Tecla::Letra('v' | 'V') => self.abrir_sobre(),
                Tecla::Letra(c) => {
                    let minuscula = c.to_lowercase().next().unwrap_or(c);
                    if let Some((_, valor, _)) =
                        RESULTADOS.iter().find(|(tecla, _, _)| *tecla == minuscula)
                    {
                        self.responder(valor);
                    }
                }
                _ => {}
            }
            return;
        }
        if self.relogio.em_sprint() || self.player_avulso {
            match tecla {
                Tecla::Letra('e' | 'E') if !self.player_avulso => self.abrir_extensao(None),
                Tecla::Letra(' ') if !self.player_avulso => self.alternar_pausa(),
                Tecla::Letra('c' | 'C') if !self.player_avulso => self.alternar_contagem(),
                Tecla::Letra('c' | 'C') if self.player_avulso => self.abrir_curador(),
                Tecla::Letra('v' | 'V') => self.abrir_sobre(),
                Tecla::Esc if self.player_avulso && !self.ajuda => self.fechar_player(),
                Tecla::Letra('q' | 'Q') if self.player_avulso => self.rodando = false,
                Tecla::Letra('?') => self.ajuda = !self.ajuda,
                Tecla::Esc => self.ajuda = false,
                Tecla::Letra('m' | 'M') => self.abrir_musica(),
                Tecla::Letra('j' | 'J') => self.alternar_dj(),
                Tecla::Letra('p' | 'P' | ' ') => self.alternar_musica(),
                Tecla::Letra('[') => self.proxima_faixa(-1),
                Tecla::Letra(']') => self.proxima_faixa(1),
                Tecla::Letra('-') | Tecla::Baixo | Tecla::Esquerda => self.tocador.mudar_volume(-5),
                Tecla::Letra('+' | '=') | Tecla::Cima | Tecla::Direita => {
                    self.tocador.mudar_volume(5)
                }
                Tecla::Letra(',' | '<') => self.tocador.pular(-15.0),
                Tecla::Letra('.' | '>') => self.tocador.pular(15.0),
                Tecla::Letra('n' | 'N') if !self.player_avulso => self.recomecar(),
                _ => {}
            }
            return;
        }
        match tecla {
            Tecla::Tab => return self.focar(self.foco as i64 + 1),
            Tecla::BackTab => return self.focar(self.foco as i64 - 1),
            Tecla::Esc => return self.focar(INICIAR as i64),
            Tecla::Enter => {
                match self.foco {
                    MOTIVO => self.focar(TEMPO as i64),
                    MUSICA => self.abrir_musica(),
                    _ => self.iniciar(),
                }
                return;
            }
            _ => {}
        }
        if self.foco == MOTIVO {
            let fim = n(&self.motivo) as usize;
            match tecla {
                Tecla::Apagar if self.cursor > 0 => {
                    remover(&mut self.motivo, self.cursor - 1);
                    self.cursor -= 1;
                }
                Tecla::Delete => remover(&mut self.motivo, self.cursor),
                Tecla::Esquerda => self.cursor = self.cursor.saturating_sub(1),
                Tecla::Direita => self.cursor = (self.cursor + 1).min(fim),
                Tecla::Inicio => self.cursor = 0,
                Tecla::Fim => self.cursor = fim,
                Tecla::Limpar => {
                    self.motivo.clear();
                    self.cursor = 0;
                }
                Tecla::Letra(c) if !c.is_control() && fim < 180 => {
                    inserir(&mut self.motivo, self.cursor, c);
                    self.cursor += 1;
                }
                _ => {}
            }
            return;
        }
        if self.foco == TEMPO {
            match tecla {
                Tecla::Letra(c) if !c.is_control() => {
                    self.minutos.push(c);
                    self.minutos = fatia(&self.minutos, 0, 10);
                }
                Tecla::Apagar => {
                    self.minutos.pop();
                }
                Tecla::Limpar => self.minutos.clear(),
                _ => return,
            }
            self.mensagem.clear();
            return;
        }
        match tecla {
            Tecla::Letra('q' | 'Q') => self.rodando = false,
            Tecla::Letra('m' | 'M') => self.abrir_musica(),
            Tecla::Letra('j' | 'J') => self.alternar_dj(),
            Tecla::Letra('c' | 'C') => self.abrir_curador(),
            Tecla::Letra('v' | 'V') => self.abrir_sobre(),
            Tecla::Letra('d' | 'D') => self.focar(MOTIVO as i64),
            Tecla::Letra('t' | 'T') => self.focar(TEMPO as i64),
            Tecla::Letra('e' | 'E') => self.abrir_extensao(None),
            Tecla::Letra('h' | 'H') => self.abrir_historico(),
            _ => {}
        }
    }

    pub fn tique(&mut self) -> bool {
        self.sincronizar();
        if self.relogio.atualizar(base::agora()) {
            self.concluir();
        }
        self.atualizar_musica();
        let tocando = self.tocador.processo.is_some();
        if self.relogio.fase == Fase::Rodando && tocando && base::mono() - self.ultimo_salvo >= 5.0
        {
            self.guardar();
        }
        let pronta = self.observador.as_mut().is_some_and(Observador::pronta);
        if pronta && self.quieta() {
            let pasta = self
                .observador
                .as_ref()
                .map(|o| o.pasta.clone())
                .unwrap_or_default();
            if atualizar::abre(&pasta) && self.preparar_recarga() {
                return false;
            }
            if let Some(observador) = self.observador.as_mut() {
                observador.rejeitar();
            }
        }
        true
    }

    pub fn espera(&self) -> f64 {
        if self.relogio.fase == Fase::Rodando
            || self.tocador.ocupado()
            || self.dj.ocupado()
            || self.curador.ocupado()
        {
            0.1
        } else {
            1.0
        }
    }

    pub fn fechar(&mut self) {
        self.reordenar(false);
        if self.sprint.is_some() {
            self.guardar();
            self.deixado = self.loja.espiar(&self.id_do_sprint());
        } else if self.player_avulso {
            self.guardar();
        }
        self.tocador.links.parar();
        if self.recarga.is_none() {
            self.tocador.parar();
            self.soltar_audio();
        }
    }
}

pub fn indices_de(estilos: &Estilos, estilo: &Option<String>) -> Vec<usize> {
    estilos
        .iter()
        .find(|(nome, _)| nome == estilo)
        .map(|(_, indices)| indices.clone())
        .unwrap_or_default()
}

pub fn estado_da_previa(estado: Estado) -> &'static str {
    match estado {
        Estado::Abrindo => "opening…",
        Estado::Tocando => "♪ playing",
        Estado::Ajustando => "buffering…",
        Estado::Reconectando => "reconnecting",
        Estado::Erro => "failed",
        Estado::Pausado => "paused",
        Estado::Parado | Estado::Acabou => "stopped",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::musica::{Baixadas, Links, Tocador};

    fn test_app(nome: &str) -> App {
        let dir = base::pasta_de_teste(nome);
        let loja = Loja::em(&dir);
        let tocador = Tocador::novo(
            50,
            Links::em(dir.join("links.json")),
            Baixadas::em(dir.join("musicas")),
        );
        App::com(loja, None, None, tocador, false)
    }

    #[test]
    fn vitrine_cruzada_modal_v_renderiza_sem_overflow_em_4_tamanhos() {
        let mut app = test_app("app-vitrine");
        // Verify discreet footer on setup screen with official support link
        app.desenhar(24, 80);
        let tela_inicial = app.quadro.tudo();
        assert!(tela_inicial.contains("More free projects"));
        assert!(tela_inicial.contains("About [V]"));
        assert!(tela_inicial.contains("Support"));

        // Press Esc (move focus off input) then V to open About & Projects modal
        app.tecla(Tecla::Esc);
        app.tecla(Tecla::Letra('v'));
        assert!(app.sobre_aberto);

        for (h, w) in [(24, 48), (24, 80), (30, 100), (40, 140)] {
            app.desenhar(h, w);
            let txt = app.quadro.tudo();
            assert!(txt.contains("RamDog"), "missing RamDog at {w}x{h}");
            assert!(txt.contains("Sussurro"), "missing Sussurro at {w}x{h}");
            assert!(txt.contains("Ponte"), "missing Ponte at {w}x{h}");
            assert!(
                txt.contains("lucas-ol.com"),
                "missing lucas-ol.com at {w}x{h}"
            );
            assert!(txt.contains("Foco"), "missing Foco at {w}x{h}");
            let links = app.quadro.links();
            assert!(
                links.iter().all(|u| u.contains("?ref=foco")),
                "every link must carry ?ref=foco: {links:?}"
            );
            assert!(links.len() >= 6, "expected 5 showcase + support link at {w}x{h}");
            assert!(
                links.iter().any(|u| u == DEFAULT_SUPPORT_URL),
                "missing support link at {w}x{h}: {links:?}"
            );
            // Verify no line overflows width
            for y in 0..h {
                assert!(app.quadro.linha(y).chars().count() <= w as usize);
            }
        }
        // V closes modal
        app.tecla(Tecla::Letra('v'));
        assert!(!app.sobre_aberto);
    }

    #[test]
    fn aprovar_e_recusar_em_testes_recalibra_pesos_e_salva_dj_pesos_json() {
        let mut app = test_app("app-trial-recal");
        crate::musica::adicionar_faixa(
            &app.loja.raiz,
            crate::musica::NovaFaixa {
                fonte: "https://example.com/ambient-1".into(),
                nome: Some("Ambient Trial".into()),
                categoria: Some("Ambient".into()),
                teste: true,
                ..Default::default()
            },
        )
        .unwrap();
        app.recarregar_faixas();
        assert_eq!(app.testes.len(), 1);
        app.abrir_testes();
        // Press A twice to approve
        app.tecla(Tecla::Letra('a'));
        app.tecla(Tecla::Letra('a'));
        assert!(app.aprovadas.contains("Ambient Trial"));
        assert!(app.loja.raiz.join("dj-pesos.json").is_file());
        let sum: i64 = app.dj.pesos_base.values().filter_map(Value::as_i64).sum();
        assert_eq!(sum, 100);
    }

    #[test]
    fn adicionar_faixa_pelo_modal_a_no_seletor_de_musica() {
        let mut app = test_app("app-modal-add");
        app.abrir_musica();
        app.tecla(Tecla::Letra('a'));
        assert!(app.adicionando);
        for c in "https://example.com/focus-track".chars() {
            app.tecla(Tecla::Letra(c));
        }
        app.tecla(Tecla::Tab);
        for c in "Deep Focus Flow".chars() {
            app.tecla(Tecla::Letra(c));
        }
        app.tecla(Tecla::Enter);
        assert!(!app.adicionando);
        assert_eq!(app.faixas.len(), 1);
        assert_eq!(app.faixas[0].nome, "Deep Focus Flow");
    }
}
