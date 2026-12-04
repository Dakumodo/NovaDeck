//! Sección Perfiles (Jose, 2026-12-04): la lista de perfiles con el activo marcado.
//! Clic en un nombre lo carga. "Guardar perfil" crea uno nuevo con lo que suena ahora y
//! lo deja activo. Cada fila ofrece Renombrar y Borrar (con confirmación; el último
//! perfil no se borra). El perfil activo se guarda solo con cada cambio (opción A).
//! Sin textos de ayuda.
//!
//! El nombre se escribe en un campo propio ([`TextField`]): Enter acepta, Esc cancela.

#![forbid(unsafe_code)]

use crate::geom::Rect;
use crate::mezcla::{MINIMUM, MixCmd, MixState};
use crate::sidebar::SidebarLayout;
use crate::textfield::TextField;
use crate::theme::{
    ACCENT, BORDER, DIM, MUTED, ON_ACCENT, RAISED, SURFACE, TEXT, TEXT_2, TEXT_3, soft,
};
use crate::{Align, Canvas, Font, Key, View};

/// Largo máximo de un nombre (el mismo que acepta la configuración).
pub const MAX_NAME_CHARS: usize = 40;

// --- Distribución ------------------------------------------------------------------

const CARD_PAD: f32 = 14.0;
const HEADER_H: f32 = 34.0;
const BLOCK_MAX_W: f32 = 620.0;
const BLOCK_MAX_H: f32 = 640.0;
const ROW_H: f32 = 46.0;
const BTN_H: f32 = 28.0;
const SAVE_W: f32 = 128.0;
const RENAME_W: f32 = 92.0;
const DELETE_W: f32 = 72.0;
const ACCEPT_W: f32 = 84.0;
const CANCEL_W: f32 = 84.0;
const BTN_GAP: f32 = 8.0;
const AVATAR: f32 = 26.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Layout {
    card: Rect,
    title: Rect,
    save: Rect,
    /// Zona de las filas.
    list: Rect,
}

impl Layout {
    fn new(width: f32, height: f32) -> Self {
        let width = width.max(MINIMUM.0);
        let height = height.max(MINIMUM.1);
        let side = SidebarLayout::new(width, height);
        let content = side.content();
        let pad_x = if side.compact { 20.0 } else { 28.0 };
        let avail = Rect::new(
            content.x + pad_x,
            22.0,
            content.w - 2.0 * pad_x,
            height - 44.0,
        );
        let bw = avail.w.min(BLOCK_MAX_W);
        let bh = avail.h.min(BLOCK_MAX_H);
        // Centrado en los dos ejes, como el Ecualizador.
        let card = Rect::new(
            avail.x + (avail.w - bw) / 2.0,
            avail.y + (avail.h - bh) / 2.0,
            bw,
            bh,
        );
        let title = Rect::new(
            card.x + CARD_PAD,
            card.y + CARD_PAD,
            card.w - 2.0 * CARD_PAD - SAVE_W,
            HEADER_H,
        );
        let save = Rect::new(
            card.right() - CARD_PAD - SAVE_W,
            card.y + CARD_PAD + (HEADER_H - BTN_H) / 2.0,
            SAVE_W,
            BTN_H,
        );
        let top = title.bottom() + 8.0;
        let list = Rect::new(
            card.x + 6.0,
            top,
            card.w - 12.0,
            card.bottom() - CARD_PAD - top,
        );
        Self {
            card,
            title,
            save,
            list,
        }
    }

    /// Filas enteras que caben.
    fn capacity(&self) -> usize {
        ((self.list.h / ROW_H).floor() as usize).max(1)
    }

    /// Fila visible `k` (0 = la de arriba).
    fn row(&self, k: usize) -> Rect {
        Rect::new(
            self.list.x,
            self.list.y + k as f32 * ROW_H,
            self.list.w,
            ROW_H - 4.0,
        )
    }
}

/// Dos botones a la derecha de la fila `r`: `(izquierdo, derecho)`.
fn row_buttons(r: Rect, left_w: f32, right_w: f32) -> (Rect, Rect) {
    let y = r.center_y() - BTN_H / 2.0;
    let right = Rect::new(r.right() - 8.0 - right_w, y, right_w, BTN_H);
    let left = Rect::new(right.x - BTN_GAP - left_w, y, left_w, BTN_H);
    (left, right)
}

