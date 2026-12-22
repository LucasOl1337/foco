//! Music selector, preview, reordering, manual Add Track modal, AI DJ, and Taste Curator handlers.

use std::cell::Cell;
use std::collections::BTreeSet;

use serde_json::json;

use super::{categoria_da, fatia, grupos_de_musica, indice_da_faixa, indices_de, inserir, remover};
use super::{Acao, App, Estilos, Grupos, Linha, JANELA_DO_ATALHO, TESTES};
use crate::base;
use crate::dj::{self, Contexto, Controle, Evento};
use crate::musica::{self, Estado, Faixa, NovaFaixa};
use crate::tela::Gesto;
use crate::tela::Tecla::{self, *};

fn reposicionar<T>(
    lista: &mut Vec<T>,
    item: impl Fn(&T) -> bool,
    ancora: impl Fn(&T) -> bool,
    depois: bool,
) -> bool {
    let Some(de) = lista.iter().position(&item) else {
        return false;
    };
    let movido = lista.remove(de);
    match lista.iter().position(&ancora) {
        Some(para) => {
            lista.insert(para + depois as usize, movido);
            true
        }
        None => {
            lista.insert(de, movido);
            false
        }
    }
}

impl App {
    pub fn abrir_player(&mut self) {
        if self.player_avulso || self.relogio.em_sprint() {
            return;
        }
        self.player_avulso = true;
        self.visao = super::Visao::Principal;
        self.mensagem.clear();
        if self.musica > 0 {
            self.tocar_selecao();
        }
    }

    pub fn fechar_player(&mut self) {
        self.guardar();
        self.tocador.parar();
        self.player_avulso = false;
        self.dj_aberto = false;
        self.focar(super::INICIAR as i64);
    }

    pub fn faixa_salva(&self, nome: &str, indice: Option<&serde_json::Value>) -> usize {
        let indice = indice_da_faixa(&self.faixas, nome, indice);
        if self.ordem.contains(&indice) {
            indice
        } else {
            0
        }
    }

    pub fn carregar_grupos(&mut self) {
        self.grupos = grupos_de_musica(
            &self.faixas,
            &self.excluidas,
            &self.ordem_salva,
            &self.aprovadas,
        );
        self.ordem = std::iter::once(0)
            .chain(
                self.grupos
                    .iter()
                    .flat_map(|(_, estilos)| estilos.iter().flat_map(|(_, i)| i.iter().copied())),
            )
            .collect();
        self.testes = self
            .faixas
            .iter()
            .enumerate()
            .filter(|(_, f)| {
                f.teste && !self.aprovadas.contains(&f.nome) && !self.excluidas.contains(&f.nome)
            })
            .map(|(i, _)| i + 1)
            .collect();
    }

    pub fn nomes_ativos(&self) -> BTreeSet<String> {
        self.ordem[1..]
            .iter()
            .map(|i| self.faixas[i - 1].nome.clone())
            .collect()
    }

    pub fn grupos_do_seletor(&self) -> Grupos {
        let mut grupos = self.grupos.clone();
        if !self.reordenando {
            grupos.retain(|(nome, _)| nome != TESTES);
            grupos.push((TESTES.into(), vec![(None, self.testes.clone())]));
        }
        grupos
    }

    pub fn estilos_de(&self, categoria: Option<&str>) -> Estilos {
        let Some(categoria) = categoria else {
            return Vec::new();
        };
        self.grupos_do_seletor()
            .into_iter()
            .find(|(nome, _)| nome == categoria)
            .map(|(_, estilos)| estilos)
            .unwrap_or_default()
    }

    pub fn linhas(&self) -> Vec<Linha> {
        if self.categoria.as_deref() == Some(TESTES) {
            let mut linhas = vec![Linha::Categoria(TESTES.into())];
            linhas.extend(self.testes.iter().map(|i| Linha::Faixa(*i)));
            return linhas;
        }
        let mut linhas = vec![Linha::Faixa(0)];
        for (categoria, estilos) in self.grupos_do_seletor() {
            let aberta = self.categoria.as_ref() == Some(&categoria);
            linhas.push(Linha::Categoria(categoria));
            if !aberta {
                continue;
            }
            for (estilo, indices) in estilos {
                let nome = estilo.clone().filter(|e| !e.is_empty());
                if let Some(nome) = &nome {
                    linhas.push(Linha::Estilo(nome.clone()));
                }
                if nome.is_none() || estilo == self.estilo {
                    linhas.extend(indices.into_iter().map(Linha::Faixa));
                }
            }
        }
        linhas
    }

    pub fn caminho(&self, linha: &Linha) -> (Option<String>, Option<String>) {
        match linha {
            Linha::Categoria(nome) => (Some(nome.clone()), None),
            Linha::Estilo(nome) => (self.categoria.clone(), Some(nome.clone())),
            Linha::Faixa(0) => (None, None),
            Linha::Faixa(indice) if self.testes.contains(indice) => (Some(TESTES.into()), None),
            Linha::Faixa(indice) => match self.faixa(*indice) {
                Some(faixa) => (Some(categoria_da(faixa)), faixa.estilo.clone()),
                None => (None, None),
            },
        }
    }

