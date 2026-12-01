//! Sección Ecualizador (distribución A, Jose 2026-12-01): a la izquierda la lista de los
//! 19 presets del DAC; a la derecha la curva CUSTOM de 10 bandas. El DAC da siempre la
//! curva CUSTOM (doc 02 §4.11); con un preset con nombre se ve atenuada y tocarla pasa a
//! CUSTOM. Sin textos de ayuda.
//!
//! Cada cambio sale como [`MixCmd::Device`] y se aplica al momento en la copia local.
//! Al tocar la curva con un preset con nombre, primero sale la banda y después el preset
//! CUSTOM (doc 02 §4.10).

#![forbid(unsafe_code)]

use protocol::Setting;
use protocol::values::{EQ_PRESET_NAMES, EqBandIndex, EqLevel, EqPreset};

use crate::geom::Rect;
use crate::mezcla::{DeviceSettings, MINIMUM, MixCmd, MixState};
use crate::sidebar::SidebarLayout;
use crate::theme::{
    ACCENT, BORDER, DETENT, DIM, RAISED, SURFACE, TEXT, TEXT_2, TEXT_3, THUMB, TRACK, soft,
};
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
/// Lo que hay que mover el ratón para que un clic en la curva sea un arrastre.
const DRAG_THRESHOLD: f32 = 4.0;
/// Re Pág / Av Pág en la curva: 5 dB.
const BIG_STEP: i32 = 10;
const POINT_R: f32 = 6.0;
const POINT_R_ACTIVE: f32 = 8.0;

/// Etiquetas del eje de dB (de arriba abajo) y su nivel.
const DB_MARKS: [(&str, u8); 5] = [("+10", 40), ("+5", 30), ("0", 20), ("−5", 10), ("−10", 0)];
const FREQ_LABELS: [&str; 10] = [
    "31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k",
];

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

    /// Ancho de una columna de banda.
    fn col_w(&self) -> f32 {
        self.plot.w / 9.0
    }

    /// Centro del punto de la banda `band` (0–9) con nivel `level`.
    fn point(&self, band: usize, level: EqLevel) -> (f32, f32) {
        let x = self.plot.x + self.col_w() * band as f32;
        let y = self.plot.y + self.plot.h * (1.0 - f32::from(level.get()) / 40.0);
        (x, y)
    }

    /// Banda de la columna más cercana, si `(x, y)` cae en la curva.
    fn band_at(&self, x: f32, y: f32) -> Option<usize> {
        let half = self.col_w() / 2.0;
        let area = Rect::new(
            self.plot.x - half,
            self.plot.y - POINT_ROOM,
            self.plot.w + 2.0 * half,
            self.plot.h + 2.0 * POINT_ROOM,
        );
        area.contains(x, y)
            .then(|| ((x - self.plot.x) / self.col_w()).round().clamp(0.0, 9.0) as usize)
    }

    /// Nivel bajo la altura `y`, al escalón y con tope (también fuera de la curva).
    fn level_at(&self, y: f32) -> EqLevel {
        let v = (1.0 - (y - self.plot.y) / self.plot.h) * 40.0;
        EqLevel::clamped(v.round().clamp(0.0, 40.0) as u8)
    }
}