/// Lo que hay en la fila mientras se edita o confirma.
#[derive(Clone, Debug, PartialEq)]
enum Mode {
    Normal,
    /// Nombre para un perfil nuevo (fila extra al final).
    New(TextField),
    Rename(usize, TextField),
    ConfirmDelete(usize),
}

/// Lo que hay bajo el ratón.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Save,
    Row(usize),
    Rename(usize),
    Delete(usize),
    /// Aceptar (Guardar o Borrar) en la fila que se edita o confirma.
    Accept,
    Cancel,
    /// Dentro del campo de texto.
    Field,
}

/// Lo que tiene el foco del teclado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    List,
    Save,
}

pub struct Perfiles {
    state: MixState,
    layout: Layout,
    mode: Mode,
    /// Fila con el foco del teclado.
    sel: usize,
    /// Primera fila visible (si no caben todas).
    scroll: usize,
    focus: Focus,
    show_focus: bool,
    hover: Option<Hit>,
    cmds: Vec<MixCmd>,
}

impl Perfiles {
    pub fn new(state: MixState) -> Self {
        let sel = active_index(&state);
        Self {
            state,
            layout: Layout::new(MINIMUM.0, MINIMUM.1),
            mode: Mode::Normal,
            sel,
            scroll: 0,
            focus: Focus::List,
            show_focus: false,
            hover: None,
            cmds: Vec::new(),
        }
    }

    pub fn set_state(&mut self, new: MixState) -> bool {
        if new == self.state {
            return false;
        }
        let n = new.profiles.len();
        if new.profiles != self.state.profiles {
            // La lista cambió por fuera: lo que se editaba puede no existir ya.
            match self.mode {
                Mode::Rename(i, _) | Mode::ConfirmDelete(i) if i >= n => self.mode = Mode::Normal,
                _ => {}
            }
            self.sel = active_index(&new);
        }
        self.sel = self.sel.min(n.saturating_sub(1));
        self.state = new;
        self.clamp_scroll();
        true
    }

    pub fn take_commands(&mut self) -> Vec<MixCmd> {
        std::mem::take(&mut self.cmds)
    }

    #[cfg(test)]
    pub(crate) fn save_rect(&self) -> Rect {
        self.layout.save
    }

    fn names(&self) -> &[String] {
        &self.state.profiles
    }

    /// Filas que se dibujan: los perfiles más la del nombre nuevo.
    fn rows(&self) -> usize {
        self.names().len() + usize::from(matches!(self.mode, Mode::New(_)))
    }

    fn clamp_scroll(&mut self) {
        let max = self.rows().saturating_sub(self.layout.capacity());
        self.scroll = self.scroll.min(max);
    }

    /// Desplaza lo justo para que la fila `i` se vea.
    fn reveal(&mut self, i: usize) {
        let cap = self.layout.capacity();
        if i < self.scroll {
            self.scroll = i;
        } else if i >= self.scroll + cap {
            self.scroll = i + 1 - cap;
        }
        self.clamp_scroll();
    }

    /// Rectángulo de la fila `i` (índice absoluto), si se ve.
    fn row_rect(&self, i: usize) -> Option<Rect> {
        (i >= self.scroll && i < self.scroll + self.layout.capacity() && i < self.rows())
            .then(|| self.layout.row(i - self.scroll))
    }

    /// Fila que se edita o confirma (índice absoluto).
    fn editing_row(&self) -> Option<usize> {
        match self.mode {
            Mode::Normal => None,
            Mode::New(_) => Some(self.names().len()),
            Mode::Rename(i, _) | Mode::ConfirmDelete(i) => Some(i),
        }
    }

