//! Pantalla Mezcla (etapa 1a, diseño B "Consola de mezcla").
//!
//! - Entra un [`MixState`] con [`Mezcla::set_state`]; sale lo que pidió el usuario como
//!   [`MixCmd`] con [`Mezcla::take_commands`]. La lógica de los controles es la de
//!   [`crate::model`], compartida con el panel de la bandeja.
//!
//! Distribución adaptable (D16): barra lateral completa o solo iconos según el ancho;
//! las tiras se reparten el ancho y los faders se alargan con el alto. ChatMix con Game a
//! la izquierda (D17).

#![forbid(unsafe_code)]

use mixer::Channel;

use crate::geom::Rect;
use crate::icon::{self, Icon};
use crate::model::{
    Control, MASTER_STEPS, METER_SEGMENTS, Model, channel_color, channel_icon, meter_lit,
};
use crate::theme::{
    ACCENT, AUX, BG, BORDER, CHAT, Color, DETENT, DIM, GAME, GRIP, MUTED, RAISED, SIDEBAR, SURFACE,
    TEXT, TEXT_2, TEXT_3, THUMB, TRACK, soft,
};
use crate::widgets::{CROSSFADER_MAX, crossfader_pos_at, crossfader_x, fader_level_at};
use crate::{Align, Canvas, Font, Key, View};

pub use crate::model::{AppChip, DacLink, MixCmd, MixState, channel_name};

/// Orden de Tab: general, cada canal (fader, silencio, sus apps y "+"), ChatMix, micro.
const ORDER: [Control; 19] = [
    Control::Master,
    Control::Fader(0),
    Control::Mute(0),
    Control::Apps(0),
    Control::AddApp(0),
    Control::Fader(1),
    Control::Mute(1),
    Control::Apps(1),
    Control::AddApp(1),
    Control::Fader(2),
    Control::Mute(2),
    Control::Apps(2),
    Control::AddApp(2),
    Control::Fader(3),
    Control::Mute(3),
    Control::Apps(3),
    Control::AddApp(3),
    Control::Crossfader,
    Control::Mic,
];

/// Lo que hay que mover el ratón (DIP) con una app pulsada para que sea un arrastre y no
/// un clic.
const DRAG_THRESHOLD: f32 = 4.0;

// --- Distribución -------------------------------------------------------------------

const PREFERRED: (f32, f32) = (1040.0, 646.0);
/// En ventanas mayores que el diseño todo crece en proporción, en escalones (pocas
/// cachés de texto distintas) y hasta este máximo.
const ZOOM_STEP: f32 = 0.125;
const MAX_ZOOM: f32 = 1.75;
/// Parte de la ventana que ocupa la consola al crecer (Jose: llenándola entera se veía
/// grande); el resto queda de margen alrededor, centrado.
const ZOOM_FILL: f32 = 0.8;

/// Zoom para un área de `width`×`height`: lo que cabe del diseño, a escalones.
fn zoom_for(width: f32, height: f32) -> f32 {
    let fit = (width / PREFERRED.0).min(height / PREFERRED.1) * ZOOM_FILL;
    ((fit / ZOOM_STEP).floor() * ZOOM_STEP).clamp(1.0, MAX_ZOOM)
}
const MINIMUM: (f32, f32) = (660.0, 540.0);
const SIDEBAR_W: f32 = 212.0;
const SIDEBAR_COMPACT_W: f32 = 68.0;
/// Por debajo de este ancho de ventana la barra lateral queda solo con iconos.
const COMPACT_BELOW: f32 = 960.0;
const GAP: f32 = 14.0;
const HEADER_H: f32 = 50.0;
const BOTTOM_H: f32 = 104.0;
/// Encima del fader: icono, nombre y cifra. Debajo: nota, botón y apps.
const STRIP_TOP: f32 = 124.0;
/// Bajo el fader, sin contar las apps: hueco 20, nota 16, hueco 10, botón 30, hueco 10
/// y margen 12.
const BELOW_FADER: f32 = 98.0;
/// Recorrido mínimo del fader antes de dar filas a las apps.
const FADER_MIN: f32 = 110.0;
const APP_ROW_H: f32 = 24.0;
const MAX_APP_ROWS: usize = 5;
/// Tiras como máximo así de anchas, y no más altas que `MAX_STRIP_RATIO` veces su ancho
/// (la proporción del tamaño de diseño): en ventanas grandes la consola no se estira,
/// queda centrada.
const MAX_STRIP_W: f32 = 190.0;
const MAX_STRIP_RATIO: f32 = 3.0;
/// El límite de proporción solo recorta en grande: nunca por debajo del alto de las
/// tiras en el tamaño de diseño.
const DESIGN_STRIPS_H: f32 = 420.0;
/// Tira por debajo de este ancho: botón de silencio solo con icono.
const NARROW_STRIP: f32 = 120.0;
/// Secciones de la barra lateral. Sin "Apps": se asignan desde Mezcla (D18).
const NAV_ITEMS: [(&Icon, &str); 5] = [
    (&icon::MIX, "Mezcla"),
    (&icon::EQUALIZER, "Ecualizador"),
    (&icon::HEADPHONES, "Auriculares"),
    (&icon::PROFILES, "Perfiles"),
    (&icon::SETTINGS, "Ajustes"),
];
const DEVICE_CARD_H: f32 = 160.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Layout {
    width: f32,
    height: f32,
    compact: bool,
    sidebar: Rect,
    nav: [Rect; NAV_ITEMS.len()],
    /// Tarjeta del aparato en la barra lateral (no cabe en barra compacta o ventana baja).
    device_card: Option<Rect>,
    main: Rect,
    /// 0 = general; 1–4 = canales en el orden de [`Channel::ALL`].
    strips: [Rect; 5],
    /// Filas para apps bajo cada canal: dependen del alto, no de cuántas apps haya, para
    /// que los faders no cambien de largo cuando una app empieza a sonar.
    app_rows: usize,
    chatmix: Rect,
    mic: Rect,
}

impl Layout {
    fn new(width: f32, height: f32) -> Self {
        let width = width.max(MINIMUM.0);
        let height = height.max(MINIMUM.1);
        let compact = width < COMPACT_BELOW;
        let side_w = if compact {
            SIDEBAR_COMPACT_W
        } else {
            SIDEBAR_W
        };
        let sidebar = Rect::new(0.0, 0.0, side_w, height);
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

        let pad_x = if compact { 20.0 } else { 28.0 };
        // Espacio disponible; la consola ocupa como mucho su tamaño proporcionado y se
        // centra en él.
        let avail = Rect::new(
            side_w + pad_x,
            18.0,
            width - side_w - 2.0 * pad_x,
            height - 18.0 - 22.0,
        );
        let strip_w = ((avail.w - 4.0 * GAP) / 5.0).min(MAX_STRIP_W);
        let fixed_h = HEADER_H + 18.0 + GAP + BOTTOM_H;
        let strips_h = (avail.h - fixed_h).min((strip_w * MAX_STRIP_RATIO).max(DESIGN_STRIPS_H));
        let block_w = 5.0 * strip_w + 4.0 * GAP;
        let block_h = fixed_h + strips_h;
        let main = Rect::new(
            avail.x + (avail.w - block_w) / 2.0,
            avail.y + ((avail.h - block_h) / 2.0).max(0.0),
            block_w,
            block_h,
        );
        let strips_top = main.y + HEADER_H + 18.0;
        let bottom_y = main.bottom() - BOTTOM_H;
        let strips = std::array::from_fn(|i| {
            Rect::new(
                main.x + i as f32 * (strip_w + GAP),
                strips_top,
                strip_w,
                strips_h,
            )
        });
        let spare = strips_h - STRIP_TOP - FADER_MIN - BELOW_FADER;
        let app_rows = ((spare / APP_ROW_H).floor().max(1.0) as usize).min(MAX_APP_ROWS);
        let mic_w = if main.w < 640.0 { 210.0 } else { 250.0 };
        let mic = Rect::new(main.right() - mic_w, bottom_y, mic_w, BOTTOM_H);
        let chatmix = Rect::new(main.x, bottom_y, main.w - mic_w - GAP, BOTTOM_H);
        Self {
            width,
            height,
            compact,
            sidebar,
            nav,
            device_card,
            main,
            strips,
            app_rows,
            chatmix,
            mic,
        }
    }

    fn strip(&self, i: usize) -> Rect {
        self.strips[i + 1]
    }

    fn fader_track(&self, i: usize) -> Rect {
        let s = self.strip(i);
        Rect::new(
            s.center_x() - 6.0,
            s.y + STRIP_TOP,
            12.0,
            s.h - STRIP_TOP - BELOW_FADER - self.app_rows as f32 * APP_ROW_H,
        )
    }

    fn fader_hit(&self, i: usize) -> Rect {
        let t = self.fader_track(i);
        Rect::new(t.x - 24.0, t.y - 14.0, t.w + 48.0, t.h + 28.0)
    }

    fn narrow(&self) -> bool {
        self.strips[0].w < NARROW_STRIP
    }

    /// Nota "Suena al X %", bajo el fader (y bajo el tirador cuando está a 0).
    fn note_rect(&self, i: usize) -> Rect {
        let s = self.strip(i);
        Rect::new(
            s.x + 4.0,
            self.fader_track(i).bottom() + 20.0,
            s.w - 8.0,
            16.0,
        )
    }

    fn mute_button(&self, i: usize) -> Rect {
        let s = self.strip(i);
        let w = if self.narrow() {
            40.0
        } else {
            (s.w - 24.0).min(116.0)
        };
        Rect::centered(s.center_x(), self.note_rect(i).bottom() + 25.0, w, 30.0)
    }

    /// Zona de las apps del canal: `app_rows` filas bajo el botón de silencio.
    fn apps_zone(&self, i: usize) -> Rect {
        let s = self.strip(i);
        Rect::new(
            s.x + 10.0,
            self.mute_button(i).bottom() + 10.0,
            s.w - 20.0,
            self.app_rows as f32 * APP_ROW_H,
        )
    }

    /// Medidor del volumen general.
    fn meter(&self) -> Rect {
        let s = self.strips[0];
        Rect::new(
            s.center_x() - 19.0,
            s.y + STRIP_TOP,
            38.0,
            s.h - STRIP_TOP - 62.0,
        )
    }

