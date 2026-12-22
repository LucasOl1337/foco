//! Framebuffer rendering for all Foco views with i18n, Add Track modal, Taste Curator,
//! AI DJ drawer, and Cross-Showcase ("About & Projects") modal.

use super::{estado_da_previa, fatia, quebrar, relogio_em_texto, support_url, VITRINE_PROJETOS};
use super::{Acao, App, Fase, Linha, Visao, INICIAR, MOTIVO, MUSICA, RESULTADOS, TEMPO, TESTES};
use crate::base;
use crate::dj;
use crate::ia;
use crate::musica::Estado;
use crate::progresso;
use crate::sessoes;
use crate::tela::{colunas, cortar, n, tinta, Quadro};
use crate::tela::{ACCENT, ACTIVE, BG, FG, LINE, MUTED, PANEL, WARNING};

const DIGITOS: [(char, [&str; 5]); 11] = [
    ('0', ["111", "101", "101", "101", "111"]),
    ('1', ["010", "110", "010", "010", "111"]),
    ('2', ["111", "001", "111", "100", "111"]),
    ('3', ["111", "001", "111", "001", "111"]),
    ('4', ["101", "101", "111", "001", "001"]),
    ('5', ["111", "100", "111", "001", "111"]),
    ('6', ["111", "100", "111", "101", "111"]),
    ('7', ["111", "001", "001", "001", "001"]),
    ('8', ["111", "101", "111", "101", "111"]),
    ('9', ["111", "101", "111", "001", "111"]),
    (':', ["0", "1", "0", "1", "0"]),
];

