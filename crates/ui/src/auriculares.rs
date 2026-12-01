//! Sección Auriculares (distribución C, Jose 2026-12-01): a la izquierda el aparato
//! (ilustración, baterías, firmware) y la pantalla del DAC; a la derecha el sonido
//! ambiente y las tarjetas Micro, Salida, Bluetooth y Conexión. Sin textos de ayuda.
//!
//! Cada cambio sale como [`MixCmd::Device`] y se aplica al momento en la copia local.

#![forbid(unsafe_code)]

use protocol::values::{
    AmbientMode, BtAutoMute, Gain, HomeScreen, LineOut, MicLed, ScreenBrightness, Sidetone,
    Timeout, Transparency, WirelessMode,
};
use protocol::{BtStatus, Setting};

use crate::controls::{
    Menu, MenuKey, TOGGLE_H, TOGGLE_W, level_at, paint_dropdown, paint_level, paint_segmented,
    paint_toggle, segment_at,
};
use crate::geom::Rect;
use crate::icon;
use crate::mezcla::{DacLink, DeviceSettings, MINIMUM, MixCmd, MixState};
use crate::sidebar::SidebarLayout;
use crate::theme::{ACCENT, AUX, CHAT, DIM, GRIP, SURFACE, TEXT, TEXT_2, TEXT_3, TRACK};
use crate::{Align, Canvas, Font, Key, View};

// --- Controles de la sección -------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ctl {
    Firmware,
    Brightness,
    Dim,
    Home,
    Ambient,
    Transparency,
    Sidetone,
    MicLed,
    Gain,
    LineOut,
    BtOnPower,
    BtAutoMute,
    Wireless,
    AutoOff,
}

/// Orden de Tab: columna izquierda de arriba abajo y luego la derecha.
const ORDER: [Ctl; 14] = [
    Ctl::Firmware,
    Ctl::Brightness,
    Ctl::Dim,
    Ctl::Home,
    Ctl::Ambient,
    Ctl::Transparency,
    Ctl::Sidetone,
    Ctl::MicLed,
    Ctl::Gain,
    Ctl::LineOut,
    Ctl::BtOnPower,
    Ctl::BtAutoMute,
    Ctl::Wireless,
    Ctl::AutoOff,
];

const AMBIENT: [&str; 3] = ["Off", "Transparencia", "ANC"];
const SIDETONE: [&str; 4] = ["Off", "Bajo", "Medio", "Alto"];
const GAIN: [&str; 2] = ["Baja", "Alta"];
const LINE_OUT: [&str; 2] = ["Altavoces", "Stream"];
const BT_AUTO_MUTE: [&str; 3] = ["Off", "−12 dB", "Silencio"];
const WIRELESS: [&str; 2] = ["Velocidad", "Alcance"];
const AUTO_OFF: [&str; 7] = [
    "Off", "1 min", "5 min", "10 min", "15 min", "30 min", "60 min",
];
const DIM_TIMES: [&str; 7] = [
    "Nunca", "1 min", "5 min", "10 min", "15 min", "30 min", "60 min",
];
const HOME: [&str; 2] = ["Detallada", "Simple"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Segmented,
    Level { min: u8, max: u8 },
    Toggle,
    Dropdown,
    Expander,
}

impl Ctl {
    fn kind(self) -> Kind {
        match self {
            Ctl::Ambient => Kind::Segmented,
            Ctl::Transparency => Kind::Level { min: 0, max: 10 },
            Ctl::MicLed | Ctl::Brightness => Kind::Level { min: 1, max: 10 },
            Ctl::BtOnPower => Kind::Toggle,
            Ctl::Firmware => Kind::Expander,
            _ => Kind::Dropdown,
        }
    }

    fn options(self) -> &'static [&'static str] {
        match self {
            Ctl::Ambient => &AMBIENT,
            Ctl::Sidetone => &SIDETONE,
            Ctl::Gain => &GAIN,
            Ctl::LineOut => &LINE_OUT,
            Ctl::BtAutoMute => &BT_AUTO_MUTE,
            Ctl::Wireless => &WIRELESS,
            Ctl::AutoOff => &AUTO_OFF,
            Ctl::Dim => &DIM_TIMES,
            Ctl::Home => &HOME,
            _ => &[],
        }
    }

    /// Valor actual: índice de opción, nivel o 0/1 del interruptor. `None` = desconocido.
    fn current(self, d: &DeviceSettings) -> Option<u8> {
        Some(match self {
            Ctl::Ambient => d.ambient.raw(),
            Ctl::Transparency => d.transparency.get(),
            Ctl::Sidetone => d.sidetone.raw(),
            Ctl::MicLed => d.mic_led.get(),
            Ctl::Gain => d.gain.raw() - 1,
            Ctl::LineOut => d.line_out.raw() - 1,
            Ctl::BtOnPower => u8::from(d.bt_on_power),
            Ctl::BtAutoMute => d.bt_auto_mute.raw(),
            Ctl::Wireless => d.wireless.raw(),
            Ctl::AutoOff => d.auto_off.get(),
            Ctl::Brightness => d.screen_brightness?.get(),
            Ctl::Dim => d.screen_dim?.get(),
            Ctl::Home => d.home_screen?.raw(),
            Ctl::Firmware => return None,
        })
    }

    /// El ajuste para el valor `v` (mismo significado que [`Ctl::current`]).
    fn setting(self, v: u8) -> Option<Setting> {
        Some(match self {
            Ctl::Ambient => Setting::AmbientMode(AmbientMode::from_raw(v)?),
            Ctl::Transparency => Setting::Transparency(Transparency::new(v)?),
            Ctl::Sidetone => Setting::Sidetone(Sidetone::from_raw(v)?),
            Ctl::MicLed => Setting::MicLed(MicLed::new(v)?),
            Ctl::Gain => Setting::Gain(Gain::from_raw(v + 1)?),
            Ctl::LineOut => Setting::LineOut(LineOut::from_raw(v + 1)?),
            Ctl::BtOnPower => Setting::BtOnPower(v != 0),
            Ctl::BtAutoMute => Setting::BtAutoMute(BtAutoMute::from_raw(v)?),
            Ctl::Wireless => Setting::WirelessMode(WirelessMode::from_raw(v)?),
            Ctl::AutoOff => Setting::AutoOff(Timeout::new(v)?),
            Ctl::Brightness => Setting::ScreenBrightness(ScreenBrightness::new(v)?),
            Ctl::Dim => Setting::ScreenDim(Timeout::new(v)?),
            Ctl::Home => Setting::HomeScreen(HomeScreen::from_raw(v)?),
            Ctl::Firmware => return None,
        })
    }
}