    pub fn adiantar_indices(&mut self, indices: &[usize]) {
        let faixas: Vec<Faixa> = indices
            .iter()
            .filter_map(|i| self.faixa(*i).cloned())
            .collect();
        let faixas: Vec<&Faixa> = faixas.iter().collect();
        if !faixas.is_empty() {
            self.tocador.adiantar(&faixas);
        }
    }

    pub fn renovar_musicas(
        &mut self,
        excluidas: BTreeSet<String>,
        ordem: Option<Vec<String>>,
        aprovadas: Option<BTreeSet<String>>,
    ) {
        let ordem = ordem.unwrap_or_else(|| self.ordem_salva.clone());
        let aprovadas = aprovadas.unwrap_or_else(|| self.aprovadas.clone());
        if excluidas == self.excluidas && ordem == self.ordem_salva && aprovadas == self.aprovadas {
            return;
        }
        let antes = self.linhas();
        let (categoria, estilo) = self.caminho(&self.cursor_da_musica);
        let previa_era_teste = self.previa.is_some_and(|p| self.testes.contains(&p));
        self.excluidas = excluidas;
        self.ordem_salva = ordem;
        self.aprovadas = aprovadas;
        self.carregar_grupos();
        let ativos = self.nomes_ativos();
        self.dj.podar_fila(&ativos);
        let estilos = self.estilos_de(self.categoria.as_deref());
        if estilos.is_empty() {
            self.categoria = None;
        }
        if !estilos.iter().any(|(nome, _)| *nome == self.estilo) {
            self.estilo = None;
        }
        let linhas = self.linhas();
        if !linhas.contains(&self.cursor_da_musica) {
            let em = antes
                .iter()
                .position(|l| *l == self.cursor_da_musica)
                .unwrap_or(0);
            let irmaos: Vec<Linha> = indices_de(&estilos, &estilo)
                .into_iter()
                .map(Linha::Faixa)
                .collect();
            let da_categoria = categoria.map(Linha::Categoria);
            self.cursor_da_musica = if let Some(ultimo) = irmaos.last() {
                antes[(em + 1).min(antes.len())..]
                    .iter()
                    .find(|l| irmaos.contains(l))
                    .unwrap_or(ultimo)
                    .clone()
            } else if let Some(linha) = da_categoria.filter(|l| linhas.contains(l)) {
                linha
            } else {
                linhas[em.min(linhas.len() - 1)].clone()
            };
            self.atalho = None;
        }
        if !self.pego.as_ref().is_some_and(|l| linhas.contains(l)) {
            self.pego = None;
            self.alvo = None;
        } else if !self.alvo.as_ref().is_some_and(|l| linhas.contains(l)) {
            self.alvo = None;
        }
        let selecao_saiu = !self.ordem.contains(&self.musica);
        if selecao_saiu {
            self.musica = 0;
            self.retomar_em = None;
        }
        let previa_saiu = match self.previa {
            Some(previa) if previa_era_teste => !self.testes.contains(&previa),
            Some(previa) => !self.ordem.contains(&previa),
            None => false,
        };
        if previa_saiu {
            self.parar_previa();
        } else if selecao_saiu && self.previa.is_none() {
            self.tocador.parar();
        }
    }

    pub fn tocar_selecao(&mut self) {
        if self.sprint.is_some() && self.audio.is_none() {
            return;
        }
        let faixa = self.faixa(self.musica).cloned();
        let pausado = self.relogio.fase == super::Fase::Pausado;
        self.tocador
            .tocar(faixa.as_ref(), self.do_link, pausado, None);
    }

    pub fn abrir_musica(&mut self) {
        self.menu_de_musica = true;
        self.categoria = None;
        self.estilo = None;
        let (categoria, _) = self.caminho(&Linha::Faixa(self.musica));
        self.cursor_da_musica = categoria.map_or(Linha::Faixa(0), Linha::Categoria);
        self.primeira = 0;
        self.atalho = None;
        self.aviso_da_musica.clear();
    }

    pub fn abrir_testes(&mut self) {
        self.abrir_musica();
        self.alternar_grupo(Linha::Categoria(TESTES.into()));
    }

    pub fn alternar_grupo(&mut self, linha: Linha) {
        self.mover_cursor(linha.clone());
        match linha {
            Linha::Categoria(nome) => {
                self.categoria = if self.categoria.as_ref() == Some(&nome) {
                    None
                } else {
                    Some(nome)
                };
                self.estilo = None;
            }
            Linha::Estilo(nome) => {
                self.estilo = if self.estilo.as_ref() == Some(&nome) {
                    None
                } else {
                    Some(nome)
                };
            }
            Linha::Faixa(_) => return,
        }
        let estilos = self.estilos_de(self.categoria.as_deref());
        let indices = indices_de(&estilos, &self.estilo);
        if self.categoria.as_deref() == Some(TESTES) && !indices.is_empty() {
            self.cursor_da_musica = Linha::Faixa(indices[0]);
        }
        if !self.reordenando {
            self.adiantar_indices(&indices[..indices.len().min(3)]);
        }
    }