    /// Por qué no se puede aceptar el nombre escrito: `Some("")` si está vacío (sin
    /// aviso), `Some(aviso)` si ya existe.
    fn name_problem(&self) -> Option<&'static str> {
        let (f, own) = match &self.mode {
            Mode::New(f) => (f, None),
            Mode::Rename(i, f) => (f, Some(*i)),
            _ => return None,
        };
        let name = f.text().trim();
        if name.is_empty() {
            return Some("");
        }
        let taken = self
            .names()
            .iter()
            .enumerate()
            .any(|(j, n)| n == name && Some(j) != own);
        taken.then_some("Ya existe")
    }

    fn start_new(&mut self) {
        self.mode = Mode::New(TextField::new("", MAX_NAME_CHARS));
        self.reveal(self.names().len());
    }

    fn start_rename(&mut self, i: usize) {
        if let Some(name) = self.names().get(i) {
            self.mode = Mode::Rename(i, TextField::new(name, MAX_NAME_CHARS));
            self.sel = i;
            self.reveal(i);
        }
    }

    fn ask_delete(&mut self, i: usize) {
        if self.names().len() > 1 && i < self.names().len() {
            self.mode = Mode::ConfirmDelete(i);
            self.sel = i;
            self.reveal(i);
        }
    }

    fn load(&mut self, i: usize) {
        self.sel = i;
        if let Some(name) = self.names().get(i)
            && *name != self.state.profile
        {
            self.cmds.push(MixCmd::LoadProfile(name.clone()));
        }
    }

    /// Enter o el botón de aceptar. Devuelve si cambió algo.
    fn accept(&mut self) -> bool {
        if self.name_problem().is_some() {
            return false;
        }
        match std::mem::replace(&mut self.mode, Mode::Normal) {
            Mode::Normal => return false,
            Mode::New(f) => {
                self.cmds
                    .push(MixCmd::SaveProfile(f.text().trim().to_string()));
                self.sel = self.names().len(); // el nuevo, al final
            }
            Mode::Rename(i, f) => {
                let new = f.text().trim().to_string();
                if let Some(old) = self.names().get(i)
                    && *old != new
                {
                    self.cmds.push(MixCmd::RenameProfile {
                        old: old.clone(),
                        new,
                    });
                }
            }
            Mode::ConfirmDelete(i) => {
                if let Some(name) = self.names().get(i) {
                    self.cmds.push(MixCmd::DeleteProfile(name.clone()));
                }
            }
        }
        true
    }

    fn cancel_mode(&mut self) -> bool {
        let was = self.mode != Mode::Normal;
        self.mode = Mode::Normal;
        self.clamp_scroll();
        was
    }

    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        let l = &self.layout;
        if l.save.contains(x, y) {
            return Some(Hit::Save);
        }
        if let Some(i) = self.editing_row() {
            let r = self.row_rect(i)?;
            if !r.contains(x, y) {
                return None;
            }
            let (accept, cancel) = row_buttons(r, ACCEPT_W, CANCEL_W);
            return Some(if accept.contains(x, y) {
                Hit::Accept
            } else if cancel.contains(x, y) {
                Hit::Cancel
            } else {
                Hit::Field
            });
        }
        let k = ((y - l.list.y) / ROW_H).floor();
        if !l.list.contains(x, y) || k < 0.0 {
            return None;
        }
        let i = self.scroll + k as usize;
        let r = self.row_rect(i)?;
        if !r.contains(x, y) {
            return None;
        }
        let (rename, delete) = row_buttons(r, RENAME_W, DELETE_W);
        Some(if rename.contains(x, y) {
            Hit::Rename(i)
        } else if delete.contains(x, y) && self.names().len() > 1 {
            Hit::Delete(i)
        } else {
            Hit::Row(i)
        })
    }

    // --- Dibujo ---

    fn button(&self, c: &Canvas<'_>, r: Rect, label: &str, hit: Hit, primary: bool) {
        let hover = self.hover == Some(hit);
        let (bg, fg) = match (primary, hover) {
            (true, false) => (ACCENT, ON_ACCENT),
            (true, true) => (ACCENT.with_alpha(0.85), ON_ACCENT),
            (false, false) => (RAISED, TEXT_2),
            (false, true) => (BORDER, TEXT),
        };
        c.fill(r, 8.0, bg);
        c.text(label, r, Font::Small, fg, Align::Center);
    }

    fn avatar(c: &Canvas<'_>, r: Rect, name: &str, active: bool) -> f32 {
        let a = Rect::centered(r.x + 10.0 + AVATAR / 2.0, r.center_y(), AVATAR, AVATAR);
        let tone = if active { ACCENT } else { TEXT_3 };
        c.fill(a, AVATAR / 2.0, soft(tone));
        let initial: String = name.chars().take(1).collect::<String>().to_uppercase();
        c.text(&initial, a, Font::SmallBold, tone, Align::Center);
        a.right() + 10.0
    }

    fn paint_field(&self, c: &Canvas<'_>, r: Rect, f: &TextField) {
        let problem = self.name_problem();
        let warn = matches!(problem, Some(p) if !p.is_empty());
        c.fill(r, 8.0, RAISED);
        c.stroke(r, 8.0, 1.5, if warn { MUTED } else { ACCENT });
        let mut inner = Rect::new(r.x + 10.0, r.y, r.w - 20.0, r.h);
        if let Some(p) = problem.filter(|p| !p.is_empty()) {
            let w = c.text_width(p, Font::Small) + 4.0;
            c.text(
                p,
                Rect::new(inner.right() - w, r.y, w, r.h),
                Font::Small,
                MUTED,
                Align::Right,
            );
            inner.w -= w + 8.0;
        }
        // Si no cabe, se muestra el tramo que acaba en el cursor.
        let text = f.text();
        let before = f.before_caret();
        let mut start = 0;
        while start < before.len() && c.text_width(&before[start..], Font::Body) > inner.w {
            start += before[start..].chars().next().map_or(1, char::len_utf8);
        }
        let shown = &text[start..];
        c.text(shown, inner, Font::Body, TEXT, Align::Left);
        let caret_x = inner.x + c.text_width(&before[start..], Font::Body);
        c.fill(
            Rect::new(caret_x.min(inner.right()), r.center_y() - 9.0, 1.5, 18.0),
            0.0,
            TEXT,
        );
    }
}

