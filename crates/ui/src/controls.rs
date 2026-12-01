//! Controles reutilizables de las secciones: selector segmentado, barra de nivel
//! discreta, interruptor, desplegable con su menú, y la tarjeta flotante con filas que
//! usan los menús y las listas de Mezcla. Lógica pura (testeable) + dibujo.

#![forbid(unsafe_code)]

use crate::geom::Rect;
use crate::theme::{
    ACCENT, BORDER, Color, DIM, ON_ACCENT, RAISED, TEXT, TEXT_2, TEXT_3, THUMB, TRACK, soft,
};
use crate::{Align, Canvas, Font, Key};

// --- Tarjeta flotante con filas (menús, listas de Mezcla) ----------------------------

/// Alto de una fila de tarjeta flotante.
pub(crate) const ROW_H: f32 = 24.0;
/// Margen interior de una tarjeta flotante, separación con la ventana y ancho mínimo.
pub(crate) const CARD_PAD: f32 = 4.0;
pub(crate) const CARD_MARGIN: f32 = 8.0;
pub(crate) const CARD_MIN_W: f32 = 150.0;

/// La tarjeta que contiene estas filas (inversa de [`rows_in`]).
pub(crate) fn rows_in_card(rows: &[Rect]) -> Rect {
    let (first, last) = (rows[0], rows[rows.len() - 1]);
    Rect::new(
        first.x - CARD_PAD,
        first.y - CARD_PAD,
        first.w + 2.0 * CARD_PAD,
        last.bottom() - first.y + 2.0 * CARD_PAD,
    )
}

/// Filas de una tarjeta flotante, de arriba abajo.
pub(crate) fn rows_in(card: Rect) -> Vec<Rect> {
    let rows = ((card.h - 2.0 * CARD_PAD) / ROW_H).round() as usize;
    (0..rows)
        .map(|r| {
            Rect::new(
                card.x + CARD_PAD,
                card.y + CARD_PAD + r as f32 * ROW_H,
                card.w - 2.0 * CARD_PAD,
                ROW_H,
            )
        })
        .collect()
}

/// Fondo y borde de una tarjeta flotante.
pub(crate) fn paint_card(c: &Canvas<'_>, card: Rect) {
    c.fill(card, 10.0, RAISED);
    c.stroke(card, 10.0, 1.0, BORDER);
}

// --- Selector segmentado ------------------------------------------------------------

const SEG_PAD: f32 = 3.0;

/// Los `n` segmentos de `r`, del mismo ancho.
pub(crate) fn segment_rects(r: Rect, n: usize) -> Vec<Rect> {
    let n = n.max(1);
    let inner = r.inset(SEG_PAD);
    let w = (inner.w - (n - 1) as f32 * SEG_PAD) / n as f32;
    (0..n)
        .map(|i| Rect::new(inner.x + i as f32 * (w + SEG_PAD), inner.y, w, inner.h))
        .collect()
}

/// Segmento bajo `x` (dentro de `r` a lo ancho).
pub(crate) fn segment_at(r: Rect, n: usize, x: f32) -> Option<usize> {
    if x < r.x || x > r.right() || n == 0 {
        return None;
    }
    let i = ((x - r.x) / r.w * n as f32).floor() as usize;
    Some(i.min(n - 1))
}

pub(crate) fn paint_segmented(
    c: &Canvas<'_>,
    r: Rect,
    labels: &[&str],
    sel: Option<usize>,
    enabled: bool,
    font: Font,
) {
    c.fill(r, (r.h / 2.0).min(12.0), TRACK);
    for (i, (s, label)) in segment_rects(r, labels.len())
        .iter()
        .zip(labels)
        .enumerate()
    {
        let on = sel == Some(i);
        if on {
            c.fill(*s, (s.h / 2.0).min(10.0), if enabled { TEXT } else { DIM });
        }
        let fg = match (on, enabled) {
            (true, _) => ON_ACCENT,
            (false, true) => TEXT_3,
            (false, false) => DIM,
        };
        c.text(label, *s, font, fg, Align::Center);
    }
}

// --- Barra de nivel discreta -----------------------------------------------------------

/// Valor `min..=max` según `x` sobre la pista (redondeado al escalón más cercano).
pub(crate) fn level_at(track: Rect, x: f32, min: u8, max: u8) -> u8 {
    let t = ((x - track.x) / track.w).clamp(0.0, 1.0);
    let span = f32::from(max - min);
    min + (t * span).round() as u8
}

/// Posición `x` del valor `v` sobre la pista.
pub(crate) fn level_x(track: Rect, v: u8, min: u8, max: u8) -> f32 {
    let span = f32::from(max.saturating_sub(min)).max(1.0);
    track.x + track.w * f32::from(v.clamp(min, max) - min) / span
}

