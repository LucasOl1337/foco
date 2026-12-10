//! In-memory cell framebuffer and cross-platform terminal renderer with OSC-8 hyperlink support.

use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

use crossterm::event::{
    self, Event, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};
use unicode_width::UnicodeWidthChar;

use crate::plataforma;

pub const BG: u8 = 234;
pub const PANEL: u8 = 235;
pub const LINE: u8 = 239;
pub const FG: u8 = 253;
pub const MUTED: u8 = 246;
pub const ACCENT: u8 = 115;
pub const ACTIVE: u8 = 237;
pub const WARNING: u8 = 216;

#[inline]
pub fn largura(c: char) -> usize {
    if (' '..='~').contains(&c) {
        return 1;
    }
    match c.width() {
        Some(0) => 0,
        Some(2) => 2,
        _ => 1,
    }
}

pub fn colunas(texto: &str) -> usize {
    texto.chars().map(largura).sum()
}

pub fn cortar(texto: &str, limite: usize) -> String {
    let mut saida = String::new();
    let mut usado = 0;
    for c in texto.chars() {
        let n = largura(c);
        if usado + n > limite {
            break;
        }
        saida.push(c);
        usado += n;
    }
    saida
}

pub fn n(texto: &str) -> i64 {
    texto.chars().count() as i64
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tinta {
    pub fg: u8,
    pub bg: u8,
    pub forte: bool,
}

pub fn tinta(fg: u8) -> Tinta {
    Tinta {
        fg,
        bg: BG,
        forte: false,
    }
}

impl Tinta {
    pub fn sobre(mut self, bg: u8) -> Self {
        self.bg = bg;
        self
    }

    pub fn forte(self) -> Self {
        self.forte_se(true)
    }

    pub fn forte_se(mut self, forte: bool) -> Self {
        self.forte = forte;
        self
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Celula {
    /// Base glyph (`'\0'` marks the trailing half of a 2-column wide character).
    ch: char,
    /// Rare combining marks attached to `ch`.
    extra: Option<Box<str>>,
    tinta: Tinta,
    link: Option<Arc<str>>,
}

impl Celula {
    #[inline]
    fn vazia(tinta: Tinta) -> Self {
        Self {
            ch: ' ',
            extra: None,
            tinta,
            link: None,
        }
    }

    #[inline]
    fn reset(&mut self, ch: char, tinta: Tinta) {
        self.ch = ch;
        self.tinta = tinta;
        if self.extra.is_some() {
            self.extra = None;
        }
        if self.link.is_some() {
            self.link = None;
        }
    }

    #[inline]
    fn append_combining(&mut self, c: char) {
        let mut s = match self.extra.take() {
            Some(prev) => prev.into_string(),
            None => String::with_capacity(4),
        };
        s.push(c);
        self.extra = Some(s.into_boxed_str());
    }
}

pub struct Quadro {
    pub h: i64,
    pub w: i64,
    celulas: Vec<Celula>,
}

impl Quadro {
    pub fn novo(h: i64, w: i64) -> Self {
        let mut quadro = Quadro {
            h: 0,
            w: 0,
            celulas: Vec::new(),
        };
        quadro.limpar(h, w);
        quadro
    }

    pub fn limpar(&mut self, h: i64, w: i64) {
        self.h = h.max(0);
        self.w = w.max(0);
        let total = (self.h * self.w) as usize;
        let cor = tinta(FG);
        if self.celulas.len() == total {
            for cell in &mut self.celulas {
                cell.reset(' ', cor);
            }
        } else {
            self.celulas.clear();
            self.celulas.resize(total, Celula::vazia(cor));
        }
    }

    fn escrever(
        &mut self,
        y: i64,
        x: i64,
        valor: &str,
        tinta: Tinta,
        limite: Option<i64>,
        link: Option<&str>,
    ) {
        if y < 0 || y >= self.h || x < 0 || x >= self.w - 1 {
            return;
        }
        let cabe = (self.w - x - 1).min(limite.unwrap_or(self.w)).max(0) as usize;
        let mut coluna = x;
        let inicio = (y * self.w) as usize;
        let mut usado = 0;
        let link_arc: Option<Arc<str>> = link.map(Arc::from);
        for c in valor.chars() {
            let celulas = largura(c);
            if usado + celulas > cabe {
                break;
            }
            usado += celulas;
            if celulas == 0 {
                if coluna > x {
                    let mut target = inicio + coluna as usize - 1;
                    if self.celulas[target].ch == '\0' && coluna > x + 1 {
                        target -= 1;
                    }
                    self.celulas[target].append_combining(c);
                }
                continue;
            }
            let idx = inicio + coluna as usize;
            if let Some(ref url) = link_arc {
                let cell = &mut self.celulas[idx];
                cell.ch = c;
                cell.tinta = tinta;
                if cell.extra.is_some() {
                    cell.extra = None;
                }
                cell.link = Some(Arc::clone(url));
                if celulas == 2 {
                    let trail = &mut self.celulas[idx + 1];
                    trail.ch = '\0';
                    trail.tinta = tinta;
                    if trail.extra.is_some() {
                        trail.extra = None;
                    }
                    trail.link = Some(Arc::clone(url));
                }
            } else {
                self.celulas[idx].reset(c, tinta);
                if celulas == 2 {
                    self.celulas[idx + 1].reset('\0', tinta);
                }
            }
            coluna += celulas as i64;
        }
    }

    pub fn texto(&mut self, y: i64, x: i64, valor: &str, tinta: Tinta, limite: Option<i64>) {
        self.escrever(y, x, valor, tinta, limite, None);
    }

    /// Writes text annotated with an OSC-8 clickable terminal hyperlink.
    pub fn link(
        &mut self,
        y: i64,
        x: i64,
        valor: &str,
        url: &str,
        tinta: Tinta,
        limite: Option<i64>,
    ) {
        self.escrever(y, x, valor, tinta, limite, Some(url));
    }

    pub fn t(&mut self, y: i64, x: i64, valor: &str, tinta: Tinta) {
        self.texto(y, x, valor, tinta, None);
    }

    pub fn preencher(&mut self, y: i64, x: i64, largura: i64, altura: i64, bg: u8) {
        if largura <= 0 || altura <= 0 || x < 0 || x >= self.w - 1 {
            return;
        }
        let max_cols = (self.w - x - 1).min(largura).max(0) as usize;
        let cor = tinta(FG).sobre(bg);
        for i in 0..altura {
            let row = y + i;
            if row < 0 || row >= self.h {
                continue;
            }
            let start = (row * self.w + x) as usize;
            for cell in &mut self.celulas[start..start + max_cols] {
                cell.reset(' ', cor);
            }
        }
    }

    fn set_char(&mut self, y: i64, x: i64, ch: char, tinta: Tinta) {
        if y < 0 || y >= self.h || x < 0 || x >= self.w - 1 {
            return;
        }
        let idx = (y * self.w + x) as usize;
        self.celulas[idx].reset(ch, tinta);
    }

    pub fn caixa(&mut self, y: i64, x: i64, largura: i64, altura: i64, ativa: bool, bg: u8) {
        self.preencher(y, x, largura, altura, bg);
        let cor = tinta(if ativa { ACCENT } else { LINE }).sobre(bg);
        let inner = (largura - 2).max(0);
        self.set_char(y, x, '╭', cor);
        self.set_char(y + altura - 1, x, '╰', cor);
        for dx in 0..inner {
            self.set_char(y, x + 1 + dx, '─', cor);
            self.set_char(y + altura - 1, x + 1 + dx, '─', cor);
        }
        self.set_char(y, x + 1 + inner, '╮', cor);
        self.set_char(y + altura - 1, x + 1 + inner, '╯', cor);
        for i in 1..altura - 1 {
            self.set_char(y + i, x, '│', cor);
            self.set_char(y + i, x + largura - 1, '│', cor);
        }
    }

    pub fn centro(&mut self, y: i64, x: i64, largura: i64, valor: &str, tinta: Tinta) {
        let valor = cortar(valor, largura.max(0) as usize);
        self.t(
            y,
            x + ((largura - colunas(&valor) as i64).div_euclid(2)).max(0),
            &valor,
            tinta,
        );
    }

    #[cfg(test)]
    pub fn linha(&self, y: i64) -> String {
        if y < 0 || y >= self.h {
            return String::new();
        }
        let inicio = (y * self.w) as usize;
        let mut out = String::with_capacity(self.w as usize);
        for c in &self.celulas[inicio..inicio + self.w as usize] {
            if c.ch != '\0' {
                out.push(c.ch);
                if let Some(extra) = &c.extra {
                    out.push_str(extra);
                }
            }
        }
        out
    }

    #[cfg(test)]
    pub fn tudo(&self) -> String {
        (0..self.h)
            .map(|y| self.linha(y))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[cfg(test)]
    pub fn links(&self) -> Vec<String> {
        let mut found = Vec::new();
        for c in &self.celulas {
            if let Some(url) = &c.link {
                let s = url.as_ref();
                if !found.iter().any(|u: &String| u == s) {
                    found.push(s.to_string());
                }
            }
        }
        found
    }
}

// ---------------------------------------------------------------- input

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Gesto {
    Apertou,
    Soltou,
    Arrastou,
    RodaCima,
    RodaBaixo,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tecla {
    Letra(char),
    Enter,
    Esc,
    Tab,
    BackTab,
    Apagar,
    Delete,
    Cima,
    Baixo,
    Esquerda,
    Direita,
    ShiftEsquerda,
    ShiftDireita,
    ShiftCima,
    ShiftBaixo,
    Inicio,
    Fim,
    PgCima,
    PgBaixo,
    Sair,
    Limpar,
    Rato { x: i64, y: i64, gesto: Gesto },
    Redimensionou,
}

fn traduzir(evento: Event) -> Option<Tecla> {
    match evento {
        Event::Resize(..) => Some(Tecla::Redimensionou),
        Event::Mouse(rato) => {
            let gesto = match rato.kind {
                MouseEventKind::Down(MouseButton::Left) => Gesto::Apertou,
                MouseEventKind::Up(MouseButton::Left) => Gesto::Soltou,
                MouseEventKind::Drag(MouseButton::Left) => Gesto::Arrastou,
                MouseEventKind::ScrollUp => Gesto::RodaCima,
                MouseEventKind::ScrollDown => Gesto::RodaBaixo,
                _ => return None,
            };
            Some(Tecla::Rato {
                x: rato.column as i64,
                y: rato.row as i64,
                gesto,
            })
        }
        Event::Key(tecla) if tecla.kind != KeyEventKind::Release => {
            let ctrl = tecla.modifiers.contains(KeyModifiers::CONTROL);
            let shift = tecla.modifiers.contains(KeyModifiers::SHIFT);
            Some(match tecla.code {
                KeyCode::Char(c) if ctrl => match c.to_ascii_lowercase() {
                    'q' | 'c' => Tecla::Sair,
                    'u' => Tecla::Limpar,
                    'a' => Tecla::Inicio,
                    'e' => Tecla::Fim,
                    'h' => Tecla::Apagar,
                    'j' | 'm' => Tecla::Enter,
                    'i' => Tecla::Tab,
                    _ => return None,
                },
                KeyCode::Char(c) => Tecla::Letra(c),
                KeyCode::Enter => Tecla::Enter,
                KeyCode::Esc => Tecla::Esc,
                KeyCode::Tab if shift => Tecla::BackTab,
                KeyCode::Tab => Tecla::Tab,
                KeyCode::BackTab => Tecla::BackTab,
                KeyCode::Backspace => Tecla::Apagar,
                KeyCode::Delete => Tecla::Delete,
                KeyCode::Up if shift => Tecla::ShiftCima,
                KeyCode::Down if shift => Tecla::ShiftBaixo,
                KeyCode::Left if shift => Tecla::ShiftEsquerda,
                KeyCode::Right if shift => Tecla::ShiftDireita,
                KeyCode::Up => Tecla::Cima,
                KeyCode::Down => Tecla::Baixo,
                KeyCode::Left => Tecla::Esquerda,
                KeyCode::Right => Tecla::Direita,
                KeyCode::Home => Tecla::Inicio,
                KeyCode::End => Tecla::Fim,
                KeyCode::PageUp => Tecla::PgCima,
                KeyCode::PageDown => Tecla::PgBaixo,
                _ => return None,
            })
        }
        _ => None,
    }
}

// ---------------------------------------------------------------- terminal

pub fn sinal() -> i32 {
    plataforma::received_signal()
}

const ENTRAR: &str = "\x1b[?1049h\x1b[?1000h\x1b[?1006h\x1b[?25l";
const SAIR: &str = "\x1b[?1002l\x1b[?1000l\x1b[?1006l\x1b[0m\x1b[?25h\x1b[?1049l";

fn restaurar() {
    let mut saida = std::io::stdout();
    let _ = saida.write_all(SAIR.as_bytes());
    let _ = saida.flush();
    let _ = crossterm::terminal::disable_raw_mode();
}

pub struct Terminal {
    anterior: Vec<Celula>,
    tamanho: (i64, i64),
    rico: bool,
    arrasto: bool,
    cursor: Option<(i64, i64)>,
}

impl Terminal {
    pub fn abrir() -> std::io::Result<Self> {
        crossterm::terminal::enable_raw_mode()?;
        let gancho = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restaurar();
            gancho(info);
        }));
        plataforma::install_signal_handlers();
        let mut saida = std::io::stdout();
        saida.write_all(ENTRAR.as_bytes())?;
        saida.flush()?;
        let termo = std::env::var("TERM").unwrap_or_default();
        let rico = cfg!(windows)
            || std::env::var_os("COLORTERM").is_some_and(|v| !v.is_empty())
            || [
                "256color",
                "kitty",
                "alacritty",
                "ghostty",
                "foot",
                "wezterm",
                "direct",
            ]
            .iter()
            .any(|marca| termo.contains(marca));
        Ok(Terminal {
            anterior: Vec::new(),
            tamanho: (0, 0),
            rico,
            arrasto: false,
            cursor: None,
        })
    }

    pub fn tamanho(&self) -> (i64, i64) {
        let (w, h) = crossterm::terminal::size().unwrap_or((80, 24));
        (h as i64, w as i64)
    }

    fn sgr(&self, saida: &mut String, t: Tinta) {
        use std::fmt::Write;
        let forte = if t.forte { ";1" } else { "" };
        if self.rico {
            let _ = write!(saida, "\x1b[0{forte};38;5;{};48;5;{}m", t.fg, t.bg);
        } else {
            let fg = if t.fg == ACCENT { 36 } else { 37 };
            let _ = write!(saida, "\x1b[0{forte};{fg};40m");
        }
    }

    pub fn mostrar(&mut self, quadro: &Quadro, cursor: Option<(i64, i64)>, arrasto: bool) {
        use std::fmt::Write as _;
        let mut saida = String::from("\x1b[?2026h");
        let inteiro =
            self.tamanho != (quadro.h, quadro.w) || self.anterior.len() != quadro.celulas.len();
        if inteiro {
            self.sgr(&mut saida, tinta(FG));
            saida.push_str("\x1b[2J");
        }
        let w = quadro.w as usize;
        let mut mudou = inteiro;
        for y in 0..quadro.h as usize {
            let linha = &quadro.celulas[y * w..(y + 1) * w];
            if !inteiro && self.anterior[y * w..(y + 1) * w] == *linha {
                continue;
            }
            mudou = true;
            let _ = write!(saida, "\x1b[{};1H", y + 1);
            let mut atual: Option<Tinta> = None;
            let mut link_atual: Option<&str> = None;
            for celula in &linha[..w.saturating_sub(1)] {
                if celula.ch == '\0' {
                    continue;
                }
                if link_atual != celula.link.as_deref() {
                    if link_atual.is_some() {
                        saida.push_str("\x1b]8;;\x1b\\");
                    }
                    if let Some(url) = celula.link.as_deref() {
                        let _ = write!(saida, "\x1b]8;;{url}\x1b\\");
                    }
                    link_atual = celula.link.as_deref();
                }
                if atual != Some(celula.tinta) {
                    self.sgr(&mut saida, celula.tinta);
                    atual = Some(celula.tinta);
                }
                saida.push(celula.ch);
                if let Some(extra) = &celula.extra {
                    saida.push_str(extra);
                }
            }
            if link_atual.is_some() {
                saida.push_str("\x1b]8;;\x1b\\");
            }
            self.sgr(&mut saida, tinta(FG));
            saida.push_str("\x1b[K");
        }
        if arrasto != self.arrasto {
            saida.push_str(if arrasto {
                "\x1b[?1002h"
            } else {
                "\x1b[?1002l\x1b[?1000h"
            });
            self.arrasto = arrasto;
            mudou = true;
        }
        if mudou || cursor != self.cursor {
            match cursor {
                Some((y, x)) => {
                    let _ = write!(saida, "\x1b[{};{}H\x1b[?25h", y + 1, x + 1);
                }
                None => saida.push_str("\x1b[?25l"),
            }
            mudou = true;
        }
        if !mudou {
            return;
        }
        saida.push_str("\x1b[?2026l");
        let mut terminal = std::io::stdout();
        let _ = terminal.write_all(saida.as_bytes());
        let _ = terminal.flush();
        self.anterior.clone_from(&quadro.celulas);
        self.tamanho = (quadro.h, quadro.w);
        self.cursor = cursor;
    }

    pub fn bipe(&self) {
        let mut terminal = std::io::stdout();
        let _ = terminal.write_all(b"\x07");
        let _ = terminal.flush();
    }

    pub fn ler(&mut self, prazo: f64) -> Option<Vec<Tecla>> {
        if plataforma::stdin_hangup() {
            return None;
        }
        let mut teclas = Vec::new();
        let mut espera = Duration::from_secs_f64(prazo);
        while teclas.len() < 64 && event::poll(espera).unwrap_or(false) {
            match event::read() {
                Ok(evento) => teclas.extend(traduzir(evento)),
                Err(_) => break,
            }
            espera = Duration::from_millis(1);
        }
        Some(teclas)
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        restaurar();
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn corte_respeita_acentos_e_caracteres_largos() {
        assert_eq!(cortar("ação", 3), "açã");
        assert_eq!(cortar("日本語", 5), "日本");
        assert_eq!(colunas("日本"), 4);
    }

    #[test]
    fn quadro_link_guarda_url_osc8_sem_quebrar_alinhamento() {
        let mut q = Quadro::novo(3, 30);
        q.link(
            1,
            2,
            "RamDog",
            "https://ramdog.symbiose.si/?ref=foco",
            tinta(ACCENT),
            Some(20),
        );
        assert!(q.linha(1).contains("RamDog"));
        assert_eq!(
            q.links(),
            vec!["https://ramdog.symbiose.si/?ref=foco"]
        );
    }

    #[test]
    fn combining_mark_e_variation_selector_apos_caractere_largo_ficam_na_celula_lider() {
        // CJK wide char ('か', width 2) + combining voiced mark ('\u{3099}', width 0)
        assert_eq!(largura('か'), 2);
        assert_eq!(largura('\u{3099}'), 0);
        // Wide emoji ('👍', width 2) + variation selector-16 ('\u{FE0F}', width 0)
        assert_eq!(largura('👍'), 2);
        assert_eq!(largura('\u{FE0F}'), 0);
        // Wide emoji + ZWJ ('\u{200D}', width 0) + wide emoji
        assert_eq!(largura('👨'), 2);
        assert_eq!(largura('\u{200D}'), 0);

        let mut q = Quadro::novo(4, 30);
        q.t(0, 2, "か\u{3099}!", tinta(FG));
        let row0 = q.linha(0);
        assert!(row0.contains("か\u{3099}!"), "linha 0: {row0:?}");
        // Combining mark must sit on the leading cell (col 2), not the trailing '\0' cell (col 3).
        assert_eq!(q.celulas[2].ch, 'か');
        assert_eq!(q.celulas[2].extra.as_deref(), Some("\u{3099}"));
        assert_eq!(q.celulas[3].ch, '\0');
        assert_eq!(q.celulas[3].extra, None);

        q.t(1, 0, "👍\u{FE0F} 👨\u{200D}💻", tinta(FG));
        let row1 = q.linha(1);
        assert!(row1.contains("👍\u{FE0F}"), "linha 1: {row1:?}");
        assert!(row1.contains("👨\u{200D}💻"), "linha 1: {row1:?}");

        // OSC-8 hyperlink path preserves combining marks on wide leading cells too.
        q.link(
            2,
            1,
            "👍\u{FE0F}ok",
            "https://foco.symbiose.si/",
            tinta(ACCENT),
            Some(12),
        );
        assert!(q.linha(2).contains("👍\u{FE0F}ok"));

        // Narrow base + combining mark and leading combining mark stay safe.
        q.t(3, 1, "\u{0301}e\u{0301}", tinta(FG));
        assert!(q.linha(3).contains("e\u{0301}"));
        assert_eq!(q.celulas[(3 * q.w) as usize].extra, None);
    }
}