fn active_index(s: &MixState) -> usize {
    s.profiles.iter().position(|n| *n == s.profile).unwrap_or(0)
}

impl View for Perfiles {
    fn title(&self) -> &str {
        "NovaDeck"
    }

    fn size(&self) -> (f32, f32) {
        MINIMUM
    }

    fn resize(&mut self, width: f32, height: f32) {
        self.layout = Layout::new(width, height);
        self.clamp_scroll();
    }

    fn paint(&mut self, c: &Canvas<'_>, _width: f32, _height: f32) {
        let l = self.layout;
        c.fill(l.card, 16.0, SURFACE);
        c.text("Perfiles", l.title, Font::Label, TEXT, Align::Left);
        self.button(c, l.save, "Guardar perfil", Hit::Save, true);
        if self.show_focus && self.focus == Focus::Save {
            c.stroke(l.save.inset(-3.0), 10.0, 2.0, ACCENT);
        }

        for i in self.scroll..self.rows() {
            let Some(r) = self.row_rect(i) else { break };
            let editing = self.editing_row() == Some(i);
            let name = self.names().get(i).map_or("", String::as_str);
            let active = name == self.state.profile && i < self.names().len();
            let hovered = matches!(
                self.hover,
                Some(Hit::Row(j) | Hit::Rename(j) | Hit::Delete(j)) if j == i
            );
            if active {
                c.fill(r, 10.0, soft(ACCENT));
            } else if hovered || editing {
                c.fill(r, 10.0, RAISED);
            }

            match &self.mode {
                Mode::New(f) | Mode::Rename(_, f) if editing => {
                    let (accept, cancel) = row_buttons(r, ACCEPT_W, CANCEL_W);
                    let x = Self::avatar(c, r, f.text(), active);
                    let field = Rect::new(x, r.y + 6.0, accept.x - BTN_GAP - x, r.h - 12.0);
                    self.paint_field(c, field, f);
                    self.button(c, accept, "Guardar", Hit::Accept, true);
                    self.button(c, cancel, "Cancelar", Hit::Cancel, false);
                }
                Mode::ConfirmDelete(_) if editing => {
                    let (accept, cancel) = row_buttons(r, ACCEPT_W, CANCEL_W);
                    let x = Self::avatar(c, r, name, active);
                    c.text(
                        &format!("¿Borrar «{name}»?"),
                        Rect::new(x, r.y, accept.x - BTN_GAP - x, r.h),
                        Font::Label,
                        MUTED,
                        Align::Left,
                    );
                    let hover = self.hover == Some(Hit::Accept);
                    c.fill(
                        accept,
                        8.0,
                        MUTED.with_alpha(if hover { 0.30 } else { 0.18 }),
                    );
                    c.text("Borrar", accept, Font::Small, MUTED, Align::Center);
                    self.button(c, cancel, "Cancelar", Hit::Cancel, false);
                }
                _ => {
                    let x = Self::avatar(c, r, name, active);
                    let focused = self.show_focus && self.focus == Focus::List && self.sel == i;
                    let show_btns = self.mode == Mode::Normal && (hovered || focused);
                    let (rename, delete) = row_buttons(r, RENAME_W, DELETE_W);
                    let text_right = if show_btns {
                        rename.x - BTN_GAP
                    } else {
                        r.right() - 8.0
                    };
                    let (font, color) = if active {
                        (Font::Label, TEXT)
                    } else {
                        (
                            Font::Body,
                            if self.mode == Mode::Normal {
                                TEXT_2
                            } else {
                                DIM
                            },
                        )
                    };
                    c.text(
                        name,
                        Rect::new(x, r.y, text_right - x, r.h),
                        font,
                        color,
                        Align::Left,
                    );
                    if show_btns {
                        self.button(c, rename, "Renombrar", Hit::Rename(i), false);
                        if self.names().len() > 1 {
                            self.button(c, delete, "Borrar", Hit::Delete(i), false);
                        }
                    }
                    if focused {
                        c.stroke(r.inset(-2.0), 12.0, 2.0, ACCENT);
                    }
                }
            }
        }
    }