    pub fn ouvir(&mut self, indice: usize) {
        if self.sprint.is_some() && self.audio.is_none() {
            if self.testes.contains(&indice) {
                self.aviso_da_musica = "Open Trials in the sprint window to preview.".into();
            }
            return;
        }
        if self.previa.is_none() {
            let tocando = self.tocador.processo.is_some() && self.musica > 0;
            self.retomar_em = tocando.then_some(self.tocador.posicao);
        }
        self.previa = Some(indice);
        let faixa = self.faixa(indice).cloned();
        self.tocador
            .tocar(faixa.as_ref(), self.do_link, false, None);
    }

    pub fn parar_previa(&mut self) {
        if self.previa.take().is_none() {
            return;
        }
        match self.faixa(self.musica).cloned() {
            Some(faixa) if self.relogio.em_sprint() || self.player_avulso => {
                let pausado = self.relogio.fase == super::Fase::Pausado;
                self.tocador
                    .tocar(Some(&faixa), self.do_link, pausado, self.retomar_em);
            }
            _ => self.tocador.parar(),
        }
    }

    pub fn fechar_musica(&mut self) {
        self.parar_previa();
        self.reordenar(false);
        self.menu_de_musica = false;
    }

    pub fn escolher_musica(&mut self, indice: usize) {
        if self.testes.contains(&indice) {
            self.cursor_da_musica = Linha::Faixa(indice);
            if self.previa != Some(indice) {
                self.ouvir(indice);
            }
            return;
        }
        self.dj.desativar();
        let em_sprint = self.relogio.em_sprint();
        if !em_sprint && indice > 0 && self.minutos.trim().is_empty() {
            self.player_avulso = true;
        }
        let tocando = em_sprint || self.player_avulso;
        if tocando && indice > 0 && self.previa == Some(indice) {
            self.previa = None;
            self.musica = indice;
            self.menu_de_musica = false;
            self.tocador
                .pausar_pelo_foco(self.relogio.fase == super::Fase::Pausado);
            self.guardar_reproducao();
            return;
        }
        self.previa = None;
        self.musica = indice;
        self.menu_de_musica = false;
        if tocando {
            self.tocar_selecao();
            self.guardar_reproducao();
        } else {
            self.tocador.parar();
            self.focar(super::INICIAR as i64);
        }
    }

    fn guardar_escolha(&self) {
        self.loja.salvar_prefs(&[
            ("musica", json!(self.nome_da_musica())),
            ("musica_index", json!(self.musica)),
            ("from_link", json!(self.do_link)),
        ]);
    }

    fn guardar_reproducao(&mut self) {
        if self.player_avulso {
            self.guardar_escolha();
        }
        self.guardar();
    }

    pub fn proxima_faixa(&mut self, delta: i64) {
        if !self.relogio.em_sprint() && !self.player_avulso {
            return;
        }
        if self.dj.ativo && !self.dj.fila.is_empty() {
            let atual = self.nome_da_musica();
            let indice = match self.dj.proxima(delta, &atual) {
                Some(nome) => self.faixa_salva(&nome, None),
                None => 0,
            };
            if indice > 0 {
                self.musica = indice;
                self.adiantar_dj();
                self.tocar_selecao();
                self.guardar_reproducao();
                return;
            }
        }
        let faixas = &self.ordem[1..];
        if faixas.is_empty() {
            return;
        }
        self.musica = if self.musica > 0 {
            let em = faixas.iter().position(|i| *i == self.musica).unwrap_or(0) as i64;
            faixas[(em + delta).rem_euclid(faixas.len() as i64) as usize]
        } else {
            faixas[0]
        };
        self.tocar_selecao();
        self.guardar_reproducao();
    }

    pub fn atualizar_musica(&mut self) {
        self.consultar_dj();
        self.consultar_curador();
        self.tocador.consultar();
        if self.tocador.estado == Estado::Acabou {
            if self.previa.is_some() {
                self.parar_previa();
            } else {
                self.proxima_faixa(1);
            }
        }
    }

    pub fn alternar_musica(&mut self) {
        if self.musica == 0
            || (!self.player_avulso && (!self.relogio.em_sprint() || self.audio.is_none()))
        {
            return;
        }
        match self.tocador.estado {
            Estado::Erro => {
                let faixa = self.faixas[self.musica - 1].clone();
                let pausado = self.relogio.fase == super::Fase::Pausado;
                let posicao = self.tocador.posicao;
                self.tocador
                    .tocar(Some(&faixa), self.do_link, pausado, Some(posicao));
            }
            Estado::Parado => self.tocar_selecao(),
            _ => self.tocador.alternar(),
        }
    }

