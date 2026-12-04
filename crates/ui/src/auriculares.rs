//! Sección Auriculares (distribución C, Jose 2026-12-01): a la izquierda el aparato
//! (ilustración, baterías, firmware) y la pantalla del DAC; a la derecha el sonido
//! ambiente y las tarjetas Micro, Salida, Bluetooth y Conexión. Sin textos de ayuda.
//!
//! Cada cambio sale como [`MixCmd::Device`] y se aplica al momento en la copia local.

#![forbid(unsafe_code)]

use protocol::values::{
    AmbientMode, BtAutoMute, Gain, HomeScreen, LineOut, MicLed, ScreenBrightness, Sidetone,
    StreamMix, Timeout, Transparency, WirelessMode,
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
    /// Stream Mix: niveles 0–20 (×5 %).
    StreamMain,
    StreamAux,
    StreamMic,
}

/// Orden de Tab: columna izquierda de arriba abajo y luego la derecha.
const ORDER: [Ctl; 17] = [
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
    Ctl::StreamMain,
    Ctl::StreamAux,
    Ctl::StreamMic,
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
            Ctl::StreamMain | Ctl::StreamAux | Ctl::StreamMic => Kind::Level { min: 0, max: 20 },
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
            Ctl::StreamMain => d.stream_mix.main() / 5,
            Ctl::StreamAux => d.stream_mix.aux() / 5,
            Ctl::StreamMic => d.stream_mix.mic() / 5,
            Ctl::Firmware => return None,
        })
    }

    /// El ajuste para el valor `v` (mismo significado que [`Ctl::current`]). `d`: lo
    /// actual, para el Stream Mix (sus tres niveles van siempre juntos, doc 02 §4.1).
    fn setting(self, v: u8, d: &DeviceSettings) -> Option<Setting> {
        let m = d.stream_mix;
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
            Ctl::StreamMain => Setting::StreamMix(StreamMix::new(v * 5, m.aux(), m.mic())),
            Ctl::StreamAux => Setting::StreamMix(StreamMix::new(m.main(), v * 5, m.mic())),
            Ctl::StreamMic => Setting::StreamMix(StreamMix::new(m.main(), m.aux(), v * 5)),
            Ctl::Firmware => return None,
        })
    }
}

// --- Distribución --------------------------------------------------------------------

const GAP: f32 = 12.0;
const CARD_PAD: f32 = 14.0;
const TITLE_H: f32 = 22.0;
/// Fila con etiqueta y control en la misma línea, o (tarjeta estrecha) uno encima del otro.
const ROW_INLINE: f32 = 40.0;
const ROW_STACKED: f32 = 50.0;
/// Alto de la tarjeta de baterías (dos baterías y la fila del firmware).
const BATTERY_H: f32 = CARD_PAD + 2.0 * 36.0 + FIRMWARE_ROW_H + 10.0;
/// Alto máximo del mosaico: en ventanas muy altas, lo que sobre queda de margen.
const BLOCK_MAX_H: f32 = 640.0;
/// Lo que puede crecer cada fila del mosaico sobre su mínimo (fracción) y la separación
/// máxima de las filas de una tarjeta (veces la normal): sin espacios desperdigados.
const ROW_GROW_MAX: f32 = 0.2;
const ROW_STEP_MAX: f32 = 1.3;
/// Peso de cada fila del mosaico al repartir el alto que sobra (arriba, la más usada).
const ROW_WEIGHTS: [f32; 3] = [1.25, 1.0, 1.15];
/// Alto mínimo de la figura de los auriculares.
const ILLUS_MIN_H: f32 = 110.0;
/// Tarjetas más estrechas que esto ponen la etiqueta encima del control.
const INLINE_MIN_W: f32 = 230.0;
const BLOCK_MAX_W: f32 = 1100.0;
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
    /// Lo que se dibuja dentro de `battery` (centrado en su franja).
    battery_body: Rect,
    firmware: Rect,
    /// Tarjetas con título: pantalla, micro, salida, bluetooth, conexión.
    cards: Vec<(&'static str, Rect)>,
    ambient: Rect,
    ambient_seg: Rect,
    transparency: Row,
    rows: Vec<Row>,
}