    fn mouse_down(&mut self, x: f32, y: f32) -> bool {
        self.show_focus = false;
        let hit = self.hit(x, y);
        if self.mode != Mode::Normal {
            return match hit {
                Some(Hit::Accept) => self.accept(),
                Some(Hit::Field) => false,
                Some(Hit::Save) => {
                    self.start_new();
                    true
                }
                // Cancelar o clic fuera de la fila.
                _ => self.cancel_mode(),
            };
        }
        match hit {
            Some(Hit::Save) => {
                self.focus = Focus::Save;
                self.start_new();
            }
            Some(Hit::Row(i)) => {
                self.focus = Focus::List;
                self.load(i);
            }
            Some(Hit::Rename(i)) => {
                self.focus = Focus::List;
                self.start_rename(i);
            }
            Some(Hit::Delete(i)) => {
                self.focus = Focus::List;
                self.ask_delete(i);
            }
            _ => return false,
        }
        true
    }

    fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        let hit = self.hit(x, y);
        if hit == self.hover {
            return false;
        }
        self.hover = hit;
        true
    }

    fn mouse_leave(&mut self) -> bool {
        self.hover.take().is_some()
    }

    fn cancel(&mut self) {
        self.mode = Mode::Normal;
        self.hover = None;
        self.clamp_scroll();
    }

    fn wheel(&mut self, x: f32, y: f32, notches: i32) -> bool {
        if !self.layout.list.contains(x, y) {
            return false;
        }
        let before = self.scroll;
        self.scroll = if notches > 0 {
            self.scroll.saturating_sub(notches as usize)
        } else {
            self.scroll + notches.unsigned_abs() as usize
        };
        self.clamp_scroll();
        let changed = self.scroll != before;
        if changed {
            self.hover = self.hit(x, y);
        }
        changed
    }

    fn key(&mut self, key: Key, shift: bool) -> bool {
        let reveal = !self.show_focus;
        self.show_focus = true;
        // Editando un nombre: el campo se queda con las teclas.
        if let Mode::New(f) | Mode::Rename(_, f) = &mut self.mode {
            return match key {
                Key::Enter => self.accept(),
                Key::Escape => self.cancel_mode(),
                k => f.key(k) || reveal,
            };
        }
        if let Mode::ConfirmDelete(_) = self.mode {
            return match key {
                Key::Enter => self.accept(),
                Key::Escape => self.cancel_mode(),
                _ => reveal,
            };
        }
        let n = self.names().len();
        let done = match (self.focus, key) {
            (_, Key::Tab) => {
                self.focus = match (self.focus, shift) {
                    (Focus::List, _) => Focus::Save,
                    (Focus::Save, _) => Focus::List,
                };
                true
            }
            (Focus::Save, Key::Enter | Key::Space) => {
                self.start_new();
                true
            }
            (Focus::List, Key::Up) if self.sel > 0 => {
                self.sel -= 1;
                self.reveal(self.sel);
                true
            }
            (Focus::List, Key::Down) if self.sel + 1 < n => {
                self.sel += 1;
                self.reveal(self.sel);
                true
            }
            (Focus::List, Key::Home) if n > 0 => {
                self.sel = 0;
                self.reveal(0);
                true
            }
            (Focus::List, Key::End) if n > 0 => {
                self.sel = n - 1;
                self.reveal(self.sel);
                true
            }
            (Focus::List, Key::Enter | Key::Space) => {
                self.load(self.sel);
                true
            }
            (Focus::List, Key::Delete) => {
                self.ask_delete(self.sel);
                self.mode != Mode::Normal
            }
            _ => false,
        };
        done || reveal
    }

    fn text(&mut self, s: &str) -> bool {
        match &mut self.mode {
            Mode::New(f) | Mode::Rename(_, f) => f.insert(s),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mezcla::PREFERRED;

    fn estado(names: &[&str], activo: &str) -> MixState {
        MixState {
            profile: activo.into(),
            profiles: names.iter().map(|n| n.to_string()).collect(),
            ..MixState::default()
        }
    }

    fn seccion(names: &[&str], activo: &str) -> Perfiles {
        let mut p = Perfiles::new(estado(names, activo));
        p.resize(PREFERRED.0, PREFERRED.1);
        p
    }

    fn clic(p: &mut Perfiles, r: Rect) {
        p.mouse_move(r.center_x(), r.center_y());
        p.mouse_down(r.center_x(), r.center_y());
        p.mouse_up(r.center_x(), r.center_y());
    }

    fn fila(p: &Perfiles, i: usize) -> Rect {
        p.row_rect(i).unwrap()
    }

    fn escribir(p: &mut Perfiles, s: &str) {
        for ch in s.chars() {
            p.text(&ch.to_string());
        }
    }

    #[test]
    fn todo_cabe_a_cualquier_tamano() {
        for (w, h) in [MINIMUM, PREFERRED, (2560.0, 1380.0)] {
            let l = Layout::new(w, h);
            let area = SidebarLayout::new(w, h).content();
            assert!(area.contains(l.card.x, l.card.y), "{w}x{h}");
            assert!(area.contains(l.card.right() - 0.1, l.card.bottom() - 0.1));
            assert!(l.card.contains(l.save.x, l.save.y));
            assert!(l.capacity() >= 5, "{w}x{h}");
            let (rename, _) = row_buttons(l.row(0), RENAME_W, DELETE_W);
            assert!(
                rename.x - l.row(0).x > 150.0,
                "{w}x{h}: hueco para el nombre"
            );
        }
    }

    #[test]
    fn clic_en_un_nombre_lo_carga() {
        let mut p = seccion(&["Predeterminado", "Juego"], "Predeterminado");
        let r = fila(&p, 1);
        p.mouse_down(r.x + 60.0, r.center_y());
        assert_eq!(p.take_commands(), [MixCmd::LoadProfile("Juego".into())]);
        let r = fila(&p, 0);
        p.mouse_down(r.x + 60.0, r.center_y()); // el activo: nada
        assert!(p.take_commands().is_empty());
    }

    #[test]
    fn guardar_perfil_pide_nombre_y_lo_manda() {
        let mut p = seccion(&["Predeterminado"], "Predeterminado");
        let save = p.layout.save;
        clic(&mut p, save);
        assert!(matches!(p.mode, Mode::New(_)));
        p.key(Key::Enter, false); // vacío: no se acepta
        assert!(p.take_commands().is_empty());
        assert!(matches!(p.mode, Mode::New(_)));
        escribir(&mut p, " Noche");
        p.key(Key::Enter, false);
        assert_eq!(p.take_commands(), [MixCmd::SaveProfile("Noche".into())]);
        assert_eq!(p.mode, Mode::Normal);
    }

    #[test]
    fn un_nombre_repetido_no_se_acepta() {
        let mut p = seccion(&["Predeterminado", "Juego"], "Predeterminado");
        p.start_new();
        escribir(&mut p, "Juego");
        assert_eq!(p.name_problem(), Some("Ya existe"));
        let r = fila(&p, 2);
        let (accept, _) = row_buttons(r, ACCEPT_W, CANCEL_W);
        clic(&mut p, accept);
        assert!(p.take_commands().is_empty());
        p.key(Key::Backspace, false);
        assert_eq!(p.name_problem(), None);
    }

    #[test]
    fn esc_y_clic_fuera_cancelan() {
        let mut p = seccion(&["Predeterminado", "Juego"], "Predeterminado");
        p.start_new();
        escribir(&mut p, "x");
        p.key(Key::Escape, false);
        assert_eq!(p.mode, Mode::Normal);
        p.start_rename(1);
        let r = fila(&p, 0);
        p.mouse_down(r.x + 60.0, r.center_y());
        assert_eq!(p.mode, Mode::Normal);
        assert!(p.take_commands().is_empty()); // el clic solo cancela, no carga
    }

    #[test]
    fn renombrar_desde_la_fila() {
        let mut p = seccion(&["Predeterminado", "Juego"], "Predeterminado");
        let r = fila(&p, 1);
        let (rename, _) = row_buttons(r, RENAME_W, DELETE_W);
        clic(&mut p, rename);
        assert!(matches!(&p.mode, Mode::Rename(1, f) if f.text() == "Juego"));
        escribir(&mut p, " 2");
        p.key(Key::Enter, false);
        assert_eq!(
            p.take_commands(),
            [MixCmd::RenameProfile {
                old: "Juego".into(),
                new: "Juego 2".into()
            }]
        );
        // Sin cambios: no se manda nada.
        p.start_rename(1);
        p.key(Key::Enter, false);
        assert!(p.take_commands().is_empty());
    }

    #[test]
    fn borrar_pide_confirmacion() {
        let mut p = seccion(&["Predeterminado", "Juego"], "Predeterminado");
        let r = fila(&p, 1);
        let (_, delete) = row_buttons(r, RENAME_W, DELETE_W);
        clic(&mut p, delete);
        assert_eq!(p.mode, Mode::ConfirmDelete(1));
        assert!(p.take_commands().is_empty());
        let (accept, _) = row_buttons(r, ACCEPT_W, CANCEL_W);
        clic(&mut p, accept);
        assert_eq!(p.take_commands(), [MixCmd::DeleteProfile("Juego".into())]);
        // Con teclado: Supr y Esc.
        p.key(Key::Delete, false);
        assert!(matches!(p.mode, Mode::ConfirmDelete(_)));
        p.key(Key::Escape, false);
        assert!(p.take_commands().is_empty());
    }

    #[test]
    fn el_ultimo_perfil_no_se_puede_borrar() {
        let mut p = seccion(&["Predeterminado"], "Predeterminado");
        let r = fila(&p, 0);
        let (_, delete) = row_buttons(r, RENAME_W, DELETE_W);
        clic(&mut p, delete);
        assert_eq!(p.mode, Mode::Normal);
        p.key(Key::Delete, false);
        assert_eq!(p.mode, Mode::Normal);
    }

    #[test]
    fn teclado_en_la_lista() {
        let mut p = seccion(&["A", "B", "C"], "A");
        p.key(Key::Down, false);
        p.key(Key::Down, false);
        p.key(Key::Down, false); // tope
        p.key(Key::Enter, false);
        assert_eq!(p.take_commands(), [MixCmd::LoadProfile("C".into())]);
        p.key(Key::Tab, false);
        p.key(Key::Enter, false);
        assert!(matches!(p.mode, Mode::New(_)));
        // Mientras se escribe, las flechas mueven el cursor, no la lista.
        escribir(&mut p, "ab");
        p.key(Key::Left, false);
        assert!(matches!(&p.mode, Mode::New(f) if f.caret() == 1));
    }

    #[test]
    fn muchos_perfiles_se_desplazan_con_la_rueda() {
        let names: Vec<String> = (0..40).map(|i| format!("P{i}")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut p = seccion(&refs, "P0");
        let cap = p.layout.capacity();
        assert!(p.row_rect(cap).is_none());
        let l = p.layout.list;
        p.wheel(l.center_x(), l.center_y(), -3);
        assert_eq!(p.scroll, 3);
        p.wheel(l.center_x(), l.center_y(), -100);
        assert_eq!(p.scroll, 40 - cap);
        // El nombre nuevo aparece al final y se ve.
        p.scroll = 0;
        p.start_new();
        assert!(p.row_rect(40).is_some());
        // Bajar con el teclado lleva la vista con el foco.
        p.cancel_mode();
        p.scroll = 0;
        for _ in 0..cap + 2 {
            p.key(Key::Down, false);
        }
        assert!(p.row_rect(p.sel).is_some());
    }

    #[test]
    fn si_la_lista_cambia_por_fuera_no_queda_nada_colgado() {
        let mut p = seccion(&["A", "B", "C"], "A");
        p.ask_delete(2);
        p.set_state(estado(&["A", "B"], "A"));
        assert_eq!(p.mode, Mode::Normal);
        assert_eq!(p.sel, 0);
    }
}
