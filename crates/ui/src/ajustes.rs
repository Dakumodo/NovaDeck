//! Sección Ajustes (Jose, 2026-12-04): iniciar con Windows, qué hace la X, aplicar el
//! perfil al conectar, globos de la bandeja, abrir la carpeta de configuración y la
//! versión al pie. Sin textos de ayuda.
//!
//! Cada cambio sale como [`MixCmd::App`] y se ve al momento en la copia local.

#![forbid(unsafe_code)]

use crate::controls::{TOGGLE_H, TOGGLE_W, paint_segmented, paint_toggle, segment_at};
use crate::geom::Rect;
use crate::mezcla::{AppCmd, AppSettings, MINIMUM, MixCmd, MixState};
use crate::sidebar::SidebarLayout;
use crate::theme::{ACCENT, BORDER, DIM, RAISED, SURFACE, TEXT, TEXT_2};
use crate::{Align, Canvas, Font, Key, View};

const CARD_PAD: f32 = 14.0;
const HEADER_H: f32 = 34.0;
const BLOCK_MAX_W: f32 = 620.0;
const ROW_H: f32 = 52.0;
const FOOTER_H: f32 = 30.0;
const SEG_W: f32 = 300.0;
const SEG_H: f32 = 30.0;
const OPEN_W: f32 = 84.0;
const BTN_H: f32 = 28.0;

const CLOSE_LABELS: [&str; 2] = ["Ir a la bandeja", "Cerrar NovaDeck"];

/// Las filas, de arriba abajo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Autostart,
    Close,
    ApplyOnConnect,
    NotifyBattery,
    NotifyConnection,
    Folder,
}

const ROWS: [Row; 6] = [
    Row::Autostart,
    Row::Close,
    Row::ApplyOnConnect,
    Row::NotifyBattery,
    Row::NotifyConnection,
    Row::Folder,
];