// --- Distribución --------------------------------------------------------------------

const GAP: f32 = 12.0;
const CARD_PAD: f32 = 14.0;
const TITLE_H: f32 = 22.0;
/// Fila con etiqueta y control en la misma línea, o (tarjeta estrecha) uno encima del otro.
const ROW_INLINE: f32 = 34.0;
const ROW_STACKED: f32 = 50.0;
/// Tarjetas más estrechas que esto ponen la etiqueta encima del control.
const INLINE_MIN_W: f32 = 230.0;
const BLOCK_MAX_W: f32 = 1100.0;
const BLOCK_MAX_H: f32 = 680.0;
const FIRMWARE_ROW_H: f32 = 28.0;
const FIRMWARE_LINE_H: f32 = 20.0;
const AMBIENT_H: f32 = 124.0;

/// Una fila de ajuste: etiqueta y su control (o un texto, como el estado BT).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Row {
    label: &'static str,
    ctl: Option<Ctl>,
    label_r: Rect,
    ctrl_r: Rect,
}

#[derive(Clone, Debug, PartialEq)]
struct Layout {
    width: f32,
    height: f32,
    block: Rect,
    illus: Rect,
    battery: Rect,
    firmware: Rect,
    /// Tarjetas con título: pantalla, micro, salida, bluetooth, conexión.
    cards: Vec<(&'static str, Rect)>,
    ambient: Rect,
    ambient_seg: Rect,
    transparency: Row,
    rows: Vec<Row>,
}

fn card_h(rows: usize, stacked: bool) -> f32 {
    let row = if stacked { ROW_STACKED } else { ROW_INLINE };
    CARD_PAD + TITLE_H + rows as f32 * row + 8.0
}

/// Ancho que pide un desplegable con estas opciones (estimado, sin medir texto).
fn dropdown_w(options: &[&str]) -> f32 {
    let chars = options.iter().map(|o| o.chars().count()).max().unwrap_or(4);
    chars as f32 * 7.0 + 40.0
}

/// Filas de una tarjeta.
fn card_rows(card: Rect, items: &[(&'static str, Option<Ctl>)], stacked: bool) -> Vec<Row> {
    let inner_w = card.w - 2.0 * CARD_PAD;
    let x = card.x + CARD_PAD;
    let top = card.y + CARD_PAD + TITLE_H;
    items
        .iter()
        .enumerate()
        .map(|(k, &(label, ctl))| {
            let control_w = |kind: Option<Kind>| match kind {
                Some(Kind::Dropdown) => dropdown_w(ctl.map_or(&[][..], Ctl::options)).min(inner_w),
                Some(Kind::Level { .. }) => 110.0_f32.min(inner_w * 0.5),
                Some(Kind::Toggle) => TOGGLE_W,
                _ => inner_w * 0.5,
            };
            let kind = ctl.map(Ctl::kind);
            if stacked {
                let y = top + k as f32 * ROW_STACKED;
                let label_r = Rect::new(x, y, inner_w, 18.0);
                let cy = y + 18.0 + 14.0;
                let ctrl_r = match kind {
                    Some(Kind::Toggle) => Rect::new(x, cy - TOGGLE_H / 2.0, TOGGLE_W, TOGGLE_H),
                    Some(Kind::Level { .. }) => Rect::new(x + 8.0, cy - 3.0, inner_w - 16.0, 6.0),
                    _ => Rect::new(x, cy - 13.0, inner_w, 26.0),
                };
                Row {
                    label,
                    ctl,
                    label_r,
                    ctrl_r,
                }
            } else {
                let y = top + k as f32 * ROW_INLINE;
                let cy = y + ROW_INLINE / 2.0;
                let w = control_w(kind);
                let right = x + inner_w;
                let ctrl_r = match kind {
                    Some(Kind::Toggle) => {
                        Rect::new(right - TOGGLE_W, cy - TOGGLE_H / 2.0, TOGGLE_W, TOGGLE_H)
                    }
                    Some(Kind::Level { .. }) => Rect::new(right - w - 8.0, cy - 3.0, w, 6.0),
                    _ => Rect::new(right - w, cy - 13.0, w, 26.0),
                };
                Row {
                    label,
                    ctl,
                    label_r: Rect::new(x, y, inner_w - w - 8.0, ROW_INLINE),
                    ctrl_r,
                }
            }
        })
        .collect()
}

impl Layout {
    fn new(width: f32, height: f32, firmware_open: bool) -> Self {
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
        let left_w = (block.w * 0.33).clamp(190.0, 320.0);
        let left = Rect::new(block.x, block.y, left_w, block.h);
        let right = Rect::new(left.right() + GAP, block.y, block.w - left_w - GAP, block.h);

        // Columna izquierda, de abajo arriba: pantalla, baterías, ilustración.
        let left_stacked = left.w < INLINE_MIN_W;
        let screen_h = card_h(3, left_stacked);
        let screen = Rect::new(left.x, left.bottom() - screen_h, left.w, screen_h);
        let battery_h = CARD_PAD
            + 2.0 * 36.0
            + FIRMWARE_ROW_H
            + if firmware_open {
                4.0 * FIRMWARE_LINE_H
            } else {
                0.0
            }
            + 10.0;
        let battery = Rect::new(left.x, screen.y - GAP - battery_h, left.w, battery_h);
        let illus = Rect::new(left.x, left.y, left.w, (battery.y - GAP - left.y).max(0.0));
        let firmware = Rect::new(
            battery.x + CARD_PAD,
            battery.y + CARD_PAD + 2.0 * 36.0,
            battery.w - 2.0 * CARD_PAD,
            FIRMWARE_ROW_H,
        );

        // Columna derecha: ambiente y tarjetas en 2×2.
        let ambient = Rect::new(right.x, right.y, right.w, AMBIENT_H);
        let ambient_seg = Rect::new(
            ambient.x + CARD_PAD,
            ambient.y + CARD_PAD + TITLE_H,
            ambient.w - 2.0 * CARD_PAD,
            40.0,
        );
        let ty = ambient_seg.bottom() + 8.0;
        let transparency = Row {
            label: "Nivel",
            ctl: Some(Ctl::Transparency),
            label_r: Rect::new(ambient.x + CARD_PAD, ty, 60.0, 30.0),
            ctrl_r: Rect::new(
                ambient.x + CARD_PAD + 68.0,
                ty + 12.0,
                ambient.w - 2.0 * CARD_PAD - 76.0,
                6.0,
            ),
        };
        let cw = (right.w - GAP) / 2.0;
        let stacked = cw < INLINE_MIN_W;
        let row1_h = card_h(2, stacked);
        let row2_h = card_h(3, stacked);
        let y1 = ambient.bottom() + GAP;
        let y2 = y1 + row1_h + GAP;
        let micro = Rect::new(right.x, y1, cw, row1_h);
        let salida = Rect::new(right.x + cw + GAP, y1, cw, row1_h);
        let bt = Rect::new(right.x, y2, cw, row2_h);
        let conexion = Rect::new(right.x + cw + GAP, y2, cw, row2_h);

        let mut rows = Vec::new();
        rows.extend(card_rows(
            screen,
            &[
                ("Brillo", Some(Ctl::Brightness)),
                ("Atenuar", Some(Ctl::Dim)),
                ("Inicio", Some(Ctl::Home)),
            ],
            left_stacked,
        ));
        rows.extend(card_rows(
            micro,
            &[
                ("Sidetone", Some(Ctl::Sidetone)),
                ("LED", Some(Ctl::MicLed)),
            ],
            stacked,
        ));
        rows.extend(card_rows(
            salida,
            &[
                ("Ganancia", Some(Ctl::Gain)),
                ("Line Out", Some(Ctl::LineOut)),
            ],
            stacked,
        ));
        rows.extend(card_rows(
            bt,
            &[
                ("Estado", None),
                ("Con el headset", Some(Ctl::BtOnPower)),
                ("Auto-silencio", Some(Ctl::BtAutoMute)),
            ],
            stacked,
        ));
        rows.extend(card_rows(
            conexion,
            &[
                ("Modo", Some(Ctl::Wireless)),
                ("Auto-apagado", Some(Ctl::AutoOff)),
            ],
            stacked,
        ));
        Self {
            width,
            height,
            block,
            illus,
            battery,
            firmware,
            cards: vec![
                ("Pantalla del DAC", screen),
                ("Micro", micro),
                ("Salida", salida),
                ("Bluetooth", bt),
                ("Conexión", conexion),
            ],
            ambient,
            ambient_seg,
            transparency,
            rows,
        }
    }

    fn window(&self) -> Rect {
        Rect::new(0.0, 0.0, self.width, self.height)
    }

    /// Rect del control `c`.
    fn ctrl(&self, c: Ctl) -> Rect {
        match c {
            Ctl::Firmware => self.firmware,
            Ctl::Ambient => self.ambient_seg,
            Ctl::Transparency => self.transparency.ctrl_r,
            _ => self
                .rows
                .iter()
                .find(|r| r.ctl == Some(c))
                .map_or(Rect::new(0.0, 0.0, 0.0, 0.0), |r| r.ctrl_r),
        }
    }

    /// Zona de clic del control (las barras, más alta que la pista).
    fn hit_rect(&self, c: Ctl) -> Rect {
        let r = self.ctrl(c);
        match c.kind() {
            Kind::Level { .. } => Rect::new(r.x - 9.0, r.y - 12.0, r.w + 18.0, r.h + 24.0),
            _ => r,
        }
    }
}

/// Almohadillas del icono de auriculares dibujado en `r` (cuadrado).
fn cup_rects(r: Rect) -> [Rect; 2] {
    let side = r.w.min(r.h);
    let k = side / 24.0;
    let (x0, y0) = (r.center_x() - side / 2.0, r.center_y() - side / 2.0);
    icon::HEADPHONE_CUPS.map(|(x, y, w, h, _)| Rect::new(x0 + x * k, y0 + y * k, w * k, h * k))
}

/// Ajustes de ejemplo para pruebas de otros módulos.
#[cfg(test)]
pub(crate) fn tests_device() -> DeviceSettings {
    tests::dispositivo()
}

// --- Sección ---------------------------------------------------------------------------

pub struct Auriculares {
    state: MixState,
    layout: Layout,
    focus: Ctl,
    show_focus: bool,
    hover: Option<Ctl>,
    /// Barra que se está arrastrando: su valor local manda sobre lo que llegue.
    drag: Option<Ctl>,
    /// Desplegable abierto.
    menu: Option<(Ctl, Menu)>,
    firmware_open: bool,
    cmds: Vec<MixCmd>,
}

impl Auriculares {
    pub fn new(state: MixState) -> Self {
        Self {
            state,
            layout: Layout::new(MINIMUM.0, MINIMUM.1, false),
            focus: Ctl::Ambient,
            show_focus: false,
            hover: None,
            drag: None,
            menu: None,
            firmware_open: false,
            cmds: Vec::new(),
        }
    }

    /// Estado nuevo desde fuera. Devuelve si cambia lo que se ve. La barra que se está
    /// arrastrando conserva su valor local.
    pub fn set_state(&mut self, mut new: MixState) -> bool {
        if let (Some(c), Some(local), Some(d)) = (self.drag, self.state.device, &mut new.device)
            && let Some(s) = c.current(&local).and_then(|v| c.setting(v))
        {
            d.apply(s);
        }
        if new == self.state {
            return false;
        }
        self.state = new;
        if self.state.device.is_none() {
            self.menu = None;
            self.drag = None;
        }
        true
    }

    pub fn take_commands(&mut self) -> Vec<MixCmd> {
        std::mem::take(&mut self.cmds)
    }

    /// Barra del LED (para pruebas de la ventana).
    #[cfg(test)]
    pub(crate) fn led_rect(&self) -> Rect {
        self.layout.ctrl(Ctl::MicLed)
    }

    fn device(&self) -> Option<DeviceSettings> {
        self.state.device
    }

    fn visible(&self, c: Ctl) -> bool {
        c != Ctl::Transparency
            || self
                .device()
                .is_some_and(|d| d.ambient == AmbientMode::Transparency)
    }

    fn enabled(&self, c: Ctl) -> bool {
        c == Ctl::Firmware || (self.device().is_some() && self.visible(c))
    }

    /// Fija el control `c` al valor `v`: copia local y orden. Devuelve si cambió.
    fn set(&mut self, c: Ctl, v: u8) -> bool {
        let Some(d) = &mut self.state.device else {
            return false;
        };
        let Some(s) = c.setting(v) else { return false };
        if !d.apply(s) {
            return false;
        }
        self.cmds.push(MixCmd::Device(s));
        true
    }

    fn relayout(&mut self) {
        self.layout = Layout::new(self.layout.width, self.layout.height, self.firmware_open);
    }

    fn hit(&self, x: f32, y: f32) -> Option<Ctl> {
        ORDER
            .into_iter()
            .filter(|&c| self.visible(c))
            .find(|&c| self.layout.hit_rect(c).contains(x, y))
    }

    /// Acción de clic o Enter/Espacio sobre `c`.
    fn activate(&mut self, c: Ctl, x: f32) -> bool {
        let cur = self.device().and_then(|d| c.current(&d));
        match c.kind() {
            Kind::Expander => {
                self.firmware_open = !self.firmware_open;
                self.relayout();
                true
            }
            Kind::Segmented => {
                let n = c.options().len();
                segment_at(self.layout.ctrl(c), n, x).is_some_and(|i| self.set(c, i as u8))
            }
            Kind::Toggle => self.set(c, u8::from(cur != Some(1))),
            Kind::Dropdown => {
                let menu = Menu::new(
                    c.options().to_vec(),
                    usize::from(cur.unwrap_or(0)),
                    self.layout.ctrl(c),
                );
                self.menu = Some((c, menu));
                true
            }
            Kind::Level { min, max } => {
                self.drag = Some(c);
                self.set(c, level_at(self.layout.ctrl(c), x, min, max));
                true
            }
        }
    }

    fn choose(&mut self, i: usize) -> bool {
        let Some((c, _)) = self.menu.take() else {
            return false;
        };
        self.set(c, i as u8);
        true
    }

    fn step(&mut self, c: Ctl, delta: i32) -> bool {
        let Some(cur) = self.device().and_then(|d| c.current(&d)) else {
            return false;
        };
        let (min, max) = match c.kind() {
            Kind::Level { min, max } => (min, max),
            Kind::Segmented => (0, (c.options().len() - 1) as u8),
            _ => return false,
        };
        let v = (i32::from(cur) + delta).clamp(i32::from(min), i32::from(max)) as u8;
        self.set(c, v)
    }

    fn tab(&mut self, back: bool) {
        let n = ORDER.len();
        let mut i = ORDER.iter().position(|&c| c == self.focus).unwrap_or(0);
        for _ in 0..n {
            i = if back { (i + n - 1) % n } else { (i + 1) % n };
            if self.enabled(ORDER[i]) {
                self.focus = ORDER[i];
                return;
            }
        }
    }
}

impl View for Auriculares {
    fn title(&self) -> &str {
        "NovaDeck"
    }

    fn size(&self) -> (f32, f32) {
        MINIMUM
    }

    fn resize(&mut self, width: f32, height: f32) {
        self.layout = Layout::new(width, height, self.firmware_open);
        self.menu = None;
    }

    fn paint(&mut self, c: &Canvas<'_>, _width: f32, _height: f32) {
        let l = &self.layout;
        let d = self.device();
        let on = d.is_some();

        // Ilustración.
        c.fill(l.illus, 16.0, SURFACE);
        let s = (l.illus.w.min(l.illus.h) * 0.5).max(0.0);
        if s > 8.0 {
            let cy = l.illus.center_y() - if on { 0.0 } else { 10.0 };
            let r = Rect::centered(l.illus.center_x(), cy, s, s);
            // Almohadillas rellenas siempre; apagados o sin base: atenuados y tachados.
            let headset_on = on && self.state.headset.is_some_and(|h| h.connected);
            let (figure, color) = if headset_on {
                (&icon::HEADPHONES, GRIP)
            } else {
                (&icon::HEADPHONES_OFF, DIM)
            };
            c.icon(figure, r, color);
            let radius = icon::HEADPHONE_CUPS[0].4 * s / 24.0;
            for cup in cup_rects(r) {
                c.fill(cup, radius, color);
            }
            if !on && l.illus.h > 60.0 {
                c.text(
                    "Sin conexión con la base",
                    Rect::new(l.illus.x, cy + s / 2.0 + 6.0, l.illus.w, 18.0),
                    Font::Small,
                    TEXT_3,
                    Align::Center,
                );
            }
        }

        // Baterías y firmware.
        c.fill(l.battery, 16.0, SURFACE);
        let x = l.battery.x + CARD_PAD;
        let w = l.battery.w - 2.0 * CARD_PAD;
        let headset = self
            .state
            .headset
            .filter(|_| self.state.dac == DacLink::Connected);
        let rows = [
            (
                "Auriculares",
                headset.map(|h| h.connected.then_some(h.headset_battery)),
                "apagados",
            ),
            ("Base", headset.map(|h| h.dock_battery), "sin batería"),
        ];
        for (k, (label, battery, missing)) in rows.into_iter().enumerate() {
            let y = l.battery.y + CARD_PAD + k as f32 * 36.0;
            c.text(
                label,
                Rect::new(x, y, w, 16.0),
                Font::Small,
                TEXT_2,
                Align::Left,
            );
            let (value, pct, color) = match battery {
                None => ("—".to_string(), 0, TEXT_2),
                Some(None) => (missing.to_string(), 0, TEXT_2),
                Some(Some(b)) => (
                    format!("{} %", b.percent()),
                    b.percent(),
                    if b.is_low() { CHAT } else { AUX },
                ),
            };
            c.text(
                &value,
                Rect::new(x, y, w, 16.0),
                Font::SmallBold,
                TEXT,
                Align::Right,
            );
            let bar = Rect::new(x, y + 22.0, w, 6.0);
            c.fill(bar, 3.0, TRACK);
            if pct > 0 {
                c.fill(
                    Rect::new(bar.x, bar.y, bar.w * f32::from(pct) / 100.0, bar.h),
                    3.0,
                    color,
                );
            }
        }
        let f = l.firmware;
        let hover = self.hover == Some(Ctl::Firmware);
        c.text(
            "Firmware",
            f,
            Font::Small,
            if hover { TEXT } else { TEXT_3 },
            Align::Left,
        );
        c.text(
            if self.firmware_open { "▾" } else { "▸" },
            f,
            Font::Small,
            TEXT_3,
            Align::Right,
        );
        if self.firmware_open {
            let fw = &self.state.firmware;
            let lines = [
                ("DSP", &fw.dsp),
                ("MCU", &fw.mcu),
                ("Auriculares", &fw.headset),
                ("Bluetooth", &fw.bluetooth),
            ];
            for (k, (label, v)) in lines.into_iter().enumerate() {
                let r = Rect::new(
                    f.x,
                    f.bottom() + k as f32 * FIRMWARE_LINE_H,
                    f.w,
                    FIRMWARE_LINE_H,
                );
                c.text(label, r, Font::Small, TEXT_3, Align::Left);
                c.text(
                    v.as_deref().unwrap_or("—"),
                    r,
                    Font::Small,
                    TEXT_2,
                    Align::Right,
                );
            }
        }

        // Tarjetas con título.
        for &(title, r) in &l.cards {
            c.fill(r, 16.0, SURFACE);
            c.text(
                title,
                Rect::new(
                    r.x + CARD_PAD,
                    r.y + CARD_PAD - 2.0,
                    r.w - 2.0 * CARD_PAD,
                    20.0,
                ),
                Font::Label,
                TEXT,
                Align::Left,
            );
        }
        // Sonido ambiente.
        c.fill(l.ambient, 16.0, SURFACE);
        c.text(
            "Sonido ambiente",
            Rect::new(
                l.ambient.x + CARD_PAD,
                l.ambient.y + CARD_PAD - 2.0,
                l.ambient.w - 2.0 * CARD_PAD,
                20.0,
            ),
            Font::Label,
            TEXT,
            Align::Left,
        );
        let amb = d.map(|d| usize::from(d.ambient.raw()));
        paint_segmented(c, l.ambient_seg, &AMBIENT, amb, on, Font::Body);
        if self.visible(Ctl::Transparency) {
            let t = l.transparency;
            c.text(t.label, t.label_r, Font::Small, TEXT_2, Align::Left);
            self.paint_control(c, Ctl::Transparency, t.ctrl_r);
        }
        for row in &l.rows {
            c.text(row.label, row.label_r, Font::Small, TEXT_2, Align::Left);
            match row.ctl {
                Some(ctl) => self.paint_control(c, ctl, row.ctrl_r),
                None => {
                    // Estado del Bluetooth (solo se muestra).
                    let text = match d.map(|d| d.bt_status) {
                        None => "—",
                        Some(BtStatus::Off) => "Apagado",
                        Some(BtStatus::Pairing) => "Emparejando",
                        Some(BtStatus::Searching) => "Buscando",
                        Some(BtStatus::Connected) => "Conectado",
                        Some(BtStatus::Unknown(..)) => "—",
                    };
                    c.text(text, row.ctrl_r, Font::SmallBold, TEXT, Align::Right);
                }
            }
        }

        // Anillo de foco (teclado).
        if self.show_focus && self.enabled(self.focus) && self.menu.is_none() {
            let r = self.layout.hit_rect(self.focus).inset(-4.0);
            c.stroke(r, 10.0, 2.0, ACCENT);
        }
        // Menú abierto, encima de todo.
        if let Some((ctl, menu)) = &self.menu {
            let cur = d.and_then(|d| ctl.current(&d)).map(usize::from);
            menu.paint(c, self.layout.window(), cur);
        }
    }

    fn mouse_down(&mut self, x: f32, y: f32) -> bool {
        self.show_focus = false;
        if let Some((_, menu)) = &self.menu {
            if let Some(i) = menu.row_at(self.layout.window(), x, y) {
                return self.choose(i);
            }
            self.menu = None; // un clic fuera cierra, y sigue
        }
        let Some(c) = self.hit(x, y).filter(|&c| self.enabled(c)) else {
            return true;
        };
        self.focus = c;
        self.activate(c, x)
    }

    fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        if let Some(c) = self.drag
            && let Kind::Level { min, max } = c.kind()
        {
            return self.set(c, level_at(self.layout.ctrl(c), x, min, max));
        }
        if let Some((_, menu)) = &mut self.menu
            && let Some(i) = menu.row_at(self.layout.window(), x, y)
            && menu.sel != i
        {
            menu.sel = i;
            return true;
        }
        let hover = self.hit(x, y).filter(|&c| self.enabled(c));
        if hover == self.hover {
            return false;
        }
        self.hover = hover;
        true
    }

    fn mouse_up(&mut self, _x: f32, _y: f32) -> bool {
        self.drag.take().is_some()
    }

    fn cancel(&mut self) {
        self.drag = None;
        self.menu = None;
        self.hover = None;
    }

    fn mouse_leave(&mut self) -> bool {
        self.hover.take().is_some()
    }

    fn wheel(&mut self, x: f32, y: f32, notches: i32) -> bool {
        match self.hit(x, y).filter(|&c| self.enabled(c)) {
            Some(c) if matches!(c.kind(), Kind::Level { .. }) => self.step(c, notches),
            _ => false,
        }
    }

    fn key(&mut self, key: Key, shift: bool) -> bool {
        if let Some((_, menu)) = &mut self.menu {
            return match menu.key(key) {
                MenuKey::Moved => true,
                MenuKey::Chosen(i) => self.choose(i),
                MenuKey::Closed => {
                    self.menu = None;
                    true
                }
                MenuKey::Ignored => false,
            };
        }
        let reveal = !self.show_focus;
        self.show_focus = true;
        if key == Key::Tab {
            self.tab(shift);
            return true;
        }
        let c = self.focus;
        if !self.enabled(c) {
            return reveal;
        }
        let done = match (c.kind(), key) {
            (Kind::Level { .. } | Kind::Segmented, Key::Left | Key::Down) => self.step(c, -1),
            (Kind::Level { .. } | Kind::Segmented, Key::Right | Key::Up) => self.step(c, 1),
            (Kind::Level { min, .. }, Key::Home) => self.set(c, min),
            (Kind::Level { max, .. }, Key::End) => self.set(c, max),
            (Kind::Toggle | Kind::Dropdown | Kind::Expander, Key::Space | Key::Enter) => {
                self.activate(c, 0.0)
            }
            _ => false,
        };
        done || reveal
    }
}

impl Auriculares {
    fn paint_control(&self, c: &Canvas<'_>, ctl: Ctl, r: Rect) {
        let d = self.device();
        let on = self.enabled(ctl);
        let cur = d.and_then(|d| ctl.current(&d));
        let hover = self.hover == Some(ctl);
        match ctl.kind() {
            Kind::Level { min, max } => {
                let active = self.drag == Some(ctl) || hover;
                paint_level(c, r, cur, (min, max), on, active);
            }
            Kind::Toggle => paint_toggle(c, r, cur.map(|v| v == 1), on, hover),
            Kind::Dropdown => {
                let text = cur
                    .and_then(|v| ctl.options().get(usize::from(v)))
                    .copied()
                    .unwrap_or("—");
                paint_dropdown(c, r, text, on, hover);
            }
            Kind::Segmented | Kind::Expander => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use protocol::values::{Battery, HeadphoneVolume};
    use protocol::{HeadsetLink, HeadsetStatus};

    use super::*;
    use crate::mezcla::PREFERRED;

    pub(super) fn dispositivo() -> DeviceSettings {
        DeviceSettings {
            ambient: AmbientMode::Off,
            transparency: Transparency::clamped(5),
            sidetone: Sidetone::Low,
            mic_led: MicLed::clamped(4),
            gain: Gain::Low,
            line_out: LineOut::Speakers,
            bt_on_power: false,
            bt_auto_mute: BtAutoMute::Minus12Db,
            bt_status: BtStatus::Connected,
            wireless: WirelessMode::Speed,
            auto_off: Timeout::clamped(4),
            screen_brightness: Some(ScreenBrightness::clamped(7)),
            screen_dim: None,
            home_screen: None,
            dock_battery: Some(Battery::clamped(8)),
            headset_link: HeadsetLink::Connected,
        }
    }

    fn conectado() -> MixState {
        MixState {
            dac: DacLink::Connected,
            master: Some(HeadphoneVolume::clamped(28)),
            headset: Some(HeadsetStatus {
                headset_battery: Battery::clamped(6),
                dock_battery: Some(Battery::clamped(8)),
                connected: true,
            }),
            device: Some(dispositivo()),
            ..MixState::default()
        }
    }

    fn seccion(state: MixState) -> Auriculares {
        let mut a = Auriculares::new(state);
        a.resize(PREFERRED.0, PREFERRED.1);
        a
    }

    fn centro(r: Rect) -> (f32, f32) {
        (r.center_x(), r.center_y())
    }

    fn solapan(a: Rect, b: Rect) -> bool {
        a.x < b.right() - 0.01
            && b.x < a.right() - 0.01
            && a.y < b.bottom() - 0.01
            && b.y < a.bottom() - 0.01
    }

    #[test]
    fn todo_cabe_a_cualquier_tamano_y_sin_solapes() {
        for (w, h) in [MINIMUM, PREFERRED, (2560.0, 1380.0)] {
            for open in [false, true] {
                let l = Layout::new(w, h, open);
                let area = SidebarLayout::new(w, h).content();
                let mut cajas = vec![l.illus, l.battery, l.ambient];
                cajas.extend(l.cards.iter().map(|&(_, r)| r));
                for r in &cajas {
                    assert!(
                        area.contains(r.x, r.y) && area.contains(r.right(), r.bottom()),
                        "{w}x{h} ({open}): {r:?}"
                    );
                }
                for (i, a) in cajas.iter().enumerate() {
                    for b in &cajas[i + 1..] {
                        assert!(!solapan(*a, *b), "{w}x{h}: {a:?} pisa {b:?}");
                    }
                }
                assert!(
                    l.illus.h >= 60.0,
                    "{w}x{h} ({open}): ilustración {}",
                    l.illus.h
                );
                // Cada control dentro de su tarjeta, sin pisar su etiqueta.
                for row in &l.rows {
                    let card = cajas
                        .iter()
                        .find(|c| c.contains(row.ctrl_r.center_x(), row.ctrl_r.center_y()))
                        .copied();
                    let card = card.expect("control fuera de las tarjetas");
                    assert!(
                        card.contains(row.ctrl_r.x, row.ctrl_r.y),
                        "{w}x{h}: {row:?}"
                    );
                    assert!(
                        card.contains(row.ctrl_r.right(), row.ctrl_r.bottom()),
                        "{w}x{h}: {row:?}"
                    );
                    assert!(!solapan(row.label_r, row.ctrl_r) || row.label_r.h < 20.0);
                }
            }
        }
    }

    #[test]
    fn clic_en_anc_lo_pide_y_se_ve_al_momento() {
        let mut a = seccion(conectado());
        let seg = crate::controls::segment_rects(a.layout.ambient_seg, 3)[2];
        let (x, y) = centro(seg);
        assert!(a.mouse_down(x, y));
        assert_eq!(
            a.take_commands(),
            [MixCmd::Device(Setting::AmbientMode(AmbientMode::Anc))]
        );
        assert_eq!(a.state.device.unwrap().ambient, AmbientMode::Anc);
    }

    #[test]
    fn la_transparencia_se_arrastra_y_no_la_pisa_el_estado() {
        let mut st = conectado();
        st.device.as_mut().unwrap().ambient = AmbientMode::Transparency;
        let mut a = seccion(st.clone());
        let t = a.layout.transparency.ctrl_r;
        a.mouse_down(t.right(), t.center_y());
        assert_eq!(
            a.take_commands(),
            [MixCmd::Device(Setting::Transparency(
                Transparency::clamped(10)
            ))]
        );
        // Llega un estado viejo a mitad del arrastre.
        a.set_state(st.clone());
        assert_eq!(a.state.device.unwrap().transparency.get(), 10);
        a.mouse_move(t.x, t.center_y());
        assert_eq!(
            a.take_commands(),
            [MixCmd::Device(Setting::Transparency(
                Transparency::clamped(0)
            ))]
        );
        a.mouse_up(0.0, 0.0);
        a.set_state(st);
        assert_eq!(a.state.device.unwrap().transparency.get(), 5);
    }

    #[test]
    fn la_transparencia_solo_en_modo_transparencia() {
        let mut a = seccion(conectado()); // ambiente Off
        let t = a.layout.transparency.ctrl_r;
        a.mouse_down(t.right(), t.center_y()); // 10, distinto del 5 actual
        assert!(a.take_commands().is_empty());
    }

    #[test]
    fn desplegable_con_teclado_y_escape_no_aplica() {
        let mut a = seccion(conectado());
        let (x, y) = centro(a.layout.ctrl(Ctl::AutoOff));
        a.mouse_down(x, y);
        assert!(a.menu.is_some());
        a.key(Key::Down, false);
        a.key(Key::Enter, false);
        assert_eq!(
            a.take_commands(),
            [MixCmd::Device(Setting::AutoOff(Timeout::clamped(5)))]
        );
        assert!(a.menu.is_none());
        // Abierto, el DAC cambia el valor, Esc: nada.
        a.mouse_down(x, y);
        let mut otro = conectado();
        otro.device.as_mut().unwrap().auto_off = Timeout::clamped(1);
        a.set_state(otro);
        a.key(Key::Down, false);
        a.key(Key::Escape, false);
        assert!(a.take_commands().is_empty());
        assert!(a.menu.is_none());
    }

    #[test]
    fn elegir_en_el_menu_con_el_raton() {
        let mut a = seccion(conectado());
        let (x, y) = centro(a.layout.ctrl(Ctl::Sidetone));
        a.mouse_down(x, y);
        let rows = a.menu.as_ref().unwrap().1.rows(a.layout.window());
        let (x, y) = centro(rows[3]);
        a.mouse_down(x, y);
        assert_eq!(
            a.take_commands(),
            [MixCmd::Device(Setting::Sidetone(Sidetone::High))]
        );
    }

    #[test]
    fn interruptor_bt_con_espacio() {
        let mut a = seccion(conectado());
        a.focus = Ctl::BtOnPower;
        a.key(Key::Space, false);
        assert_eq!(
            a.take_commands(),
            [MixCmd::Device(Setting::BtOnPower(true))]
        );
    }

    #[test]
    fn sin_base_no_responde() {
        let mut a = seccion(MixState::default());
        let (x, y) = centro(a.layout.ambient_seg);
        a.mouse_down(x, y);
        let (x, y) = centro(a.layout.ctrl(Ctl::AutoOff));
        a.mouse_down(x, y);
        assert!(a.take_commands().is_empty());
        assert!(a.menu.is_none());
    }

    #[test]
    fn el_firmware_se_despliega() {
        let mut a = seccion(conectado());
        let antes = a.layout.battery.h;
        let (x, y) = centro(a.layout.firmware);
        a.mouse_down(x, y);
        assert!(a.firmware_open);
        assert!(a.layout.battery.h > antes);
        // También sin base.
        let mut b = seccion(MixState::default());
        let (x, y) = centro(b.layout.firmware);
        b.mouse_down(x, y);
        assert!(b.firmware_open);
    }

    #[test]
    fn tab_recorre_solo_lo_disponible() {
        let mut a = seccion(MixState::default());
        a.focus = Ctl::Firmware;
        a.key(Key::Tab, false);
        assert_eq!(a.focus, Ctl::Firmware); // sin base solo queda el firmware
        let mut b = seccion(conectado());
        b.focus = Ctl::Ambient;
        b.key(Key::Tab, false);
        assert_eq!(b.focus, Ctl::Sidetone); // la transparencia no está visible
    }

    #[test]
    fn las_almohadillas_caen_dentro_del_icono() {
        let r = Rect::new(100.0, 50.0, 120.0, 120.0);
        let cups = cup_rects(r);
        for cup in cups {
            assert!(r.contains(cup.x, cup.y) && r.contains(cup.right(), cup.bottom()));
        }
        assert!(cups[0].right() < r.center_x() && cups[1].x > r.center_x());
    }
}
