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

use protocol::Setting;
use protocol::values::{EQ_PRESET_NAMES, EqPreset};

use crate::controls::{
    CARD_MARGIN, CARD_MIN_W, CARD_PAD, Menu, MenuKey, paint_card, rows_in, rows_in_card,
};
use crate::geom::Rect;
use crate::icon::{self, Icon};
use crate::model::{
    Control, MASTER_STEPS, METER_SEGMENTS, Model, channel_color, channel_icon, meter_lit,
};
use crate::sidebar::SidebarLayout;
use crate::theme::{
    ACCENT, AUX, BG, BORDER, CHAT, Color, DETENT, DIM, GAME, GRIP, MUTED, RAISED, SURFACE, TEXT,
    TEXT_2, TEXT_3, THUMB, TRACK, soft,
};
use crate::widgets::{CROSSFADER_MAX, crossfader_pos_at, crossfader_x, fader_level_at};
use crate::{Align, Canvas, Font, Key, View};

pub use crate::model::{
    AppChip, AppCmd, AppSettings, DacLink, DeviceSettings, Firmware, MixCmd, MixState, channel_name,
};

/// Orden de Tab: general (y su silencio), cada canal (fader, silencio, sus apps y "+"),
/// ChatMix, micro.
const ORDER: [Control; 20] = [
    Control::Master,
    Control::MasterMute,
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

/// 650 de alto: lo que pide Auriculares con el Stream Mix en la tarjeta Salida.
pub(crate) const PREFERRED: (f32, f32) = (1040.0, 650.0);
/// Tamaño de diseño de la consola, la base del zoom.
const DESIGN: (f32, f32) = (1040.0, 646.0);
/// En ventanas mayores que el diseño todo crece en proporción, en escalones (pocas
/// cachés de texto distintas) y hasta este máximo.
const ZOOM_STEP: f32 = 0.125;
const MAX_ZOOM: f32 = 1.75;
/// Parte de la ventana que ocupa la consola al crecer (Jose: llenándola entera se veía
/// grande); el resto queda de margen alrededor, centrado.
const ZOOM_FILL: f32 = 0.8;

/// Zoom para un área de `width`×`height`: lo que cabe del diseño, a escalones.
pub(crate) fn zoom_for(width: f32, height: f32) -> f32 {
    let fit = (width / DESIGN.0).min(height / DESIGN.1) * ZOOM_FILL;
    ((fit / ZOOM_STEP).floor() * ZOOM_STEP).clamp(1.0, MAX_ZOOM)
}
pub(crate) const MINIMUM: (f32, f32) = (660.0, 650.0);
const GAP: f32 = 14.0;
const HEADER_H: f32 = 50.0;
const BOTTOM_H: f32 = 104.0;
/// Encima del fader: icono, nombre y cifra. Debajo: nota, botón y apps.
const STRIP_TOP: f32 = 124.0;
/// Bajo el fader, sin contar las apps: hueco 20 (el tirador asoma 11), botón de silencio
/// 30, hueco 10, [apps], hueco 6, botón "+" 22 y margen 8.
const BELOW_FADER: f32 = 96.0;
/// Botón "+" al pie de la tira: lado y margen inferior.
const ADD_SIZE: f32 = 22.0;
const ADD_MARGIN: f32 = 8.0;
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

#[derive(Clone, Copy, Debug, PartialEq)]
struct Layout {
    width: f32,
    height: f32,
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
        // La barra lateral es de la ventana (`sidebar`); Mezcla ocupa lo que queda.
        let side = SidebarLayout::new(width, height);
        let compact = side.compact;
        let side_w = side.content().x;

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

    fn mute_button(&self, i: usize) -> Rect {
        let s = self.strip(i);
        let w = if self.narrow() {
            40.0
        } else {
            (s.w - 24.0).min(116.0)
        };
        Rect::new(
            s.center_x() - w / 2.0,
            self.fader_track(i).bottom() + 20.0,
            w,
            30.0,
        )
    }

    /// Botón "+" del canal: fijo al pie de la tira, a la derecha (con el margen de la zona
    /// de apps), debajo de ellas (no se mueve con ellas).
    fn add_button(&self, i: usize) -> Rect {
        let s = self.strip(i);
        Rect::new(
            s.right() - 10.0 - ADD_SIZE,
            s.bottom() - ADD_MARGIN - ADD_SIZE,
            ADD_SIZE,
            ADD_SIZE,
        )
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

    /// Botón de silencio del general, bajo el medidor (mismo tamaño que el de los canales).
    fn master_mute_button(&self) -> Rect {
        let s = self.strips[0];
        let w = if self.narrow() {
            40.0
        } else {
            (s.w - 24.0).min(116.0)
        };
        Rect::new(s.center_x() - w / 2.0, s.bottom() - 16.0 - 30.0, w, 30.0)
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
            Control::MasterMute => (self.master_mute_button().inset(-4.0), 19.0),
            Control::AddApp(i) => (self.add_button(i).inset(-3.0), 14.0),
            Control::Crossfader => (self.cross_hit(), 14.0),
            Control::Mic => (self.mic_hit().inset(-4.0), 10.0),
            // Las apps muestran su propia marca (anillo en la app marcada).
            Control::OpenMain | Control::Apps(_) => (Rect::new(0.0, 0.0, 0.0, 0.0), 0.0),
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
        if self.master_mute_button().contains(x, y) {
            return Some(Control::MasterMute);
        }
        for i in 0..4 {
            if self.mute_button(i).contains(x, y) {
                return Some(Control::Mute(i));
            }
            if self.add_button(i).contains(x, y) {
                return Some(Control::AddApp(i));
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

/// Cómo se muestran las apps de un canal en su zona.
#[derive(Clone, Copy, Debug, PartialEq)]
enum AppsView {
    Empty,
    /// Una fila por app (icono + nombre). `more` > 0: última fila "+N más".
    List {
        shown: usize,
        more: usize,
    },
    /// Solo iconos de `size` en filas de `per_row`. `more` > 0: último hueco "+N".
    Icons {
        size: f32,
        gap: f32,
        per_row: usize,
        shown: usize,
        more: usize,
    },
}

/// Icono grande y pequeño del modo solo iconos (tamaño, separación).
const ICONS_BIG: (f32, f32) = (20.0, 4.0);
const ICONS_SMALL: (f32, f32) = (14.0, 3.0);

/// Elige cómo mostrar `n` apps: con nombre si hay ancho y caben (o hay filas para
/// "+N más"); si no, solo iconos; si tampoco, iconos pequeños.
fn apps_view(zone: Rect, n: usize, narrow: bool) -> AppsView {
    if n == 0 {
        return AppsView::Empty;
    }
    let rows = ((zone.h / APP_ROW_H).round() as usize).max(1);
    if !narrow && (n <= rows || rows >= 2) {
        let shown = if n <= rows { n } else { rows - 1 };
        return AppsView::List {
            shown,
            more: n - shown,
        };
    }
    let per_row =
        |(size, gap): (f32, f32)| (((zone.w + gap) / (size + gap)).floor() as usize).max(1);
    for (size, gap) in [ICONS_BIG, ICONS_SMALL] {
        let per_row = per_row((size, gap));
        if n <= per_row * rows {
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
    let shown = per_row * rows - 1;
    AppsView::Icons {
        size,
        gap,
        per_row,
        shown,
        more: n - shown,
    }
}

/// Rect de cada una de las `n` apps **visibles** de una zona (sin el hueco de las que no
/// caben): la fila entera en modo lista, el icono en modo solo iconos.
fn chip_rects(zone: Rect, n: usize, narrow: bool) -> Vec<Rect> {
    match apps_view(zone, n, narrow) {
        AppsView::Empty => Vec::new(),
        AppsView::List { shown, .. } => (0..shown)
            .map(|k| Rect::new(zone.x, zone.y + k as f32 * APP_ROW_H, zone.w, APP_ROW_H))
            .collect(),
        AppsView::Icons {
            size,
            gap,
            per_row,
            shown,
            more,
        } => {
            let total = shown + usize::from(more > 0);
            (0..shown)
                .map(|idx| icon_slot(zone, size, gap, per_row, total, idx))
                .collect()
        }
    }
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
    match apps_view(zone, n, narrow) {
        AppsView::List { shown, more } if more > 0 => Some(Rect::new(
            zone.x,
            zone.y + shown as f32 * APP_ROW_H,
            zone.w,
            APP_ROW_H,
        )),
        AppsView::Icons {
            size,
            gap,
            per_row,
            shown,
            more,
        } if more > 0 => Some(icon_slot(zone, size, gap, per_row, shown + 1, shown).inset(-3.0)),
        _ => None,
    }
}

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
    /// Lista de apps abiertas del botón "+", si está abierta.
    picker: Option<Picker>,
    /// Píldoras de la cabecera tal como se dibujaron (dependen del ancho del texto).
    pills: [Option<Rect>; 2],
    /// Lista abierta desde una píldora de la cabecera.
    pill_menu: Option<(Pill, Menu)>,
    pill_hover: Option<Pill>,
}

/// Píldoras de la cabecera: se pulsan para cambiar de perfil o de ecualización.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pill {
    Profile = 0,
    Eq = 1,
}

/// Lista de apps abiertas para el canal `i`; `sel` = fila marcada (ratón o teclado).
#[derive(Clone, Debug)]
struct Picker {
    i: usize,
    apps: Vec<AppChip>,
    sel: usize,
}

impl Mezcla {
    pub fn new(state: MixState) -> Self {
        Self {
            model: Model::new(state),
            layout: Layout::new(PREFERRED.0, PREFERRED.1),
            drag_chip: None,
            overflow: None,
            picker: None,
            pills: [None; 2],
            pill_menu: None,
            pill_hover: None,
        }
    }

    fn window(&self) -> Rect {
        Rect::new(0.0, 0.0, self.layout.width, self.layout.height)
    }

    /// Píldora bajo `(x, y)` que se puede pulsar (la del EQ solo con la base).
    fn pill_at(&self, x: f32, y: f32) -> Option<Pill> {
        [Pill::Profile, Pill::Eq].into_iter().find(|&p| {
            self.pills[p as usize].is_some_and(|r| r.contains(x, y))
                && (p == Pill::Profile || self.model.connected())
        })
    }

    /// Abre la lista de la píldora `p` con lo actual marcado.
    fn open_pill(&mut self, p: Pill) {
        let Some(anchor) = self.pills[p as usize] else {
            return;
        };
        let s = &self.model.state;
        let (options, sel) = match p {
            Pill::Profile => (
                s.profiles.clone(),
                s.profiles.iter().position(|n| *n == s.profile).unwrap_or(0),
            ),
            Pill::Eq => (
                EQ_PRESET_NAMES.iter().map(|n| n.to_string()).collect(),
                usize::from(s.eq_preset.get()),
            ),
        };
        if options.is_empty() {
            return;
        }
        self.pill_menu = Some((p, Menu::new(options, sel, anchor)));
    }

    /// Elige la opción `i` de la lista abierta y la cierra.
    fn choose_pill(&mut self, i: usize) {
        let Some((p, menu)) = self.pill_menu.take() else {
            return;
        };
        let s = &self.model.state;
        let cmd = match p {
            Pill::Profile => menu
                .options
                .get(i)
                .filter(|n| **n != s.profile)
                .map(|n| MixCmd::LoadProfile(n.clone())),
            Pill::Eq => (i < EQ_PRESET_NAMES.len() && i != usize::from(s.eq_preset.get()))
                .then(|| MixCmd::Device(Setting::EqPreset(EqPreset::clamped(i as u8)))),
        };
        if let Some(cmd) = cmd {
            self.model.push(cmd);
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
        self.card_rect(i, self.hidden(i))
    }

    /// Filas que caben como mucho en una tarjeta (alto de la ventana).
    fn card_max_rows(&self) -> usize {
        let h = self.layout.height - 2.0 * (CARD_MARGIN + CARD_PAD);
        ((h / APP_ROW_H).floor() as usize).max(1)
    }

    /// Tarjeta flotante de `rows` filas junto a la zona de apps del canal `i`: encima (o
    /// debajo si no cabe), dentro de la ventana; con más filas de las que caben, se recorta.
    fn card_rect(&self, i: usize, rows: usize) -> Rect {
        let l = &self.layout;
        let rows = rows.min(self.card_max_rows());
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
        rows_in(self.overflow_card(i))
    }

    // --- Lista de apps abiertas del "+" ---

    /// Muestra la lista de apps abiertas para meter una en `channel` (respuesta al botón
    /// "+"). Cierra el "…" y cualquier arrastre.
    pub fn open_picker(&mut self, channel: Channel, apps: Vec<AppChip>) {
        let i = Channel::ALL.iter().position(|&c| c == channel).unwrap_or(0);
        self.overflow = None;
        self.drag_chip = None;
        self.picker = Some(Picker { i, apps, sel: 0 });
    }

    /// Filas de la lista abierta: las apps que caben y, la última, "Buscar .exe…".
    fn picker_rows(&self) -> Vec<Rect> {
        self.picker
            .as_ref()
            .map_or_else(Vec::new, |p| rows_in(self.card_rect(p.i, p.apps.len() + 1)))
    }

    /// Elige la fila `row` de la lista (la última = buscar a mano) y la cierra.
    fn choose_picker(&mut self, row: usize) {
        let Some(p) = self.picker.take() else { return };
        let channel = Channel::ALL[p.i];
        let last = self.card_rect(p.i, p.apps.len() + 1);
        let rows = rows_in(last).len();
        let cmd = match p.apps.get(row).filter(|_| row + 1 < rows) {
            Some(app) => MixCmd::PickedApp {
                exe: app.exe.clone(),
                channel,
            },
            None => MixCmd::BrowseExe(channel),
        };
        self.model.push(cmd);
    }

    /// Teclas con la lista abierta: ↑/↓ mueven, Enter/Espacio eligen, Esc cierra. Las
    /// demás no hacen nada mientras está abierta.
    fn picker_key(&mut self, key: Key) -> bool {
        let rows = self.picker_rows().len();
        let Some(p) = &mut self.picker else {
            return false;
        };
        match key {
            Key::Up => p.sel = p.sel.saturating_sub(1),
            Key::Down => p.sel = (p.sel + 1).min(rows.saturating_sub(1)),
            Key::Enter | Key::Space => {
                let row = p.sel;
                self.choose_picker(row);
            }
            Key::Escape => self.picker = None,
            _ => {}
        }
        true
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

    /// Botón de silencio del canal `i` (para pruebas de la ventana).
    #[cfg(test)]
    pub(crate) fn mute_button_rect(&self, i: usize) -> Rect {
        self.layout.mute_button(i)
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
            Control::Mute(_)
            | Control::MasterMute
            | Control::OpenMain
            | Control::Apps(_)
            | Control::AddApp(_) => false,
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
        self.pills = self.paint_header(c);
        self.paint_master(c);
        for i in 0..4 {
            self.paint_channel(c, i);
        }
        self.paint_chatmix(c);
        self.paint_mic(c);
        let m = &self.model;
        if m.show_focus && m.enabled(m.focus) {
            let (r, radius) = self.layout.focus_rect(m.focus);
            c.stroke(r, radius, 2.0, ACCENT);
        }
        self.paint_overflow(c);
        self.paint_picker(c);
        self.paint_chip_drag(c);
        if let Some((p, menu)) = &self.pill_menu {
            let s = &self.model.state;
            let current = match p {
                Pill::Profile => s.profiles.iter().position(|n| *n == s.profile),
                Pill::Eq => Some(usize::from(s.eq_preset.get())),
            };
            menu.paint(c, self.window(), current);
        }
    }

    fn mouse_down(&mut self, x: f32, y: f32) -> bool {
        // Lista de una píldora abierta: dentro, elegir; fuera (o en su píldora), cerrar.
        if let Some((p, menu)) = &self.pill_menu {
            let p = *p;
            if let Some(i) = menu.row_at(self.window(), x, y) {
                self.choose_pill(i);
                return true;
            }
            self.pill_menu = None;
            if self.pill_at(x, y) == Some(p) {
                return true;
            }
        }
        if let Some(p) = self.pill_at(x, y) {
            self.picker = None;
            self.overflow = None;
            self.open_pill(p);
            return true;
        }
        // Lista del "+" abierta: dentro, elegir; fuera, se cierra y el clic sigue.
        if self.picker.is_some() {
            if let Some(row) = self.picker_rows().iter().position(|r| r.contains(x, y)) {
                self.choose_picker(row);
                return true;
            }
            self.picker = None;
        }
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
        let Some(ctl) = self.layout.hit(x, y).filter(|&c| self.model.enabled(c)) else {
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
        if let Some((_, menu)) = &self.pill_menu {
            let row = menu.row_at(self.window(), x, y);
            if let (Some(row), Some((_, menu))) = (row, &mut self.pill_menu)
                && menu.sel != row
            {
                menu.sel = row;
                return true;
            }
            return false;
        }
        if self.picker.is_some() {
            let row = self.picker_rows().iter().position(|r| r.contains(x, y));
            if let (Some(row), Some(p)) = (row, &mut self.picker)
                && p.sel != row
            {
                p.sel = row;
                return true;
            }
        }
        if let Some(d) = &mut self.drag_chip {
            d.at = (x, y);
            let (dx, dy) = (x - d.start.0, y - d.start.1);
            d.moving |= dx.hypot(dy) > DRAG_THRESHOLD;
            return d.moving;
        }
        if let Some(ctl) = self.model.drag {
            return self.pointer(ctl, x, y);
        }
        let pill = self.pill_at(x, y);
        let pill_changed = pill != self.pill_hover;
        self.pill_hover = pill;
        let hover = self.layout.hit(x, y).filter(|&c| self.model.enabled(c));
        if hover == self.model.hover {
            return pill_changed;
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
        let pill = self.pill_hover.take().is_some();
        self.model.hover.take().is_some() || pill
    }

    fn cancel(&mut self) {
        self.model.drag = None;
        self.model.hover = None;
        self.drag_chip = None;
        self.overflow = None;
        self.picker = None;
        self.pill_menu = None;
    }

    fn wheel(&mut self, x: f32, y: f32, notches: i32) -> bool {
        self.layout
            .wheel_target(x, y)
            .filter(|&c| self.model.enabled(c))
            .is_some_and(|c| self.model.wheel_on(c, notches))
    }

    fn key(&mut self, key: Key, shift: bool) -> bool {
        if let Some((_, menu)) = &mut self.pill_menu {
            match menu.key(key) {
                MenuKey::Chosen(i) => self.choose_pill(i),
                MenuKey::Closed => self.pill_menu = None,
                MenuKey::Moved => {}
                MenuKey::Ignored => return false,
            }
            return true;
        }
        if self.picker.is_some() {
            return self.picker_key(key);
        }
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
        crate::sidebar::icon_box(c, cx, cy, size, bg, icon, fg);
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

    /// Devuelve dónde quedaron las píldoras de perfil y de EQ (si caben).
    fn paint_header(&self, c: &Canvas<'_>) -> [Option<Rect>; 2] {
        let mut pills = [None; 2];
        let open = self.pill_menu.as_ref().map(|(p, _)| *p);
        let hover = |p: Pill| open == Some(p) || self.pill_hover == Some(p);
        let m = self.layout.main;
        // Título a la altura de las píldoras (sin subtítulo: Jose ya conoce la app).
        let cy = m.y + 24.0;
        let title = "Mezcla";
        c.text(
            title,
            Rect::new(m.x, cy - 14.0, m.w, 28.0),
            Font::Title,
            TEXT,
            Align::Left,
        );

        // Píldoras a la derecha (perfil y ecualización), si caben junto al título.
        let free_x = m.x + c.text_width(title, Font::Title) + 24.0;
        let mut right = m.right();
        let eq = self.model.state.eq_preset.name();
        let eq_w = 14.0 + 16.0 + 8.0 + c.text_width(eq, Font::Body) + 14.0;
        if right - eq_w >= free_x {
            let r = Rect::new(right - eq_w, cy - 19.0, eq_w, 38.0);
            let lit = self.model.connected() && hover(Pill::Eq);
            c.fill(r, 19.0, if lit { RAISED } else { SURFACE });
            c.stroke(r, 19.0, 1.0, BORDER);
            pills[Pill::Eq as usize] = Some(r);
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
            let lit = hover(Pill::Profile);
            c.fill(r, 19.0, if lit { RAISED } else { SURFACE });
            c.stroke(r, 19.0, 1.0, BORDER);
            pills[Pill::Profile as usize] = Some(r);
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
        pills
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
        if self.model.enabled(Control::MasterMute) {
            let hover = self.model.hover == Some(Control::MasterMute);
            let muted = self.model.state.master_muted;
            Self::mute_button(c, l.master_mute_button(), muted, hover, l.narrow());
        }
        // Sin base, el medidor queda vacío: se dice por qué.
        if !self.model.connected() {
            for (text, dy) in [("Sin conexión", 50.0), ("con la base", 34.0)] {
                c.text(
                    text,
                    Rect::new(s.x, s.bottom() - dy, s.w, 16.0),
                    Font::Small,
                    TEXT_3,
                    Align::Center,
                );
            }
        }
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

        // Silencio.
        let hover = self.model.hover == Some(Control::Mute(i));
        Self::mute_button(c, l.mute_button(i), level.muted, hover, l.narrow());

        // Apps que suenan en el canal.
        self.paint_apps(c, l.apps_zone(i), &self.model.state.apps[i], color);
        self.paint_selected(c, i);
        // Botón "+": meter un exe en el canal aunque no suene.
        let b = l.add_button(i);
        let hover = self.model.hover == Some(Control::AddApp(i));
        c.fill(b, b.w / 2.0, if hover { BORDER } else { RAISED });
        c.text(
            "+",
            b,
            Font::Label,
            if hover { TEXT } else { TEXT_2 },
            Align::Center,
        );
    }

    /// Botón "Silenciar" / "Silenciado" (canales y general); estrecho, solo el icono.
    fn mute_button(c: &Canvas<'_>, b: Rect, muted: bool, hover: bool, narrow: bool) {
        let (bg, border, fg, label) = if muted {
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
        let speaker = if muted {
            &icon::SPEAKER_OFF
        } else {
            &icon::SPEAKER_BODY
        };
        if narrow {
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

    fn paint_apps(&self, c: &Canvas<'_>, zone: Rect, apps: &[AppChip], color: Color) {
        match apps_view(zone, apps.len(), self.layout.narrow()) {
            AppsView::Empty => {
                let row = Rect::new(zone.x, zone.y, zone.w, APP_ROW_H);
                c.text("Sin apps", row, Font::Small, DIM, Align::Center);
            }
            AppsView::List { shown, more } => {
                for (k, app) in apps[..shown].iter().enumerate() {
                    let y = zone.y + k as f32 * APP_ROW_H;
                    let cy = y + APP_ROW_H / 2.0;
                    Self::app_icon(c, app, Rect::centered(zone.x + 10.0, cy, 16.0, 16.0), color);
                    c.text(
                        &app.name,
                        Rect::new(zone.x + 24.0, y, zone.w - 24.0, APP_ROW_H),
                        Font::Small,
                        TEXT_2,
                        Align::Left,
                    );
                }
                if more > 0 {
                    let y = zone.y + shown as f32 * APP_ROW_H;
                    c.text(
                        "…",
                        Rect::new(zone.x + 4.0, y, 24.0, APP_ROW_H),
                        Font::Label,
                        TEXT_2,
                        Align::Center,
                    );
                }
            }
            AppsView::Icons {
                size,
                gap,
                per_row,
                shown,
                more,
            } => {
                let total = shown + usize::from(more > 0);
                for idx in 0..total {
                    let r = icon_slot(zone, size, gap, per_row, total, idx);
                    if let Some(app) = apps[..shown].get(idx) {
                        Self::app_icon(c, app, r, color);
                    } else {
                        c.text("…", r.inset(-4.0), Font::Label, TEXT_2, Align::Center);
                    }
                }
            }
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

    /// Lista de apps abiertas del "+", encima de todo.
    fn paint_picker(&self, c: &Canvas<'_>) {
        let Some(p) = &self.picker else { return };
        let rows = self.picker_rows();
        let Some(last) = rows.last() else { return };
        let card = rows_in_card(&rows);
        paint_card(c, card);
        let color = channel_color(Channel::ALL[p.i]);
        for (k, row) in rows.iter().enumerate() {
            if k == p.sel {
                c.fill(*row, 8.0, soft(ACCENT));
            }
            if row == last {
                let text = Rect::new(row.x + 26.0, row.y, row.w - 30.0, row.h);
                c.text("Buscar .exe…", text, Font::Small, TEXT_3, Align::Left);
            } else if let Some(app) = p.apps.get(k) {
                let icon = Rect::centered(row.x + 12.0, row.center_y(), 16.0, 16.0);
                Self::app_icon(c, app, icon, color);
                let name = Rect::new(row.x + 26.0, row.y, row.w - 30.0, row.h);
                c.text(&app.name, name, Font::Small, TEXT_2, Align::Left);
            }
        }
    }

    /// Tarjeta abierta con las apps que no caben, encima de todo.
    fn paint_overflow(&self, c: &Canvas<'_>) {
        let Some(i) = self.overflow else { return };
        let card = self.overflow_card(i);
        paint_card(c, card);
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
        if !on {
            let sx = m.x + 20.0 + title_w + 8.0;
            c.text(
                "sin la base no hay ChatMix",
                Rect::new(sx, m.y + 15.0, m.right() - 20.0 - sx, 20.0),
                Font::Small,
                TEXT_3,
                Align::Left,
            );
        }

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
            (900.0, 700.0),
            PREFERRED,
            (1366.0, 700.0),
            (2560.0, 1380.0),
        ] {
            let l = Layout::new(w, h);
            // Las tiras ocupan el ancho del contenido, sin salirse ni pisarse.
            assert!((l.strips[4].right() - l.main.right()).abs() < 0.01);
            for k in 0..4 {
                assert!(l.strips[k].right() < l.strips[k + 1].x);
            }
            assert!(l.strips[0].w >= 90.0, "{w}x{h}: tira de {}", l.strips[0].w);
            // Fader y medidor con recorrido útil; el botón no pisa el fader.
            for i in 0..4 {
                assert!(l.fader_track(i).h >= 56.0, "{w}x{h}");
                // El tirador (11 por debajo del final de la pista) no pisa el botón.
                assert!(l.fader_track(i).bottom() + 11.0 < l.mute_button(i).y);
                // Las apps no pisan el "+".
                assert!(
                    l.apps_zone(i).bottom() + 4.0 <= l.add_button(i).y,
                    "{w}x{h}"
                );
                // Las apps caben en la tira.
                assert!(
                    l.apps_zone(i).bottom() <= l.strip(i).bottom() - 10.0,
                    "{w}x{h}"
                );
                assert!(l.mute_button(i).y >= l.fader_track(i).bottom() + 20.0 - 0.01);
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
            // La consola no se mete en la barra lateral.
            assert!(l.main.x >= SidebarLayout::new(w, h).content().x);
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
        let left = l.main.x - (crate::sidebar::SIDEBAR_W + 28.0);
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
        let min = Layout::new(MINIMUM.0, MINIMUM.1).app_rows;
        assert!(min >= 1);
        assert!(Layout::new(PREFERRED.0, PREFERRED.1).app_rows >= min);
        assert_eq!(Layout::new(2560.0, 1380.0).app_rows, MAX_APP_ROWS);
    }

    #[test]
    fn apps_con_nombre_solo_icono_o_icono_pequeno() {
        let ancha = Rect::new(0.0, 0.0, 150.0, 3.0 * APP_ROW_H);
        assert_eq!(apps_view(ancha, 0, false), AppsView::Empty);
        assert_eq!(
            apps_view(ancha, 3, false),
            AppsView::List { shown: 3, more: 0 }
        );
        // Sobran: dos con nombre y "+3 más".
        assert_eq!(
            apps_view(ancha, 5, false),
            AppsView::List { shown: 2, more: 3 }
        );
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
        // Tira estrecha: iconos; si no caben grandes, pequeños; si tampoco, "+N".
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
            apps_view(estrecha, 4, true),
            AppsView::Icons {
                size: 14.0,
                shown: 4,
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
        assert_eq!((shown + 1, shown + more), (per_row, 9));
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

    /// Mezcla con dos perfiles y las píldoras donde las dejaría la cabecera.
    fn con_pildoras(dac: DacLink) -> Mezcla {
        let mut st = conectado();
        st.dac = dac;
        st.profile = "Predeterminado".into();
        st.profiles = vec!["Predeterminado".into(), "Juego".into()];
        let mut m = Mezcla::new(st);
        m.resize(PREFERRED.0, PREFERRED.1);
        m.pills = [
            Some(Rect::new(700.0, 20.0, 160.0, 38.0)),
            Some(Rect::new(870.0, 20.0, 140.0, 38.0)),
        ];
        m
    }

    #[test]
    fn la_pildora_del_perfil_abre_la_lista_y_cambia() {
        let mut m = con_pildoras(DacLink::Connected);
        let (x, y) = centro(m.pills[0].unwrap());
        assert!(m.mouse_down(x, y));
        let menu = &m.pill_menu.as_ref().unwrap().1;
        assert_eq!(menu.options, ["Predeterminado", "Juego"]);
        assert_eq!(menu.sel, 0, "marcado el activo");
        let fila = menu.rows(m.window())[1];
        assert!(m.mouse_down(fila.center_x(), fila.center_y()));
        assert_eq!(m.take_commands(), [MixCmd::LoadProfile("Juego".into())]);
        assert!(m.pill_menu.is_none());
        // Elegir el activo no manda nada.
        m.mouse_down(x, y);
        m.key(Key::Enter, false);
        assert!(m.take_commands().is_empty());
    }

    #[test]
    fn la_pildora_del_eq_cambia_el_preset_con_teclado() {
        let mut m = con_pildoras(DacLink::Connected);
        let (x, y) = centro(m.pills[1].unwrap());
        m.mouse_down(x, y);
        assert_eq!(m.pill_menu.as_ref().unwrap().1.options.len(), 19);
        m.key(Key::Down, false);
        m.key(Key::Enter, false);
        let cur = m.state().eq_preset.get();
        assert_eq!(
            m.take_commands(),
            [MixCmd::Device(Setting::EqPreset(EqPreset::clamped(
                cur + 1
            )))]
        );
        // Escape cierra sin cambiar; un clic en la píldora abierta también.
        m.mouse_down(x, y);
        m.key(Key::Escape, false);
        assert!(m.pill_menu.is_none());
        m.mouse_down(x, y);
        m.mouse_down(x, y);
        assert!(m.pill_menu.is_none());
        assert!(m.take_commands().is_empty());
    }

    #[test]
    fn sin_base_el_eq_no_se_abre_pero_el_perfil_si() {
        let mut m = con_pildoras(DacLink::Searching);
        let (x, y) = centro(m.pills[1].unwrap());
        m.mouse_down(x, y);
        assert!(m.pill_menu.is_none());
        let (x, y) = centro(m.pills[0].unwrap());
        m.mouse_down(x, y);
        assert!(m.pill_menu.is_some());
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
        s.apps[i] = (0..30)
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
        assert!(v < 30);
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
        let b = m.layout.add_button(2);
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
    fn el_mas_queda_al_pie_de_la_tira_sin_moverse() {
        for (w, h) in [MINIMUM, PREFERRED, (2560.0, 1380.0)] {
            let mut pos = None;
            for n in [0, 3, 12] {
                let mut s = con_apps();
                s.apps[2] = (0..n)
                    .map(|k| AppChip::named(format!("App{k:02}")))
                    .collect();
                let mut m = Mezcla::new(s);
                m.resize(w, h);
                let l = &m.layout;
                let b = l.add_button(2);
                let s = l.strip(2);
                // Al pie de la tira, debajo de las apps, sin salirse.
                assert!(b.y >= l.apps_zone(2).bottom() + 4.0, "{w}x{h}");
                assert!(b.bottom() <= s.bottom() - 6.0, "{w}x{h}");
                // Alineado a la derecha, con el mismo margen que la zona de apps.
                assert!((b.right() - l.apps_zone(2).right()).abs() < 0.01);
                // No depende de cuántas apps hay.
                assert_eq!(*pos.get_or_insert(b), b, "{w}x{h}, {n} apps");
            }
        }
    }

    #[test]
    fn sin_nota_bajo_el_fader() {
        // El botón de silencio va justo bajo el fader (sin "Suena al X %" en medio).
        for (w, h) in [MINIMUM, PREFERRED] {
            let l = Layout::new(w, h);
            for i in 0..4 {
                let gap = l.mute_button(i).y - l.fader_track(i).bottom();
                assert!((gap - 20.0).abs() < 0.01, "{w}x{h}: {gap}");
            }
        }
    }

    #[test]
    fn al_agrandar_hasta_que_caben_todas_la_tarjeta_se_cierra() {
        // A 900×650 caben tres filas de lista: cinco apps no caben.
        let mut s = con_apps();
        s.apps[0] = (0..5)
            .map(|k| AppChip::named(format!("App{k:02}")))
            .collect();
        let mut m = Mezcla::new(s);
        m.resize(900.0, MINIMUM.1);
        assert!(m.hidden(0) > 0);
        abrir(&mut m, 0);
        assert_eq!(m.overflow, Some(0));
        m.resize(2560.0, 1380.0);
        assert_eq!(m.hidden(0), 0);
        assert_eq!(m.overflow, None);
    }

    // --- Lista de apps abiertas del "+" ---

    fn abiertas(nombres: &[&str]) -> Vec<AppChip> {
        nombres.iter().map(|n| AppChip::named(*n)).collect()
    }

    fn picked(exe: &str, channel: Channel) -> MixCmd {
        MixCmd::PickedApp {
            exe: exe.into(),
            channel,
        }
    }

    fn clic(m: &mut Mezcla, (x, y): (f32, f32)) {
        m.mouse_down(x, y);
        m.mouse_up(x, y);
    }

    #[test]
    fn el_mas_abre_la_lista_de_apps_abiertas_y_elegir_asigna() {
        let mut m = Mezcla::new(con_apps());
        m.open_picker(Channel::Media, abiertas(&["Discord", "Spotify"]));
        let filas = m.picker_rows();
        assert_eq!(filas.len(), 3); // dos apps y "Buscar .exe…"
        clic(&mut m, centro(filas[1]));
        assert_eq!(m.take_commands(), [picked("Spotify", Channel::Media)]);
        assert!(m.picker.is_none());
    }

    #[test]
    fn la_ultima_fila_busca_el_exe_a_mano() {
        let mut m = Mezcla::new(con_apps());
        m.open_picker(Channel::Aux, abiertas(&["Discord"]));
        let ultima = *m.picker_rows().last().unwrap();
        clic(&mut m, centro(ultima));
        assert_eq!(m.take_commands(), [MixCmd::BrowseExe(Channel::Aux)]);
        assert!(m.picker.is_none());
        // Sin apps abiertas queda solo esa fila.
        m.open_picker(Channel::Aux, Vec::new());
        assert_eq!(m.picker_rows().len(), 1);
    }

    #[test]
    fn escape_o_un_clic_fuera_cierran_la_lista_sin_hacer_nada() {
        let mut m = Mezcla::new(con_apps());
        m.open_picker(Channel::Chat, abiertas(&["Discord"]));
        assert!(m.key(Key::Escape, false));
        assert!(m.picker.is_none());
        m.open_picker(Channel::Chat, abiertas(&["Discord"]));
        m.mouse_down(5.0, 5.0);
        assert!(m.picker.is_none());
        assert!(m.take_commands().is_empty());
    }

    #[test]
    fn con_el_teclado_se_elige_en_la_lista() {
        let mut m = Mezcla::new(con_apps());
        m.open_picker(Channel::Game, abiertas(&["Discord", "Spotify"]));
        m.key(Key::Up, false); // ya arriba: se queda
        m.key(Key::Down, false);
        m.key(Key::Enter, false);
        assert_eq!(m.take_commands(), [picked("Spotify", Channel::Game)]);
        m.open_picker(Channel::Game, abiertas(&["Discord"]));
        m.key(Key::Down, false);
        m.key(Key::Down, false); // ya en "Buscar .exe…"
        m.key(Key::Space, false);
        assert_eq!(m.take_commands(), [MixCmd::BrowseExe(Channel::Game)]);
    }

    #[test]
    fn la_lista_cabe_en_la_ventana() {
        let muchas: Vec<String> = (0..40).map(|k| format!("App{k:02}")).collect();
        let nombres: Vec<&str> = muchas.iter().map(String::as_str).collect();
        for (w, h) in [MINIMUM, PREFERRED, (2560.0, 1380.0)] {
            let mut m = Mezcla::new(con_apps());
            m.resize(w, h);
            m.open_picker(Channel::Aux, abiertas(&nombres));
            let ventana = Rect::new(0.0, 0.0, m.layout.width, m.layout.height);
            let filas = m.picker_rows();
            for r in [filas[0], *filas.last().unwrap()] {
                assert!(
                    ventana.contains(r.x, r.y) && ventana.contains(r.right(), r.bottom()),
                    "{w}x{h}: {r:?}"
                );
            }
        }
    }

    // --- Silencio del general ---

    #[test]
    fn el_general_tiene_su_boton_de_silencio() {
        let mut m = Mezcla::new(conectado());
        let b = m.layout.master_mute_button();
        assert!(m.mouse_down(b.center_x(), b.center_y()));
        m.mouse_up(b.center_x(), b.center_y());
        assert_eq!(m.take_commands(), [MixCmd::MasterMute(true)]);
        assert!(m.state().master_muted);
        m.model.focus = Control::MasterMute;
        m.key(Key::Space, false);
        assert_eq!(m.take_commands(), [MixCmd::MasterMute(false)]);
        // Tab: del medidor al botón.
        m.model.focus = Control::Master;
        m.key(Key::Tab, false);
        assert_eq!(m.model.focus, Control::MasterMute);
    }

    #[test]
    fn sin_base_el_silencio_del_general_no_hace_nada() {
        let mut m = Mezcla::new(MixState::default());
        let b = m.layout.master_mute_button();
        m.mouse_down(b.center_x(), b.center_y());
        assert!(m.take_commands().is_empty());
    }

    #[test]
    fn el_boton_del_general_va_bajo_el_medidor() {
        for (w, h) in [MINIMUM, PREFERRED, (2560.0, 1380.0)] {
            let l = Layout::new(w, h);
            let b = l.master_mute_button();
            let s = l.strips[0];
            assert!(b.y >= l.meter().bottom() + 8.0, "{w}x{h}");
            assert!(
                s.contains(b.x, b.y) && s.contains(b.right(), b.bottom()),
                "{w}x{h}"
            );
        }
    }
}