    fn meter_hit(&self) -> Rect {
        self.meter().inset(-10.0)
    }

    /// Ancho de los bloques Game y Chat a los lados de la barra. En una tarjeta estrecha
    /// pierden el icono para que la barra conserve recorrido.
    fn chat_side_w(&self) -> f32 {
        if self.chatmix.w < 440.0 { 56.0 } else { 92.0 }
    }

    fn cross_track(&self) -> Rect {
        let m = self.chatmix;
        let side = self.chat_side_w();
        let x = m.x + 20.0 + side + 14.0;
        Rect::new(x, m.y + 63.0, m.right() - 20.0 - side - 14.0 - x, 6.0)
    }

    fn cross_hit(&self) -> Rect {
        let t = self.cross_track();
        Rect::new(t.x - 14.0, t.y - 18.0, t.w + 28.0, t.h + 36.0)
    }

    /// Fila de los 10 segmentos del micro.
    fn mic_row(&self) -> Rect {
        let c = self.mic;
        Rect::new(c.x + 18.0, c.y + 54.0, c.w - 36.0, 6.0)
    }

    fn mic_hit(&self) -> Rect {
        let r = self.mic_row();
        Rect::new(r.x - 4.0, r.y - 10.0, r.w + 8.0, r.h + 20.0)
    }

    fn mic_segment(&self, i: u8) -> Rect {
        let r = self.mic_row();
        let w = (r.w - 9.0 * 4.0) / 10.0;
        Rect::new(r.x + f32::from(i) * (w + 4.0), r.y, w, r.h)
    }

    /// Volumen de micro (1–10) según la `x` sobre la fila.
    fn mic_at(&self, x: f32) -> u8 {
        let r = self.mic_row();
        let slot = (r.w + 4.0) / 10.0;
        (((x - r.x) / slot).floor().clamp(0.0, 9.0) as u8) + 1
    }

    fn focus_rect(&self, c: Control) -> (Rect, f32) {
        match c {
            Control::Master => (self.meter_hit(), 22.0),
            Control::Fader(i) => (self.fader_hit(i), 14.0),
            Control::Mute(i) => (self.mute_button(i).inset(-4.0), 19.0),
            Control::Crossfader => (self.cross_hit(), 14.0),
            Control::Mic => (self.mic_hit().inset(-4.0), 10.0),
            // Las apps muestran su propia marca (anillo en la app marcada); el "+" depende
            // de cuántas apps hay y lo pone Mezcla.
            Control::OpenMain | Control::Apps(_) | Control::AddApp(_) => {
                (Rect::new(0.0, 0.0, 0.0, 0.0), 0.0)
            }
        }
    }

    /// Canal y posición de la app visible bajo `(x, y)`.
    fn chip_at(&self, apps: &[Vec<AppChip>; 4], x: f32, y: f32) -> Option<(usize, usize)> {
        (0..4).find_map(|i| {
            chip_rects(self.apps_zone(i), apps[i].len(), self.narrow())
                .iter()
                .position(|r| r.contains(x, y))
                .map(|k| (i, k))
        })
    }

    /// Canal cuya tira está bajo `(x, y)` (sin contar la del general).
    fn strip_at(&self, x: f32, y: f32) -> Option<usize> {
        (0..4).find(|&i| self.strip(i).contains(x, y))
    }

    /// Control bajo el ratón (para pulsar).
    fn hit(&self, x: f32, y: f32) -> Option<Control> {
        if self.meter_hit().contains(x, y) {
            return Some(Control::Master);
        }
        for i in 0..4 {
            if self.mute_button(i).contains(x, y) {
                return Some(Control::Mute(i));
            }
            if self.fader_hit(i).contains(x, y) {
                return Some(Control::Fader(i));
            }
        }
        if self.cross_hit().contains(x, y) {
            return Some(Control::Crossfader);
        }
        if self.mic_hit().contains(x, y) {
            return Some(Control::Mic);
        }
        None
    }

    /// Control que mueve la rueda del ratón (toda su tarjeta).
    fn wheel_target(&self, x: f32, y: f32) -> Option<Control> {
        if self.strips[0].contains(x, y) {
            return Some(Control::Master);
        }
        if let Some(i) = (0..4).find(|&i| self.strip(i).contains(x, y)) {
            return Some(Control::Fader(i));
        }
        if self.chatmix.contains(x, y) {
            return Some(Control::Crossfader);
        }
        if self.mic.contains(x, y) {
            return Some(Control::Mic);
        }
        None
    }
}

/// Cómo se muestran las apps de un canal en su zona. Detrás de las apps siempre va el
/// botón "+" (y, si no caben todas, antes de él el hueco "…").
#[derive(Clone, Copy, Debug, PartialEq)]
enum AppsView {
    /// Una fila por app (icono + nombre). `more` > 0: fila "…" antes de la del "+".
    List { shown: usize, more: usize },
    /// Solo iconos de `size` en filas de `per_row`. `more` > 0: hueco "…" antes del "+".
    Icons {
        size: f32,
        gap: f32,
        per_row: usize,
        shown: usize,
        more: usize,
    },
}

impl AppsView {
    /// Huecos ocupados: apps visibles, "…" si sobran y "+".
    fn slots(self) -> usize {
        let (shown, more) = match self {
            Self::List { shown, more } | Self::Icons { shown, more, .. } => (shown, more),
        };
        shown + usize::from(more > 0) + 1
    }

    /// Rect del hueco `idx`: la fila entera en modo lista, el icono en modo solo iconos.
    fn slot(self, zone: Rect, idx: usize) -> Rect {
        match self {
            Self::List { .. } => {
                Rect::new(zone.x, zone.y + idx as f32 * APP_ROW_H, zone.w, APP_ROW_H)
            }
            Self::Icons {
                size, gap, per_row, ..
            } => icon_slot(zone, size, gap, per_row, self.slots(), idx),
        }
    }

    fn shown(self) -> usize {
        match self {
            Self::List { shown, .. } | Self::Icons { shown, .. } => shown,
        }
    }

    fn more(self) -> usize {
        match self {
            Self::List { more, .. } | Self::Icons { more, .. } => more,
        }
    }
}

/// Lo que crecen las zonas de clic de "…" y "+" en modo iconos: la mitad de la
/// separación pequeña, para que se toquen sin pisarse.
const ICON_HIT_PAD: f32 = 1.5;

/// Icono grande y pequeño del modo solo iconos (tamaño, separación).
const ICONS_BIG: (f32, f32) = (20.0, 4.0);
const ICONS_SMALL: (f32, f32) = (14.0, 3.0);

/// Elige cómo mostrar `n` apps más el "+": con nombre si hay ancho y caben (o hay filas
/// para "…" y "+"); si no, solo iconos; si tampoco, iconos pequeños.
fn apps_view(zone: Rect, n: usize, narrow: bool) -> AppsView {
    let rows = ((zone.h / APP_ROW_H).round() as usize).max(1);
    if !narrow && (n < rows || rows >= 3) {
        let shown = if n < rows { n } else { rows - 2 };
        return AppsView::List {
            shown,
            more: n - shown,
        };
    }
    let per_row =
        |(size, gap): (f32, f32)| (((zone.w + gap) / (size + gap)).floor() as usize).max(1);
    for (size, gap) in [ICONS_BIG, ICONS_SMALL] {
        let per_row = per_row((size, gap));
        if n < per_row * rows {
            return AppsView::Icons {
                size,
                gap,
                per_row,
                shown: n,
                more: 0,
            };
        }
    }
    let (size, gap) = ICONS_SMALL;
    let per_row = per_row(ICONS_SMALL);
    let shown = (per_row * rows).saturating_sub(2);
    AppsView::Icons {
        size,
        gap,
        per_row,
        shown,
        more: n - shown,
    }
}

/// Rect de cada una de las `n` apps **visibles** de una zona.
fn chip_rects(zone: Rect, n: usize, narrow: bool) -> Vec<Rect> {
    let v = apps_view(zone, n, narrow);
    (0..v.shown()).map(|k| v.slot(zone, k)).collect()
}

/// Hueco `idx` (de `total`) en modo solo iconos: filas centradas.
fn icon_slot(zone: Rect, size: f32, gap: f32, per_row: usize, total: usize, idx: usize) -> Rect {
    let (row, col) = (idx / per_row, idx % per_row);
    let in_row = per_row.min(total - row * per_row);
    let row_w = in_row as f32 * (size + gap) - gap;
    let x = zone.center_x() - row_w / 2.0 + col as f32 * (size + gap);
    let cy = zone.y + row as f32 * APP_ROW_H + APP_ROW_H / 2.0;
    Rect::new(x, cy - size / 2.0, size, size)
}

/// Hueco "…" de las apps que no caben, si sobran.
fn overflow_rect(zone: Rect, n: usize, narrow: bool) -> Option<Rect> {
    let v = apps_view(zone, n, narrow);
    (v.more() > 0).then(|| match v {
        AppsView::List { .. } => v.slot(zone, v.shown()),
        AppsView::Icons { .. } => v.slot(zone, v.shown()).inset(-ICON_HIT_PAD),
    })
}

/// Botón "+" de la zona: el último hueco, detrás de las apps (y del "…").
fn add_rect(zone: Rect, n: usize, narrow: bool) -> Rect {
    let v = apps_view(zone, n, narrow);
    let r = v.slot(zone, v.slots() - 1);
    match v {
        AppsView::List { .. } => r,
        AppsView::Icons { .. } => r.inset(-ICON_HIT_PAD),
    }
}

/// Margen interior de la tarjeta de las apps que no caben, y separación con la ventana.
const CARD_PAD: f32 = 4.0;
const CARD_MARGIN: f32 = 8.0;
const CARD_MIN_W: f32 = 150.0;

// --- Pantalla -----------------------------------------------------------------------

/// Una app pulsada con el ratón: se vuelve arrastre al alejarse más de
/// [`DRAG_THRESHOLD`].
#[derive(Clone, Debug)]
struct ChipDrag {
    exe: String,
    start: (f32, f32),
    at: (f32, f32),
    moving: bool,
}