    /// X X rejects/excludes, D D downloads, A A approves trials and recalibrates the 9 weights.
    fn acao_da_musica(&mut self, acao: char, indice: usize) {
        let agora = base::mono();
        self.aviso_da_musica.clear();
        let confirma = self
            .atalho
            .is_some_and(|(a, ate, i)| a == acao && agora < ate && i == indice);
        if !confirma {
            self.atalho = Some((acao, agora + JANELA_DO_ATALHO, indice));
            return;
        }
        self.atalho = None;
        let faixa = self.faixas[indice - 1].clone();
        if acao == 'd' {
            match self.tocador.baixadas.iniciar(&faixa.url) {
                Ok(()) => {}
                Err(erro) if erro.kind() == std::io::ErrorKind::NotFound => {
                    self.aviso_da_musica = "Install yt-dlp to download tracks.".into();
                }
                Err(_) => self.aviso_da_musica = "Could not start download.".into(),
            }
            return;
        }
        // How long it was heard tells a bad first impression from a close call.
        let ouviu = (self.previa == Some(indice)).then_some(self.tocador.posicao);
        if acao == 'a' {
            match self.loja.aprovar_faixa(&faixa.nome) {
                Err(_) => self.aviso_da_musica = "Could not approve track.".into(),
                Ok(aprovadas) => {
                    self.loja
                        .registrar_decisao(&faixa.nome, "aprovada", true, ouviu);
                    // Adaptive weight recalibration (sum == 100, anti-overfitting bounds)
                    let novos = dj::recalibrar_pesos(&self.dj.pesos_base, &faixa, true);
                    let _ = dj::salvar_pesos_base(&self.loja.raiz, &novos);
                    self.dj.recarregar_pesos();
                    self.renovar_musicas(self.excluidas.clone(), None, Some(aprovadas));
                    let approved_lbl = self.i18n.t("music.approved").to_string();
                    self.aviso_da_musica = format!("{approved_lbl} · {}", faixa.categoria);
                    if faixa.tem_estilo() {
                        self.aviso_da_musica +=
                            &format!(" › {}", faixa.estilo.as_deref().unwrap_or(""));
                    }
                }
            }
            return;
        }
        let era_teste = self.testes.contains(&indice);
        match self.loja.excluir_faixa(&faixa.nome) {
            Err(_) => self.aviso_da_musica = "Could not exclude track.".into(),
            Ok(excluidas) => {
                self.loja
                    .registrar_decisao(&faixa.nome, "excluida", era_teste, ouviu);
                if era_teste {
                    let novos = dj::recalibrar_pesos(&self.dj.pesos_base, &faixa, false);
                    let _ = dj::salvar_pesos_base(&self.loja.raiz, &novos);
                    self.dj.recarregar_pesos();
                }
                self.renovar_musicas(excluidas, None, None);
                self.aviso_da_musica = if era_teste {
                    self.i18n.t("music.rejected").to_string()
                } else {
                    format!("{}: {}", self.i18n.t("music.excluded"), faixa.nome)
                };
            }
        }
    }

    // ------------------------------------------------------------ manual add modal (A)

    pub fn abrir_adicionar(&mut self) {
        self.adicionando = true;
        self.add_campo = 0;
        self.add_url.clear();
        self.add_nome.clear();
        self.add_categoria.clear();
        self.add_erro.clear();
    }

    pub fn confirmar_adicionar(&mut self) {
        let res = musica::adicionar_faixa(
            &self.loja.raiz,
            NovaFaixa {
                fonte: self.add_url.clone(),
                nome: Some(self.add_nome.clone()),
                categoria: Some(self.add_categoria.clone()),
                teste: false,
                ..Default::default()
            },
        );
        match res {
            Ok(faixa) => {
                self.adicionando = false;
                self.add_erro.clear();
                self.recarregar_faixas();
                self.aviso_da_musica =
                    format!("{}: {}", self.i18n.t("music.add_saved"), faixa.nome);
            }
            Err(err) => {
                self.add_erro = err;
            }
        }
    }

