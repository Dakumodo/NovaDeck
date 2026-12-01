//! Sección Ecualizador (distribución A, Jose 2026-12-01): a la izquierda la lista de los
//! 19 presets del DAC; a la derecha la curva CUSTOM de 10 bandas. El DAC da siempre la
//! curva CUSTOM (doc 02 §4.11); con un preset con nombre se ve atenuada y tocarla pasa a
//! CUSTOM. Sin textos de ayuda.
//!
//! Cada cambio sale como [`MixCmd::Device`] y se aplica al momento en la copia local.

#![forbid(unsafe_code)]

use protocol::Setting;
use protocol::values::{EQ_PRESET_NAMES, EqPreset};

use crate::geom::Rect;
use crate::mezcla::{DeviceSettings, MINIMUM, MixCmd, MixState};
use crate::sidebar::SidebarLayout;
use crate::theme::{ACCENT, DIM, RAISED, SURFACE, TEXT, TEXT_2, soft};
use crate::{Align, Canvas, Font, Key, View};

/// Lo que tiene el foco del teclado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    Presets,
    /// Banda 0–9 de la curva.
    Band(usize),
    Flat,
}

// --- Distribución ------------------------------------------------------------------

const GAP: f32 = 12.0;
const CARD_PAD: f32 = 14.0;
const TITLE_H: f32 = 22.0;
/// Ancho fijo de la lista de presets.
const LIST_W: f32 = 200.0;
/// Alto máximo de una fila de la lista (lo que sobre queda debajo).
const ROW_MAX_H: f32 = 30.0;
const BLOCK_MAX_W: f32 = 1100.0;
const BLOCK_MAX_H: f32 = 640.0;
/// Etiquetas de dB a la izquierda de la cuadrícula y de frecuencia debajo.
const DB_LABEL_W: f32 = 34.0;
const FREQ_LABEL_H: f32 = 22.0;
/// Margen para que los puntos de los extremos no se corten.
const POINT_ROOM: f32 = 10.0;
const FLAT_W: f32 = 64.0;
const FLAT_H: f32 = 26.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Layout {
    list: Rect,
    rows: [Rect; 19],
    curve: Rect,
    /// Cuadrícula de la curva: x = bandas 1–10, y = +10 dB arriba, −10 dB abajo.
    plot: Rect,
    flat: Rect,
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
        let block = Rect::new(
            avail.x + (avail.w - bw) / 2.0,
            avail.y + (avail.h - bh) / 2.0,
            bw,
            bh,
        );
        let list = Rect::new(block.x, block.y, LIST_W, block.h);
        let rows_top = list.y + CARD_PAD + TITLE_H + 6.0;
        let row_h = ((list.bottom() - CARD_PAD - rows_top) / 19.0).min(ROW_MAX_H);
        let rows = std::array::from_fn(|i| {
            Rect::new(
                list.x + 6.0,
                rows_top + i as f32 * row_h,
                list.w - 12.0,
                row_h,
            )
        });
        let curve = Rect::new(
            list.right() + GAP,
            block.y,
            block.right() - list.right() - GAP,
            block.h,
        );
        let flat = Rect::new(
            curve.right() - CARD_PAD - FLAT_W,
            curve.y + CARD_PAD - 4.0,
            FLAT_W,
            FLAT_H,
        );
        let top = flat.bottom() + POINT_ROOM + 6.0;
        let plot = Rect::new(
            curve.x + CARD_PAD + DB_LABEL_W + POINT_ROOM,
            top,
            curve.w - 2.0 * CARD_PAD - DB_LABEL_W - 2.0 * POINT_ROOM,
            curve.bottom() - CARD_PAD - FREQ_LABEL_H - POINT_ROOM - top,
        );
        Self {
            list,
            rows,
            curve,
            plot,
            flat,
        }
    }

    fn row_at(&self, x: f32, y: f32) -> Option<usize> {
        self.rows.iter().position(|r| r.contains(x, y))
    }
}

/// `s` recortado con "…" para que quepa en `w` DIPs.
fn fit(c: &Canvas<'_>, s: &str, w: f32, font: Font) -> String {
    if c.text_width(s, font) <= w {
        return s.to_string();
    }
    let mut t = s.to_string();
    while !t.is_empty() {
        t.pop();
        let cand = format!("{}…", t.trim_end());
        if c.text_width(&cand, font) <= w {
            return cand;
        }
    }
    "…".to_string()
}

// --- Sección -----------------------------------------------------------------------

pub struct Ecualizador {
    state: MixState,
    layout: Layout,
    focus: Focus,
    show_focus: bool,
    /// Fila de la lista bajo el ratón.
    hover: Option<usize>,
    cmds: Vec<MixCmd>,
}

impl Ecualizador {
    pub fn new(state: MixState) -> Self {
        Self {
            state,
            layout: Layout::new(MINIMUM.0, MINIMUM.1),
            focus: Focus::Presets,
            show_focus: false,
            hover: None,
            cmds: Vec::new(),
        }
    }