pub struct Mezcla {
    model: Model,
    layout: Layout,
    drag_chip: Option<ChipDrag>,
    /// Canal con la tarjeta de las apps que no caben abierta.
    overflow: Option<usize>,
}

impl Mezcla {
    pub fn new(state: MixState) -> Self {
        Self {
            model: Model::new(state),
            layout: Layout::new(PREFERRED.0, PREFERRED.1),
            drag_chip: None,
            overflow: None,
        }
    }

    pub fn state(&self) -> &MixState {
        &self.model.state
    }

    /// Estado nuevo desde fuera. Devuelve si cambia lo que se ve.
    pub fn set_state(&mut self, new: MixState) -> bool {
        let changed = self.model.set_state(new);
        self.close_needless_overflow();
        changed
    }

    /// Si ya caben todas las apps del canal (llegó otra lista o la ventana creció), la
    /// tarjeta sobra: abierta quedaría vacía y tapando controles.
    fn close_needless_overflow(&mut self) {
        if self.overflow.is_some_and(|i| self.hidden(i) == 0) {
            self.overflow = None;
        }
    }

    /// Botón "+" del canal `i`, detrás de sus apps.
    fn add_rect(&self, i: usize) -> Rect {
        let l = &self.layout;
        add_rect(l.apps_zone(i), self.model.state.apps[i].len(), l.narrow())
    }

    /// Control bajo el ratón: los "+" (dependen de las apps) y luego los de la distribución.
    fn hit(&self, x: f32, y: f32) -> Option<Control> {
        (0..4)
            .find(|&i| self.add_rect(i).contains(x, y))
            .map(Control::AddApp)
            .or_else(|| self.layout.hit(x, y))
            .filter(|&c| self.model.enabled(c))
    }

    /// Apps del canal `i` que se ven en su tira.
    fn visible(&self, i: usize) -> usize {
        let l = &self.layout;
        chip_rects(l.apps_zone(i), self.model.state.apps[i].len(), l.narrow()).len()
    }

    fn hidden(&self, i: usize) -> usize {
        self.model.state.apps[i].len() - self.visible(i)
    }

    /// Tarjeta con las apps del canal `i` que no caben: encima de su zona de apps (o
    /// debajo si no cabe), dentro de la ventana. Con muchísimas apps se recorta.
    fn overflow_card(&self, i: usize) -> Rect {
        let l = &self.layout;
        let max_rows = ((l.height - 2.0 * (CARD_MARGIN + CARD_PAD)) / APP_ROW_H).floor() as usize;
        let rows = self.hidden(i).min(max_rows.max(1));
        let h = rows as f32 * APP_ROW_H + 2.0 * CARD_PAD;
        let strip = l.strip(i);
        let w = (strip.w - 8.0).max(CARD_MIN_W);
        let x = (strip.center_x() - w / 2.0).clamp(CARD_MARGIN, l.width - CARD_MARGIN - w);
        let zone = l.apps_zone(i);
        let above = zone.y - CARD_PAD - h;
        let y = if above >= CARD_MARGIN {
            above
        } else {
            (zone.bottom() + CARD_PAD)
                .min(l.height - CARD_MARGIN - h)
                .max(CARD_MARGIN)
        };
        Rect::new(x, y, w, h)
    }

    /// Filas de la tarjeta del canal `i`, una por app oculta (en orden).
    fn card_rows(&self, i: usize) -> Vec<Rect> {
        let card = self.overflow_card(i);
        let rows = ((card.h - 2.0 * CARD_PAD) / APP_ROW_H).round() as usize;
        (0..rows)
            .map(|r| {
                Rect::new(
                    card.x + CARD_PAD,
                    card.y + CARD_PAD + r as f32 * APP_ROW_H,
                    card.w - 2.0 * CARD_PAD,
                    APP_ROW_H,
                )
            })
            .collect()
    }

    /// Canal y posición de la app bajo `(x, y)`: en la tarjeta abierta o en las tiras.
    fn chip_under(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        if let Some(i) = self.overflow {
            let first = self.visible(i);
            return self
                .card_rows(i)
                .iter()
                .position(|r| r.contains(x, y))
                .map(|k| (i, first + k));
        }
        self.layout.chip_at(&self.model.state.apps, x, y)
    }

    /// Con el teclado: si la marcada no cabe en su tira, se abre su tarjeta; si se mueve
    /// a otro canal, se cierra la del anterior.
    fn sync_overflow(&mut self) {
        let Control::Apps(i) = self.model.focus else {
            return;
        };
        if self.model.selected_hidden(i, self.visible(i)) {
            self.overflow = Some(i);
        } else if self.overflow.is_some_and(|j| j != i) {
            self.overflow = None;
        }
    }

    /// Órdenes pendientes del usuario, en orden.
    pub fn take_commands(&mut self) -> Vec<MixCmd> {
        self.model.take_commands()
    }

    /// Arrastre o clic en la posición `(x, y)` sobre el control `c`.
    fn pointer(&mut self, c: Control, x: f32, y: f32) -> bool {
        let l = self.layout;
        let m = &mut self.model;
        match c {
            Control::Master => {
                let r = l.meter();
                let t = ((r.bottom() - y) / r.h).clamp(0.0, 1.0);
                m.set_master((t * f32::from(MASTER_STEPS)).round() as u8)
            }
            Control::Fader(i) => m.set_level(i, fader_level_at(l.fader_track(i), y)),
            Control::Crossfader => m.set_pos(crossfader_pos_at(l.cross_track(), x)),
            Control::Mic => m.set_mic(l.mic_at(x)),
            Control::Mute(_) | Control::OpenMain | Control::Apps(_) | Control::AddApp(_) => false,
        }
    }

    /// Pulsar sobre una app: la marca y empieza un posible arrastre.
    fn press_chip(&mut self, x: f32, y: f32) -> bool {
        let Some((i, k)) = self.chip_under(x, y) else {
            return false;
        };
        let exe = self.model.state.apps[i][k].exe.clone();
        self.model.select(&exe);
        self.model.show_focus = false;
        self.drag_chip = Some(ChipDrag {
            exe,
            start: (x, y),
            at: (x, y),
            moving: false,
        });
        true
    }

    /// Soltar la app arrastrada en `(x, y)`: si cae en la tira de otro canal, se mueve.
    fn drop_chip(&mut self, d: ChipDrag, x: f32, y: f32) -> bool {
        if !d.moving {
            return false;
        }
        self.overflow = None;
        // El canal de origen se busca ahora: la lista puede haber cambiado a mitad.
        let from = self.model.find_app(&d.exe).map(|(i, _)| i);
        if let (Some(from), Some(to)) = (from, self.layout.strip_at(x, y)) {
            self.model.selected = Some(d.exe);
            self.model.move_selected(from, to);
        }
        true // se quita la copia que seguía al ratón
    }
}

impl View for Mezcla {
    fn title(&self) -> &str {
        "NovaDeck"
    }

    fn size(&self) -> (f32, f32) {
        PREFERRED
    }

    fn min_size(&self) -> (f32, f32) {
        MINIMUM
    }

    fn zoom(&self, width: f32, height: f32) -> f32 {
        zoom_for(width, height)
    }

    fn resize(&mut self, width: f32, height: f32) {
        self.layout = Layout::new(width, height);
        self.close_needless_overflow();
    }

    fn paint(&mut self, c: &Canvas<'_>, _width: f32, _height: f32) {
        c.clear(BG);
        self.paint_sidebar(c);
        self.paint_header(c);
        self.paint_master(c);
        for i in 0..4 {
            self.paint_channel(c, i);
        }
        self.paint_chatmix(c);
        self.paint_mic(c);
        let m = &self.model;
        if m.show_focus && m.enabled(m.focus) {
            let (r, radius) = match m.focus {
                Control::AddApp(i) => {
                    let b = self.add_rect(i);
                    (b.inset(-3.0), (b.h / 2.0 + 3.0).min(12.0))
                }
                f => self.layout.focus_rect(f),
            };
            c.stroke(r, radius, 2.0, ACCENT);
        }
        self.paint_overflow(c);
        self.paint_chip_drag(c);
    }

    fn mouse_down(&mut self, x: f32, y: f32) -> bool {
        // Tarjeta abierta: dentro, solo sus apps; fuera, se cierra.
        if let Some(i) = self.overflow
            && self.overflow_card(i).contains(x, y)
        {
            self.press_chip(x, y);
            return true;
        }
        let l = &self.layout;
        let apps = &self.model.state.apps;
        if let Some(i) = (0..4).find(|&i| {
            overflow_rect(l.apps_zone(i), apps[i].len(), l.narrow())
                .is_some_and(|r| r.contains(x, y))
        }) {
            self.overflow = (self.overflow != Some(i)).then_some(i);
            return true;
        }
        let closed = self.overflow.take().is_some();
        if self.press_chip(x, y) {
            return true;
        }
        // Un clic fuera de las apps desmarca la marcada.
        let deselected = self.model.selected.take().is_some();
        let Some(ctl) = self.hit(x, y) else {
            return deselected || closed;
        };
        self.model.focus = ctl;
        self.model.show_focus = false;
        if !self.model.press(ctl) {
            self.model.drag = Some(ctl);
            self.pointer(ctl, x, y);
        }
        true
    }

    fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        if let Some(d) = &mut self.drag_chip {
            d.at = (x, y);
            let (dx, dy) = (x - d.start.0, y - d.start.1);
            d.moving |= dx.hypot(dy) > DRAG_THRESHOLD;
            return d.moving;
        }
        if let Some(ctl) = self.model.drag {
            return self.pointer(ctl, x, y);
        }
        let hover = self.hit(x, y);
        if hover == self.model.hover {
            return false;
        }
        self.model.hover = hover;
        true
    }

    fn mouse_up(&mut self, x: f32, y: f32) -> bool {
        self.model.drag = None;
        match self.drag_chip.take() {
            Some(d) => self.drop_chip(d, x, y),
            None => false,
        }
    }

    fn mouse_leave(&mut self) -> bool {
        self.model.hover.take().is_some()
    }

    fn wheel(&mut self, x: f32, y: f32, notches: i32) -> bool {
        self.layout
            .wheel_target(x, y)
            .filter(|&c| self.model.enabled(c))
            .is_some_and(|c| self.model.wheel_on(c, notches))
    }

    fn key(&mut self, key: Key, shift: bool) -> bool {
        if key == Key::Escape && (self.drag_chip.take().is_some() || self.overflow.take().is_some())
        {
            return true;
        }
        let changed = self.model.key(&ORDER, key, shift);
        let before = self.overflow;
        self.sync_overflow();
        changed || before != self.overflow
    }
}