/// `"+2,5 dB"`, `"0,0 dB"`, `"−4,0 dB"`.
fn db_text(l: EqLevel) -> String {
    let db = l.db();
    let sign = if db > 0.0 {
        "+"
    } else if db < 0.0 {
        "−"
    } else {
        ""
    };
    format!("{sign}{:.1} dB", db.abs()).replace('.', ",")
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

/// Arrastre de un punto de la curva.
#[derive(Clone, Copy, Debug)]
struct Drag {
    band: usize,
    from: (f32, f32),
    /// Ya pasó el umbral: el punto sigue al ratón.
    moving: bool,
}

// --- Sección -----------------------------------------------------------------------

pub struct Ecualizador {
    state: MixState,
    layout: Layout,
    focus: Focus,
    /// Última banda con foco: Tab vuelve a ella.
    last_band: usize,
    show_focus: bool,
    /// Fila de la lista bajo el ratón.
    hover: Option<usize>,
    hover_flat: bool,
    drag: Option<Drag>,
    cmds: Vec<MixCmd>,
}

impl Ecualizador {
    pub fn new(state: MixState) -> Self {
        Self {
            state,
            layout: Layout::new(MINIMUM.0, MINIMUM.1),
            focus: Focus::Presets,
            last_band: 0,
            show_focus: false,
            hover: None,
            hover_flat: false,
            drag: None,
            cmds: Vec::new(),
        }
    }

    /// Estado nuevo desde fuera. Devuelve si cambia lo que se ve. La banda que se está
    /// arrastrando conserva su valor local (un eco atrasado no la hace saltar).
    pub fn set_state(&mut self, mut new: MixState) -> bool {
        if let (Some(drag), Some(local), Some(d)) = (self.drag, self.state.device, &mut new.device)
            && drag.moving
        {
            d.eq_bands[drag.band] = local.eq_bands[drag.band];
        }
        if new.device.is_none() {
            self.drag = None;
        }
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

    /// Aplica `s` en la copia local y, si cambia algo, lo pide.
    fn send(&mut self, s: Setting) -> bool {
        let Some(d) = &mut self.state.device else {
            return false;
        };
        if !d.apply(s) {
            return false;
        }
        self.cmds.push(MixCmd::Device(s));
        true
    }

    /// Elige el preset `p`. Devuelve si cambió.
    fn set_preset(&mut self, p: EqPreset) -> bool {
        self.send(Setting::EqPreset(p))
    }

    /// Preset anterior o siguiente, sin dar la vuelta.
    fn step_preset(&mut self, delta: i32) -> bool {
        let Some(d) = self.device() else { return false };
        let v = i32::from(d.eq_preset.get()) + delta;
        (0..19).contains(&v) && self.set_preset(EqPreset::clamped(v as u8))
    }

    /// Pone la banda `band` (0–9) a `level`. Con un preset con nombre, después pasa a
    /// CUSTOM. Devuelve si cambió.
    fn set_band(&mut self, band: usize, level: EqLevel) -> bool {
        let s = Setting::EqBand {
            band: EqBandIndex::clamped(band as u8 + 1),
            level,
        };
        if !self.send(s) {
            return false;
        }
        self.send(Setting::EqPreset(EqPreset::CUSTOM));
        true
    }

    fn step_band(&mut self, band: usize, delta: i32) -> bool {
        let Some(d) = self.device() else { return false };
        let v = (i32::from(d.eq_bands[band].get()) + delta).clamp(0, 40);
        self.set_band(band, EqLevel::clamped(v as u8))
    }

    /// "Plana": todas las bandas a 0 dB y CUSTOM en uso.
    fn flatten(&mut self) -> bool {
        let mut changed = false;
        for band in 0..10 {
            changed |= self.send(Setting::EqBand {
                band: EqBandIndex::clamped(band as u8 + 1),
                level: EqLevel::FLAT,
            });
        }
        self.send(Setting::EqPreset(EqPreset::CUSTOM)) || changed
    }

    fn tab(&mut self, back: bool) {
        if let Focus::Band(b) = self.focus {
            self.last_band = b;
        }
        let order = [Focus::Presets, Focus::Band(self.last_band), Focus::Flat];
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

        // Curva: título, "Plana" y cuadrícula.
        c.fill(l.curve, 16.0, SURFACE);
        let custom = on && preset == Some(EqPreset::CUSTOM);
        let tone = if custom { ACCENT } else { DIM };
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
        c.fill(
            l.flat,
            8.0,
            if on && self.hover_flat {
                BORDER
            } else {
                RAISED
            },
        );
        c.text(
            "Plana",
            l.flat,
            Font::Small,
            if on { TEXT_2 } else { DIM },
            Align::Center,
        );
        for (label, level) in DB_MARKS {
            let (_, y) = l.point(0, EqLevel::clamped(level));
            let line = if level == 20 { DETENT } else { TRACK };
            c.fill(Rect::new(l.plot.x, y - 0.5, l.plot.w, 1.0), 0.0, line);
            c.text(
                label,
                Rect::new(l.curve.x + CARD_PAD, y - 9.0, DB_LABEL_W - 6.0, 18.0),
                Font::Small,
                DIM,
                Align::Right,
            );
        }
        for (band, label) in FREQ_LABELS.iter().enumerate() {
            let (x, _) = l.point(band, EqLevel::FLAT);
            c.fill(Rect::new(x - 0.5, l.plot.y, 1.0, l.plot.h), 0.0, TRACK);
            c.text(
                label,
                Rect::centered(
                    x,
                    l.plot.bottom() + POINT_ROOM + FREQ_LABEL_H / 2.0,
                    l.col_w().max(30.0),
                    FREQ_LABEL_H,
                ),
                Font::Small,
                TEXT_3,
                Align::Center,
            );
        }

        // La curva CUSTOM (con base).
        if let Some(d) = d {
            let pts: Vec<(f32, f32)> = (0..10).map(|b| l.point(b, d.eq_bands[b])).collect();
            let (_, zero) = l.point(0, EqLevel::FLAT);
            let mut area = pts.clone();
            area.extend([(pts[9].0, zero), (pts[0].0, zero)]);
            c.fill_polygon(&area, tone.with_alpha(0.10));
            c.polyline(&pts, 2.5, tone);
            let dragged = self.drag.filter(|g| g.moving).map(|g| g.band);
            let focused = match self.focus {
                Focus::Band(b) if self.show_focus => Some(b),
                _ => None,
            };
            for (b, &(x, y)) in pts.iter().enumerate() {
                if dragged == Some(b) || focused == Some(b) {
                    let r = POINT_R_ACTIVE;
                    c.fill(
                        Rect::centered(x, y, 2.0 * r + 4.0, 2.0 * r + 4.0),
                        r + 2.0,
                        SURFACE,
                    );
                    c.fill(Rect::centered(x, y, 2.0 * r, 2.0 * r), r, THUMB);
                } else {
                    let r = POINT_R;
                    c.fill(
                        Rect::centered(x, y, 2.0 * r + 4.0, 2.0 * r + 4.0),
                        r + 2.0,
                        SURFACE,
                    );
                    c.fill(Rect::centered(x, y, 2.0 * r, 2.0 * r), r, tone);
                }
            }
            if let Some(b) = dragged {
                let (x, y) = pts[b];
                let tip = Rect::centered(x, y - POINT_R_ACTIVE - 20.0, 70.0, 24.0);
                c.fill(tip, 6.0, RAISED);
                c.stroke(tip, 6.0, 1.0, BORDER);
                c.text(
                    &db_text(d.eq_bands[b]),
                    tip,
                    Font::Small,
                    TEXT,
                    Align::Center,
                );
            }
        }

        // Anillo de foco (teclado).
        if self.show_focus && on {
            match self.focus {
                Focus::Presets => {
                    if let Some(p) = preset {
                        let r = l.rows[usize::from(p.get())].inset(-2.0);
                        c.stroke(r, 10.0, 2.0, ACCENT);
                    }
                }
                Focus::Flat => c.stroke(l.flat.inset(-3.0), 10.0, 2.0, ACCENT),
                Focus::Band(_) => {} // el punto con foco va resaltado
            }
        }
    }

    fn mouse_down(&mut self, x: f32, y: f32) -> bool {
        self.show_focus = false;
        if self.device().is_none() {
            return false;
        }
        if self.layout.flat.contains(x, y) {
            self.focus = Focus::Flat;
            self.flatten();
            return true;
        }
        if let Some(i) = self.layout.row_at(x, y) {
            self.focus = Focus::Presets;
            self.set_preset(EqPreset::clamped(i as u8));
            return true;
        }
        if let Some(band) = self.layout.band_at(x, y) {
            self.focus = Focus::Band(band);
            self.last_band = band;
            self.drag = Some(Drag {
                band,
                from: (x, y),
                moving: false,
            });
            return true;
        }
        false
    }

    fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        if let Some(mut drag) = self.drag {
            if !drag.moving {
                let (fx, fy) = drag.from;
                if (x - fx).hypot(y - fy) < DRAG_THRESHOLD {
                    return false;
                }
                drag.moving = true;
                self.drag = Some(drag);
            }
            self.set_band(drag.band, self.layout.level_at(y));
            return true;
        }
        let on = self.device().is_some();
        let hover = self.layout.row_at(x, y).filter(|_| on);
        let hover_flat = on && self.layout.flat.contains(x, y);
        if (hover, hover_flat) == (self.hover, self.hover_flat) {
            return false;
        }
        self.hover = hover;
        self.hover_flat = hover_flat;
        true
    }

    fn mouse_up(&mut self, _x: f32, _y: f32) -> bool {
        self.drag.take().is_some()
    }

    fn mouse_leave(&mut self) -> bool {
        let changed = self.hover.is_some() || self.hover_flat;
        self.hover = None;
        self.hover_flat = false;
        changed
    }

    fn cancel(&mut self) {
        self.drag = None;
        self.hover = None;
        self.hover_flat = false;
    }

    fn wheel(&mut self, x: f32, y: f32, notches: i32) -> bool {
        match self.layout.band_at(x, y) {
            Some(band) if self.drag.is_none() => self.step_band(band, notches),
            _ => false,
        }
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
            (Focus::Band(b), Key::Left) if b > 0 => {
                self.focus = Focus::Band(b - 1);
                true
            }
            (Focus::Band(b), Key::Right) if b < 9 => {
                self.focus = Focus::Band(b + 1);
                true
            }
            (Focus::Band(b), Key::Up) => self.step_band(b, 1),
            (Focus::Band(b), Key::Down) => self.step_band(b, -1),
            (Focus::Band(b), Key::PageUp) => self.step_band(b, BIG_STEP),
            (Focus::Band(b), Key::PageDown) => self.step_band(b, -BIG_STEP),
            (Focus::Flat, Key::Enter | Key::Space) => self.flatten(),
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

    // --- Curva ---

    fn lv(v: u8) -> EqLevel {
        EqLevel::clamped(v)
    }

    fn banda(b: u8, v: u8) -> MixCmd {
        MixCmd::Device(Setting::EqBand {
            band: EqBandIndex::clamped(b),
            level: lv(v),
        })
    }

    fn a_custom() -> MixCmd {
        MixCmd::Device(Setting::EqPreset(EqPreset::CUSTOM))
    }

    fn bandas(e: &Ecualizador) -> [EqLevel; 10] {
        e.device().unwrap().eq_bands
    }

    #[test]
    fn puntos_y_niveles_ida_y_vuelta() {
        let l = Layout::new(PREFERRED.0, PREFERRED.1);
        for b in [0, 4, 9] {
            for v in [0, 13, 20, 40] {
                let (x, y) = l.point(b, lv(v));
                assert_eq!(l.level_at(y), lv(v));
                assert_eq!(l.band_at(x, y), Some(b));
            }
        }
        let (x0, _) = l.point(0, lv(20));
        let (x1, _) = l.point(1, lv(20));
        assert_eq!(l.band_at(x0 + (x1 - x0) * 0.4, l.plot.center_y()), Some(0));
        assert_eq!(l.band_at(x0 + (x1 - x0) * 0.6, l.plot.center_y()), Some(1));
        assert_eq!(l.band_at(l.list.center_x(), l.plot.center_y()), None);
    }

    #[test]
    fn arrastrar_por_debajo_del_umbral_no_manda_nada() {
        let mut e = seccion(conectado());
        let (x, y) = e.layout.point(3, lv(21));
        e.mouse_down(x, y);
        e.mouse_move(x, y - 3.0);
        e.mouse_up(x, y - 3.0);
        assert!(e.take_commands().is_empty());
        assert_eq!(bandas(&e)[3], lv(21));
    }

    #[test]
    fn arrastrar_una_banda_la_cambia_por_escalones() {
        let mut e = seccion(conectado()); // CUSTOM
        let (x, y) = e.layout.point(3, lv(21));
        e.mouse_down(x, y);
        let (_, y30) = e.layout.point(3, lv(30));
        e.mouse_move(x + 2.0, y30 + 0.4);
        let c = e.take_commands();
        assert_eq!(c.last(), Some(&banda(4, 30)));
        assert!(!c.contains(&a_custom()));
        assert_eq!(bandas(&e)[3], lv(30));
    }

    #[test]
    fn con_preset_con_nombre_la_primera_banda_pasa_a_custom_una_vez() {
        let mut e = seccion(con_preset(12));
        let (x, y) = e.layout.point(0, lv(20));
        e.mouse_down(x, y);
        e.mouse_move(x, e.layout.point(0, lv(25)).1);
        e.mouse_move(x, e.layout.point(0, lv(27)).1);
        let c = e.take_commands();
        assert_eq!(c.iter().filter(|&m| *m == a_custom()).count(), 1);
        assert_eq!(e.device().unwrap().eq_preset, EqPreset::CUSTOM);
    }

    #[test]
    fn la_banda_va_antes_que_el_preset() {
        let mut e = seccion(con_preset(12));
        e.focus = Focus::Band(2);
        e.key(Key::Up, false);
        assert_eq!(e.take_commands(), [banda(3, 22), a_custom()]);
    }

    #[test]
    fn si_el_dac_cambia_de_preset_a_mitad_del_arrastre_se_vuelve_a_pedir_custom() {
        let mut e = seccion(conectado());
        let (x, y) = e.layout.point(5, lv(20));
        e.mouse_down(x, y);
        e.mouse_move(x, e.layout.point(5, lv(24)).1);
        e.take_commands();
        let mut st = e.state.clone();
        st.device.as_mut().unwrap().eq_preset = EqPreset::clamped(1);
        e.set_state(st);
        e.mouse_move(x, e.layout.point(5, lv(26)).1);
        assert_eq!(e.take_commands(), [banda(6, 26), a_custom()]);
    }

    #[test]
    fn fuera_de_la_curva_se_queda_en_el_tope() {
        let mut e = seccion(conectado());
        let (x, y) = e.layout.point(9, lv(23));
        e.mouse_down(x, y);
        e.mouse_move(-50.0, -500.0);
        assert_eq!(bandas(&e)[9], lv(40));
        e.mouse_move(x, 5000.0);
        assert_eq!(bandas(&e)[9], lv(0));
    }

    #[test]
    fn el_estado_que_llega_no_mueve_la_banda_arrastrada() {
        let mut e = seccion(conectado());
        let (x, y) = e.layout.point(1, lv(26));
        e.mouse_down(x, y);
        e.mouse_move(x, e.layout.point(1, lv(34)).1);
        let mut st = e.state.clone();
        let d = st.device.as_mut().unwrap();
        d.eq_bands[1] = lv(27); // eco atrasado
        d.eq_bands[7] = lv(10); // otra banda cambiada en el DAC
        e.set_state(st);
        let b = bandas(&e);
        assert_eq!((b[1], b[7]), (lv(34), lv(10)));
        e.mouse_up(x, 0.0);
        // Ya suelto, lo que llegue manda.
        let mut st = e.state.clone();
        st.device.as_mut().unwrap().eq_bands[1] = lv(27);
        e.set_state(st);
        assert_eq!(bandas(&e)[1], lv(27));
    }

    #[test]
    fn perder_la_base_a_mitad_del_arrastre_lo_suelta() {
        let mut e = seccion(conectado());
        let (x, y) = e.layout.point(4, lv(21));
        e.mouse_down(x, y);
        e.mouse_move(x, y - 20.0);
        e.take_commands();
        e.set_state(MixState::default());
        e.mouse_move(x, y - 60.0);
        assert!(e.take_commands().is_empty());
        assert!(e.drag.is_none());
    }

    #[test]
    fn teclado_en_la_curva() {
        let mut e = seccion(conectado());
        e.focus = Focus::Band(0); // nivel 20
        e.key(Key::Right, false);
        assert_eq!(e.focus, Focus::Band(1));
        e.key(Key::Left, false);
        e.key(Key::Left, false);
        assert_eq!(e.focus, Focus::Band(0));
        e.key(Key::Up, false);
        assert_eq!(bandas(&e)[0], lv(21));
        e.key(Key::PageDown, false);
        assert_eq!(bandas(&e)[0], lv(11));
        for _ in 0..5 {
            e.key(Key::PageDown, false);
        }
        assert_eq!(bandas(&e)[0], lv(0));
        e.take_commands();
        e.key(Key::Down, false);
        assert!(e.take_commands().is_empty());
        e.focus = Focus::Band(9);
        e.key(Key::Right, false);
        assert_eq!(e.focus, Focus::Band(9));
    }

    #[test]
    fn tab_vuelve_a_la_banda_que_tenia_el_foco() {
        let mut e = seccion(conectado());
        e.focus = Focus::Band(6);
        e.key(Key::Tab, false);
        e.key(Key::Tab, true);
        assert_eq!(e.focus, Focus::Band(6));
    }

    #[test]
    fn plana_pone_todo_a_cero_y_despues_custom() {
        let mut e = seccion(con_preset(12)); // bandas de conectado(): 7 distintas de 20
        let f = e.layout.flat;
        e.mouse_down(f.center_x(), f.center_y());
        let c = e.take_commands();
        assert_eq!(c.len(), 7 + 1);
        assert_eq!(c[0], banda(2, 20));
        assert_eq!(c.last(), Some(&a_custom()));
        assert!(bandas(&e).iter().all(|&b| b == EqLevel::FLAT));
        e.focus = Focus::Flat;
        e.key(Key::Enter, false); // ya plana y en CUSTOM
        assert!(e.take_commands().is_empty());
    }

    #[test]
    fn globito_en_db_con_coma() {
        assert_eq!(db_text(lv(25)), "+2,5 dB");
        assert_eq!(db_text(EqLevel::FLAT), "0,0 dB");
        assert_eq!(db_text(lv(12)), "−4,0 dB");
        assert_eq!(db_text(lv(40)), "+10,0 dB");
    }
}