/// `value` `None` = desconocido: pista vacía y sin tirador.
pub(crate) fn paint_level(
    c: &Canvas<'_>,
    track: Rect,
    value: Option<u8>,
    (min, max): (u8, u8),
    enabled: bool,
    active: bool,
) {
    c.fill(track, track.h / 2.0, TRACK);
    let Some(v) = value else { return };
    let x = level_x(track, v, min, max);
    let fill = if enabled { ACCENT } else { DIM };
    c.fill(
        Rect::new(track.x, track.y, x - track.x, track.h),
        track.h / 2.0,
        fill,
    );
    if enabled {
        let knob = if active { 18.0 } else { 16.0 };
        c.fill(
            Rect::centered(x, track.center_y(), knob, knob),
            knob / 2.0,
            THUMB,
        );
    }
}

// --- Interruptor ------------------------------------------------------------------------

pub(crate) const TOGGLE_W: f32 = 34.0;
pub(crate) const TOGGLE_H: f32 = 20.0;

pub(crate) fn paint_toggle(c: &Canvas<'_>, r: Rect, on: Option<bool>, enabled: bool, hover: bool) {
    let track = match (on, enabled) {
        (Some(true), true) => ACCENT,
        (Some(true), false) => DIM,
        _ if hover && enabled => BORDER,
        _ => TRACK,
    };
    c.fill(r, r.h / 2.0, track);
    let Some(on) = on else { return };
    let d = r.h - 6.0;
    let cx = if on {
        r.right() - 3.0 - d / 2.0
    } else {
        r.x + 3.0 + d / 2.0
    };
    let knob = if on {
        ON_ACCENT
    } else if enabled {
        TEXT_2
    } else {
        DIM
    };
    c.fill(Rect::centered(cx, r.center_y(), d, d), d / 2.0, knob);
}

// --- Desplegable --------------------------------------------------------------------------

/// Botón del desplegable con el valor actual y la flecha.
pub(crate) fn paint_dropdown(c: &Canvas<'_>, r: Rect, text: &str, enabled: bool, hover: bool) {
    let bg = if hover && enabled { BORDER } else { RAISED };
    c.fill(r, 8.0, bg);
    c.stroke(r, 8.0, 1.0, Color::hex(0x2B3038));
    let fg = if enabled { TEXT } else { DIM };
    c.text(
        text,
        Rect::new(r.x + 10.0, r.y, r.w - 30.0, r.h),
        Font::Small,
        fg,
        Align::Left,
    );
    c.text(
        "▾",
        Rect::new(r.right() - 22.0, r.y, 14.0, r.h),
        Font::Small,
        if enabled { TEXT_3 } else { DIM },
        Align::Center,
    );
}

/// Ancho de un botón de desplegable que quepa su opción más larga.
pub(crate) fn dropdown_width(c: &Canvas<'_>, options: &[&str]) -> f32 {
    let widest = options
        .iter()
        .map(|o| c.text_width(o, Font::Small))
        .fold(0.0, f32::max);
    widest + 10.0 + 30.0
}

/// Menú abierto de un desplegable.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Menu {
    pub options: Vec<&'static str>,
    /// Opción marcada (ratón o teclado).
    pub sel: usize,
    /// Botón que lo abrió.
    pub anchor: Rect,
}

/// Qué hizo una tecla con el menú abierto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MenuKey {
    Moved,
    Chosen(usize),
    Closed,
    Ignored,
}

impl Menu {
    pub fn new(options: Vec<&'static str>, sel: usize, anchor: Rect) -> Self {
        let sel = sel.min(options.len().saturating_sub(1));
        Self {
            options,
            sel,
            anchor,
        }
    }

    /// Filas del menú: debajo del botón, o encima si no cabe; dentro de `window`.
    pub fn rows(&self, window: Rect) -> Vec<Rect> {
        let h = self.options.len() as f32 * ROW_H + 2.0 * CARD_PAD;
        let w = self.anchor.w.max(120.0);
        let x = self
            .anchor
            .x
            .min(window.right() - CARD_MARGIN - w)
            .max(window.x + CARD_MARGIN);
        let below = self.anchor.bottom() + 4.0;
        let y = if below + h <= window.bottom() - CARD_MARGIN {
            below
        } else {
            (self.anchor.y - 4.0 - h).max(window.y + CARD_MARGIN)
        };
        rows_in(Rect::new(x, y, w, h))
    }