// --- Dibujo -------------------------------------------------------------------------

impl Mezcla {
    fn card(c: &Canvas<'_>, r: Rect) {
        c.fill(r, 18.0, SURFACE);
        c.stroke(r, 18.0, 1.0, BORDER);
    }

    fn icon_box(c: &Canvas<'_>, cx: f32, cy: f32, size: f32, bg: Color, icon: &Icon, fg: Color) {
        let b = Rect::centered(cx, cy, size, size);
        c.fill(b, size * 0.32, bg);
        let s = size * 0.53;
        c.icon(icon, Rect::centered(cx, cy, s, s), fg);
    }

    /// Cifra grande con la unidad pequeña al lado, centradas juntas.
    fn big_number(c: &Canvas<'_>, value: &str, unit: &str, r: Rect, color: Color) {
        let wv = c.text_width(value, Font::Number);
        let wu = if unit.is_empty() {
            0.0
        } else {
            c.text_width(unit, Font::Unit) + 2.0
        };
        let x = r.center_x() - (wv + wu) / 2.0;
        c.text(
            value,
            Rect::new(x, r.y, wv + 1.0, r.h),
            Font::Number,
            color,
            Align::Left,
        );
        if !unit.is_empty() {
            c.text(
                unit,
                Rect::new(x + wv + 2.0, r.y + 4.0, wu + 1.0, r.h),
                Font::Unit,
                TEXT_2,
                Align::Left,
            );
        }
    }

    fn paint_sidebar(&self, c: &Canvas<'_>) {
        let l = &self.layout;
        c.fill(l.sidebar, 0.0, SIDEBAR);
        // Marca.
        let brand_x = if l.compact {
            l.sidebar.center_x()
        } else {
            24.0 + 15.0
        };
        Self::icon_box(c, brand_x, 30.0, 30.0, soft(ACCENT), &icon::MIX, ACCENT);
        if !l.compact {
            c.text(
                "NovaDeck",
                Rect::new(64.0, 18.0, 140.0, 24.0),
                Font::Brand,
                TEXT,
                Align::Left,
            );
        }
        // Secciones (por ahora solo Mezcla; el resto llega en etapas siguientes).
        for (i, (icon, name)) in NAV_ITEMS.iter().enumerate() {
            let r = l.nav[i];
            let active = i == 0;
            if active {
                c.fill(r, 10.0, soft(ACCENT));
            }
            let fg = if active { ACCENT } else { TEXT_3 };
            let icon_cx = if l.compact { r.center_x() } else { r.x + 21.0 };
            c.icon(icon, Rect::centered(icon_cx, r.center_y(), 18.0, 18.0), fg);
            if !l.compact {
                c.text(
                    name,
                    Rect::new(r.x + 42.0, r.y, r.w - 42.0, r.h),
                    if active { Font::NavActive } else { Font::Nav },
                    if active { TEXT } else { TEXT_3 },
                    Align::Left,
                );
            }
        }
        let (status, dot) = self.status();
        match l.device_card {
            Some(card) => self.paint_device_card(c, card, status, dot),
            None => {
                // Compacta: solo el punto de estado al pie.
                c.fill(
                    Rect::centered(l.sidebar.center_x(), l.height - 28.0, 10.0, 10.0),
                    5.0,
                    dot,
                );
            }
        }
    }

    /// Texto y color del estado del aparato.
    fn status(&self) -> (&'static str, Color) {
        match self.model.state.dac {
            DacLink::Searching => ("Buscando la base…", CHAT),
            DacLink::Connected => match self.model.state.headset {
                Some(h) if h.connected && h.headset_battery.is_low() => ("Batería baja", CHAT),
                Some(h) if h.connected => ("Todo en orden", AUX),
                _ => ("Auriculares apagados", TEXT_3),
            },
        }
    }