    /// Estado nuevo desde fuera. Devuelve si cambia lo que se ve.
    pub fn set_state(&mut self, new: MixState) -> bool {
        if new == self.state {
            return false;
        }
        self.state = new;
        true
    }

    pub fn take_commands(&mut self) -> Vec<MixCmd> {
        std::mem::take(&mut self.cmds)
    }

    fn device(&self) -> Option<DeviceSettings> {
        self.state.device
    }

    /// Elige el preset `p`: copia local y orden. Devuelve si cambió.
    fn set_preset(&mut self, p: EqPreset) -> bool {
        let Some(d) = &mut self.state.device else {
            return false;
        };
        let s = Setting::EqPreset(p);
        if !d.apply(s) {
            return false;
        }
        self.cmds.push(MixCmd::Device(s));
        true
    }

    /// Preset anterior o siguiente, sin dar la vuelta.
    fn step_preset(&mut self, delta: i32) -> bool {
        let Some(d) = self.device() else { return false };
        let v = i32::from(d.eq_preset.get()) + delta;
        (0..19).contains(&v) && self.set_preset(EqPreset::clamped(v as u8))
    }

    fn tab(&mut self, back: bool) {
        let order = [Focus::Presets, Focus::Band(0), Focus::Flat];
        let i = match self.focus {
            Focus::Presets => 0,
            Focus::Band(_) => 1,
            Focus::Flat => 2,
        };
        self.focus = order[if back { (i + 2) % 3 } else { (i + 1) % 3 }];
    }
}

impl View for Ecualizador {
    fn title(&self) -> &str {
        "NovaDeck"
    }

    fn size(&self) -> (f32, f32) {
        MINIMUM
    }

    fn resize(&mut self, width: f32, height: f32) {
        self.layout = Layout::new(width, height);
    }

    fn paint(&mut self, c: &Canvas<'_>, _width: f32, _height: f32) {
        let l = self.layout;
        let d = self.device();
        let on = d.is_some();
        let preset = d.map(|d| d.eq_preset);

        // Lista de presets.
        c.fill(l.list, 16.0, SURFACE);
        c.text(
            "Preset",
            Rect::new(
                l.list.x + CARD_PAD,
                l.list.y + CARD_PAD - 2.0,
                l.list.w - 2.0 * CARD_PAD,
                20.0,
            ),
            Font::Label,
            if on { TEXT } else { DIM },
            Align::Left,
        );
        for (i, (&r, name)) in l.rows.iter().zip(EQ_PRESET_NAMES).enumerate() {
            let active = preset.is_some_and(|p| usize::from(p.get()) == i);
            if active {
                c.fill(r, 8.0, soft(ACCENT));
            } else if on && self.hover == Some(i) {
                c.fill(r, 8.0, RAISED);
            }
            let font = if active { Font::SmallBold } else { Font::Small };
            let color = match (on, active) {
                (false, _) => DIM,
                (true, true) => TEXT,
                (true, false) => TEXT_2,
            };
            let text_r = Rect::new(r.x + 8.0, r.y, r.w - 16.0, r.h);
            c.text(
                &fit(c, name, text_r.w, font),
                text_r,
                font,
                color,
                Align::Left,
            );
        }

        // Curva.
        c.fill(l.curve, 16.0, SURFACE);
        let custom = preset == Some(EqPreset::CUSTOM);
        c.text(
            EqPreset::CUSTOM.name(),
            Rect::new(
                l.curve.x + CARD_PAD,
                l.curve.y + CARD_PAD - 2.0,
                l.flat.x - l.curve.x - 2.0 * CARD_PAD,
                20.0,
            ),
            Font::Label,
            if custom { TEXT } else { DIM },
            Align::Left,
        );

        // Anillo de foco (teclado).
        if self.show_focus
            && self.focus == Focus::Presets
            && let Some(p) = preset
        {
            let r = l.rows[usize::from(p.get())].inset(-2.0);
            c.stroke(r, 10.0, 2.0, ACCENT);
        }
    }

    fn mouse_down(&mut self, x: f32, y: f32) -> bool {
        self.show_focus = false;
        if self.device().is_none() {
            return false;
        }
        if let Some(i) = self.layout.row_at(x, y) {
            self.focus = Focus::Presets;
            self.set_preset(EqPreset::clamped(i as u8));
            return true;
        }
        false
    }

    fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        let hover = self.layout.row_at(x, y).filter(|_| self.device().is_some());
        if hover == self.hover {
            return false;
        }
        self.hover = hover;
        true
    }

    fn mouse_leave(&mut self) -> bool {
        self.hover.take().is_some()
    }

    fn cancel(&mut self) {
        self.hover = None;
    }

    fn key(&mut self, key: Key, shift: bool) -> bool {
        let reveal = !self.show_focus;
        self.show_focus = true;
        if key == Key::Tab {
            self.tab(shift);
            return true;
        }
        if self.device().is_none() {
            return reveal;
        }
        let done = match (self.focus, key) {
            (Focus::Presets, Key::Up) => self.step_preset(-1),
            (Focus::Presets, Key::Down) => self.step_preset(1),
            _ => false,
        };
        done || reveal
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mezcla::{DacLink, PREFERRED};
    use crate::sidebar::SidebarLayout;
    use protocol::values::HeadphoneVolume;

    fn conectado() -> MixState {
        MixState {
            dac: DacLink::Connected,
            master: Some(HeadphoneVolume::clamped(28)),
            device: Some(crate::auriculares::tests_device()),
            ..MixState::default()
        }
    }

    fn con_preset(n: u8) -> MixState {
        let mut st = conectado();
        st.device.as_mut().unwrap().eq_preset = EqPreset::clamped(n);
        st
    }

    fn seccion(state: MixState) -> Ecualizador {
        let mut e = Ecualizador::new(state);
        e.resize(PREFERRED.0, PREFERRED.1);
        e
    }

    fn solapan(a: Rect, b: Rect) -> bool {
        a.x < b.right() - 0.01
            && b.x < a.right() - 0.01
            && a.y < b.bottom() - 0.01
            && b.y < a.bottom() - 0.01
    }

    fn dentro(outer: Rect, r: Rect) -> bool {
        outer.contains(r.x, r.y) && outer.contains(r.right() - 0.01, r.bottom() - 0.01)
    }

    #[test]
    fn todo_cabe_a_cualquier_tamano_y_las_19_filas_se_leen() {
        for (w, h) in [MINIMUM, PREFERRED, (2560.0, 1380.0)] {
            let l = Layout::new(w, h);
            let area = SidebarLayout::new(w, h).content();
            for r in [l.list, l.curve] {
                assert!(dentro(area, r), "{w}x{h}: {r:?}");
            }
            assert!(!solapan(l.list, l.curve));
            assert!(l.rows.iter().all(|&r| dentro(l.list, r)), "{w}x{h}");
            assert!(l.rows.iter().all(|r| r.h >= 20.0), "{w}x{h}");
            for pair in l.rows.windows(2) {
                assert!(!solapan(pair[0], pair[1]));
            }
            assert!(dentro(l.curve, l.plot), "{w}x{h}");
            assert!(dentro(l.curve, l.flat), "{w}x{h}");
            assert!(!solapan(l.flat, l.plot));
            assert!(l.plot.h >= 200.0, "{w}x{h}: {}", l.plot.h);
            assert!(l.plot.w >= 200.0, "{w}x{h}: {}", l.plot.w);
        }
    }

    #[test]
    fn clic_en_un_preset_lo_pide_y_se_ve_al_momento() {
        let mut e = seccion(conectado());
        let r = e.layout.rows[1];
        e.mouse_down(r.center_x(), r.center_y());
        e.mouse_up(r.center_x(), r.center_y());
        assert_eq!(
            e.take_commands(),
            [MixCmd::Device(Setting::EqPreset(EqPreset::clamped(1)))]
        );
        assert_eq!(e.device().unwrap().eq_preset.get(), 1);
        e.mouse_down(r.center_x(), r.center_y()); // el mismo: nada
        assert!(e.take_commands().is_empty());
    }

    #[test]
    fn flechas_en_la_lista_sin_dar_la_vuelta() {
        let mut e = seccion(con_preset(0));
        e.key(Key::Up, false);
        assert!(e.take_commands().is_empty());
        e.key(Key::Down, false);
        assert_eq!(
            e.take_commands(),
            [MixCmd::Device(Setting::EqPreset(EqPreset::clamped(1)))]
        );
        let mut e = seccion(con_preset(18));
        e.key(Key::Down, false);
        assert!(e.take_commands().is_empty());
    }

    #[test]
    fn tab_recorre_lista_curva_y_plana() {
        let mut e = seccion(conectado());
        assert_eq!(e.focus, Focus::Presets);
        e.key(Key::Tab, false);
        assert_eq!(e.focus, Focus::Band(0));
        e.key(Key::Tab, false);
        assert_eq!(e.focus, Focus::Flat);
        e.key(Key::Tab, false);
        assert_eq!(e.focus, Focus::Presets);
        e.key(Key::Tab, true);
        assert_eq!(e.focus, Focus::Flat);
    }

    #[test]
    fn sin_base_no_responde() {
        let mut e = seccion(MixState::default());
        let r = e.layout.rows[3];
        e.mouse_down(r.center_x(), r.center_y());
        e.key(Key::Down, false);
        assert!(e.take_commands().is_empty());
    }

    #[test]
    fn los_nombres_son_los_del_dac() {
        assert_eq!(EQ_PRESET_NAMES.len(), 19);
        assert_eq!(EqPreset::CUSTOM.name(), "CUSTOM EQ");
    }
}