impl Row {
    fn label(self) -> &'static str {
        match self {
            Row::Autostart => "Iniciar con Windows",
            Row::Close => "Al cerrar con la X",
            Row::ApplyOnConnect => "Aplicar el perfil al conectar",
            Row::NotifyBattery => "Avisar de batería baja",
            Row::NotifyConnection => "Avisar de conexión",
            Row::Folder => "Carpeta de configuración",
        }
    }

    /// Valor del interruptor, si la fila es un interruptor.
    fn toggle(self, a: &AppSettings) -> Option<bool> {
        match self {
            Row::Autostart => Some(a.autostart),
            Row::ApplyOnConnect => Some(a.apply_on_connect),
            Row::NotifyBattery => Some(a.notify_battery),
            Row::NotifyConnection => Some(a.notify_connection),
            Row::Close | Row::Folder => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Layout {
    card: Rect,
    title: Rect,
    rows: [Rect; ROWS.len()],
    footer: Rect,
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
        let bh = 2.0 * CARD_PAD + HEADER_H + 8.0 + ROWS.len() as f32 * ROW_H + FOOTER_H;
        // Centrado en los dos ejes, como el Ecualizador (arriba si no cabe).
        let card = Rect::new(
            avail.x + (avail.w - bw) / 2.0,
            avail.y + ((avail.h - bh) / 2.0).max(0.0),
            bw,
            bh,
        );
        let title = Rect::new(
            card.x + CARD_PAD,
            card.y + CARD_PAD,
            card.w - 2.0 * CARD_PAD,
            HEADER_H,
        );
        let top = title.bottom() + 8.0;
        let rows = std::array::from_fn(|i| {
            Rect::new(
                card.x + CARD_PAD,
                top + i as f32 * ROW_H,
                card.w - 2.0 * CARD_PAD,
                ROW_H,
            )
        });
        let footer = Rect::new(
            card.x + CARD_PAD,
            top + ROWS.len() as f32 * ROW_H,
            card.w - 2.0 * CARD_PAD,
            FOOTER_H,
        );
        Self {
            card,
            title,
            rows,
            footer,
        }
    }

    /// El control de la fila `i`, a la derecha.
    fn control(&self, i: usize) -> Rect {
        let r = self.rows[i];
        let (w, h) = match ROWS[i] {
            Row::Close => (SEG_W, SEG_H),
            Row::Folder => (OPEN_W, BTN_H),
            _ => (TOGGLE_W, TOGGLE_H),
        };
        Rect::new(r.right() - w, r.center_y() - h / 2.0, w, h)
    }

    fn row_at(&self, x: f32, y: f32) -> Option<usize> {
        self.rows.iter().position(|r| r.contains(x, y))
    }
}

pub struct Ajustes {
    state: MixState,
    layout: Layout,
    /// Fila con el foco del teclado.
    focus: usize,
    show_focus: bool,
    hover: Option<usize>,
    cmds: Vec<MixCmd>,
}

impl Ajustes {
    pub fn new(state: MixState) -> Self {
        Self {
            state,
            layout: Layout::new(MINIMUM.0, MINIMUM.1),
            focus: 0,
            show_focus: false,
            hover: None,
            cmds: Vec::new(),
        }
    }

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

    /// Aplica `cmd` en la copia local y lo pide.
    fn send(&mut self, cmd: AppCmd) {
        let a = &mut self.state.app;
        match cmd {
            AppCmd::Autostart(v) => a.autostart = v,
            AppCmd::ApplyOnConnect(v) => a.apply_on_connect = v,
            AppCmd::CloseToTray(v) => a.close_to_tray = v,
            AppCmd::NotifyBattery(v) => a.notify_battery = v,
            AppCmd::NotifyConnection(v) => a.notify_connection = v,
            AppCmd::OpenDataFolder => {}
        }
        self.cmds.push(MixCmd::App(cmd));
    }

    /// Clic o Espacio en la fila `i`: cambia el interruptor, alterna la X o abre la
    /// carpeta.
    fn activate(&mut self, i: usize) {
        let a = self.state.app;
        match ROWS[i] {
            Row::Autostart => self.send(AppCmd::Autostart(!a.autostart)),
            Row::ApplyOnConnect => self.send(AppCmd::ApplyOnConnect(!a.apply_on_connect)),
            Row::NotifyBattery => self.send(AppCmd::NotifyBattery(!a.notify_battery)),
            Row::NotifyConnection => self.send(AppCmd::NotifyConnection(!a.notify_connection)),
            Row::Close => self.send(AppCmd::CloseToTray(!a.close_to_tray)),
            Row::Folder => self.send(AppCmd::OpenDataFolder),
        }
    }

    fn set_close(&mut self, to_tray: bool) -> bool {
        if self.state.app.close_to_tray == to_tray {
            return false;
        }
        self.send(AppCmd::CloseToTray(to_tray));
        true
    }

    fn close_index(&self) -> usize {
        usize::from(!self.state.app.close_to_tray)
    }
}

impl View for Ajustes {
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
        let a = self.state.app;
        c.fill(l.card, 16.0, SURFACE);
        c.text("Ajustes", l.title, Font::Label, TEXT, Align::Left);
        for (i, (&r, row)) in l.rows.iter().zip(ROWS).enumerate() {
            if i > 0 {
                c.fill(Rect::new(r.x, r.y - 0.5, r.w, 1.0), 0.0, BORDER);
            }
            let ctrl = l.control(i);
            c.text(
                row.label(),
                Rect::new(r.x, r.y, ctrl.x - r.x - 12.0, r.h),
                Font::Body,
                TEXT,
                Align::Left,
            );
            let hover = self.hover == Some(i);
            match row {
                Row::Close => paint_segmented(
                    c,
                    ctrl,
                    &CLOSE_LABELS,
                    Some(self.close_index()),
                    true,
                    Font::Small,
                ),
                Row::Folder => {
                    c.fill(ctrl, 8.0, if hover { BORDER } else { RAISED });
                    c.text(
                        "Abrir",
                        ctrl,
                        Font::Small,
                        if hover { TEXT } else { TEXT_2 },
                        Align::Center,
                    );
                }
                _ => paint_toggle(c, ctrl, row.toggle(&a), true, hover),
            }
            if self.show_focus && self.focus == i {
                c.stroke(ctrl.inset(-3.0), 10.0, 2.0, ACCENT);
            }
        }
        c.text(
            concat!("NovaDeck ", env!("CARGO_PKG_VERSION")),
            l.footer,
            Font::Small,
            DIM,
            Align::Left,
        );
    }

    fn mouse_down(&mut self, x: f32, y: f32) -> bool {
        self.show_focus = false;
        let Some(i) = self.layout.row_at(x, y) else {
            return false;
        };
        self.focus = i;
        let ctrl = self.layout.control(i);
        match ROWS[i] {
            // La X: el segmento pulsado; fuera del selector no hace nada.
            Row::Close => {
                if ctrl.contains(x, y)
                    && let Some(seg) = segment_at(ctrl, CLOSE_LABELS.len(), x)
                {
                    self.set_close(seg == 0);
                }
            }
            Row::Folder if !ctrl.contains(x, y) => {}
            // Interruptores: toda la fila responde.
            _ => self.activate(i),
        }
        true
    }

    fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        let hover = self.layout.row_at(x, y);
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
        let n = ROWS.len();
        let done = match key {
            Key::Tab if shift => {
                self.focus = (self.focus + n - 1) % n;
                true
            }
            Key::Tab => {
                self.focus = (self.focus + 1) % n;
                true
            }
            Key::Up if self.focus > 0 => {
                self.focus -= 1;
                true
            }
            Key::Down if self.focus + 1 < n => {
                self.focus += 1;
                true
            }
            Key::Left if ROWS[self.focus] == Row::Close => self.set_close(true),
            Key::Right if ROWS[self.focus] == Row::Close => self.set_close(false),
            Key::Space | Key::Enter => {
                self.activate(self.focus);
                true
            }
            _ => false,
        };
        done || reveal
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mezcla::PREFERRED;

    fn seccion() -> Ajustes {
        let mut a = Ajustes::new(MixState::default());
        a.resize(PREFERRED.0, PREFERRED.1);
        a
    }

    fn clic(a: &mut Ajustes, x: f32, y: f32) -> Vec<MixCmd> {
        a.mouse_down(x, y);
        a.mouse_up(x, y);
        a.take_commands()
    }

    #[test]
    fn todo_cabe_a_cualquier_tamano() {
        for (w, h) in [MINIMUM, PREFERRED, (2560.0, 1380.0)] {
            let l = Layout::new(w, h);
            let area = SidebarLayout::new(w, h).content();
            assert!(area.contains(l.card.x, l.card.y), "{w}x{h}");
            assert!(area.contains(l.card.right() - 0.1, l.card.bottom() - 0.1));
            // Centrada en vertical: el mismo hueco arriba que abajo.
            let (top, bottom) = (l.card.y, h.max(MINIMUM.1) - l.card.bottom());
            assert!(
                (top - bottom).abs() < 1.0 || top <= 22.0,
                "{w}x{h}: {top} vs {bottom}"
            );
            for i in 0..ROWS.len() {
                let ctrl = l.control(i);
                assert!(l.rows[i].contains(ctrl.x, ctrl.y), "{w}x{h}");
                assert!(ctrl.x - l.rows[i].x > 180.0, "{w}x{h}: hueco para el texto");
            }
        }
    }

    #[test]
    fn los_interruptores_responden_en_toda_la_fila() {
        let mut a = seccion();
        let r = a.layout.rows[0];
        assert_eq!(
            clic(&mut a, r.x + 20.0, r.center_y()),
            [MixCmd::App(AppCmd::Autostart(true))]
        );
        assert!(a.state.app.autostart);
        let r = a.layout.rows[3];
        assert_eq!(
            clic(&mut a, r.center_x(), r.center_y()),
            [MixCmd::App(AppCmd::NotifyBattery(false))]
        );
    }

    #[test]
    fn la_x_se_elige_en_el_selector() {
        let mut a = seccion();
        let ctrl = a.layout.control(1);
        assert_eq!(
            clic(&mut a, ctrl.right() - 10.0, ctrl.center_y()),
            [MixCmd::App(AppCmd::CloseToTray(false))]
        );
        assert!(clic(&mut a, ctrl.right() - 10.0, ctrl.center_y()).is_empty());
        assert_eq!(
            clic(&mut a, ctrl.x + 10.0, ctrl.center_y()),
            [MixCmd::App(AppCmd::CloseToTray(true))]
        );
        // Fuera del selector, en el texto: nada.
        let r = a.layout.rows[1];
        assert!(clic(&mut a, r.x + 20.0, r.center_y()).is_empty());
    }

    #[test]
    fn abrir_la_carpeta_solo_con_el_boton() {
        let mut a = seccion();
        let r = a.layout.rows[5];
        assert!(clic(&mut a, r.x + 20.0, r.center_y()).is_empty());
        let b = a.layout.control(5);
        assert_eq!(
            clic(&mut a, b.center_x(), b.center_y()),
            [MixCmd::App(AppCmd::OpenDataFolder)]
        );
    }

    #[test]
    fn con_teclado() {
        let mut a = seccion();
        a.key(Key::Down, false); // la X
        a.key(Key::Right, false);
        assert_eq!(a.take_commands(), [MixCmd::App(AppCmd::CloseToTray(false))]);
        a.key(Key::Down, false);
        a.key(Key::Space, false);
        assert_eq!(
            a.take_commands(),
            [MixCmd::App(AppCmd::ApplyOnConnect(false))]
        );
        a.key(Key::Tab, true);
        a.key(Key::Tab, true);
        a.key(Key::Enter, false);
        assert_eq!(a.take_commands(), [MixCmd::App(AppCmd::Autostart(true))]);
    }
}