    pub fn tecla_do_adicionar(&mut self, tecla: Tecla) {
        match tecla {
            Esc => self.adicionando = false,
            Tab => self.add_campo = (self.add_campo + 1) % 3,
            BackTab => self.add_campo = (self.add_campo + 2) % 3,
            Enter => self.confirmar_adicionar(),
            Apagar => {
                self.add_erro.clear();
                match self.add_campo {
                    0 => {
                        self.add_url.pop();
                    }
                    1 => {
                        self.add_nome.pop();
                    }
                    _ => {
                        self.add_categoria.pop();
                    }
                }
            }
            Limpar => {
                self.add_erro.clear();
                match self.add_campo {
                    0 => self.add_url.clear(),
                    1 => self.add_nome.clear(),
                    _ => self.add_categoria.clear(),
                }
            }
            Letra(c) if !c.is_control() => {
                self.add_erro.clear();
                let target = match self.add_campo {
                    0 => &mut self.add_url,
                    1 => &mut self.add_nome,
                    _ => &mut self.add_categoria,
                };
                if target.chars().count() < 260 {
                    target.push(c);
                }
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ reorder

    pub fn reordenar(&mut self, ligar: bool) {
        if self.reordenando == ligar {
            return;
        }
        self.reordenando = ligar;
        self.pego = None;
        self.alvo = None;
        self.atalho = None;
        self.aviso_da_musica.clear();
        if ligar {
            self.parar_previa();
            let em_testes = self.categoria.as_deref() == Some(TESTES)
                || self.cursor_da_musica == Linha::Categoria(TESTES.into());
            if em_testes {
                self.categoria = None;
                self.estilo = None;
                self.cursor_da_musica = Linha::Faixa(0);
            }
        }
    }

    pub fn irmaos(&self, linha: &Linha) -> Vec<Linha> {
        let (categoria, estilo) = self.caminho(linha);
        let estilos = || {
            self.grupos
                .iter()
                .find(|(nome, _)| Some(nome) == categoria.as_ref())
                .map(|(_, estilos)| estilos.clone())
                .unwrap_or_default()
        };
        match linha {
            Linha::Categoria(_) => self
                .grupos
                .iter()
                .map(|(nome, _)| Linha::Categoria(nome.clone()))
                .collect(),
            Linha::Estilo(_) => estilos()
                .into_iter()
                .filter_map(|(nome, _)| nome.map(Linha::Estilo))
                .collect(),
            Linha::Faixa(_) => indices_de(&estilos(), &estilo)
                .into_iter()
                .map(Linha::Faixa)
                .collect(),
        }
    }

    pub fn mover_musica(&mut self, origem: Linha, alvo: Linha) {
        let irmaos = self.irmaos(&origem);
        let de = irmaos.iter().position(|l| *l == origem);
        let para = irmaos.iter().position(|l| *l == alvo);
        let (Some(de), Some(para)) = (de, para) else {
            return;
        };
        if origem == alvo {
            return;
        }
        let depois = de < para;
        let (categoria, estilo) = self.caminho(&origem);
        let (faixas, aprovadas) = (self.faixas.clone(), self.aprovadas.clone());
        let falhou = Cell::new(false);
        let resultado = self.loja.mudar_ordem(|ordem| {
            let mut grupos = grupos_de_musica(&faixas, &BTreeSet::new(), &ordem, &aprovadas);
            let da_categoria = grupos
                .iter()
                .position(|(nome, _)| Some(nome) == categoria.as_ref());
            let feito = match (&origem, &alvo) {
                (Linha::Categoria(item), Linha::Categoria(ancora)) => {
                    reposicionar(&mut grupos, |g| g.0 == *item, |g| g.0 == *ancora, depois)
                }
                (Linha::Estilo(item), Linha::Estilo(ancora)) => da_categoria.is_some_and(|c| {
                    let estilos = &mut grupos[c].1;
                    reposicionar(
                        estilos,
                        |e| e.0.as_ref() == Some(item),
                        |e| e.0.as_ref() == Some(ancora),
                        depois,
                    )
                }),
                (Linha::Faixa(item), Linha::Faixa(ancora)) => da_categoria.is_some_and(|c| {
                    let do_estilo = grupos[c].1.iter_mut().find(|(nome, _)| *nome == estilo);
                    do_estilo.is_some_and(|(_, indices)| {
                        reposicionar(indices, |i| i == item, |i| i == ancora, depois)
                    })
                }),
                _ => false,
            };
            if !feito {
                falhou.set(true);
                return ordem;
            }
            grupos
                .iter()
                .flat_map(|(_, estilos)| estilos.iter().flat_map(|(_, indices)| indices.iter()))
                .map(|i| faixas[i - 1].nome.clone())
                .collect()
        });
        match resultado {
            Ok(ordem) if !falhou.get() => {
                self.renovar_musicas(self.excluidas.clone(), Some(ordem), None);
                self.cursor_da_musica = origem;
            }
            _ => self.aviso_da_musica = "Could not save track order.".into(),
        }
    }

    pub fn rato_ao_reordenar(&mut self, x: i64, y: i64, gesto: Gesto) {
        let linha = self.toques.iter().find_map(|t| match &t.acao {
            Acao::LinhaDeReordenar(linha)
                if t.x <= x && x < t.x + t.w && t.y <= y && y < t.y + t.h =>
            {
                Some(linha.clone())
            }
            _ => None,
        });
        match gesto {
            Gesto::RodaCima | Gesto::RodaBaixo => {
                let linhas = self.linhas();
                let delta = if gesto == Gesto::RodaCima { -3 } else { 3 };
                let em = linhas
                    .iter()
                    .position(|l| *l == self.cursor_da_musica)
                    .unwrap_or(0) as i64;
                self.cursor_da_musica =
                    linhas[(em + delta).clamp(0, linhas.len() as i64 - 1) as usize].clone();
                self.alvo = None;
            }
            Gesto::Apertou => {
                if let Some(linha) = linha {
                    self.cursor_da_musica = linha.clone();
                    self.pego = (linha != Linha::Faixa(0)).then_some(linha);
                    self.alvo = None;
                    self.aviso_da_musica.clear();
                }
            }
            Gesto::Soltou => {
                let origem = self.pego.take();
                self.alvo = None;
                match (origem, linha) {
                    (Some(origem), Some(linha))
                        if linha == origem && !matches!(origem, Linha::Faixa(_)) =>
                    {
                        self.alternar_grupo(origem);
                    }
                    (Some(origem), Some(linha)) => self.mover_musica(origem, linha),
                    _ => {}
                }
            }
            Gesto::Arrastou => {
                if let Some(pego) = self.pego.clone() {
                    let irmaos = self.irmaos(&pego);
                    self.alvo = linha.filter(|l| *l != pego && irmaos.contains(l));
                }
            }
        }
    }

    pub fn tecla_da_musica(&mut self, tecla: Tecla) {
        let cursor = self.cursor_da_musica.clone();
        if matches!(tecla, Letra('r' | 'R')) || (tecla == Esc && self.reordenando) {
            self.reordenar(!self.reordenando);
            return;
        }
        if self.reordenando {
            self.pego = None;
            self.alvo = None;
            self.aviso_da_musica.clear();
            if matches!(tecla, ShiftCima | ShiftBaixo) {
                let irmaos = self.irmaos(&cursor);
                if let Some(em) = irmaos.iter().position(|l| *l == cursor) {
                    let para = em as i64 + if tecla == ShiftCima { -1 } else { 1 };
                    if (0..irmaos.len() as i64).contains(&para) {
                        self.mover_musica(cursor, irmaos[para as usize].clone());
                    }
                }
                return;
            }
            if !matches!(
                tecla,
                Letra('m' | 'M') | Baixo | Cima | Tab | BackTab | PgCima | PgBaixo | Enter
            ) {
                return;
            }
            if matches!(cursor, Linha::Faixa(_)) && tecla == Enter {
                return;
            }
        }
        if let (Linha::Faixa(indice), Letra(c)) = (&cursor, tecla) {
            let acao = c.to_ascii_lowercase();
            let vale = matches!(acao, 'x' | 'd') || (acao == 'a' && self.testes.contains(indice));
            if *indice > 0 && vale {
                self.acao_da_musica(acao, *indice);
                return;
            }
        }
        self.atalho = None;
        self.aviso_da_musica.clear();
        match tecla {
            Letra('a' | 'A') => self.abrir_adicionar(),
            Letra('c' | 'C') => self.abrir_curador(),
            Esc => {
                if let Some(estilo) = self.estilo.clone().filter(|e| !e.is_empty()) {
                    self.alternar_grupo(Linha::Estilo(estilo));
                } else if let Some(categoria) = self.categoria.clone() {
                    self.alternar_grupo(Linha::Categoria(categoria));
                } else {
                    self.fechar_musica();
                }
            }
            Letra('m' | 'M') => self.fechar_musica(),
            Letra('t' | 'T') => self.abrir_testes(),
            Letra('j' | 'J') => self.alternar_dj(),
            Baixo | Cima => {
                let linhas = self.linhas();
                let delta = if tecla == Baixo { 1 } else { -1 };
                let em = linhas.iter().position(|l| *l == cursor).unwrap_or(0) as i64;
                self.mover_cursor(
                    linhas[(em + delta).rem_euclid(linhas.len() as i64) as usize].clone(),
                );
            }
            Tab | BackTab => {
                let mut raizes = vec![Linha::Faixa(0)];
                raizes.extend(
                    self.grupos_do_seletor()
                        .into_iter()
                        .map(|(nome, _)| Linha::Categoria(nome)),
                );
                let raiz = self
                    .caminho(&cursor)
                    .0
                    .map_or(Linha::Faixa(0), Linha::Categoria);
                let delta = if tecla == BackTab { -1 } else { 1 };
                if self.categoria.as_deref() == Some(TESTES) {
                    self.categoria = None;
                    self.primeira = 0;
                }
                let em = raizes.iter().position(|l| *l == raiz).unwrap_or(0) as i64;
                self.mover_cursor(
                    raizes[(em + delta).rem_euclid(raizes.len() as i64) as usize].clone(),
                );
            }
            PgCima => self.pular_estilo(-1),
            PgBaixo => self.pular_estilo(1),
            Letra(' ') => {
                if let Linha::Faixa(indice) = cursor {
                    if indice > 0 && self.previa == Some(indice) {
                        self.parar_previa();
                    } else if indice > 0 {
                        self.ouvir(indice);
                    }
                }
            }
            Enter => match cursor {
                Linha::Faixa(indice) => self.escolher_musica(indice),
                grupo => self.alternar_grupo(grupo),
            },
            Letra('i' | 'I') => {
                self.do_link = !self.do_link;
                if let Some(previa) = self.previa.filter(|p| *p > 0) {
                    self.ouvir(previa);
                }
            }
            Letra('-') | Esquerda => self.tocador.mudar_volume(-5),
            Letra('+' | '=') | Direita => self.tocador.mudar_volume(5),
            _ => {}
        }
    }

    pub fn mover_cursor(&mut self, linha: Linha) {
        self.cursor_da_musica = linha.clone();
        if self.reordenando {
            return;
        }
        match linha {
            Linha::Faixa(indice) if indice > 0 => {
                self.adiantar_indices(&[indice]);
                if self.previa.is_some() {
                    self.ouvir(indice);
                }
            }
            _ => self.parar_previa(),
        }
    }

    fn pular_estilo(&mut self, delta: i64) {
        let (categoria, estilo) = self.caminho(&self.cursor_da_musica);
        if categoria.is_none() || categoria != self.categoria {
            return;
        }
        let estilos: Vec<String> = self
            .estilos_de(categoria.as_deref())
            .into_iter()
            .filter_map(|(nome, _)| nome.filter(|e| !e.is_empty()))
            .collect();
        if estilos.is_empty() {
            return;
        }
        let em = match estilo.filter(|e| !e.is_empty()) {
            Some(estilo) => estilos.iter().position(|e| *e == estilo).unwrap_or(0) as i64,
            None if delta > 0 => -1,
            None => 0,
        };
        let proximo = estilos[(em + delta).rem_euclid(estilos.len() as i64) as usize].clone();
        self.mover_cursor(Linha::Estilo(proximo));
    }

    // ------------------------------------------------------------ Taste Curator (C)

    pub fn abrir_curador(&mut self) {
        self.curador_aberto = true;
        self.dj_aberto = false;
        self.sobre_aberto = false;
        self.ajuda = false;
        self.curador_rolagem = 0;
        self.reordenar(false);
    }

    pub fn enviar_ao_curador(&mut self) {
        let texto = self.curador_texto.trim().to_string();
        if texto.is_empty() {
            return;
        }
        self.curador_texto.clear();
        self.curador_cursor = 0;
        self.curador_rolagem = 0;
        self.curador.enviar(
            &texto,
            &self.i18n.lang,
            &self.dj.pesos_base,
            &self.aprovadas,
            &self.excluidas,
            &self.faixas,
        );
    }

    fn consultar_curador(&mut self) {
        let Some(turn) = self.curador.consultar() else {
            return;
        };
        if let Some(new_w) = turn.new_weights {
            self.dj.pesos_base = new_w.clone();
            self.dj.pesos = new_w;
        }
        if !turn.added_tracks.is_empty() {
            self.recarregar_faixas();
        }
    }

    pub fn tecla_do_curador(&mut self, tecla: Tecla) {
        let fim = self.curador_texto.chars().count();
        match tecla {
            Esc => self.curador_aberto = false,
            Enter => self.enviar_ao_curador(),
            Cima => self.curador_rolagem += 2,
            Baixo => self.curador_rolagem = (self.curador_rolagem - 2).max(0),
            PgCima => self.curador_rolagem += 8,
            PgBaixo => self.curador_rolagem = (self.curador_rolagem - 8).max(0),
            Apagar => {
                if self.curador_cursor > 0 {
                    remover(&mut self.curador_texto, self.curador_cursor - 1);
                    self.curador_cursor -= 1;
                }
            }
            Delete => {
                remover(&mut self.curador_texto, self.curador_cursor);
            }
            Esquerda => self.curador_cursor = self.curador_cursor.saturating_sub(1),
            Direita => self.curador_cursor = (self.curador_cursor + 1).min(fim),
            Inicio => self.curador_cursor = 0,
            Fim => self.curador_cursor = fim,
            Limpar => {
                self.curador_texto.clear();
                self.curador_cursor = 0;
            }
            Letra(c) if !c.is_control() && fim < 240 => {
                inserir(&mut self.curador_texto, self.curador_cursor, c);
                self.curador_cursor += 1;
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ DJ mode (J)

    pub fn abrir_dj(&mut self) {
        self.dj_aberto = true;
        self.curador_aberto = false;
        self.sobre_aberto = false;
        self.dj_rolagem = 0;
        self.ajuda = false;
        self.reordenar(false);
    }

    pub fn alternar_dj(&mut self) {
        if self.dj_aberto {
            self.dj_aberto = false;
        } else {
            self.abrir_dj();
        }
    }

    fn adiantar_dj(&mut self) {
        if self.dj.fila.is_empty() {
            return;
        }
        let mut proximas: Vec<usize> = Vec::new();
        for passo in [1, 2] {
            let nome = self.dj.fila[(self.dj.indice + passo) % self.dj.fila.len()].clone();
            let indice = self.faixa_salva(&nome, None);
            if indice > 0 && !proximas.contains(&indice) {
                proximas.push(indice);
            }
        }
        self.adiantar_indices(&proximas);
    }

    fn contexto_do_dj(&self) -> Contexto {
        let em_sprint = self.sprint.is_some() && self.relogio.em_sprint();
        Contexto {
            motivo: self.motivo.trim().to_string(),
            tocando: self
                .tocador
                .faixa
                .as_ref()
                .filter(|_| self.tocador.processo.is_some())
                .map(|faixa| faixa.nome.clone())
                .unwrap_or_default(),
            pausado: self.tocador.pausado(),
            volume: self.tocador.volume,
            restante_min: em_sprint.then(|| base::arredondar(self.relogio.restante / 60.0).max(1)),
            lang: self.i18n.lang.clone(),
        }
    }

    pub fn enviar_ao_dj(&mut self) {
        let texto = self.dj_texto.trim().to_string();
        if texto.is_empty() {
            return;
        }
        self.dj_texto.clear();
        self.dj_cursor = 0;
        self.dj_rolagem = 0;
        let ativas: Vec<Faixa> = self.ordem[1..]
            .iter()
            .map(|i| self.faixas[i - 1].clone())
            .collect();
        let contexto = self.contexto_do_dj();
        if let Some(evento) = self
            .dj
            .perguntar(&texto, &ativas, &self.aprovadas, &contexto)
        {
            self.aplicar_evento(evento);
        }
    }

    fn consultar_dj(&mut self) {
        if let Some(evento) = self.dj.consultar() {
            self.aplicar_evento(evento);
        }
    }

    pub fn tocar_fila_do_dj(&mut self, posicao: usize) {
        let Some(nome) = self.dj.fila.get(posicao).cloned() else {
            return;
        };
        let indice = self.faixa_salva(&nome, None);
        if indice == 0 {
            return;
        }
        self.dj.ativo = true;
        self.dj.indice = posicao;
        self.dj.lembrar_tocada(&nome);
        self.previa = None;
        self.musica = indice;
        self.adiantar_dj();
        if !self.relogio.em_sprint() {
            self.player_avulso = true;
            self.visao = super::Visao::Principal;
            self.menu_de_musica = false;
        }
        self.tocar_selecao();
        self.guardar_escolha();
        self.guardar();
    }

    pub fn aplicar_evento(&mut self, evento: Evento) {
        self.dj_rolagem = 0;
        match evento {
            Evento::Tocar if !self.dj.fila.is_empty() => self.tocar_fila_do_dj(self.dj.indice),
            Evento::Fila if !self.dj.fila.is_empty() => self.adiantar_dj(),
            Evento::Passo(delta) => self.proxima_faixa(delta),
            Evento::Controle(controle) => {
                let resposta = self.controlar_player_pelo_dj(controle);
                self.dj.dizer("assistant", &resposta);
            }
            Evento::Parar => {
                self.previa = None;
                self.musica = 0;
                self.tocador.parar();
                self.guardar_reproducao();
            }
            _ => {}
        }
    }

    fn controlar_player_pelo_dj(&mut self, controle: Controle) -> String {
        if self.relogio.em_sprint() && self.audio.is_none() {
            return "Audio for this sprint is playing in another window.".into();
        }
        match controle {
            Controle::Pausa(pausar) => {
                if self.tocador.processo.is_none() {
                    return "No track is playing right now.".into();
                }
                if pausar {
                    self.tocador.pausar_pelo_usuario(true);
                    "Music paused.".into()
                } else {
                    self.tocador.retomar_pelo_dj();
                    "Music resumed.".into()
                }
            }
            Controle::Faixa(delta) => {
                if (!self.relogio.em_sprint() && !self.player_avulso) || self.ordem.len() <= 1 {
                    return "No track available to switch.".into();
                }
                self.parar_previa();
                self.proxima_faixa(delta);
                if self.tocador.estado == Estado::Erro {
                    return self.tocador.erro.clone();
                }
                format!("Now playing: {}.", self.nome_da_musica())
            }
            Controle::Busca(segundos) => {
                if !self.tocador.carregada {
                    return "Load a track before seeking.".into();
                }
                self.tocador.pular(segundos as f64);
                format!("Seeked {segundos:+}s.")
            }
            Controle::Volume(delta) => self.ajustar_volume_pelo_dj(delta),
            Controle::Nivel(nivel) => self.ajustar_volume_pelo_dj(nivel - self.tocador.volume),
        }
    }

    fn ajustar_volume_pelo_dj(&mut self, delta: i64) -> String {
        self.tocador.mudar_volume(delta);
        self.guardar();
        format!("Volume at {}%.", self.tocador.volume)
    }

    pub fn tecla_do_dj(&mut self, tecla: Tecla) {
        let fim = self.dj_texto.chars().count();
        match tecla {
            Esc => self.dj_aberto = false,
            Enter => self.enviar_ao_dj(),
            Cima => self.dj_rolagem += 2,
            Baixo => self.dj_rolagem = (self.dj_rolagem - 2).max(0),
            PgCima => self.dj_rolagem += 8,
            PgBaixo => self.dj_rolagem = (self.dj_rolagem - 8).max(0),
            Apagar => {
                if self.dj_cursor > 0 {
                    self.dj_texto = fatia(&self.dj_texto, 0, self.dj_cursor - 1)
                        + &fatia(&self.dj_texto, self.dj_cursor, usize::MAX);
                    self.dj_cursor -= 1;
                }
            }
            Delete => {
                self.dj_texto = fatia(&self.dj_texto, 0, self.dj_cursor)
                    + &fatia(&self.dj_texto, self.dj_cursor + 1, usize::MAX);
            }
            Esquerda => self.dj_cursor = self.dj_cursor.saturating_sub(1),
            Direita => self.dj_cursor = (self.dj_cursor + 1).min(fim),
            Inicio => self.dj_cursor = 0,
            Fim => self.dj_cursor = fim,
            Limpar => {
                self.dj_texto.clear();
                self.dj_cursor = 0;
            }
            Letra(c) if !c.is_control() && fim < 240 => {
                self.dj_texto = fatia(&self.dj_texto, 0, self.dj_cursor)
                    + &c.to_string()
                    + &fatia(&self.dj_texto, self.dj_cursor, usize::MAX);
                self.dj_cursor += 1;
            }
            _ => {}
        }
    }
}