    fn paint_device_card(&self, c: &Canvas<'_>, r: Rect, status: &str, dot: Color) {
        c.fill(r, 14.0, SURFACE);
        let x = r.x + 14.0;
        let w = r.w - 28.0;
        Self::icon_box(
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

        let headset = self.model.state.headset.filter(|_| self.model.connected());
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

    fn paint_header(&self, c: &Canvas<'_>) {
        let m = self.layout.main;
        c.text(
            "Mezcla",
            Rect::new(m.x, m.y, m.w, 28.0),
            Font::Title,
            TEXT,
            Align::Left,
        );
        let sub = "Ajusta cuánto suena cada cosa. Se guarda solo.";
        c.text(
            sub,
            Rect::new(m.x, m.y + 30.0, m.w, 18.0),
            Font::Body,
            TEXT_2,
            Align::Left,
        );

        // Píldoras a la derecha (perfil y ecualización), si caben junto al texto.
        let free_x = m.x + c.text_width(sub, Font::Body) + 24.0;
        let cy = m.y + 24.0;
        let mut right = m.right();
        let eq = self.model.state.eq_preset.name();
        let eq_w = 14.0 + 16.0 + 8.0 + c.text_width(eq, Font::Body) + 14.0;
        if right - eq_w >= free_x {
            let r = Rect::new(right - eq_w, cy - 19.0, eq_w, 38.0);
            c.fill(r, 19.0, SURFACE);
            c.stroke(r, 19.0, 1.0, BORDER);
            c.icon(
                &icon::EQUALIZER,
                Rect::centered(r.x + 22.0, cy, 16.0, 16.0),
                TEXT_2,
            );
            c.text(
                eq,
                Rect::new(r.x + 38.0, r.y, r.w - 44.0, r.h),
                Font::Body,
                TEXT_2,
                Align::Left,
            );
            right = r.x - 8.0;
        }
        let name = self.model.state.profile.as_str();
        let p_w = 6.0 + 26.0 + 8.0 + c.text_width(name, Font::Label) + 14.0;
        if !name.is_empty() && right - p_w >= free_x {
            let r = Rect::new(right - p_w, cy - 19.0, p_w, 38.0);
            c.fill(r, 19.0, SURFACE);
            c.stroke(r, 19.0, 1.0, BORDER);
            let avatar = Rect::centered(r.x + 19.0, cy, 26.0, 26.0);
            c.fill(avatar, 13.0, soft(ACCENT));
            let initial: String = name.chars().take(1).collect::<String>().to_uppercase();
            c.text(&initial, avatar, Font::SmallBold, ACCENT, Align::Center);
            c.text(
                name,
                Rect::new(r.x + 40.0, r.y, r.w - 46.0, r.h),
                Font::Label,
                TEXT,
                Align::Left,
            );
        }
    }

    fn paint_master(&self, c: &Canvas<'_>) {
        let l = &self.layout;
        let s = l.strips[0];
        let cx = s.center_x();
        Self::card(c, s);
        Self::icon_box(c, cx, s.y + 33.0, 34.0, TRACK, &icon::SPEAKER, TEXT);
        c.text(
            "General",
            Rect::new(s.x, s.y + 56.0, s.w, 18.0),
            Font::Label,
            TEXT,
            Align::Center,
        );
        let num = Rect::new(s.x, s.y + 76.0, s.w, 38.0);
        match self.model.state.master.filter(|_| self.model.connected()) {
            Some(v) => Self::big_number(c, &v.percent().to_string(), "%", num, TEXT),
            None => Self::big_number(c, "—", "", num, DIM),
        }

        let m = l.meter();
        c.fill(m, 19.0, BG);
        let inner = m.inset(6.0);
        let seg_h = (inner.h - f32::from(METER_SEGMENTS - 1) * 2.0) / f32::from(METER_SEGMENTS);
        let on = meter_lit(&self.model.state);
        let lit = if self.model.drag == Some(Control::Master)
            || self.model.hover == Some(Control::Master)
        {
            THUMB
        } else {
            TEXT
        };
        for k in 0..METER_SEGMENTS {
            let y = inner.bottom() - f32::from(k + 1) * seg_h - f32::from(k) * 2.0;
            let color = if k < on { lit } else { TRACK };
            c.fill(
                Rect::new(inner.x, y, inner.w, seg_h),
                3.0_f32.min(seg_h / 2.0),
                color,
            );
        }
        let note = if self.model.connected() {
            "Sigue a la rueda"
        } else {
            "Sin conexión"
        };
        let note2 = if self.model.connected() {
            "del DAC"
        } else {
            "con la base"
        };
        c.text(
            note,
            Rect::new(s.x, s.bottom() - 50.0, s.w, 16.0),
            Font::Small,
            TEXT_3,
            Align::Center,
        );
        c.text(
            note2,
            Rect::new(s.x, s.bottom() - 34.0, s.w, 16.0),
            Font::Small,
            TEXT_3,
            Align::Center,
        );
    }

    fn paint_channel(&self, c: &Canvas<'_>, i: usize) {
        let l = &self.layout;
        let ch = Channel::ALL[i];
        let color = channel_color(ch);
        let level = self.model.state.channels[i];
        let s = l.strip(i);
        let cx = s.center_x();
        Self::card(c, s);
        Self::icon_box(
            c,
            cx,
            s.y + 33.0,
            34.0,
            soft(color),
            channel_icon(ch),
            color,
        );
        c.text(
            channel_name(ch),
            Rect::new(s.x, s.y + 56.0, s.w, 18.0),
            Font::Label,
            TEXT,
            Align::Center,
        );
        Self::big_number(
            c,
            &level.level.to_string(),
            "%",
            Rect::new(s.x, s.y + 76.0, s.w, 38.0),
            if level.muted { DIM } else { TEXT },
        );

        // Fader.
        let t = l.fader_track(i);
        c.fill(t, 6.0, TRACK);
        let fill_h = t.h * f32::from(level.level) / 100.0;
        if fill_h > 0.5 {
            c.fill(
                Rect::new(t.x, t.bottom() - fill_h, t.w, fill_h),
                6.0_f32.min(fill_h / 2.0),
                if level.muted { DIM } else { color },
            );
        }
        let thumb = Rect::centered(cx, t.bottom() - fill_h, 40.0, 22.0);
        c.fill(
            thumb.inset(-1.0),
            12.0,
            Color::hex(0x000000).with_alpha(0.35),
        );
        c.fill(thumb, 11.0, THUMB);
        for dx in [-4.0, 0.0, 4.0] {
            c.fill(
                Rect::centered(cx + dx, thumb.center_y(), 1.0, 8.0),
                0.0,
                GRIP,
            );
        }

        // Nota: lo que reciben de verdad las apps (D14).
        let (note, note_color) = if level.muted {
            ("En silencio".to_string(), MUTED)
        } else {
            let side = match ch {
                Channel::Game => u32::from(self.model.state.chatmix.game()),
                Channel::Chat => u32::from(self.model.state.chatmix.chat()),
                _ => 100,
            };
            let pct = (u32::from(level.level) * side + 50) / 100;
            (format!("Suena al {pct} %"), TEXT_2)
        };
        c.text(
            &note,
            l.note_rect(i),
            Font::Small,
            note_color,
            Align::Center,
        );

        // Silencio.
        let b = l.mute_button(i);
        let hover = self.model.hover == Some(Control::Mute(i));
        let (bg, border, fg, label) = if level.muted {
            (
                Color::hex(0xFF7A6E).with_alpha(if hover { 0.22 } else { 0.14 }),
                Color::hex(0xFF7A6E).with_alpha(0.35),
                MUTED,
                "Silenciado",
            )
        } else {
            (
                if hover { BORDER } else { RAISED },
                Color::hex(0x2B3038),
                if hover { TEXT } else { TEXT_2 },
                "Silenciar",
            )
        };
        c.fill(b, 15.0, bg);
        c.stroke(b, 15.0, 1.0, border);
        let speaker = if level.muted {
            &icon::SPEAKER_OFF
        } else {
            &icon::SPEAKER_BODY
        };
        if l.narrow() {
            c.icon(
                speaker,
                Rect::centered(b.center_x(), b.center_y(), 15.0, 15.0),
                fg,
            );
        } else {
            let tw = c.text_width(label, Font::SmallBold);
            let x = b.center_x() - (14.0 + 6.0 + tw) / 2.0;
            c.icon(speaker, Rect::new(x, b.center_y() - 7.0, 14.0, 14.0), fg);
            c.text(
                label,
                Rect::new(x + 20.0, b.y, tw + 2.0, b.h),
                Font::SmallBold,
                fg,
                Align::Left,
            );
        }

        // Apps que suenan en el canal.
        self.paint_apps(c, i, color);
        self.paint_selected(c, i);
    }

    /// Icono de una app, o su inicial en un círculo del color del canal si no tiene.
    fn app_icon(c: &Canvas<'_>, app: &AppChip, r: Rect, color: Color) {
        match &app.icon {
            Some(img) => c.image(img, r),
            None => {
                c.fill(r, r.w / 2.0, soft(color));
                let initial: String = app.name.chars().take(1).collect::<String>().to_uppercase();
                c.text(&initial, r, Font::Tiny, color, Align::Center);
            }
        }
    }

    fn paint_apps(&self, c: &Canvas<'_>, i: usize, color: Color) {
        let l = &self.layout;
        let zone = l.apps_zone(i);
        let apps = &self.model.state.apps[i];
        let v = apps_view(zone, apps.len(), l.narrow());
        let list = matches!(v, AppsView::List { .. });
        for (k, app) in apps[..v.shown()].iter().enumerate() {
            let r = v.slot(zone, k);
            if list {
                let icon = Rect::centered(r.x + 10.0, r.center_y(), 16.0, 16.0);
                Self::app_icon(c, app, icon, color);
                let name = Rect::new(r.x + 24.0, r.y, r.w - 24.0, r.h);
                c.text(&app.name, name, Font::Small, TEXT_2, Align::Left);
            } else {
                Self::app_icon(c, app, r, color);
            }
        }
        if let Some(r) = overflow_rect(zone, apps.len(), l.narrow()) {
            let r = if list {
                Rect::new(r.x + 4.0, r.y, 24.0, r.h)
            } else {
                r
            };
            c.text("…", r, Font::Label, TEXT_2, Align::Center);
        }
        // "+": meter un exe en el canal aunque no suene.
        let b = self.add_rect(i);
        let hover = self.model.hover == Some(Control::AddApp(i));
        let fg = if hover { TEXT } else { TEXT_3 };
        let circle = if list {
            Rect::centered(b.x + 10.0, b.center_y(), 18.0, 18.0)
        } else {
            Rect::centered(b.center_x(), b.center_y(), 18.0, 18.0)
        };
        c.fill(circle, 9.0, if hover { BORDER } else { RAISED });
        c.text("+", circle, Font::Label, fg, Align::Center);
        if list {
            let label = Rect::new(b.x + 24.0, b.y, b.w - 24.0, b.h);
            c.text("Añadir app", label, Font::Small, fg, Align::Left);
        }
    }

    /// Anillo en la app marcada del canal `i`, si está visible.
    fn paint_selected(&self, c: &Canvas<'_>, i: usize) {
        let m = &self.model;
        let Some(exe) = m.selected.as_deref() else {
            return;
        };
        let apps = &m.state.apps[i];
        let Some(k) = apps.iter().position(|a| a.exe.eq_ignore_ascii_case(exe)) else {
            return;
        };
        let l = &self.layout;
        if let Some(r) = chip_rects(l.apps_zone(i), apps.len(), l.narrow()).get(k) {
            let ring = r.inset(-2.0);
            c.stroke(ring, (ring.h / 2.0).min(8.0), 2.0, ACCENT);
        }
    }

    /// Tarjeta abierta con las apps que no caben, encima de todo.
    fn paint_overflow(&self, c: &Canvas<'_>) {
        let Some(i) = self.overflow else { return };
        let card = self.overflow_card(i);
        c.fill(card, 10.0, RAISED);
        c.stroke(card, 10.0, 1.0, BORDER);
        let apps = &self.model.state.apps[i];
        let color = channel_color(Channel::ALL[i]);
        let first = self.visible(i);
        let selected = self.model.selected.as_deref();
        for (row, app) in self.card_rows(i).into_iter().zip(&apps[first..]) {
            let cy = row.center_y();
            Self::app_icon(c, app, Rect::centered(row.x + 12.0, cy, 16.0, 16.0), color);
            c.text(
                &app.name,
                Rect::new(row.x + 26.0, row.y, row.w - 30.0, row.h),
                Font::Small,
                TEXT_2,
                Align::Left,
            );
            if selected.is_some_and(|exe| exe.eq_ignore_ascii_case(&app.exe)) {
                c.stroke(row, 8.0, 2.0, ACCENT);
            }
        }
    }

    /// Mientras se arrastra una app: la tira destino resaltada y la app bajo el ratón.
    fn paint_chip_drag(&self, c: &Canvas<'_>) {
        let Some(d) = self.drag_chip.as_ref().filter(|d| d.moving) else {
            return;
        };
        let m = &self.model;
        let Some((from, k)) = m.find_app(&d.exe) else {
            return;
        };
        let l = &self.layout;
        if let Some(to) = l.strip_at(d.at.0, d.at.1).filter(|&to| to != from) {
            let color = channel_color(Channel::ALL[to]);
            c.stroke(l.strip(to), 18.0, 2.0, color);
        }
        let app = &m.state.apps[from][k];
        let r = Rect::centered(d.at.0, d.at.1, 20.0, 20.0);
        c.fill(r.inset(-4.0), 8.0, RAISED);
        Self::app_icon(c, app, r, channel_color(Channel::ALL[from]));
    }

    fn paint_chatmix(&self, c: &Canvas<'_>) {
        let l = &self.layout;
        let m = l.chatmix;
        Self::card(c, m);
        let on = self.model.connected();
        let title_w = c.text_width("ChatMix", Font::NavActive);
        c.text(
            "ChatMix",
            Rect::new(m.x + 20.0, m.y + 14.0, title_w + 2.0, 20.0),
            Font::NavActive,
            TEXT,
            Align::Left,
        );
        let sub = if on {
            "equilibrio entre voz y juego · gira la rueda del DAC"
        } else {
            "sin la base no hay ChatMix"
        };
        let sx = m.x + 20.0 + title_w + 8.0;
        c.text(
            sub,
            Rect::new(sx, m.y + 15.0, m.right() - 20.0 - sx, 20.0),
            Font::Small,
            TEXT_3,
            Align::Left,
        );

        let mix = self.model.state.chatmix;
        let row = m.y + 66.0;
        let side_w = l.chat_side_w();
        let icons = side_w > 60.0;
        let name_color = if on { TEXT } else { DIM };
        // D17: Game a la izquierda, Chat a la derecha.
        let sides = [
            (
                GAME,
                &icon::GAMEPAD,
                "Game",
                mix.game(),
                m.x + 20.0,
                Align::Left,
            ),
            (
                CHAT,
                &icon::CHAT,
                "Chat",
                mix.chat(),
                m.right() - 20.0 - side_w,
                Align::Right,
            ),
        ];
        for (k, (color, icon, name, pct, x, align)) in sides.into_iter().enumerate() {
            let mut text = Rect::new(x, row, side_w, 16.0);
            if icons {
                let icon_cx = if k == 0 { x + 14.0 } else { x + side_w - 14.0 };
                Self::icon_box(c, icon_cx, row, 28.0, soft(color), icon, color);
                text.w -= 36.0;
                if k == 0 {
                    text.x += 36.0;
                }
            }
            c.text(
                name,
                Rect::new(text.x, row - 17.0, text.w, 16.0),
                Font::SmallBold,
                name_color,
                align,
            );
            c.text(
                &format!("{pct} %"),
                Rect::new(text.x, row + 1.0, text.w, 16.0),
                Font::Small,
                TEXT_2,
                align,
            );
        }

        let t = l.cross_track();
        c.fill(t, 3.0, TRACK);
        let center = crossfader_x(t, 12);
        let thumb_x = crossfader_x(t, self.model.pos());
        let (a, b) = if thumb_x < center {
            (thumb_x, center)
        } else {
            (center, thumb_x)
        };
        if on && b - a > 0.5 {
            c.fill(Rect::new(a, t.y, b - a, t.h), 3.0, ACCENT.with_alpha(0.55));
        }
        for p in 0..=CROSSFADER_MAX {
            let size = if p == 12 { 10.0 } else { 4.0 };
            let color = if p == 12 { TEXT_2 } else { DETENT };
            c.fill(
                Rect::centered(crossfader_x(t, p), t.center_y(), size, size),
                size / 2.0,
                color,
            );
        }
        let thumb = Rect::centered(thumb_x, t.center_y(), 28.0, 24.0);
        if on {
            c.fill(
                thumb.inset(-1.0),
                13.0,
                Color::hex(0x000000).with_alpha(0.35),
            );
            c.fill(thumb, 12.0, THUMB);
            c.fill(Rect::centered(thumb_x, t.center_y(), 8.0, 8.0), 4.0, ACCENT);
        } else {
            c.stroke(thumb, 12.0, 1.0, DETENT);
        }
    }

    fn paint_mic(&self, c: &Canvas<'_>) {
        let l = &self.layout;
        let r = l.mic;
        Self::card(c, r);
        let on = self.model.connected();
        let row = r.y + 30.0;
        Self::icon_box(c, r.x + 32.0, row, 28.0, TRACK, &icon::MIC, TEXT);
        c.text(
            "Micrófono",
            Rect::new(r.x + 56.0, row - 10.0, r.w - 140.0, 20.0),
            Font::Label,
            TEXT,
            Align::Left,
        );
        let badge = match (on, self.model.state.mic_muted) {
            (true, Some(false)) => Some(("Abierto", AUX)),
            (true, Some(true)) => Some(("Silenciado", MUTED)),
            _ => None,
        };
        if let Some((text, color)) = badge {
            let w = c.text_width(text, Font::Tiny) + 18.0;
            let b = Rect::new(r.right() - 18.0 - w, row - 11.0, w, 22.0);
            c.fill(b, 11.0, soft(color));
            c.text(text, b, Font::Tiny, color, Align::Center);
        }
        let hover = self.model.hover == Some(Control::Mic) || self.model.drag == Some(Control::Mic);
        for k in 0..10u8 {
            let seg = l.mic_segment(k);
            let lit = on && k < self.model.state.mic_volume.get();
            let color = match (lit, hover) {
                (true, true) => THUMB,
                (true, false) => TEXT,
                (false, _) => TRACK,
            };
            c.fill(seg, 3.0, color);
        }
        let y = r.y + 70.0;
        c.text(
            "Stream Mix",
            Rect::new(r.x + 18.0, y, r.w - 36.0, 18.0),
            Font::Small,
            TEXT_2,
            Align::Left,
        );
        let s = self.model.state.stream_mix;
        let value = if on {
            format!("{} · {} · {}", s.main(), s.aux(), s.mic())
        } else {
            "—".to_string()
        };
        c.text(
            &value,
            Rect::new(r.x + 18.0, y, r.w - 36.0, 18.0),
            Font::Small,
            TEXT,
            Align::Right,
        );
    }
}

#[cfg(test)]
mod tests {
    use protocol::values::{ChatMix, HeadphoneVolume, MicVolume};

    use super::*;

    fn conectado() -> MixState {
        MixState {
            dac: DacLink::Connected,
            master: Some(HeadphoneVolume::clamped(28)),
            chatmix: ChatMix::from_index(11).unwrap(),
            ..MixState::default()
        }
    }

    #[test]
    fn la_distribucion_se_adapta() {
        for (w, h) in [
            MINIMUM,
            (900.0, 600.0),
            PREFERRED,
            (1366.0, 700.0),
            (2560.0, 1380.0),
        ] {
            let l = Layout::new(w, h);
            assert_eq!(l.compact, w < COMPACT_BELOW, "{w}x{h}");
            // Las tiras ocupan el ancho del contenido, sin salirse ni pisarse.
            assert!((l.strips[4].right() - l.main.right()).abs() < 0.01);
            for k in 0..4 {
                assert!(l.strips[k].right() < l.strips[k + 1].x);
            }
            assert!(l.strips[0].w >= 90.0, "{w}x{h}: tira de {}", l.strips[0].w);
            // Fader y medidor con recorrido útil; el botón no pisa el fader.
            for i in 0..4 {
                assert!(l.fader_track(i).h >= 56.0, "{w}x{h}");
                // El tirador (11 por debajo del final de la pista) no pisa la nota.
                assert!(l.fader_track(i).bottom() + 11.0 < l.note_rect(i).y);
                // Las apps caben en la tira.
                assert!(
                    l.apps_zone(i).bottom() <= l.strip(i).bottom() - 10.0,
                    "{w}x{h}"
                );
                assert!(l.mute_button(i).y > l.fader_track(i).bottom() + 20.0);
                assert!(l.mute_button(i).right() <= l.strip(i).right());
            }
            assert!(l.meter().h >= 100.0);
            // Fila de abajo bajo las tiras, dentro de la ventana.
            assert!(l.chatmix.y > l.strips[0].bottom());
            assert!(l.chatmix.bottom() <= h - 22.0 + 0.01);
            // Proporción: tiras con ancho y alto acotados, sin estirarse.
            assert!(l.strips[0].w <= MAX_STRIP_W + 0.01);
            assert!(l.strips[0].h <= (l.strips[0].w * MAX_STRIP_RATIO).max(DESIGN_STRIPS_H) + 0.01);
            assert!(l.chatmix.right() < l.mic.x);
            assert!(l.cross_track().w > 120.0, "{w}x{h}");
            // La tarjeta del aparato no pisa las secciones.
            if let Some(card) = l.device_card {
                assert!(card.y > l.nav[4].bottom());
            }
        }
        assert_eq!(Layout::new(10.0, 10.0), Layout::new(MINIMUM.0, MINIMUM.1));
    }

    #[test]
    fn en_grande_la_consola_queda_centrada_sin_estirarse() {
        // Hasta el tamaño de diseño ocupa todo el espacio, como antes.
        let l = Layout::new(PREFERRED.0, PREFERRED.1);
        assert!((l.chatmix.bottom() - (PREFERRED.1 - 22.0)).abs() < 0.01);
        // Pantalla grande: misma proporción y centrada en el espacio que deja la barra.
        let (w, h) = (2560.0, 1380.0);
        let l = Layout::new(w, h);
        assert!((l.strips[0].w - MAX_STRIP_W).abs() < 0.01);
        assert!((l.strips[0].h - MAX_STRIP_W * MAX_STRIP_RATIO).abs() < 0.01);
        let left = l.main.x - (SIDEBAR_W + 28.0);
        let right = (w - 28.0) - l.main.right();
        assert!((left - right).abs() < 0.01 && left > 100.0);
        let top = l.main.y - 18.0;
        let bottom = (h - 22.0) - l.main.bottom();
        assert!((top - bottom).abs() < 0.01 && top > 100.0);
        // El fader no pasa de un largo razonable.
        assert!(l.fader_track(0).h < 260.0);
    }

    #[test]
    fn crece_en_proporcion_en_pantallas_grandes() {
        assert_eq!(zoom_for(PREFERRED.0, PREFERRED.1), 1.0);
        assert_eq!(zoom_for(800.0, 600.0), 1.0); // al achicar, sin zoom: se adapta
        // Algo mayor que el diseño: aún sin zoom (solo margen).
        assert_eq!(zoom_for(1200.0, 760.0), 1.0);
        // 1080p al 100 %, maximizada (~1920×1010): limita el alto.
        assert_eq!(zoom_for(1920.0, 1010.0), 1.25);
        // 1440p al 100 %, maximizada (~2560×1370).
        assert_eq!(zoom_for(2560.0, 1370.0), 1.625);
        // 1440p al 150 % (~1707×913 DIPs).
        assert_eq!(zoom_for(1707.0, 913.0), 1.125);
        // Ultrapanorámica: manda el alto; nunca pasa del máximo.
        assert_eq!(zoom_for(5120.0, 1370.0), 1.625);
        assert_eq!(zoom_for(8000.0, 4000.0), MAX_ZOOM);
    }

    #[test]
    fn filas_de_apps_segun_el_alto() {
        assert_eq!(Layout::new(MINIMUM.0, MINIMUM.1).app_rows, 1);
        assert!(Layout::new(PREFERRED.0, PREFERRED.1).app_rows >= 2);
        assert_eq!(Layout::new(2560.0, 1380.0).app_rows, MAX_APP_ROWS);
    }

    #[test]
    fn apps_con_nombre_solo_icono_o_icono_pequeno() {
        // Detrás de las apps siempre va el "+": ocupa un hueco.
        let ancha = Rect::new(0.0, 0.0, 150.0, 3.0 * APP_ROW_H);
        assert_eq!(
            apps_view(ancha, 0, false),
            AppsView::List { shown: 0, more: 0 }
        );
        assert_eq!(
            apps_view(ancha, 2, false),
            AppsView::List { shown: 2, more: 0 }
        );
        // Sobran: una con nombre, "…" y "+".
        assert_eq!(
            apps_view(ancha, 5, false),
            AppsView::List { shown: 1, more: 4 }
        );
        assert_eq!(apps_view(ancha, 5, false).slots(), 3);
        // Una sola fila y varias apps: solo iconos, todos visibles.
        let baja = Rect::new(0.0, 0.0, 150.0, APP_ROW_H);
        assert!(matches!(
            apps_view(baja, 4, false),
            AppsView::Icons {
                size: 20.0,
                shown: 4,
                more: 0,
                ..
            }
        ));
        // Tira estrecha: iconos; si no caben grandes, pequeños; si tampoco, "…".
        let estrecha = Rect::new(0.0, 0.0, 76.0, APP_ROW_H);
        assert!(matches!(
            apps_view(estrecha, 1, true),
            AppsView::Icons {
                size: 20.0,
                shown: 1,
                ..
            }
        ));
        assert!(matches!(
            apps_view(estrecha, 3, true),
            AppsView::Icons {
                size: 14.0,
                shown: 3,
                more: 0,
                ..
            }
        ));
        let AppsView::Icons {
            shown,
            more,
            per_row,
            ..
        } = apps_view(estrecha, 9, true)
        else {
            panic!()
        };
        assert_eq!((shown + 2, shown + more), (per_row, 9));
    }

    #[test]
    fn tab_salta_lo_que_necesita_la_base() {
        let mut m = Mezcla::new(MixState::default()); // sin base
        m.model.focus = Control::AddApp(3);
        m.key(Key::Tab, false);
        assert_eq!(m.model.focus, Control::Fader(0)); // ni ChatMix, ni micro, ni general
        m.key(Key::Tab, true);
        assert_eq!(m.model.focus, Control::AddApp(3));
        m.set_state(conectado());
        m.model.focus = Control::AddApp(3);
        m.key(Key::Tab, false);
        assert_eq!(m.model.focus, Control::Crossfader);
    }

    #[test]
    fn arrastrar_un_fader_manda_ordenes_y_no_lo_pisa_el_estado() {
        let mut m = Mezcla::new(conectado());
        let t = m.layout.fader_track(1); // Chat, en 100
        assert!(m.mouse_down(t.center_x(), t.bottom()));
        assert_eq!(m.take_commands(), [MixCmd::Level(Channel::Chat, 0)]);
        m.mouse_move(t.center_x(), t.center_y());
        assert_eq!(m.take_commands(), [MixCmd::Level(Channel::Chat, 50)]);
        // Llega un estado viejo a mitad del arrastre: el fader sigue donde está el ratón.
        let mut viejo = conectado();
        viejo.channels[1].level = 80;
        viejo.profile = "Juego".into();
        assert!(m.set_state(viejo));
        assert_eq!(m.state().channels[1].level, 50);
        assert_eq!(m.state().profile, "Juego");
        m.mouse_up(0.0, 0.0);
        let mut otro = conectado();
        otro.channels[1].level = 80;
        m.set_state(otro);
        assert_eq!(m.state().channels[1].level, 80);
    }

    #[test]
    fn el_general_va_en_escalones_del_dac() {
        let mut m = Mezcla::new(conectado());
        let r = m.layout.meter();
        m.mouse_down(r.center_x(), r.y - 5.0); // arriba del todo = lo más alto
        m.mouse_up(0.0, 0.0);
        assert_eq!(
            m.take_commands(),
            [MixCmd::Master(HeadphoneVolume::clamped(0))]
        );
        m.mouse_down(r.center_x(), r.bottom() + 5.0);
        m.mouse_up(0.0, 0.0);
        assert_eq!(
            m.take_commands(),
            [MixCmd::Master(HeadphoneVolume::clamped(56))]
        );
        m.model.focus = Control::Master;
        m.key(Key::Up, false);
        assert_eq!(
            m.take_commands(),
            [MixCmd::Master(HeadphoneVolume::clamped(55))]
        );
        m.wheel(r.center_x(), r.center_y(), 2);
        assert_eq!(
            m.take_commands(),
            [MixCmd::Master(HeadphoneVolume::clamped(53))]
        );
    }

    #[test]
    fn chatmix_game_a_la_izquierda() {
        let mut m = Mezcla::new(conectado());
        let t = m.layout.cross_track();
        m.mouse_down(t.x, t.center_y());
        m.mouse_up(0.0, 0.0);
        let [MixCmd::ChatMix(c)] = m.take_commands()[..] else {
            panic!()
        };
        assert_eq!((c.game(), c.chat()), (100, 0));
        m.mouse_down(t.right(), t.center_y());
        m.mouse_up(0.0, 0.0);
        assert_eq!(m.state().chatmix.chat(), 100);
        assert_eq!(m.state().chatmix.game(), 0);
    }

    #[test]
    fn sin_base_no_se_tocan_los_controles_del_dac() {
        let mut m = Mezcla::new(MixState::default());
        let t = m.layout.cross_track();
        assert!(!m.mouse_down(t.center_x(), t.center_y()));
        let r = m.layout.mic_row();
        assert!(!m.mouse_down(r.center_x(), r.center_y()));
        assert!(!m.wheel(
            m.layout.strips[0].center_x(),
            m.layout.strips[0].center_y(),
            1
        ));
        assert!(m.take_commands().is_empty());
        // Los canales sí: mueven apps de Windows aunque no haya base.
        let b = m.layout.mute_button(2);
        assert!(m.mouse_down(b.center_x(), b.center_y()));
        assert_eq!(m.take_commands(), [MixCmd::Mute(Channel::Media, true)]);
    }

    #[test]
    fn micro_por_segmentos() {
        let mut m = Mezcla::new(conectado());
        let s = m.layout.mic_segment(2);
        m.mouse_down(s.center_x(), s.center_y());
        m.mouse_up(0.0, 0.0);
        assert_eq!(m.take_commands(), [MixCmd::Mic(MicVolume::clamped(3))]);
        m.model.focus = Control::Mic;
        m.key(Key::End, false);
        m.key(Key::Left, false); // ya en el mínimo: nada
        assert_eq!(m.take_commands(), [MixCmd::Mic(MicVolume::clamped(1))]);
    }

    #[test]
    fn espacio_silencia_el_canal_con_foco() {
        let mut m = Mezcla::new(conectado());
        m.model.focus = Control::Mute(0);
        assert!(m.key(Key::Space, false));
        assert_eq!(m.take_commands(), [MixCmd::Mute(Channel::Game, true)]);
        assert!(m.state().channels[0].muted);
    }

    // --- Mover apps entre canales (D18) ---

    fn con_apps() -> MixState {
        MixState {
            apps: [
                vec![AppChip::named("Steam")],
                vec![AppChip::named("Discord")],
                vec![],
                vec![],
            ],
            ..conectado()
        }
    }

    fn assign(exe: &str, channel: Channel) -> MixCmd {
        MixCmd::Assign {
            exe: exe.into(),
            channel,
        }
    }

    /// Centro de la miniatura `k` del canal `i`.
    fn chip(m: &Mezcla, i: usize, k: usize) -> (f32, f32) {
        let l = &m.layout;
        let r = chip_rects(l.apps_zone(i), m.state().apps[i].len(), l.narrow())[k];
        (r.center_x(), r.center_y())
    }

    fn centro(r: Rect) -> (f32, f32) {
        (r.center_x(), r.center_y())
    }

    fn arrastrar(m: &mut Mezcla, from: (f32, f32), to: (f32, f32)) {
        m.mouse_down(from.0, from.1);
        m.mouse_move(from.0 + 10.0, from.1 + 10.0);
        m.mouse_move(to.0, to.1);
        m.mouse_up(to.0, to.1);
    }

    fn nombres(m: &Mezcla, i: usize) -> Vec<&str> {
        m.state().apps[i].iter().map(|a| a.name.as_str()).collect()
    }

    #[test]
    fn arrastrar_una_app_a_otra_tira_la_asigna() {
        let mut m = Mezcla::new(con_apps());
        let media = centro(m.layout.strip(2));
        let steam = chip(&m, 0, 0);
        arrastrar(&mut m, steam, media);
        assert_eq!(m.take_commands(), [assign("Steam", Channel::Media)]);
        assert_eq!(nombres(&m, 2), ["Steam"]);
        assert!(m.state().apps[0].is_empty());
    }

    #[test]
    fn un_clic_sin_mover_solo_marca() {
        let mut m = Mezcla::new(con_apps());
        let (x, y) = chip(&m, 0, 0);
        assert!(m.mouse_down(x, y));
        m.mouse_move(x + 3.0, y); // por debajo del umbral
        m.mouse_up(x + 3.0, y);
        assert!(m.take_commands().is_empty());
        assert_eq!(m.model.selected.as_deref(), Some("Steam"));
        assert_eq!(m.model.focus, Control::Apps(0));
        // Un clic fuera desmarca.
        m.mouse_down(5.0, 5.0);
        assert_eq!(m.model.selected, None);
    }

    #[test]
    fn soltar_en_la_misma_tira_en_la_general_o_fuera_no_hace_nada() {
        let mut m = Mezcla::new(con_apps());
        let destinos = [
            centro(m.layout.strip(0)),
            centro(m.layout.strips[0]),
            (5.0, 5.0),
        ];
        for to in destinos {
            let steam = chip(&m, 0, 0);
            arrastrar(&mut m, steam, to);
            assert!(m.take_commands().is_empty(), "{to:?}");
            assert_eq!(nombres(&m, 0), ["Steam"]);
        }
    }

    #[test]
    fn escape_cancela_el_arrastre() {
        let mut m = Mezcla::new(con_apps());
        let (x, y) = chip(&m, 0, 0);
        let media = centro(m.layout.strip(2));
        m.mouse_down(x, y);
        m.mouse_move(media.0, media.1);
        assert!(m.key(Key::Escape, false));
        m.mouse_up(media.0, media.1);
        assert!(m.take_commands().is_empty());
    }

    #[test]
    fn llega_otra_lista_a_mitad_del_arrastre() {
        let mut m = Mezcla::new(con_apps());
        let (x, y) = chip(&m, 0, 0);
        m.mouse_down(x, y);
        m.mouse_move(x + 10.0, y + 10.0);
        let mut nueva = con_apps();
        nueva.apps[0] = vec![AppChip::named("Chrome"), AppChip::named("Steam")];
        m.set_state(nueva);
        let chat = centro(m.layout.strip(1));
        m.mouse_move(chat.0, chat.1);
        m.mouse_up(chat.0, chat.1);
        assert_eq!(m.take_commands(), [assign("Steam", Channel::Chat)]);
        assert_eq!(nombres(&m, 0), ["Chrome"]);
        assert_eq!(nombres(&m, 1), ["Discord", "Steam"]);
    }

    #[test]
    fn flechas_mueven_la_marcada_sin_dar_la_vuelta() {
        let mut m = Mezcla::new(con_apps());
        let (x, y) = chip(&m, 0, 0);
        m.mouse_down(x, y);
        m.mouse_up(x, y);
        m.key(Key::Right, false);
        m.key(Key::Right, false);
        assert_eq!(
            m.take_commands(),
            [
                assign("Steam", Channel::Chat),
                assign("Steam", Channel::Media)
            ]
        );
        assert_eq!(m.model.focus, Control::Apps(2));
        assert_eq!(m.model.selected.as_deref(), Some("Steam"));
        m.key(Key::Left, false);
        m.key(Key::Left, false);
        m.key(Key::Left, false); // ya en Game: no da la vuelta
        assert_eq!(
            m.take_commands(),
            [
                assign("Steam", Channel::Chat),
                assign("Steam", Channel::Game)
            ]
        );
        for _ in 0..3 {
            m.key(Key::Right, false);
        }
        m.key(Key::Right, false); // ya en Aux
        assert_eq!(m.take_commands().len(), 3);
        assert_eq!(m.model.focus, Control::Apps(3));
    }

    #[test]
    fn flechas_arriba_y_abajo_cambian_la_marcada_en_el_canal() {
        let mut s = con_apps();
        s.apps[0] = vec![AppChip::named("Chrome"), AppChip::named("Steam")];
        let mut m = Mezcla::new(s);
        m.model.focus = Control::Mute(0);
        m.key(Key::Tab, false);
        assert_eq!(m.model.selected.as_deref(), Some("Chrome"));
        m.key(Key::Down, false);
        assert_eq!(m.model.selected.as_deref(), Some("Steam"));
        m.key(Key::Down, false); // la última: se queda
        assert_eq!(m.model.selected.as_deref(), Some("Steam"));
        m.key(Key::Up, false);
        assert_eq!(m.model.selected.as_deref(), Some("Chrome"));
        assert!(m.take_commands().is_empty());
        m.key(Key::Escape, false);
        assert_eq!(m.model.selected, None);
    }

    #[test]
    fn si_la_marcada_deja_de_sonar_se_desmarca() {
        let mut m = Mezcla::new(con_apps());
        let (x, y) = chip(&m, 1, 0);
        m.mouse_down(x, y);
        m.mouse_up(x, y);
        assert_eq!(m.model.focus, Control::Apps(1));
        let mut sin = con_apps();
        sin.apps[1].clear();
        m.set_state(sin);
        assert_eq!(m.model.selected, None);
        assert_eq!(m.model.focus, Control::Fader(1));
    }

    #[test]
    fn tab_pasa_por_las_apps_solo_si_hay() {
        let mut m = Mezcla::new(con_apps());
        m.model.focus = Control::Mute(0);
        m.key(Key::Tab, false);
        assert_eq!(m.model.focus, Control::Apps(0));
        assert_eq!(m.model.selected.as_deref(), Some("Steam"));
        m.key(Key::Tab, false); // salir de las apps desmarca
        assert_eq!(m.model.selected, None);
        m.model.focus = Control::Mute(2);
        m.key(Key::Tab, false);
        assert_eq!(m.model.focus, Control::AddApp(2)); // Media no tiene apps: al "+"
    }

    // --- Apps que no caben ---

    /// 12 apps en el canal `i`, en una ventana mínima: no caben todas.
    fn muchas(i: usize) -> Mezcla {
        let mut s = con_apps();
        s.apps[i] = (0..12)
            .map(|k| AppChip::named(format!("App{k:02}")))
            .collect();
        let mut m = Mezcla::new(s);
        m.resize(MINIMUM.0, MINIMUM.1);
        m
    }

    fn visibles(m: &Mezcla, i: usize) -> usize {
        let l = &m.layout;
        chip_rects(l.apps_zone(i), m.state().apps[i].len(), l.narrow()).len()
    }

    fn abrir(m: &mut Mezcla, i: usize) {
        let l = &m.layout;
        let r = overflow_rect(l.apps_zone(i), m.state().apps[i].len(), l.narrow()).unwrap();
        assert!(m.mouse_down(r.center_x(), r.center_y()));
        m.mouse_up(r.center_x(), r.center_y());
    }

    /// Centro de la fila `row` de la tarjeta abierta del canal `i`.
    fn fila(m: &Mezcla, i: usize, row: usize) -> (f32, f32) {
        let r = m.card_rows(i)[row];
        (r.center_x(), r.center_y())
    }

    #[test]
    fn el_hueco_que_sobra_abre_las_apps_ocultas() {
        let mut m = muchas(0);
        let v = visibles(&m, 0);
        assert!(v < 12);
        abrir(&mut m, 0);
        assert_eq!(m.overflow, Some(0));
        let (x, y) = fila(&m, 0, 0);
        assert_eq!(m.chip_under(x, y), Some((0, v)));
    }

    #[test]
    fn arrastrar_desde_la_tarjeta_asigna_y_la_cierra() {
        let mut m = muchas(0);
        let v = visibles(&m, 0);
        abrir(&mut m, 0);
        let desde = fila(&m, 0, 0);
        let chat = centro(m.layout.strip(1));
        arrastrar(&mut m, desde, chat);
        assert_eq!(
            m.take_commands(),
            [assign(&format!("App{v:02}"), Channel::Chat)]
        );
        assert_eq!(m.overflow, None);
    }

    #[test]
    fn escape_cierra_la_tarjeta_antes_de_desmarcar() {
        let mut m = muchas(0);
        abrir(&mut m, 0);
        let (x, y) = fila(&m, 0, 0);
        m.mouse_down(x, y);
        m.mouse_up(x, y);
        assert!(m.model.selected.is_some());
        m.key(Key::Escape, false);
        assert_eq!(m.overflow, None);
        assert!(m.model.selected.is_some());
        m.key(Key::Escape, false);
        assert_eq!(m.model.selected, None);
    }

    #[test]
    fn con_flechas_se_llega_a_las_ocultas_y_se_abre_sola() {
        let mut m = muchas(0);
        let v = visibles(&m, 0);
        m.model.focus = Control::Mute(0);
        m.key(Key::Tab, false);
        assert_eq!(m.model.selected.as_deref(), Some("App00"));
        for _ in 0..v {
            m.key(Key::Down, false);
        }
        let esperada = format!("App{v:02}");
        assert_eq!(m.model.selected.as_deref(), Some(esperada.as_str()));
        assert_eq!(m.overflow, Some(0));
    }

    #[test]
    fn un_clic_fuera_cierra_la_tarjeta() {
        let mut m = muchas(0);
        abrir(&mut m, 0);
        m.mouse_down(5.0, 5.0);
        assert_eq!(m.overflow, None);
    }

    #[test]
    fn la_tarjeta_cabe_en_la_ventana() {
        for (w, h) in [MINIMUM, PREFERRED, (2560.0, 1380.0)] {
            let mut m = muchas(3);
            m.resize(w, h);
            let n = m.state().apps[3].len();
            if overflow_rect(m.layout.apps_zone(3), n, m.layout.narrow()).is_none() {
                continue; // en grande caben todas
            }
            abrir(&mut m, 3);
            let card = m.overflow_card(3);
            let ventana = Rect::new(0.0, 0.0, m.layout.width, m.layout.height);
            assert!(
                ventana.contains(card.x, card.y) && ventana.contains(card.right(), card.bottom()),
                "{w}x{h}: {card:?}"
            );
        }
    }

    // --- Botón "+" ---

    #[test]
    fn el_boton_mas_pide_elegir_un_exe() {
        let mut m = Mezcla::new(con_apps());
        let b = m.add_rect(2);
        assert!(m.mouse_down(b.center_x(), b.center_y()));
        m.mouse_up(b.center_x(), b.center_y());
        assert_eq!(m.take_commands(), [MixCmd::PickExe(Channel::Media)]);
        // También con el teclado, y sin base.
        let mut m = Mezcla::new(MixState::default());
        m.model.focus = Control::Mute(3);
        m.key(Key::Tab, false);
        assert_eq!(m.model.focus, Control::AddApp(3));
        m.key(Key::Enter, false);
        assert_eq!(m.take_commands(), [MixCmd::PickExe(Channel::Aux)]);
    }

    #[test]
    fn el_mas_va_al_final_de_la_zona_de_apps() {
        for (w, h) in [MINIMUM, PREFERRED, (2560.0, 1380.0)] {
            for n in [0, 1, 3, 12] {
                let mut s = con_apps();
                s.apps[2] = (0..n)
                    .map(|k| AppChip::named(format!("App{k:02}")))
                    .collect();
                let mut m = Mezcla::new(s);
                m.resize(w, h);
                let l = &m.layout;
                let b = m.add_rect(2);
                let zona = l.apps_zone(2).inset(-4.0);
                assert!(
                    zona.contains(b.x, b.y) && zona.contains(b.right(), b.bottom()),
                    "{w}x{h}, {n} apps: {b:?}"
                );
                // Va detrás de todo: ni pisa una app ni el "…".
                let mut otros = chip_rects(l.apps_zone(2), n, l.narrow());
                otros.extend(overflow_rect(l.apps_zone(2), n, l.narrow()));
                for r in &otros {
                    let detras =
                        b.y >= r.bottom() - 0.01 || (b.y < r.bottom() && b.x >= r.right() - 0.01);
                    assert!(detras, "{w}x{h}, {n} apps: + {b:?} contra {r:?}");
                }
            }
        }
    }

    #[test]
    fn la_barra_lateral_tiene_cinco_secciones() {
        assert_eq!(NAV_ITEMS.len(), 5);
        assert!(NAV_ITEMS.iter().all(|(_, name)| *name != "Apps")); // D18
        for (w, h) in [MINIMUM, PREFERRED] {
            let l = Layout::new(w, h);
            assert_eq!(l.nav.len(), 5);
            if let Some(card) = l.device_card {
                assert!(card.y > l.nav[4].bottom());
            }
        }
    }

    #[test]
    fn al_agrandar_hasta_que_caben_todas_la_tarjeta_se_cierra() {
        let mut s = con_apps();
        s.apps[0] = (0..4)
            .map(|k| AppChip::named(format!("App{k:02}")))
            .collect();
        let mut m = Mezcla::new(s);
        m.resize(MINIMUM.0, MINIMUM.1);
        assert!(m.hidden(0) > 0);
        abrir(&mut m, 0);
        assert_eq!(m.overflow, Some(0));
        m.resize(2560.0, 1380.0);
        assert_eq!(m.hidden(0), 0);
        assert_eq!(m.overflow, None);
    }
}