/// Alto de una tarjeta con `rows` filas de `step`.
fn card_h_step(rows: usize, step: f32) -> f32 {
    CARD_PAD + TITLE_H + rows as f32 * step + 8.0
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
    // Las filas se reparten el alto de la tarjeta, con un tope de separación; si sobra,
    // el grupo queda centrado (una tarjeta con menos filas que su vecina no se estira).
    let avail_h = card.h - CARD_PAD - TITLE_H - 8.0;
    let n = items.len().max(1) as f32;
    let base = if stacked { ROW_STACKED } else { ROW_INLINE };
    let step = (avail_h / n).min(base * ROW_STEP_MAX);
    let top = card.y + CARD_PAD + TITLE_H + (avail_h - step * n) / 2.0;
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
                let y = top + k as f32 * step + (step - ROW_STACKED) / 2.0;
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
                let y = top + k as f32 * step;
                let cy = y + step / 2.0;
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
                    label_r: Rect::new(x, y, inner_w - w - 8.0, step),
                    ctrl_r,
                }
            }
        })
        .collect()
}

/// Las tres barras del Stream Mix al pie de la tarjeta Salida: etiqueta y barra en la
/// misma línea también en tarjetas estrechas (las etiquetas son cortas).
fn stream_rows(card: Rect, h: f32) -> Vec<Row> {
    let inner_w = card.w - 2.0 * CARD_PAD;
    let x = card.x + CARD_PAD;
    let top = card.bottom() - 8.0 - h;
    let w = 110.0_f32.min(inner_w - 92.0);
    [
        ("Stream main", Ctl::StreamMain),
        ("Stream aux", Ctl::StreamAux),
        ("Stream micro", Ctl::StreamMic),
    ]
    .iter()
    .enumerate()
    .map(|(k, &(label, ctl))| {
        let y = top + k as f32 * ROW_INLINE;
        let cy = y + ROW_INLINE / 2.0;
        Row {
            label,
            ctl: Some(ctl),
            label_r: Rect::new(x, y, inner_w - w - 16.0, ROW_INLINE),
            ctrl_r: Rect::new(x + inner_w - w - 8.0, cy - 3.0, w, 6.0),
        }
    })
    .collect()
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
        // Mosaico de 3 columnas iguales (maqueta A, Jose 2026-12-01):
        //   [aparato] [ambiente  ambiente]
        //   [aparato] [micro]    [salida]
        //   [bluetooth] [conexión] [pantalla]
        let col_w = (bw - 2.0 * GAP) / 3.0;
        let stacked = col_w < INLINE_MIN_W;
        let step = if stacked { ROW_STACKED } else { ROW_INLINE };
        // Lo mínimo de cada fila; lo que sobre se reparte según su peso (la de arriba,
        // la más usada, se lleva más), con tope para que nada quede desperdigado.
        let min_1 = AMBIENT_H.max(ILLUS_MIN_H + BATTERY_H - card_h_step(2, step) - GAP);
        // Salida lleva además las tres barras del Stream Mix (siempre en línea).
        let stream_h = 3.0 * ROW_INLINE;
        let mins = [min_1, card_h_step(2, step) + stream_h, card_h_step(3, step)];
        let fixed = mins.iter().sum::<f32>() + 2.0 * GAP;
        let total = avail.h.min(BLOCK_MAX_H).max(fixed.min(avail.h));
        let extra = (total - fixed).max(0.0);
        let weight_sum: f32 = ROW_WEIGHTS.iter().sum();
        // Cada fila crece como mucho un 20 % sobre lo que pide: lo demás, margen.
        let [h1, h2, h3] = std::array::from_fn(|i| {
            mins[i] + (extra * ROW_WEIGHTS[i] / weight_sum).min(mins[i] * ROW_GROW_MAX)
        });
        let bh = h1 + h2 + h3 + 2.0 * GAP;
        let block = Rect::new(
            avail.x + (avail.w - bw) / 2.0,
            avail.y + ((avail.h - bh) / 2.0).max(0.0),
            bw,
            bh,
        );
        let col = |i: usize| block.x + i as f32 * (col_w + GAP);
        let (y1, y2) = (block.y, block.y + h1 + GAP);
        let y3 = y2 + h2 + GAP;

        // Aparato: una tarjeta de dos filas; figura arriba, baterías y firmware abajo.
        let battery = Rect::new(col(0), y1, col_w, h1 + GAP + h2);
        let battery_body = Rect::new(battery.x, battery.bottom() - BATTERY_H, col_w, BATTERY_H);
        let illus = Rect::new(battery.x, battery.y, col_w, battery.h - BATTERY_H);
        let firmware = Rect::new(
            battery.x + CARD_PAD,
            battery_body.y + CARD_PAD + 2.0 * 36.0,
            col_w - 2.0 * CARD_PAD,
            FIRMWARE_ROW_H,
        );

        let ambient = Rect::new(col(1), y1, 2.0 * col_w + GAP, h1);
        // Selector y nivel centrados bajo el título.
        let body_top = ambient.y + CARD_PAD + TITLE_H;
        let body_h = ambient.bottom() - 10.0 - body_top;
        let seg_y = body_top + ((body_h - (40.0 + 8.0 + 30.0)) / 2.0).max(0.0);
        let ambient_seg = Rect::new(
            ambient.x + CARD_PAD,
            seg_y,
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
        let micro = Rect::new(col(1), y2, col_w, h2);
        let salida = Rect::new(col(2), y2, col_w, h2);
        let bt = Rect::new(col(0), y3, col_w, h3);
        let conexion = Rect::new(col(1), y3, col_w, h3);
        let screen = Rect::new(col(2), y3, col_w, h3);
        let left_stacked = stacked;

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
        let salida_top = Rect::new(salida.x, salida.y, salida.w, salida.h - stream_h);
        rows.extend(card_rows(
            salida_top,
            &[
                ("Ganancia", Some(Ctl::Gain)),
                ("Line Out", Some(Ctl::LineOut)),
            ],
            stacked,
        ));
        rows.extend(stream_rows(salida, stream_h));
        rows.extend(card_rows(
            bt,
            &[
                ("Estado", None),
                ("Encender con auriculares", Some(Ctl::BtOnPower)),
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
            battery_body,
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

    /// Tarjeta flotante con las versiones de firmware: bajo su fila, o encima si no cabe.
    fn firmware_card(&self) -> Rect {
        let h = 4.0 * FIRMWARE_LINE_H + 2.0 * CARD_PAD;
        let x = self.battery.x;
        let below = self.firmware.bottom() + 4.0;
        let y = if below + h <= self.height - 8.0 {
            below
        } else {
            self.firmware.y - 4.0 - h
        };
        Rect::new(x, y, self.battery.w, h)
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
            layout: Layout::new(MINIMUM.0, MINIMUM.1),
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
            && let Some(s) = c.current(&local).and_then(|v| c.setting(v, &local))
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
        let Some(s) = c.setting(v, d) else {
            return false;
        };
        if !d.apply(s) {
            return false;
        }
        self.cmds.push(MixCmd::Device(s));
        true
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
                true
            }
            Kind::Segmented => {
                let n = c.options().len();
                segment_at(self.layout.ctrl(c), n, x).is_some_and(|i| self.set(c, i as u8))
            }
            Kind::Toggle => self.set(c, u8::from(cur != Some(1))),
            Kind::Dropdown => {
                let menu = Menu::new(
                    c.options().iter().map(|s| s.to_string()).collect(),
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
        self.layout = Layout::new(width, height);
        self.menu = None;
    }

    fn paint(&mut self, c: &Canvas<'_>, _width: f32, _height: f32) {
        let l = &self.layout;
        let d = self.device();
        let on = d.is_some();

        // Tarjeta del aparato: figura arriba, baterías y firmware abajo.
        c.fill(l.battery, 16.0, SURFACE);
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
            let y = l.battery_body.y + CARD_PAD + k as f32 * 36.0;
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
        // Con Line Out en Altavoces el Stream Mix no suena: sus etiquetas, atenuadas.
        let speakers = d.is_none_or(|d| d.line_out == LineOut::Speakers);
        for row in &l.rows {
            let stream = matches!(
                row.ctl,
                Some(Ctl::StreamMain | Ctl::StreamAux | Ctl::StreamMic)
            );
            let tone = if stream && speakers { DIM } else { TEXT_2 };
            c.text(row.label, row.label_r, Font::Small, tone, Align::Left);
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
        if self.firmware_open {
            let card = self.layout.firmware_card();
            crate::controls::paint_card(c, card);
            let f = Rect::new(
                card.x + CARD_PAD,
                card.y + CARD_PAD - FIRMWARE_LINE_H,
                card.w - 2.0 * CARD_PAD,
                FIRMWARE_LINE_H,
            );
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

        // Menú abierto, encima de todo.
        if let Some((ctl, menu)) = &self.menu {
            let cur = d.and_then(|d| ctl.current(&d)).map(usize::from);
            menu.paint(c, self.layout.window(), cur);
        }
    }

    fn mouse_down(&mut self, x: f32, y: f32) -> bool {
        self.show_focus = false;
        // Firmware abierto: un clic fuera de su fila lo cierra (y sigue).
        if self.firmware_open && !self.layout.firmware.contains(x, y) {
            self.firmware_open = false;
        }
        if let Some((open, menu)) = &self.menu {
            if let Some(i) = menu.row_at(self.layout.window(), x, y) {
                return self.choose(i);
            }
            // Otro clic en el mismo desplegable lo cierra; fuera, cierra y sigue.
            let same = self.layout.hit_rect(*open).contains(x, y);
            self.menu = None;
            if same {
                return true;
            }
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
        self.firmware_open = false;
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
    use protocol::values::{Battery, EqLevel, EqPreset, HeadphoneVolume};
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
            eq_preset: EqPreset::CUSTOM,
            eq_bands: [20, 26, 21, 21, 21, 20, 20, 29, 19, 23].map(EqLevel::clamped),
            stream_mix: StreamMix::new(80, 100, 45),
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
                let l = Layout::new(w, h);
                let _ = open;
                let area = SidebarLayout::new(w, h).content();
                // El aparato es una sola tarjeta (`battery`) que contiene la figura.
                assert!(l.battery.contains(l.illus.x, l.illus.y));
                let mut cajas = vec![l.battery, l.ambient];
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
    fn las_dos_columnas_acaban_a_la_misma_altura() {
        for (w, h) in [MINIMUM, PREFERRED, (1366.0, 700.0), (2560.0, 1380.0)] {
            let l = Layout::new(w, h);
            // Mosaico alineado: la fila de abajo acaba igual en las tres columnas, el
            // aparato acaba donde micro y salida, y arriba empiezan juntos.
            let abajo: Vec<f32> = [0, 3, 4].iter().map(|&i| l.cards[i].1.bottom()).collect();
            assert!(
                abajo.iter().all(|b| (b - abajo[0]).abs() < 0.5),
                "{w}x{h}: {abajo:?}"
            );
            assert!(
                (l.battery.bottom() - l.cards[1].1.bottom()).abs() < 0.5,
                "{w}x{h}"
            );
            assert!(
                (l.battery.y - l.ambient.y).abs() < 0.5,
                "{w}x{h}: arriba también"
            );
            // Las filas no quedan desperdigadas: con tope por fila.
            // Micro va a la par de Salida (dos filas más las tres del Stream Mix).
            assert!(l.cards[1].1.h <= card_h_step(5, 64.0) + 0.5, "{w}x{h}");
            assert!(l.cards[3].1.h <= card_h_step(3, 64.0) + 0.5, "{w}x{h}");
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
    fn el_stream_mix_manda_siempre_los_tres_niveles() {
        let mut a = seccion(conectado());
        // Clic al final de la barra de Aux: 100 %, y Main y Micro quedan como estaban.
        let r = a.layout.ctrl(Ctl::StreamAux);
        assert!(
            a.layout.cards[2].1.contains(r.x, r.y),
            "en la tarjeta Salida"
        );
        assert!(a.mouse_down(r.right(), r.center_y()));
        a.mouse_up(r.right(), r.center_y());
        // Con el teclado: Micro de 45 a 50.
        a.focus = Ctl::StreamMic;
        a.key(Key::Right, false);
        let cmds = a.take_commands();
        let last = cmds.last().unwrap();
        assert_eq!(
            *last,
            MixCmd::Device(Setting::StreamMix(StreamMix::new(80, 100, 50)))
        );
        assert_eq!(
            a.state.device.unwrap().stream_mix,
            StreamMix::new(80, 100, 50)
        );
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
    fn otro_clic_en_el_desplegable_lo_cierra() {
        let mut a = seccion(conectado());
        let (x, y) = centro(a.layout.ctrl(Ctl::Gain));
        a.mouse_down(x, y);
        assert!(a.menu.is_some());
        a.mouse_down(x, y);
        assert!(a.menu.is_none());
        assert!(a.take_commands().is_empty());
        // Clic en otro desplegable con uno abierto: abre ese.
        a.mouse_down(x, y);
        let (x2, y2) = centro(a.layout.ctrl(Ctl::Wireless));
        a.mouse_down(x2, y2);
        assert_eq!(a.menu.as_ref().map(|(c, _)| *c), Some(Ctl::Wireless));
    }

    #[test]
    fn las_filas_no_quedan_desperdigadas() {
        for (w, h) in [
            MINIMUM,
            PREFERRED,
            (1366.0, 700.0),
            (1575.0, 849.0),
            (2560.0, 1380.0),
        ] {
            let l = Layout::new(w, h);
            let tope = |y: f32| y.max(0.0);
            for pair in l.rows.windows(2) {
                let (a, b) = (pair[0].label_r, pair[1].label_r);
                let mismo_card = (a.x - b.x).abs() < 0.5 && b.y > a.y;
                if mismo_card {
                    assert!(
                        tope(b.y - a.y) <= ROW_STACKED * 1.3 + 0.5,
                        "{w}x{h}: {a:?} → {b:?}"
                    );
                }
            }
            // Ninguna fila del mosaico crece más de un 20 % sobre lo que necesita.
            let bt = l.cards[3].1;
            let stacked = bt.w < INLINE_MIN_W;
            let step = if stacked { ROW_STACKED } else { ROW_INLINE };
            assert!(bt.h <= card_h_step(3, step) * 1.2 + 0.5, "{w}x{h}: {bt:?}");
        }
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
    fn el_firmware_se_despliega_en_una_tarjeta_que_cabe() {
        for (w, h) in [MINIMUM, PREFERRED, (2560.0, 1380.0)] {
            let mut a = Auriculares::new(conectado());
            a.resize(w, h);
            let antes = a.layout.clone();
            let (x, y) = centro(a.layout.firmware);
            a.mouse_down(x, y);
            assert!(a.firmware_open);
            assert_eq!(a.layout, antes, "abrirlo no mueve nada");
            let card = a.layout.firmware_card();
            let win = a.layout.window();
            assert!(win.contains(card.x, card.y) && win.contains(card.right(), card.bottom()));
            // Un clic fuera lo cierra.
            a.mouse_down(5.0, 5.0);
            assert!(!a.firmware_open);
        }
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
