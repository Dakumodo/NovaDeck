//! Barra lateral de la ventana principal, común a todas las secciones: marca, entradas
//! de sección y tarjeta del aparato. Con ventana estrecha queda solo con iconos (D16).

#![forbid(unsafe_code)]

use crate::geom::Rect;
use crate::icon::{self, Icon};
use crate::model::{DacLink, MixState};
use crate::theme::{
    ACCENT, AUX, CHAT, Color, DIM, RAISED, SIDEBAR, SURFACE, TEXT, TEXT_2, TEXT_3, TRACK, soft,
};
use crate::{Align, Canvas, Font};

pub(crate) const SIDEBAR_W: f32 = 212.0;
pub(crate) const SIDEBAR_COMPACT_W: f32 = 68.0;
/// Por debajo de este ancho de ventana la barra lateral queda solo con iconos.
pub(crate) const COMPACT_BELOW: f32 = 960.0;
const DEVICE_CARD_H: f32 = 160.0;

/// Secciones de la barra lateral. Sin "Apps": se asignan desde Mezcla (D18).
pub(crate) const NAV_ITEMS: [(&Icon, &str); 5] = [
    (&icon::MIX, "Mezcla"),
    (&icon::EQUALIZER, "Ecualizador"),
    (&icon::HEADPHONES, "Auriculares"),
    (&icon::PROFILES, "Perfiles"),
    (&icon::SETTINGS, "Ajustes"),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SidebarLayout {
    pub width: f32,
    pub height: f32,
    pub compact: bool,
    pub rect: Rect,
    pub nav: [Rect; NAV_ITEMS.len()],
    /// Tarjeta del aparato (no cabe en barra compacta o ventana baja).
    pub device_card: Option<Rect>,
}

impl SidebarLayout {
    /// Para una ventana de `width`×`height` DIPs (ya con el tamaño mínimo aplicado).
    pub fn new(width: f32, height: f32) -> Self {
        let compact = width < COMPACT_BELOW;
        let side_w = if compact {
            SIDEBAR_COMPACT_W
        } else {
            SIDEBAR_W
        };
        let rect = Rect::new(0.0, 0.0, side_w, height);
        let nav = std::array::from_fn(|i| {
            let y = 64.0 + i as f32 * 42.0;
            if compact {
                Rect::new((side_w - 40.0) / 2.0, y, 40.0, 40.0)
            } else {
                Rect::new(14.0, y, side_w - 28.0, 40.0)
            }
        });
        let nav_bottom = nav[NAV_ITEMS.len() - 1].bottom();
        let card_y = height - 16.0 - DEVICE_CARD_H;
        let device_card = (!compact && card_y > nav_bottom + 16.0)
            .then(|| Rect::new(14.0, card_y, side_w - 28.0, DEVICE_CARD_H));
        Self {
            width,
            height,
            compact,
            rect,
            nav,
            device_card,
        }
    }

    /// Lo que queda a la derecha de la barra: el área de la sección.
    pub fn content(&self) -> Rect {
        Rect::new(
            self.rect.right(),
            0.0,
            self.width - self.rect.w,
            self.height,
        )
    }

    /// Entrada bajo `(x, y)`.
    pub fn nav_at(&self, x: f32, y: f32) -> Option<usize> {
        self.nav.iter().position(|r| r.contains(x, y))
    }
}

/// Icono dentro de una caja redondeada de `size`, centrada en `(cx, cy)`.
pub(crate) fn icon_box(
    c: &Canvas<'_>,
    cx: f32,
    cy: f32,
    size: f32,
    bg: Color,
    icon: &Icon,
    fg: Color,
) {
    let r = Rect::centered(cx, cy, size, size);
    c.fill(r, size * 0.32, bg);
    c.icon(icon, Rect::centered(cx, cy, size * 0.53, size * 0.53), fg);
}

/// Dibuja la barra: `active` = sección abierta; `enabled` = las que existen; `hover` =
/// entrada bajo el ratón.
pub(crate) fn paint(
    c: &Canvas<'_>,
    l: &SidebarLayout,
    active: usize,
    enabled: [bool; NAV_ITEMS.len()],
    hover: Option<usize>,
    state: &MixState,
) {
    c.fill(l.rect, 0.0, SIDEBAR);
    // Marca.
    let brand_x = if l.compact {
        l.rect.center_x()
    } else {
        24.0 + 15.0
    };
    icon_box(c, brand_x, 30.0, 30.0, soft(ACCENT), &icon::MIX, ACCENT);
    if !l.compact {
        c.text(
            "NovaDeck",
            Rect::new(64.0, 18.0, 140.0, 24.0),
            Font::Brand,
            TEXT,
            Align::Left,
        );
    }
    for (i, (icon, name)) in NAV_ITEMS.iter().enumerate() {
        let r = l.nav[i];
        let is_active = i == active;
        if is_active {
            c.fill(r, 10.0, soft(ACCENT));
        } else if enabled[i] && hover == Some(i) {
            c.fill(r, 10.0, RAISED);
        }
        let fg = match (is_active, enabled[i]) {
            (true, _) => ACCENT,
            (false, true) => TEXT_3,
            (false, false) => DIM.with_alpha(0.6),
        };
        let icon_cx = if l.compact { r.center_x() } else { r.x + 21.0 };
        c.icon(icon, Rect::centered(icon_cx, r.center_y(), 18.0, 18.0), fg);
        if !l.compact {
            c.text(
                name,
                Rect::new(r.x + 42.0, r.y, r.w - 42.0, r.h),
                if is_active {
                    Font::NavActive
                } else {
                    Font::Nav
                },
                match (is_active, enabled[i]) {
                    (true, _) => TEXT,
                    (false, true) => TEXT_3,
                    (false, false) => DIM.with_alpha(0.6),
                },
                Align::Left,
            );
        }
    }
    let (status, dot) = status(state);
    match l.device_card {
        Some(card) => paint_device_card(c, card, status, dot, state),
        None => {
            // Compacta: solo el punto de estado al pie.
            c.fill(
                Rect::centered(l.rect.center_x(), l.height - 28.0, 10.0, 10.0),
                5.0,
                dot,
            );
        }
    }
}

/// Texto y color del estado del aparato.
fn status(state: &MixState) -> (&'static str, Color) {
    match state.dac {
        DacLink::Searching => ("Buscando la base…", CHAT),
        DacLink::Connected => match state.headset {
            Some(h) if h.connected && h.headset_battery.is_low() => ("Batería baja", CHAT),
            Some(h) if h.connected => ("Todo en orden", AUX),
            _ => ("Auriculares apagados", TEXT_3),
        },
    }
}

fn paint_device_card(c: &Canvas<'_>, r: Rect, status: &str, dot: Color, state: &MixState) {
    c.fill(r, 14.0, SURFACE);
    let x = r.x + 14.0;
    let w = r.w - 28.0;
    icon_box(
        c,
        x + 17.0,
        r.y + 31.0,
        34.0,
        RAISED,
        &icon::HEADPHONES,
        TEXT,
    );
    c.text(
        "Arctis Nova Pro",
        Rect::new(x + 44.0, r.y + 22.0, w - 44.0, 18.0),
        Font::Label,
        TEXT,
        Align::Left,
    );
    // El estado en su propia línea, con todo el ancho de la tarjeta.
    c.fill(Rect::centered(x + 3.5, r.y + 67.0, 7.0, 7.0), 3.5, dot);
    c.text(
        status,
        Rect::new(x + 13.0, r.y + 58.0, w - 13.0, 18.0),
        Font::Small,
        TEXT_2,
        Align::Left,
    );

    let headset = state.headset.filter(|_| state.dac == DacLink::Connected);
    let rows = [
        (
            "Auriculares",
            headset.map(|h| {
                if h.connected {
                    Some(h.headset_battery)
                } else {
                    None
                }
            }),
            "apagados",
        ),
        (
            "Batería de la base",
            headset.map(|h| h.dock_battery),
            "sin batería",
        ),
    ];
    for (k, (label, battery, missing)) in rows.into_iter().enumerate() {
        let y = r.y + 86.0 + k as f32 * 34.0;
        c.text(
            label,
            Rect::new(x, y, w, 16.0),
            Font::Small,
            TEXT_2,
            Align::Left,
        );
        let bar = Rect::new(x, y + 21.0, w, 5.0);
        c.fill(bar, 2.5, TRACK);
        let (value, pct, color) = match battery {
            None => ("—".to_string(), 0, TEXT_2),
            Some(None) => (missing.to_string(), 0, TEXT_2),
            Some(Some(b)) => {
                let color = if b.is_low() { CHAT } else { AUX };
                (format!("{} %", b.percent()), b.percent(), color)
            }
        };
        c.text(
            &value,
            Rect::new(x, y, w, 16.0),
            Font::SmallBold,
            TEXT,
            Align::Right,
        );
        if pct > 0 {
            c.fill(
                Rect::new(bar.x, bar.y, bar.w * f32::from(pct) / 100.0, bar.h),
                2.5,
                color,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_barra_lateral_tiene_cinco_secciones() {
        assert_eq!(NAV_ITEMS.len(), 5);
        assert!(NAV_ITEMS.iter().all(|(_, name)| *name != "Apps")); // D18
    }

    #[test]
    fn compacta_en_estrecho_y_la_tarjeta_no_pisa_las_secciones() {
        for (w, h) in [
            (660.0, 540.0),
            (900.0, 600.0),
            (1040.0, 646.0),
            (1366.0, 700.0),
            (2560.0, 1380.0),
        ] {
            let l = SidebarLayout::new(w, h);
            assert_eq!(l.compact, w < COMPACT_BELOW, "{w}x{h}");
            if let Some(card) = l.device_card {
                assert!(card.y > l.nav[4].bottom(), "{w}x{h}");
            }
            let content = l.content();
            assert!((content.x - l.rect.right()).abs() < 0.01);
            assert!((content.right() - w).abs() < 0.01);
        }
    }

    #[test]
    fn entrada_bajo_el_raton() {
        let l = SidebarLayout::new(1040.0, 646.0);
        let r = l.nav[2];
        assert_eq!(l.nav_at(r.center_x(), r.center_y()), Some(2));
        assert_eq!(l.nav_at(5.0, 5.0), None);
    }
}