    pub fn key(&mut self, key: Key) -> MenuKey {
        match key {
            Key::Up => {
                self.sel = self.sel.saturating_sub(1);
                MenuKey::Moved
            }
            Key::Down => {
                self.sel = (self.sel + 1).min(self.options.len().saturating_sub(1));
                MenuKey::Moved
            }
            Key::Enter | Key::Space => MenuKey::Chosen(self.sel),
            Key::Escape => MenuKey::Closed,
            _ => MenuKey::Ignored,
        }
    }

    /// Fila bajo `(x, y)`.
    pub fn row_at(&self, window: Rect, x: f32, y: f32) -> Option<usize> {
        self.rows(window).iter().position(|r| r.contains(x, y))
    }

    pub fn paint(&self, c: &Canvas<'_>, window: Rect, current: Option<usize>) {
        let rows = self.rows(window);
        if rows.is_empty() {
            return;
        }
        paint_card(c, rows_in_card(&rows));
        for (i, (r, text)) in rows.iter().zip(&self.options).enumerate() {
            if i == self.sel {
                c.fill(*r, 8.0, soft(ACCENT));
            }
            let fg = if current == Some(i) { TEXT } else { TEXT_2 };
            c.text(
                text,
                Rect::new(r.x + 10.0, r.y, r.w - 14.0, r.h),
                if current == Some(i) {
                    Font::SmallBold
                } else {
                    Font::Small
                },
                fg,
                Align::Left,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Key;
    use crate::geom::Rect;

    #[test]
    fn segmentado_reparte_y_acierta_en_los_bordes() {
        let r = Rect::new(100.0, 10.0, 300.0, 40.0);
        let segs = segment_rects(r, 3);
        assert_eq!(segs.len(), 3);
        assert!(segs[0].x >= r.x && segs[2].right() <= r.right());
        assert_eq!(segment_at(r, 3, r.x + 1.0), Some(0));
        assert_eq!(segment_at(r, 3, r.right() - 1.0), Some(2));
        assert_eq!(segment_at(r, 3, r.center_x()), Some(1));
        assert_eq!(segment_at(r, 3, r.x - 5.0), None);
    }

    #[test]
    fn barra_por_escalones_en_sus_extremos() {
        let t = Rect::new(0.0, 0.0, 100.0, 6.0);
        assert_eq!(level_at(t, -20.0, 1, 10), 1);
        assert_eq!(level_at(t, 500.0, 1, 10), 10);
        assert_eq!(level_at(t, 50.0, 0, 10), 5);
        assert_eq!(level_at(t, 0.0, 0, 10), 0);
        for v in 0..=10 {
            assert_eq!(level_at(t, level_x(t, v, 0, 10), 0, 10), v);
        }
    }

    #[test]
    fn el_menu_cabe_en_la_ventana() {
        let window = Rect::new(0.0, 0.0, 660.0, 540.0);
        let opciones = vec![
            "Nunca", "1 min", "5 min", "10 min", "15 min", "30 min", "60 min",
        ];
        for anchor in [
            Rect::new(10.0, 10.0, 100.0, 26.0), // arriba: se abre hacia abajo
            Rect::new(540.0, 500.0, 110.0, 26.0), // abajo a la derecha: hacia arriba
        ] {
            let m = Menu::new(opciones.clone(), 2, anchor);
            let rows = m.rows(window);
            assert_eq!(rows.len(), opciones.len());
            for r in [rows[0], *rows.last().unwrap()] {
                assert!(
                    window.contains(r.x, r.y) && window.contains(r.right(), r.bottom()),
                    "{anchor:?}: {r:?}"
                );
            }
            // No tapa el botón que lo abrió.
            assert!(rows[0].y >= anchor.bottom() || rows.last().unwrap().bottom() <= anchor.y);
        }
    }

    #[test]
    fn el_menu_con_teclado() {
        let mut m = Menu::new(vec!["A", "B", "C"], 0, Rect::new(0.0, 0.0, 80.0, 26.0));
        assert_eq!(m.key(Key::Up), MenuKey::Moved); // ya arriba: se queda
        assert_eq!(m.sel, 0);
        m.key(Key::Down);
        m.key(Key::Down);
        m.key(Key::Down); // ya abajo
        assert_eq!(m.sel, 2);
        assert_eq!(m.key(Key::Enter), MenuKey::Chosen(2));
        assert_eq!(m.key(Key::Escape), MenuKey::Closed);
        assert_eq!(m.key(Key::Tab), MenuKey::Ignored);
    }

    #[test]
    fn filas_de_tarjeta_y_su_tarjeta() {
        let card = Rect::new(10.0, 20.0, 160.0, 3.0 * ROW_H + 2.0 * CARD_PAD);
        let rows = rows_in(card);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows_in_card(&rows), card);
    }
}