fn blocos(relogio: &str) -> Vec<String> {
    (0..5)
        .map(|linha| {
            relogio
                .chars()
                .map(|c| {
                    let digito = DIGITOS
                        .iter()
                        .find(|(d, _)| *d == c)
                        .map_or("0", |(_, linhas)| linhas[linha]);
                    digito
                        .chars()
                        .map(|bit| if bit == '1' { "██" } else { "  " })
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

impl App {
    pub fn desenhar(&mut self, h: i64, w: i64) {
        let mut q = std::mem::replace(&mut self.quadro, Quadro::novo(0, 0));
        q.limpar(h, w);
        self.toques.clear();
        self.cursor_na_tela = None;
        if w < 48 || h < 24 {
            q.t(1, 2, self.i18n.t("app.min_size"), tinta(ACCENT));
            q.t(3, 2, self.i18n.t("app.resize_hint"), tinta(FG));
        } else if self.sobre_aberto {
            self.desenhar_sobre(&mut q, h, w);
        } else if self.curador_aberto {
            self.desenhar_curador(&mut q, h, w);
        } else if self.adicionando {
            self.desenhar_adicionar(&mut q, h, w);
        } else if self.dj_aberto && w < 90 {
            self.desenhar_dj(&mut q, h, 0, w);
        } else {
            let gaveta = if self.dj_aberto {
                (w / 3).clamp(38, 50)
            } else {
                0
            };
            let principal = w - gaveta;
            if self.extensao.is_some() {
                self.desenhar_extensao(&mut q, h, principal);
            } else if self.menu_de_musica {
                self.desenhar_musicas(&mut q, h, principal);
            } else if self.visao == Visao::Historico {
                self.desenhar_historico(&mut q, h, principal);
            } else if self.player_avulso {
                self.desenhar_player(&mut q, h, principal);
            } else if self.relogio.fase == Fase::Preparo {
                self.desenhar_preparo(&mut q, h, principal);
            } else {
                self.desenhar_sprint(&mut q, h, principal);
            }
            if self.dj_aberto {
                self.cursor_na_tela = None;
                self.desenhar_dj(&mut q, h, principal, gaveta);
            }
        }
        if self.erro_ao_encerrar {
            q.centro(h - 1, 0, w, self.i18n.t("sprint.end_error"), tinta(WARNING));
        } else if self.sprint.is_some() && base::mono() < self.sair_ate {
            q.centro(
                h - 1,
                0,
                w,
                self.i18n.t("sprint.confirm_quit"),
                tinta(WARNING),
            );
        }
        self.quadro = q;
    }

    fn desenhar_rodape_vitrine(&mut self, q: &mut Quadro, h: i64, w: i64) {
        let mut rodape = self.i18n.t("about.footer").to_string();
        if support_url().is_some() {
            rodape.push_str(" · ");
            rodape.push_str(self.i18n.t("about.support"));
        }
        let y = (h - 1).max(0);
        let lim = (w - 2).max(1) as usize;
        let vis = cortar(&rodape, lim);
        let x = ((w - colunas(&vis) as i64).div_euclid(2)).max(0);
        q.t(y, x, &vis, tinta(MUTED));
        self.toque(x, y, colunas(&vis) as i64, 1, Acao::Sobre);
    }

    fn desenhar_sobre(&mut self, q: &mut Quadro, h: i64, w: i64) {
        let largura = 72.min(w - 4).max(42);
        let altura = (19 + usize::from(support_url().is_some()) as i64).min(h - 2);
        let esq = (w - largura).div_euclid(2);
        let topo = ((h - altura).div_euclid(2)).max(1);
        q.caixa(topo, esq, largura, altura, true, PANEL);
        let ix = esq + 2;
        let iw = (largura - 4).max(10);
        let p = |cor: u8| tinta(cor).sobre(PANEL);

        q.texto(
            topo + 1,
            ix,
            self.i18n.t("about.title"),
            p(ACCENT).forte(),
            Some(iw),
        );
        q.texto(
            topo + 2,
            ix,
            self.i18n.t("about.subtitle"),
            p(MUTED),
            Some(iw),
        );
        q.texto(topo + 3, ix, &"─".repeat(iw as usize), p(LINE), Some(iw));

        let mut y = topo + 4;
        for (nome, desc, url) in VITRINE_PROJETOS {
            if y + 1 >= topo + altura - 2 {
                break;
            }
            let head = format!("▸ {nome}");
            q.link(y, ix, &head, url, p(ACCENT).forte(), Some(iw));
            let after = ix + colunas(&head) as i64 + 2;
            let rest = ix + iw - after;
            if rest >= 12 {
                q.texto(y, after, desc, p(FG), Some(rest));
            }
            y += 1;
            q.link(y, ix + 2, url, url, p(MUTED), Some((iw - 2).max(1)));
            y += 1;
        }
        if let Some(url) = support_url() {
            if y < topo + altura - 2 {
                let lbl = format!("{}  {url}", self.i18n.t("about.support"));
                q.link(y, ix, &lbl, &url, p(ACCENT), Some(iw));
            }
        }
        let close = self.i18n.t("about.close");
        q.texto(topo + altura - 2, ix, close, p(MUTED), Some(iw));
        self.toque(esq, topo + altura - 2, largura, 1, Acao::FecharSobre);
    }

    fn desenhar_adicionar(&mut self, q: &mut Quadro, h: i64, w: i64) {
        let largura = 66.min(w - 4).max(42);
        let esq = (w - largura).div_euclid(2);
        let topo = ((h - 17).div_euclid(2)).max(1);
        q.caixa(topo, esq, largura, 17, true, PANEL);
        let ix = esq + 2;
        let iw = (largura - 4).max(10);
        let p = |cor: u8| tinta(cor).sobre(PANEL);

        q.texto(
            topo + 1,
            ix,
            self.i18n.t("music.add_title"),
            p(ACCENT).forte(),
            Some(iw),
        );

        let campos = [
            (self.i18n.t("music.add_url_label"), &self.add_url),
            (self.i18n.t("music.add_name_label"), &self.add_nome),
            (self.i18n.t("music.add_cat_label"), &self.add_categoria),
        ];
        for (idx, (rotulo, valor)) in campos.iter().enumerate() {
            let y = topo + 3 + idx as i64 * 3;
            let ativo = self.add_campo == idx;
            q.texto(
                y,
                ix,
                rotulo,
                p(if ativo { ACCENT } else { MUTED }),
                Some(iw),
            );
            q.preencher(y + 1, ix, iw, 1, BG);
            let shown = cortar(valor, (iw - 2).max(1) as usize);
            q.texto(y + 1, ix + 1, &shown, tinta(FG), Some(iw - 2));
            if ativo {
                self.cursor_na_tela = Some((y + 1, ix + 1 + colunas(&shown) as i64));
            }
        }
        if !self.add_erro.is_empty() {
            q.texto(topo + 13, ix, &self.add_erro, p(WARNING), Some(iw));
        }
        q.texto(
            topo + 15,
            ix,
            self.i18n.t("music.add_hint"),
            p(MUTED),
            Some(iw),
        );
    }

    fn desenhar_curador(&mut self, q: &mut Quadro, h: i64, w: i64) {
        let largura = 84.min(w - 4).max(44);
        let esq = (w - largura).div_euclid(2);
        let topo = 1;
        let altura = (h - 2).max(20);
        q.caixa(topo, esq, largura, altura, true, PANEL);
        let ix = esq + 2;
        let iw = (largura - 4).max(10);
        let p = |cor: u8| tinta(cor).sobre(PANEL);

        let ocupado = self.curador.ocupado();
        let giro = ['⠋', '⠙', '⠹', '⠸'][(base::mono() * 8.0) as usize % 4];
        q.texto(
            topo + 1,
            ix,
            self.i18n.t("curator.title"),
            p(ACCENT).forte(),
            Some(iw - 8),
        );
        let fechar = "Esc ×";
        let x_fechar = ix + iw - n(fechar);
        q.t(topo + 1, x_fechar, fechar, p(MUTED));
        self.toque(x_fechar, topo + 1, n(fechar), 1, Acao::FecharCurador);

        // Live 9-criterion weights bar (sums to 100)
        let weights_line = format!(
            "{}  ·  Weights (100): {}  ·  Trials: {}",
            ia::em_uso(ia::CURADOR, "Foco AI"),
            dj::pesos_em_resumo(&self.dj.pesos_base, 3),
            self.testes.len()
        );
        q.texto(topo + 2, ix, &weights_line, p(MUTED), Some(iw));
        q.texto(topo + 3, ix, &"─".repeat(iw as usize), p(LINE), Some(iw));

        let y_start = topo + 4;
        let y_input = topo + altura - 4;
        let area_h = (y_input - y_start).max(2);
        let mut linhas: Vec<(String, u8, bool)> = Vec::new();
        let wrap = |txt: &str| {
            let l = quebrar(txt, iw as usize, None, "");
            if l.is_empty() {
                vec![String::new()]
            } else {
                l
            }
        };

        if self.curador.mensagens.is_empty() && !ocupado {
            for l in wrap(self.i18n.t("curator.intro")) {
                linhas.push((l, FG, false));
            }
            linhas.push((String::new(), MUTED, false));
            linhas.push((
                "Example: \"Hans Zimmer, Boards of Canada, Linkin Park — deep focus\"".into(),
                MUTED,
                false,
            ));
        } else {
            for m in &self.curador.mensagens {
                let user = m.papel == "user";
                let who = if user {
                    self.i18n.t("dj.you")
                } else {
                    "Curator"
                };
                linhas.push((
                    format!("{who} {}", m.hora),
                    if user { FG } else { ACCENT },
                    true,
                ));
                for para in m.texto.lines() {
                    let cor = if user { FG } else { MUTED };
                    for l in wrap(para) {
                        linhas.push((l, cor, false));
                    }
                }
                linhas.push((String::new(), MUTED, false));
            }
            if ocupado {
                linhas.push((
                    format!("{giro} {}", self.i18n.t("curator.thinking")),
                    ACCENT,
                    true,
                ));
            }
        }

        let max_scroll = (linhas.len() as i64 - area_h).max(0);
        self.curador_rolagem = self.curador_rolagem.clamp(0, max_scroll);
        let fim = linhas.len() as i64 - self.curador_rolagem;
        let inicio = (fim - area_h).max(0);
        for (i, (linha, cor, forte)) in linhas[inicio as usize..fim as usize].iter().enumerate() {
            q.texto(
                y_start + i as i64,
                ix,
                linha,
                p(*cor).forte_se(*forte),
                Some(iw),
            );
        }

        q.texto(y_input, ix, &"─".repeat(iw as usize), p(LINE), Some(iw));
        let y_field = y_input + 1;
        q.preencher(y_field, ix, iw, 1, BG);
        let seta = "› ";
        let l_campo = (iw - n(seta) - 1).max(4);
        let inv: String = fatia(&self.curador_texto, 0, self.curador_cursor)
            .chars()
            .rev()
            .collect();
        let vis = cortar(&inv, l_campo as usize);
        let off = self.curador_cursor - vis.chars().count();
        q.t(y_field, ix, seta, tinta(ACCENT).forte());
        if self.curador_texto.is_empty() {
            q.texto(
                y_field,
                ix + n(seta),
                self.i18n.t("curator.placeholder"),
                tinta(MUTED),
                Some(l_campo),
            );
        } else {
            let shown = fatia(&self.curador_texto, off, usize::MAX);
            q.texto(y_field, ix + n(seta), &shown, tinta(FG), Some(l_campo));
        }
        let x_cur = (ix + n(seta) + colunas(&vis) as i64).min(ix + iw - 1);
        self.cursor_na_tela = Some((y_field, x_cur));

        let y_hint = y_input + 2;
        q.texto(
            y_hint,
            ix,
            self.i18n.t("curator.footer"),
            p(MUTED),
            Some(iw),
        );
        let trials_btn = "[Trials]";
        if iw > n(trials_btn) + 12 {
            let xt = ix + iw - n(trials_btn);
            q.t(y_hint, xt, trials_btn, p(ACCENT));
            self.toque(xt, y_hint, n(trials_btn), 1, Acao::AbrirTestes);
        }
    }

    fn desenhar_extensao(&mut self, q: &mut Quadro, h: i64, w: i64) {
        let largura = 60.min(w - 6);
        let (esq, topo) = ((w - largura).div_euclid(2), ((h - 12).div_euclid(2)).max(1));
        q.t(
            topo,
            esq,
            self.i18n.t("sprint.extend_title"),
            tinta(ACCENT).forte(),
        );
        let motivo = match self.extensao.as_ref().map(|e| base::texto(e, "motivo")) {
            Some(motivo) if !motivo.is_empty() => motivo.to_string(),
            _ => self.i18n.t("sprint.no_goal").to_string(),
        };
        q.texto(topo + 2, esq, &motivo, tinta(FG).forte(), Some(largura));
        q.t(topo + 5, esq, self.i18n.t("sprint.more_time"), tinta(MUTED));
        let campo = format!("{:<12}", format!(" {} ", self.mais_tempo));
        q.t(topo + 5, esq + 12, &campo, tinta(BG).sobre(ACCENT).forte());
        q.texto(
            topo + 6,
            esq,
            self.i18n.t("sprint.time_hint"),
            tinta(MUTED),
            Some(largura),
        );
        q.t(
            topo + 8,
            esq,
            self.i18n.t("sprint.add_time"),
            tinta(ACCENT).forte(),
        );
        self.toque(esq, topo + 8, 20, 1, Acao::ConfirmarExtensao);
        let (aviso, cor) = if self.erro_da_extensao.is_empty() {
            (self.i18n.t("sprint.extend_footer"), MUTED)
        } else {
            (self.erro_da_extensao.as_str(), WARNING)
        };
        q.texto(topo + 10, esq, aviso, tinta(cor), Some(largura));
        let celulas = colunas(&cortar(&self.mais_tempo, 10)) as i64;
        self.cursor_na_tela = Some((topo + 5, esq + 13 + celulas));
    }

    fn desenhar_preparo(&mut self, q: &mut Quadro, h: i64, w: i64) {
        let largura = 64.min(w - 6);
        let esq = (w - largura).div_euclid(2);
        let topo = ((h - 20).div_euclid(2)).max(1);
        q.t(topo, esq, self.i18n.t("app.name"), tinta(ACCENT).forte());

        let y_motivo = topo + 2;
        let no_motivo = self.foco == MOTIVO;
        q.t(
            y_motivo,
            esq,
            self.i18n.t("setup.goal_label"),
            tinta(if no_motivo { ACCENT } else { FG }).forte(),
        );
        q.caixa(y_motivo + 1, esq, largura, 3, no_motivo, PANEL);
        let (visivel, desloca) = if no_motivo {
            let invertido: String = fatia(&self.motivo, 0, self.cursor).chars().rev().collect();
            let visivel = cortar(&invertido, (largura - 5).max(0) as usize);
            let desloca = self.cursor - visivel.chars().count();
            (visivel, desloca)
        } else {
            (String::new(), 0)
        };
        let mostrado = fatia(&self.motivo, desloca, usize::MAX);
        q.texto(
            y_motivo + 2,
            esq + 2,
            &mostrado,
            tinta(FG).sobre(PANEL),
            Some(largura - 4),
        );
        if no_motivo {
            self.cursor_na_tela = Some((y_motivo + 2, esq + 2 + colunas(&visivel) as i64));
        }
        self.toque(esq, y_motivo + 1, largura, 3, Acao::Foco(MOTIVO));

        let y_tempo = y_motivo + 5;
        let no_tempo = self.foco == TEMPO;
        q.t(
            y_tempo,
            esq,
            self.i18n.t("setup.duration_label"),
            tinta(if no_tempo { ACCENT } else { FG }).forte(),
        );
        q.caixa(y_tempo + 1, esq, largura, 3, no_tempo, PANEL);
        let (valor, cor) = if self.minutos.is_empty() {
            (self.i18n.t("setup.duration_placeholder"), MUTED)
        } else {
            (self.minutos.as_str(), FG)
        };
        q.texto(
            y_tempo + 2,
            esq + 2,
            valor,
            tinta(cor).sobre(PANEL),
            Some(largura - 4),
        );
        if no_tempo {
            self.cursor_na_tela = Some((y_tempo + 2, esq + 2 + colunas(&self.minutos) as i64));
        }
        self.toque(esq, y_tempo + 1, largura, 3, Acao::Foco(TEMPO));

        let y_botao = y_tempo + 5;
        let l_botao = 20;
        let rotulo = if self.minutos.trim().is_empty() {
            self.i18n.t("setup.open_player")
        } else {
            self.i18n.t("setup.start_focus")
        };
        q.caixa(y_botao, esq, l_botao, 3, self.foco == INICIAR, ACCENT);
        q.centro(
            y_botao + 1,
            esq + 1,
            l_botao - 2,
            rotulo,
            tinta(BG).sobre(ACCENT).forte(),
        );
        self.toque(esq, y_botao, l_botao, 3, Acao::Iniciar);
        if !self.mensagem.is_empty() {
            q.texto(
                y_tempo + 4,
                esq,
                &self.mensagem,
                tinta(WARNING),
                Some(largura),
            );
        }

        let musica = match self.nome_da_musica() {
            nome if nome.is_empty() => self.i18n.t("setup.no_music").to_string(),
            nome => nome,
        };
        let y_musica = y_botao + 4;
        let na_musica = self.foco == MUSICA;
        let cor = tinta(if na_musica { ACCENT } else { MUTED }).forte_se(na_musica);
        let linha_musica = if self.faixas.is_empty() {
            self.i18n.t("setup.empty_library_hint").to_string()
        } else {
            format!("{} · {musica}", self.i18n.t("setup.music_prefix"))
        };
        q.texto(
            y_musica,
            esq,
            &linha_musica,
            if self.faixas.is_empty() {
                tinta(ACCENT)
            } else {
                cor
            },
            Some(largura),
        );
        self.toque(esq, y_musica, largura, 1, Acao::Musica);

        let editando = no_motivo || no_tempo;
        let atalhos = if editando {
            self.i18n.t("setup.shortcuts_edit")
        } else {
            self.i18n.t("setup.shortcuts_nav")
        };
        q.texto(y_musica + 1, esq, atalhos, tinta(MUTED), Some(largura));
        self.toque(esq, y_musica + 1, 10, 1, Acao::Historico);
        self.toque(esq + 11, y_musica + 1, 10, 1, Acao::Estender);
        self.toque(esq + 22, y_musica + 1, 12, 1, Acao::Curador);

        let dica = if no_motivo {
            self.i18n.t("setup.hint_duration")
        } else if no_tempo {
            if self.minutos.trim().is_empty() {
                self.i18n.t("setup.hint_player")
            } else {
                self.i18n.t("setup.hint_start")
            }
        } else {
            ""
        };
        let partes = [
            dica,
            self.i18n.t("setup.hint_tab"),
            if editando {
                self.i18n.t("setup.hint_esc")
            } else {
                self.i18n.t("setup.hint_quit")
            },
        ];
        let rodape = partes
            .iter()
            .filter(|p| !p.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(" · ");
        q.texto(y_musica + 2, esq, &rodape, tinta(MUTED), Some(largura));

        // Discreet Cross-Showcase footer on Home/Setup screen
        self.desenhar_rodape_vitrine(q, h, w);
    }

    fn busca_em_texto(&self) -> String {
        let Some(posicao) = self.tocador.posicao_da_busca() else {
            return String::new();
        };
        if self.tocador.duracao > 0.0 {
            format!(
                "{} / {}",
                relogio_em_texto(posicao),
                relogio_em_texto(self.tocador.duracao)
            )
        } else {
            relogio_em_texto(posicao)
        }
    }

    fn desenhar_tocador(&mut self, q: &mut Quadro, y: i64, esq: i64, largura: i64) {
        let com_musica = self.musica > 0;
        let do_dj = self.dj.ativo && com_musica;
        let prefixo = if do_dj { "♫ DJ · " } else { "♪ " };
        let sufixo = if do_dj && !self.dj.fila.is_empty() {
            format!(" ({}/{})", self.dj.indice + 1, self.dj.fila.len())
        } else {
            String::new()
        };
        let nome = if com_musica {
            self.nome_da_musica()
        } else if self.player_avulso {
            self.i18n.t("player.choose_music").to_string()
        } else {
            self.i18n.t("setup.no_music").to_string()
        };
        let titulo = cortar(&format!("{prefixo}{nome}{sufixo}"), largura.max(0) as usize);
        let dono = self.player_avulso || self.audio.is_some();
        let estado = self.tocador.estado;
        let ocupado = self.dj.ocupado();
        let mut situacao = if ocupado {
            self.i18n.t("player.dj_thinking").to_string()
        } else if com_musica && !dono {
            self.i18n.t("player.audio_elsewhere").to_string()
        } else if com_musica {
            let texto = match estado {
                Estado::Abrindo => self.i18n.t("player.opening").to_string(),
                Estado::Ajustando => self.i18n.t("player.buffering").to_string(),
                Estado::Reconectando => self.i18n.t("player.reconnecting").to_string(),
                Estado::Pausado => self.i18n.t("player.paused").to_string(),
                Estado::Erro => self.tocador.erro.clone(),
                _ => String::new(),
            };
            if texto.is_empty() && self.dj.ativo && !self.dj.clima.is_empty() {
                self.dj.clima.clone()
            } else {
                texto
            }
        } else {
            String::new()
        };
        let busca = self.busca_em_texto();
        if !busca.is_empty() {
            situacao = busca;
        }
        let x = esq + (largura - colunas(&titulo) as i64).div_euclid(2);
        q.t(y, x, &titulo, tinta(ACCENT));
        self.toque(x, y, colunas(&titulo) as i64, 1, Acao::Musica);
        if !situacao.is_empty() {
            let cor = if estado == Estado::Erro {
                WARNING
            } else if ocupado {
                ACCENT
            } else {
                MUTED
            };
            q.centro(y + 1, esq, largura, &situacao, tinta(cor));
        }
        if !dono {
            return;
        }
        let tocar = if self.tocador.pausado() || estado == Estado::Erro {
            "▶"
        } else {
            "Ⅱ"
        };
        let volume = format!("{}%", self.tocador.volume);
        let controles: Vec<(&str, Option<Acao>)> = if com_musica {
            vec![
                ("‹", Some(Acao::Passo(-1))),
                (tocar, Some(Acao::AlternarMusica)),
                ("›", Some(Acao::Passo(1))),
                ("−", Some(Acao::Volume(-5))),
                (&volume, None),
                ("+", Some(Acao::Volume(5))),
                ("DJ", Some(Acao::Dj)),
            ]
        } else {
            vec![
                ("›", Some(Acao::Passo(1))),
                ("Curator", Some(Acao::Curador)),
                ("DJ", Some(Acao::Dj)),
            ]
        };
        let soma: i64 = controles.iter().map(|(rotulo, _)| n(rotulo) + 3).sum();
        let mut x = esq + (largura - soma + 1).div_euclid(2);
        for (rotulo, acao) in controles {
            let eh_dj = acao == Some(Acao::Dj);
            let aceso = eh_dj && (self.dj.ativo || self.dj_aberto || ocupado);
            let aberto = eh_dj && self.dj_aberto;
            let frente = if aberto {
                BG
            } else if acao.is_some() {
                ACCENT
            } else {
                MUTED
            };
            let fundo = if aberto {
                ACCENT
            } else if aceso {
                ACTIVE
            } else if acao.is_some() {
                PANEL
            } else {
                BG
            };
            q.t(
                y + 2,
                x,
                &format!(" {rotulo} "),
                tinta(frente).sobre(fundo).forte_se(aceso),
            );
            if let Some(acao) = acao {
                self.toque(x, y + 2, n(rotulo) + 2, 1, acao);
            }
            x += n(rotulo) + 3;
        }
    }

    fn desenhar_player(&mut self, q: &mut Quadro, h: i64, w: i64) {
        let largura = 80.min(w - 6);
        let esq = (w - largura).div_euclid(2);
        if self.ajuda {
            self.desenhar_ajuda(q, (h - 10).div_euclid(2), esq, largura);
            return;
        }
        let y = (h - 7).div_euclid(2);
        self.desenhar_tocador(q, y, esq, largura);
        let botao = self.i18n.t("player.configure_sprint");
        let x = esq + (largura - colunas(botao) as i64).div_euclid(2);
        q.t(y + 4, x, botao, tinta(MUTED));
        self.toque(x, y + 4, colunas(botao) as i64, 1, Acao::FecharPlayer);
        q.centro(
            y + 5,
            esq,
            largura,
            self.i18n.t("player.hints"),
            tinta(MUTED),
        );
        // Discreet Cross-Showcase footer on Player screen
        self.desenhar_rodape_vitrine(q, h, w);
    }

    fn desenhar_sprint(&mut self, q: &mut Quadro, h: i64, w: i64) {
        if self.relogio.fase == Fase::Fim {
            self.desenhar_conclusao(q, h, w);
            return;
        }
        let largura = 80.min(w - 6);
        let esq = (w - largura).div_euclid(2);
        if self.ajuda {
            self.desenhar_ajuda(q, (h - 14).div_euclid(2), esq, largura);
            return;
        }
        let limite = 60.min((largura - 2).div_euclid(2)).max(1) as usize;
        let meta = quebrar(&self.motivo, limite, Some(3), "…");
        let relogio = relogio_em_texto(self.relogio.restante);
        let padroes = blocos(&relogio);
        let linhas_do_relogio: Vec<String> = if !self.mostrar_contagem {
            Vec::new()
        } else if n(&padroes[0]) <= largura {
            padroes
        } else {
            vec![relogio]
        };
        let pausado = self.relogio.fase == Fase::Pausado;
        let tem_meta = !meta.is_empty();
        let tem_relogio = !linhas_do_relogio.is_empty();
        let altura = meta.len() as i64
            + if tem_meta { 2 } else { 0 }
            + linhas_do_relogio.len() as i64
            + tem_relogio as i64
            + 3;
        let mut y = (h - altura).div_euclid(2);
        if tem_meta {
            q.centro(y, esq, largura, self.i18n.t("sprint.goal"), tinta(MUTED));
            for linha in &meta {
                y += 1;
                q.centro(y, esq, largura, linha, tinta(FG).forte());
            }
            y += 2;
        }
        for linha in &linhas_do_relogio {
            q.centro(
                y,
                esq,
                largura,
                linha,
                tinta(if pausado { MUTED } else { ACCENT }).forte(),
            );
            y += 1;
        }
        self.desenhar_tocador(q, y + tem_relogio as i64, esq, largura);
    }

    fn desenhar_conclusao(&mut self, q: &mut Quadro, h: i64, w: i64) {
        let largura = 80.min(w - 6);
        let esq = (w - largura).div_euclid(2);
        let topo = ((h - 24).div_euclid(2)).max(0);
        q.t(topo, esq, self.i18n.t("app.name"), tinta(ACCENT).forte());
        let done_lbl = self.i18n.t("sprint.done");
        q.t(
            topo,
            esq + largura - colunas(done_lbl) as i64,
            done_lbl,
            tinta(ACCENT),
        );
        let relogio = relogio_em_texto(self.relogio.restante);
        let padroes = blocos(&relogio);
        if n(&padroes[0]) <= largura {
            for (i, padrao) in padroes.iter().enumerate() {
                q.centro(topo + 4 + i as i64, esq, largura, padrao, tinta(ACCENT));
            }
        } else {
            q.centro(topo + 6, esq, largura, &relogio, tinta(ACCENT).forte());
        }
        let parte = if self.relogio.total > 0.0 {
            1.0 - self.relogio.restante / self.relogio.total
        } else {
            0.0
        };
        let l_barra = 40.min(largura - 8);
        let cheio = base::arredondar(parte * l_barra as f64);
        let x_barra = esq + (largura - l_barra).div_euclid(2);
        q.t(
            topo + 10,
            x_barra,
            &"━".repeat(cheio.max(0) as usize),
            tinta(ACCENT),
        );
        q.t(
            topo + 10,
            x_barra + cheio,
            &"━".repeat((l_barra - cheio).max(0) as usize),
            tinta(LINE),
        );
        let limite = 60.min(largura - 2).max(1) as usize;
        for (i, linha) in quebrar(&self.motivo, limite, None, "")
            .iter()
            .take(3)
            .enumerate()
        {
            q.centro(
                topo + 12 + i as i64,
                esq,
                largura,
                linha,
                tinta(if i == 0 { FG } else { MUTED }),
            );
        }
        let l_botao = 26.min(largura);
        let x_botao = esq + (largura - l_botao).div_euclid(2);
        if self.hoje.hoje_n > 0 {
            let hoje = format!(
                "Today: {} in {} sessions",
                base::duracao(self.hoje.hoje as f64),
                self.hoje.hoje_n
            );
            q.centro(topo + 15, esq, largura, &hoje, tinta(MUTED));
        }
        if self.feito_gravado() {
            q.centro(
                topo + 17,
                esq,
                largura,
                self.i18n.t("sprint.outcome_prompt"),
                tinta(FG),
            );
            let celulas: Vec<String> = RESULTADOS
                .iter()
                .map(|(tecla, _, key)| format!(" {} {} ", tecla.to_uppercase(), self.i18n.t(key)))
                .collect();
            let soma: i64 = celulas.iter().map(|c| colunas(c) as i64).sum();
            let mut x = esq + ((largura - soma - 4).div_euclid(2)).max(0);
            for ((_, valor, _), celula) in RESULTADOS.iter().zip(&celulas) {
                let escolhido = self.resultado == *valor;
                let cor = if escolhido {
                    tinta(BG).sobre(ACCENT).forte()
                } else {
                    tinta(MUTED)
                };
                q.t(topo + 18, x, celula, cor);
                self.toque(
                    x,
                    topo + 18,
                    colunas(celula) as i64,
                    1,
                    Acao::Resultado(valor),
                );
                x += colunas(celula) as i64 + 2;
            }
        }
        q.preencher(topo + 20, x_botao, l_botao, 1, PANEL);
        q.centro(
            topo + 20,
            x_botao,
            l_botao,
            self.i18n.t("sprint.extend_btn"),
            tinta(ACCENT).sobre(PANEL),
        );
        self.toque(x_botao, topo + 20, l_botao, 1, Acao::Estender);
        q.centro(
            topo + 21,
            x_botao,
            l_botao,
            self.i18n.t("sprint.reuse_btn"),
            tinta(MUTED),
        );
        self.toque(x_botao, topo + 21, l_botao, 1, Acao::Repetir);
        q.centro(
            topo + 22,
            esq,
            largura,
            self.i18n.t("sprint.done_hints"),
            tinta(MUTED),
        );
    }

    fn desenhar_ajuda(&mut self, q: &mut Quadro, y: i64, esq: i64, largura: i64) {
        let sprint = [
            ("Space", "pause/resume sprint & music"),
            ("C", "show/hide countdown"),
            ("E", "extend sprint time"),
            ("N", "end sprint and start a new one"),
            ("Q Q", "end sprint and return to setup"),
            ("Ctrl+Q", "detach window (sprint keeps running)"),
            ("M", "open music selector / add tracks"),
            ("J", "toggle AI DJ side drawer"),
            ("V", "About & Free Projects"),
            ("P", "pause/resume music only"),
            ("[  ]", "previous / next track"),
            ("↑ ↓ ← →", "volume (also - and +)"),
            ("Shift+←/→", "seek · hold to accelerate"),
            ("?", "close shortcuts"),
        ];
        let player = [
            ("Space", "pause/resume music"),
            ("M", "music selector (A add track, T Trials)"),
            ("C", "open Taste Curator"),
            ("J", "open AI DJ"),
            ("V", "About & Free Projects"),
            ("[  ]", "previous / next track"),
            ("↑ ↓ ← →", "volume (also - and +)"),
            ("Shift+←/→", "seek · hold to accelerate"),
            ("Esc / Q", "back to setup / quit player"),
        ];
        let linhas = if self.player_avulso {
            &player[..]
        } else {
            &sprint[..]
        };
        let x = esq + ((largura - 48).div_euclid(2)).max(0);
        for (i, (teclas, efeito)) in linhas.iter().enumerate() {
            q.t(y + i as i64, x, &format!("{teclas:>9}"), tinta(ACCENT));
            q.texto(
                y + i as i64,
                x + 10,
                efeito,
                tinta(MUTED),
                Some(esq + largura - x - 10),
            );
        }
    }

    fn desenhar_musicas(&mut self, q: &mut Quadro, h: i64, w: i64) {
        let largura = 64.min(w - 6);
        let esq = (w - largura).div_euclid(2);
        let linhas = self.linhas();
        let grupos = self.grupos_do_seletor();
        let total = linhas.len() as i64;
        let topo = ((h - 24).div_euclid(4)).max(1);
        let visiveis = total.min(h - topo - 9).max(0);
        let titulo = if self.reordenando {
            self.i18n.t("music.reorder_title")
        } else {
            self.i18n.t("music.title")
        };
        q.t(topo, esq, titulo, tinta(ACCENT).forte());
        let selecionada = match self.nome_da_musica() {
            nome if nome.is_empty() => self.i18n.t("setup.no_music").to_string(),
            nome => nome,
        };
        q.texto(
            topo + 1,
            esq,
            &format!("{} · {selecionada}", self.i18n.t("music.selected")),
            tinta(MUTED),
            Some(largura),
        );
        let em = linhas
            .iter()
            .position(|l| *l == self.cursor_da_musica)
            .unwrap_or(0) as i64;
        let mut primeira = (self.primeira as i64).min(em);
        primeira = primeira.max(em - visiveis + 1);
        primeira = primeira.min(total - visiveis).max(0);
        self.primeira = primeira as usize;
        let mut situacao_da_escolhida = "";
        let mut artista_da_escolhida = String::new();
        let fim = (primeira + visiveis).min(total) as usize;
        for (i, linha) in linhas[primeira as usize..fim].iter().enumerate() {
            let y = topo + 3 + i as i64;
            let escolhida = *linha == self.cursor_da_musica;
            let marcada = self.pego.as_ref() == Some(linha) || self.alvo.as_ref() == Some(linha);
            let fundo = if escolhida || marcada { ACTIVE } else { BG };
            q.preencher(y, esq, largura, 1, fundo);
            if self.reordenando {
                self.toque(esq, y, largura, 1, Acao::LinhaDeReordenar(linha.clone()));
                if *linha != Linha::Faixa(0) {
                    let (marca, cor) = if marcada {
                        ("↕", ACCENT)
                    } else {
                        ("≡", MUTED)
                    };
                    q.t(y, esq + largura - 2, marca, tinta(cor).sobre(fundo));
                }
            }
            let indice = match linha {
                Linha::Faixa(indice) => *indice,
                Linha::Categoria(nome) | Linha::Estilo(nome) => {
                    let categoria = matches!(linha, Linha::Categoria(_));
                    let (quantas, aberta, recuo) = if categoria {
                        let estilos = grupos
                            .iter()
                            .find(|(g, _)| g == nome)
                            .map(|(_, e)| e.as_slice());
                        let quantas: usize =
                            estilos.unwrap_or(&[]).iter().map(|(_, i)| i.len()).sum();
                        (quantas, self.categoria.as_ref() == Some(nome), 0)
                    } else {
                        let estilos = self.estilos_de(self.categoria.as_deref());
                        let quantas = super::indices_de(&estilos, &Some(nome.clone())).len();
                        (quantas, self.estilo.as_ref() == Some(nome), 3)
                    };
                    let seta = if aberta { "▾" } else { "▸" };
                    let cor = tinta(if escolhida { ACCENT } else { FG })
                        .sobre(fundo)
                        .forte_se(escolhida || categoria);
                    let display = if nome == TESTES {
                        self.i18n.t("music.trials")
                    } else {
                        nome.as_str()
                    };
                    q.texto(
                        y,
                        esq + 1 + recuo,
                        &format!("{seta} {display}"),
                        cor,
                        Some(largura - 7 - recuo),
                    );
                    let x = esq + largura - if self.reordenando { 7 } else { 5 };
                    q.t(y, x, &format!("{quantas:>3}"), tinta(MUTED).sobre(fundo));
                    if !self.reordenando {
                        self.toque(esq, y, largura, 1, Acao::Grupo(linha.clone()));
                    }
                    continue;
                }
            };
            let faixa = self.faixa(indice).cloned();
            let mut nome = faixa
                .as_ref()
                .map_or(self.i18n.t("setup.no_music").to_string(), |f| {
                    f.nome.clone()
                });
            let teste = self.testes.contains(&indice);
            let com_estilo = faixa.as_ref().is_some_and(|f| f.tem_estilo()) && !teste;
            let recuo = if com_estilo {
                if largura >= 50 {
                    6
                } else {
                    4
                }
            } else if faixa.is_some() {
                3
            } else {
                0
            };
            let situacao = match &faixa {
                Some(faixa) if !self.reordenando => self.tocador.baixadas.situacao(&faixa.url),
                _ => "",
            };
            let icone = match situacao {
                "downloaded" => "⤓",
                "downloading" => "↓",
                "failed" => "!",
                _ => "",
            };
            let na_previa = self.previa == Some(indice);
            let mut direita = if !icone.is_empty() || na_previa {
                18
            } else if faixa.is_some() {
                13
            } else {
                1
            };
            if self.reordenando {
                direita = 4;
            }
            let marca = if escolhida {
                "› "
            } else if indice == self.musica {
                "● "
            } else {
                "  "
            };
            let l_nome = (largura - direita - recuo).max(0);
            let cabe = |texto: &str| cortar(texto, l_nome as usize) == texto;
            if teste {
                let artista = faixa
                    .as_ref()
                    .map(|f| f.artista.clone())
                    .unwrap_or_default();
                if !artista.is_empty() {
                    let completo = format!("{nome} · {artista}");
                    if cabe(&format!("{marca}{completo}")) {
                        nome = completo;
                    } else if escolhida {
                        artista_da_escolhida = artista;
                    }
                }
                if !cabe(&format!("{marca}{nome}")) {
                    nome = cortar(&nome, (l_nome - 3).max(0) as usize)
                        .trim_end()
                        .to_string()
                        + "…";
                }
            }
            let destaque = escolhida || indice == self.musica;
            let cor = tinta(if destaque { ACCENT } else { FG })
                .sobre(fundo)
                .forte_se(escolhida);
            q.texto(
                y,
                esq + 1 + recuo,
                &format!("{marca}{nome}"),
                cor,
                Some(l_nome),
            );
            if self.reordenando {
                continue;
            }
            if let Some(faixa) = &faixa {
                if escolhida {
                    situacao_da_escolhida = situacao;
                }
                if !icone.is_empty() {
                    let cor = if situacao == "failed" {
                        WARNING
                    } else {
                        ACCENT
                    };
                    q.t(y, esq + largura - 17, icone, tinta(cor).sobre(fundo));
                }
                if na_previa {
                    let estado = self.tocador.estado;
                    let cor = if estado == Estado::Erro {
                        WARNING
                    } else {
                        ACCENT
                    };
                    let texto = format!("■ {}", estado_da_previa(estado));
                    q.t(y, esq + largura - 14, &texto, tinta(cor).sobre(fundo));
                } else {
                    q.t(
                        y,
                        esq + largura - 11,
                        "▶",
                        tinta(if escolhida { ACCENT } else { MUTED }).sobre(fundo),
                    );
                    q.t(
                        y,
                        esq + largura - 8,
                        &relogio_em_texto(faixa.duracao),
                        tinta(MUTED).sobre(fundo),
                    );
                }
                self.toque(esq + largura - 14, y, 14, 1, Acao::Previa(indice));
            }
            self.toque(esq, y, largura, 1, Acao::Escolha(indice));
        }
        let y = topo + 3 + visiveis;
        let em_testes = self.categoria.as_deref() == Some(TESTES);
        if self.reordenando {
            q.texto(
                y + 1,
                esq,
                "Drag row · Shift+↑/↓ moves",
                tinta(FG),
                Some(largura),
            );
            q.texto(
                y + 2,
                esq,
                "Enter expand/collapse · R or Esc done",
                tinta(MUTED),
                Some(largura),
            );
            q.texto(
                y + 3,
                esq,
                &self.aviso_da_musica,
                tinta(WARNING),
                Some(largura),
            );
            return;
        }
        let comeco = if self.do_link {
            self.i18n.t("music.from_link")
        } else {
            self.i18n.t("music.from_start")
        };
        q.texto(
            y + 1,
            esq,
            &format!("{}: {comeco}  [I]", self.i18n.t("music.start_from")),
            tinta(FG),
            Some(largura),
        );
        self.toque(esq, y + 1, largura, 1, Acao::Origem);
        q.t(
            y + 2,
            esq,
            &format!(
                "{}: [−] {:3}% [+]",
                self.i18n.t("music.volume"),
                self.tocador.volume
            ),
            tinta(FG),
        );
        self.toque(esq + 8, y + 2, 3, 1, Acao::Volume(-5));
        self.toque(esq + 17, y + 2, 3, 1, Acao::Volume(5));
        let busca = self.busca_em_texto();
        if !busca.is_empty() || self.previa.is_some_and(|p| p > 0) {
            let (texto, cor) = if busca.is_empty() {
                ("Shift+←/→ seek track", MUTED)
            } else {
                (busca.as_str(), ACCENT)
            };
            q.texto(y + 3, esq, texto, tinta(cor), Some(largura));
        } else if !artista_da_escolhida.is_empty() {
            q.texto(
                y + 3,
                esq,
                &artista_da_escolhida,
                tinta(MUTED),
                Some(largura),
            );
        } else if self.faixas.is_empty() {
            q.texto(
                y + 3,
                esq,
                self.i18n.t("music.empty_library"),
                tinta(ACCENT),
                Some(largura),
            );
        } else if !em_testes {
            q.texto(
                y + 3,
                esq,
                self.i18n.t("music.actions_hint"),
                tinta(ACCENT),
                Some(largura),
            );
            self.toque(esq, y + 3, 6, 1, Acao::AdicionarFaixa);
            self.toque(esq + 8, y + 3, 9, 1, Acao::Reordenar);
        }

        let cursor = self.cursor_da_musica.clone();
        let teste_no_cursor = matches!(&cursor, Linha::Faixa(i) if self.testes.contains(i));
        let faixa_no_cursor = matches!(&cursor, Linha::Faixa(i) if *i > 0);
        let atalho = self.atalho.filter(|(_, ate, _)| base::mono() < *ate);
        if let Some((acao, _, _)) = atalho {
            let dica = match acao {
                'a' => self.i18n.t("music.approve_confirm"),
                'd' => self.i18n.t("music.download_confirm"),
                _ if teste_no_cursor => self.i18n.t("music.reject_confirm"),
                _ => self.i18n.t("music.delete_confirm"),
            };
            q.texto(y + 5, esq, dica, tinta(WARNING), Some(largura));
        } else if !self.aviso_da_musica.is_empty() {
            q.texto(
                y + 5,
                esq,
                &self.aviso_da_musica,
                tinta(ACCENT),
                Some(largura),
            );
        } else if em_testes && self.testes.is_empty() {
            q.texto(
                y + 5,
                esq,
                self.i18n.t("music.empty_trials"),
                tinta(MUTED),
                Some(largura),
            );
        } else if teste_no_cursor {
            q.texto(
                y + 5,
                esq,
                self.i18n.t("music.trials_hint"),
                tinta(ACCENT),
                Some(largura),
            );
        } else if situacao_da_escolhida == "downloading" {
            q.texto(
                y + 5,
                esq,
                self.i18n.t("music.downloading"),
                tinta(ACCENT),
                Some(largura),
            );
        } else if situacao_da_escolhida == "failed" {
            q.texto(
                y + 5,
                esq,
                self.i18n.t("music.download_failed"),
                tinta(WARNING),
                Some(largura),
            );
        } else if faixa_no_cursor {
            q.texto(
                y + 5,
                esq,
                self.i18n.t("music.track_hint"),
                tinta(MUTED),
                Some(largura),
            );
        }
    }

    fn desenhar_dj(&mut self, q: &mut Quadro, h: i64, esq: i64, largura: i64) {
        let borda = esq > 0;
        let ocupado = self.dj.ocupado();
        q.preencher(0, esq, largura, h, PANEL);
        if borda {
            let cor = if self.dj.ativo || ocupado {
                ACCENT
            } else {
                LINE
            };
            for linha in 0..h {
                q.t(linha, esq, "│", tinta(cor).sobre(PANEL));
            }
        }
        let ix = esq + if borda { 2 } else { 1 };
        let iw = (largura - if borda { 3 } else { 2 }).max(10);
        let painel = |cor: u8| tinta(cor).sobre(PANEL);

        let giro = ['⠋', '⠙', '⠹', '⠸'][(base::mono() * 8.0) as usize % 4];
        let (selo, cor_do_selo) = if ocupado {
            (format!("{giro} {}", self.i18n.t("dj.thinking")), WARNING)
        } else if self.dj.ativo {
            ("ON".to_string(), ACCENT)
        } else {
            ("OFF".to_string(), MUTED)
        };
        let fechar = "Esc ×";
        q.texto(
            1,
            ix,
            self.i18n.t("dj.title"),
            painel(ACCENT).forte(),
            Some((iw - n(fechar) - 1).max(1)),
        );
        let x_selo = ix + 11;
        if x_selo + n(&selo) + 1 < ix + iw - n(fechar) {
            q.t(
                1,
                x_selo,
                &selo,
                painel(cor_do_selo).forte_se(self.dj.ativo || ocupado),
            );
        }
        let x_fechar = ix + (iw - n(fechar)).max(0);
        q.t(1, x_fechar, fechar, painel(MUTED));
        self.toque(
            x_fechar,
            1,
            n(fechar).min(largura - (x_fechar - esq)),
            1,
            Acao::FecharDj,
        );

        let clima = if self.dj.clima.is_empty() {
            ia::em_uso(ia::DJ, "Foco AI")
        } else {
            self.dj.clima.clone()
        };
        let mut sublinha = clima.clone();
        for quantos in [4, 3, 2, 1] {
            let candidata = format!("{clima} · {}", dj::pesos_em_resumo(&self.dj.pesos, quantos));
            if n(&candidata) <= iw {
                sublinha = candidata;
                break;
            }
        }
        q.texto(2, ix, &sublinha, painel(MUTED), Some(iw));

        let mut y = 3;
        if !self.dj.fila.is_empty() && h >= 20 {
            let cabecalho = format!(
                "─ {} ({}/{}) ",
                self.i18n.t("dj.queue"),
                self.dj.indice + 1,
                self.dj.fila.len()
            );
            let traco = "─".repeat((iw - n(&cabecalho)).max(0) as usize);
            q.texto(
                y,
                ix,
                &format!("{cabecalho}{traco}"),
                painel(LINE),
                Some(iw),
            );
            y += 1;
            let maximo = if h >= 28 { 4 } else { 3 };
            let tamanho = self.dj.fila.len() as i64;
            let inicio = (self.dj.indice as i64 - 1).min(tamanho - maximo).max(0);
            for posicao in inicio..tamanho.min(inicio + maximo) {
                let nome = self.dj.fila[posicao as usize].clone();
                let tocando = self.dj.ativo && posicao as usize == self.dj.indice;
                let fundo = if tocando { ACTIVE } else { PANEL };
                q.preencher(y, ix, iw, 1, fundo);
                let prefixo = if tocando {
                    "▶ ".to_string()
                } else {
                    format!("{}. ", posicao + 1)
                };
                let cor = tinta(if tocando { ACCENT } else { FG })
                    .sobre(fundo)
                    .forte_se(tocando);
                q.texto(y, ix, &format!("{prefixo}{nome}"), cor, Some(iw));
                self.toque(ix, y, iw, 1, Acao::FilaDoDj(posicao as usize));
                y += 1;
            }
        }

        let cabecalho = format!("─ {} ", self.i18n.t("dj.chat"));
        let traco = "─".repeat((iw - n(&cabecalho)).max(0) as usize);
        q.texto(
            y,
            ix,
            &format!("{cabecalho}{traco}"),
            painel(LINE),
            Some(iw),
        );
        y += 1;

        let topo_do_campo = (y + 2).max(h - 3);
        let altura = (topo_do_campo - y).max(1);
        let mut linhas: Vec<(String, u8, bool)> = Vec::new();
        let quebra = |texto: &str| -> Vec<String> {
            let linhas = quebrar(texto, iw as usize, None, "");
            if linhas.is_empty() {
                vec![String::new()]
            } else {
                linhas
            }
        };
        if self.dj.mensagens.is_empty() && !ocupado {
            for (dica, cor) in [
                (self.i18n.t("dj.welcome_1"), FG),
                (self.i18n.t("dj.welcome_2"), MUTED),
                (self.i18n.t("dj.welcome_3"), MUTED),
                ("", MUTED),
                (self.i18n.t("dj.welcome_cmds"), MUTED),
            ] {
                linhas.extend(quebra(dica).into_iter().map(|linha| (linha, cor, false)));
            }
        } else {
            for mensagem in &self.dj.mensagens {
                let do_usuario = mensagem.papel == "user";
                let quem = if do_usuario {
                    self.i18n.t("dj.you")
                } else {
                    "DJ"
                };
                let cabecalho = format!("{quem} {}", mensagem.hora).trim().to_string();
                linhas.push((cabecalho, if do_usuario { FG } else { ACCENT }, true));
                let mut paragrafos: Vec<&str> = mensagem.texto.lines().collect();
                if paragrafos.is_empty() {
                    paragrafos.push("");
                }
                for paragrafo in paragrafos {
                    let cor = if do_usuario { FG } else { MUTED };
                    linhas.extend(
                        quebra(paragrafo)
                            .into_iter()
                            .map(|linha| (linha, cor, false)),
                    );
                }
                linhas.push((String::new(), MUTED, false));
            }
            if ocupado {
                linhas.push((
                    format!("{giro} {}", self.i18n.t("player.dj_thinking")),
                    ACCENT,
                    true,
                ));
            }
        }
        let rolagem_maxima = (linhas.len() as i64 - altura).max(0);
        self.dj_rolagem = self.dj_rolagem.clamp(0, rolagem_maxima);
        let fim = linhas.len() as i64 - self.dj_rolagem;
        let inicio = (fim - altura).max(0);
        for (i, (linha, cor, forte)) in linhas[inicio as usize..fim as usize].iter().enumerate() {
            q.texto(
                y + i as i64,
                ix,
                linha,
                painel(*cor).forte_se(*forte),
                Some(iw),
            );
        }

        q.texto(
            topo_do_campo,
            ix,
            &"─".repeat(iw as usize),
            painel(LINE),
            Some(iw),
        );
        let y_campo = topo_do_campo + 1;
        q.preencher(y_campo, ix, iw, 1, BG);
        let seta = "› ";
        let l_campo = (iw - n(seta) - 1).max(4);
        let invertido: String = fatia(&self.dj_texto, 0, self.dj_cursor)
            .chars()
            .rev()
            .collect();
        let visivel = cortar(&invertido, l_campo as usize);
        let desloca = self.dj_cursor - visivel.chars().count();
        q.t(y_campo, ix, seta, tinta(ACCENT).forte());
        if self.dj_texto.is_empty() {
            q.texto(
                y_campo,
                ix + n(seta),
                self.i18n.t("dj.placeholder"),
                tinta(MUTED),
                Some(l_campo),
            );
        } else {
            let mostrado = fatia(&self.dj_texto, desloca, usize::MAX);
            q.texto(y_campo, ix + n(seta), &mostrado, tinta(FG), Some(l_campo));
        }
        let x_cursor = (ix + n(seta) + colunas(&visivel) as i64).min(ix + iw - 1);
        self.cursor_na_tela = Some((y_campo, x_cursor));

        let y_dica = (h - 1).min(topo_do_campo + 2);
        q.texto(
            y_dica,
            ix,
            self.i18n.t("dj.footer_hint"),
            painel(MUTED),
            Some(iw),
        );
    }

    fn desenhar_historico(&mut self, q: &mut Quadro, h: i64, w: i64) {
        let largura = 92.min(w - 6);
        let esq = (w - largura).div_euclid(2);
        let topo = 1;
        q.t(
            topo,
            esq,
            self.i18n.t("history.title"),
            tinta(ACCENT).forte(),
        );
        let back = self.i18n.t("history.back");
        q.t(
            topo,
            esq + largura - colunas(back) as i64 - 1,
            back,
            tinta(MUTED),
        );
        self.toque(
            esq + largura - colunas(back) as i64 - 1,
            topo,
            colunas(back) as i64,
            1,
            Acao::FecharHistorico,
        );
        let mut y = topo + 2;
        let painel = progresso::painel(&self.itens, None);
        for (i, linha) in progresso::linhas_do_painel(&painel, Some(largura.max(0) as usize), false)
            .iter()
            .enumerate()
        {
            q.texto(
                y,
                esq,
                linha,
                tinta(if i == 0 { FG } else { MUTED }).forte_se(i == 0),
                Some(largura),
            );
            y += 1;
        }
        let sobra = h - y - 8;
        if let Some((dia, texto)) = self.resumo_do_agente.clone().filter(|_| sobra >= 3) {
            let titulo = format!("SUMMARY {dia}");
            q.t(y + 1, esq, &titulo, tinta(ACCENT));
            y += 2;
            for linha in texto.lines().take(6.min(sobra - 2).max(0) as usize) {
                q.texto(y, esq, linha, tinta(FG), Some(largura));
                y += 1;
            }
        }
        let y_lista = y + 1;
        let visiveis = (h - y_lista - 3).max(1);
        if self.itens.is_empty() {
            q.texto(
                y_lista,
                esq,
                self.i18n.t("history.empty"),
                tinta(MUTED),
                Some(largura),
            );
        }
        let total = self.itens.len() as i64;
        let indice = self.indice_do_historico as i64;
        let primeira = if indice >= visiveis {
            (indice - visiveis + 1).min(total - visiveis).max(0)
        } else {
            0
        };
        let l_extra = if largura >= 80 { 12 } else { 0 };
        for posicao in primeira..total.min(primeira + visiveis) {
            let item = &self.itens[posicao as usize];
            let escolhido = posicao == indice;
            let fundo = if escolhido { ACTIVE } else { BG };
            let y = y_lista + posicao - primeira;
            let (quando, marca, quanto) = sessoes::linha_do_historico(item);
            q.preencher(y, esq, largura, 1, fundo);
            q.t(y, esq + 1, &quando, tinta(MUTED).sobre(fundo));
            q.t(
                y,
                esq + 13,
                marca,
                tinta(if marca == "✓" { ACCENT } else { WARNING }).sobre(fundo),
            );
            q.t(
                y,
                esq + 15,
                &format!("{quanto:>11}"),
                tinta(MUTED).sobre(fundo),
            );
            let mut x = esq + 28;
            if l_extra > 0 {
                let marcas = progresso::marcas_da_linha(item);
                q.texto(y, x, &marcas, tinta(ACCENT).sobre(fundo), Some(l_extra - 1));
                x += l_extra;
            }
            let motivo = match item.texto("motivo") {
                "" => self.i18n.t("sprint.no_goal"),
                motivo => motivo,
            };
            let cor = tinta(if escolhido { ACCENT } else { FG })
                .sobre(fundo)
                .forte_se(escolhido);
            q.texto(y, x, motivo, cor, Some(esq + largura - x - 1));
            self.toque(esq, y, largura, 1, Acao::ItemDoHistorico(posicao as usize));
        }
        let partes = [
            "↑ ↓ navigate",
            "E extend",
            "Enter reuse goal",
            "✓ completed",
            "◐ stopped",
        ]
        .map(String::from);
        let dica = progresso::caber(&partes, " · ", Some(largura.max(0) as usize));
        q.texto(h - 2, esq, &dica, tinta(MUTED), Some(largura));
    }
}
