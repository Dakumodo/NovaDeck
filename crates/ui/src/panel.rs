//! Panel rápido de la bandeja (etapa 1b, maqueta "Bandeja"): perfil y batería, general,
//! los cuatro canales con silencio, ChatMix (Game a la izquierda, D17) y "Abrir NovaDeck".
//!
//! Tamaño fijo. La lógica de los controles es la de [`crate::model`], la misma que la de
//! la pantalla Mezcla: las órdenes son las mismas [`MixCmd`].

#![forbid(unsafe_code)]

use mixer::Channel;

use protocol::Setting;
use protocol::values::{EQ_PRESET_NAMES, EqPreset};

use crate::controls::{Menu, MenuKey};
use crate::geom::Rect;
use crate::icon::{self, Icon};
use crate::model::{
    Control, DacLink, MASTER_STEPS, METER_SEGMENTS, MixCmd, MixState, Model, channel_color,
    channel_icon, channel_name, meter_lit,
};
use crate::theme::{
    ACCENT, CHAT, Color, DETENT, DIM, GAME, MUTED, ON_ACCENT, PANEL, PANEL_BORDER, PANEL_CARD,
    PANEL_TRACK, TEXT, TEXT_2, TEXT_3, THUMB, soft,
};
use crate::widgets::{CROSSFADER_MAX, crossfader_pos_at, crossfader_x};
use crate::{Align, Canvas, Font, Key, View};

pub const SIZE: (f32, f32) = (380.0, 530.0);
const PAD: f32 = 18.0;
const ROW_H: f32 = 30.0;
const ROW_GAP: f32 = 14.0;

/// Orden de Tab del panel.
const ORDER: [Control; 12] = [
    Control::Master,
    Control::MasterMute,
    Control::Fader(0),
    Control::Mute(0),
    Control::Fader(1),
    Control::Mute(1),
    Control::Fader(2),
    Control::Mute(2),
    Control::Fader(3),
    Control::Mute(3),
    Control::Crossfader,
    Control::OpenMain,
];

fn inner_w() -> f32 {
    SIZE.0 - 2.0 * PAD
}

fn general_card() -> Rect {
    Rect::new(PAD, 68.0, inner_w(), 68.0)
}

fn meter() -> Rect {
    let c = general_card();
    Rect::new(c.x + 14.0, c.y + 44.0, c.w - 28.0, 8.0)
}

/// Silencio del general: arriba a la derecha de su tarjeta (el "X %" va a su izquierda).
fn master_mute_button() -> Rect {
    let c = general_card();
    Rect::new(c.right() - 14.0 - 30.0, c.y + 8.0, 30.0, 30.0)
}

fn channels_card() -> Rect {
    Rect::new(PAD, 150.0, inner_w(), 4.0 * ROW_H + 3.0 * ROW_GAP + 28.0)
}

fn row(i: usize) -> Rect {
    let c = channels_card();
    Rect::new(
        c.x + 14.0,
        c.y + 14.0 + i as f32 * (ROW_H + ROW_GAP),
        c.w - 28.0,
        ROW_H,
    )
}

fn mute_button(i: usize) -> Rect {
    let r = row(i);
    Rect::new(r.right() - 30.0, r.y, 30.0, 30.0)
}

fn value_rect(i: usize) -> Rect {
    let m = mute_button(i);
    Rect::new(m.x - 8.0 - 36.0, m.y, 36.0, ROW_H)
}

fn slider(i: usize) -> Rect {
    let r = row(i);
    let x = r.x + 24.0 + 10.0 + 54.0 + 8.0;
    Rect::new(x, r.center_y() - 3.0, value_rect(i).x - 10.0 - x, 6.0)
}

fn slider_hit(i: usize) -> Rect {
    let s = slider(i);
    Rect::new(s.x - 9.0, s.y - 10.0, s.w + 18.0, s.h + 20.0)
}

fn chatmix_card() -> Rect {
    Rect::new(PAD, 354.0, inner_w(), 96.0)
}

fn cross_track() -> Rect {
    let c = chatmix_card();
    Rect::new(c.x + 18.0, c.y + 47.0, c.w - 36.0, 6.0)
}

fn cross_hit() -> Rect {
    let t = cross_track();
    Rect::new(t.x - 12.0, t.y - 14.0, t.w + 24.0, t.h + 28.0)
}

fn open_button() -> Rect {
    Rect::new(PAD, 470.0, inner_w(), 42.0)
}

fn hit(x: f32, y: f32) -> Option<Control> {
    if master_mute_button().contains(x, y) {
        return Some(Control::MasterMute);
    }
    if meter().inset(-8.0).contains(x, y) {
        return Some(Control::Master);
    }
    for i in 0..4 {
        if mute_button(i).contains(x, y) {
            return Some(Control::Mute(i));
        }
        if slider_hit(i).contains(x, y) {
            return Some(Control::Fader(i));
        }
    }
    if cross_hit().contains(x, y) {
        return Some(Control::Crossfader);
    }
    if open_button().contains(x, y) {
        return Some(Control::OpenMain);
    }
    None
}

fn wheel_target(x: f32, y: f32) -> Option<Control> {
    if general_card().contains(x, y) {
        return Some(Control::Master);
    }
    if let Some(i) = (0..4).find(|&i| {
        let r = row(i);
        Rect::new(r.x, r.y - ROW_GAP / 2.0, r.w, r.h + ROW_GAP).contains(x, y)
    }) {
        return Some(Control::Fader(i));
    }
    chatmix_card().contains(x, y).then_some(Control::Crossfader)
}

fn focus_rect(c: Control) -> (Rect, f32) {
    match c {
        Control::Master => (meter().inset(-6.0), 6.0),
        Control::Fader(i) => (slider_hit(i), 12.0),
        Control::Mute(i) => (mute_button(i).inset(-3.0), 18.0),
        Control::MasterMute => (master_mute_button().inset(-3.0), 18.0),
        Control::Crossfader => (cross_hit(), 12.0),
        Control::OpenMain => (open_button().inset(-3.0), 24.0),
        Control::Mic | Control::Apps(_) | Control::AddApp(_) => {
            (Rect::new(0.0, 0.0, 0.0, 0.0), 0.0)
        }
    }
}

/// Botón redondo de silencio con solo el altavoz (canales y general).
fn mute_icon_button(c: &Canvas<'_>, b: Rect, muted: bool, hover: bool) {
    let (bg, border, fg) = if muted {
        (
            Color::hex(0xFF7A6E).with_alpha(if hover { 0.22 } else { 0.14 }),
            Color::hex(0xFF7A6E).with_alpha(0.35),
            MUTED,
        )
    } else {
        (
            if hover {
                PANEL_BORDER
            } else {
                Color::hex(0x20242B)
            },
            Color::hex(0x2B3038),
            if hover { TEXT } else { TEXT_2 },
        )
    };
    c.fill(b, 15.0, bg);
    c.stroke(b, 15.0, 1.0, border);
    let speaker: &Icon = if muted {
        &icon::SPEAKER_OFF
    } else {
        &icon::SPEAKER_BODY
    };
    c.icon(
        speaker,
        Rect::centered(b.center_x(), b.center_y(), 14.0, 14.0),
        fg,
    );
}

/// Fracción 0–1 de `x` sobre la pista `t`.
fn along(t: Rect, x: f32) -> f32 {
    ((x - t.x) / t.w).clamp(0.0, 1.0)
}

/// Píldoras de la cabecera: se pulsan para cambiar de perfil o de ecualización.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pill {
    Profile = 0,
    Eq = 1,
}

/// Ancho mínimo de la lista del EQ (los nombres de los presets son largos).
const EQ_MENU_W: f32 = 230.0;

pub struct Panel {
    model: Model,
    /// Píldoras de perfil y EQ tal como se dibujaron (dependen del ancho del texto).
    pills: [Option<Rect>; 2],
    pill_hover: Option<Pill>,
    /// Lista abierta desde una píldora.
    menu: Option<(Pill, Menu)>,
}

impl Panel {
    pub fn new(state: MixState) -> Self {
        Self {
            model: Model::new(state),
            pills: [None; 2],
            pill_hover: None,
            menu: None,
        }
    }

    fn window() -> Rect {
        Rect::new(0.0, 0.0, SIZE.0, SIZE.1)
    }

    /// Píldora bajo `(x, y)` que se puede pulsar (la del EQ solo con la base).
    fn pill_at(&self, x: f32, y: f32) -> Option<Pill> {
        [Pill::Profile, Pill::Eq].into_iter().find(|&p| {
            self.pills[p as usize].is_some_and(|r| r.contains(x, y))
                && (p == Pill::Profile || self.model.connected())
        })
    }

    /// Opción actual de la lista de la píldora `p`.
    fn current(&self, p: Pill) -> Option<usize> {
        let s = &self.model.state;
        match p {
            Pill::Profile => s.profiles.iter().position(|n| *n == s.profile),
            Pill::Eq => Some(usize::from(s.eq_preset.get())),
        }
    }

    fn open_menu(&mut self, p: Pill) {
        let Some(mut anchor) = self.pills[p as usize] else {
            return;
        };
        let options: Vec<String> = match p {
            Pill::Profile => self.model.state.profiles.clone(),
            Pill::Eq => {
                anchor.w = anchor.w.max(EQ_MENU_W);
                EQ_PRESET_NAMES.iter().map(|n| n.to_string()).collect()
            }
        };
        if options.is_empty() {
            return;
        }
        let sel = self.current(p).unwrap_or(0);
        self.menu = Some((p, Menu::new(options, sel, anchor)));
    }

    /// Elige la opción `i` de la lista abierta (si no es la actual) y la cierra.
    fn choose(&mut self, i: usize) {
        let Some((p, menu)) = self.menu.take() else {
            return;
        };
        if i >= menu.options.len() || self.current(p) == Some(i) {
            return;
        }
        self.model.push(match p {
            Pill::Profile => MixCmd::LoadProfile(menu.options[i].clone()),
            Pill::Eq => MixCmd::Device(Setting::EqPreset(EqPreset::clamped(i as u8))),
        });
    }

    pub fn state(&self) -> &MixState {
        &self.model.state
    }

    pub fn set_state(&mut self, new: MixState) -> bool {
        self.model.set_state(new)
    }

    pub fn take_commands(&mut self) -> Vec<MixCmd> {
        self.model.take_commands()
    }

    /// Al abrirse: sin foco visible ni resaltados viejos.
    pub fn reset(&mut self) {
        self.model.show_focus = false;
        self.model.hover = None;
        self.model.drag = None;
        self.model.focus = Control::Fader(0);
        self.menu = None;
        self.pill_hover = None;
    }

    fn pointer(&mut self, c: Control, x: f32) -> bool {
        let m = &mut self.model;
        match c {
            Control::Master => {
                m.set_master((along(meter(), x) * f32::from(MASTER_STEPS)).round() as u8)
            }
            Control::Fader(i) => m.set_level(i, (along(slider(i), x) * 100.0).round() as u8),
            Control::Crossfader => m.set_pos(crossfader_pos_at(cross_track(), x)),
            _ => false,
        }
    }
}

impl View for Panel {
    fn title(&self) -> &str {
        "NovaDeck"
    }

    fn size(&self) -> (f32, f32) {
        SIZE
    }

    fn paint(&mut self, c: &Canvas<'_>, _w: f32, _h: f32) {
        c.clear(PANEL);
        self.pills = self.paint_header(c);
        self.paint_general(c);
        for i in 0..4 {
            self.paint_row(c, i);
        }
        self.paint_chatmix(c);

        let b = open_button();
        let hover = self.model.hover == Some(Control::OpenMain);
        c.fill(
            b,
            21.0,
            if hover {
                ACCENT.with_alpha(0.85)
            } else {
                ACCENT
            },
        );
        c.text("Abrir NovaDeck", b, Font::Label, ON_ACCENT, Align::Center);

        let m = &self.model;
        if m.show_focus && m.enabled(m.focus) {
            let (r, radius) = focus_rect(m.focus);
            c.stroke(r, radius, 2.0, ACCENT);
        }
        if let Some((p, menu)) = &self.menu {
            menu.paint(c, Self::window(), self.current(*p));
        }
    }

    fn mouse_down(&mut self, x: f32, y: f32) -> bool {
        // Lista abierta: dentro, elegir; fuera (o en la píldora), cerrar.
        if let Some((p, menu)) = &self.menu {
            let p = *p;
            if let Some(i) = menu.row_at(Self::window(), x, y) {
                self.choose(i);
                return true;
            }
            self.menu = None;
            if self.pill_at(x, y) == Some(p) {
                return true;
            }
        }
        if let Some(p) = self.pill_at(x, y) {
            self.open_menu(p);
            return true;
        }
        let Some(ctl) = hit(x, y).filter(|&c| self.model.enabled(c)) else {
            return false;
        };
        self.model.focus = ctl;
        self.model.show_focus = false;
        if !self.model.press(ctl) {
            self.model.drag = Some(ctl);
            self.pointer(ctl, x);
        }
        true
    }

    fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        if let Some((_, menu)) = &mut self.menu {
            return match menu.row_at(Self::window(), x, y) {
                Some(i) if menu.sel != i => {
                    menu.sel = i;
                    true
                }
                _ => false,
            };
        }
        if let Some(ctl) = self.model.drag {
            return self.pointer(ctl, x);
        }
        let pill = self.pill_at(x, y);
        let pill_changed = pill != self.pill_hover;
        self.pill_hover = pill;
        let hover = hit(x, y).filter(|&c| self.model.enabled(c));
        if hover == self.model.hover {
            return pill_changed;
        }
        self.model.hover = hover;
        true
    }

    fn mouse_up(&mut self, _x: f32, _y: f32) -> bool {
        self.model.drag = None;
        false
    }

    fn mouse_leave(&mut self) -> bool {
        let pill = self.pill_hover.take().is_some();
        self.model.hover.take().is_some() || pill
    }

    fn wheel(&mut self, x: f32, y: f32, notches: i32) -> bool {
        wheel_target(x, y)
            .filter(|&c| self.model.enabled(c))
            .is_some_and(|c| self.model.wheel_on(c, notches))
    }

    fn key(&mut self, key: Key, shift: bool) -> bool {
        if let Some((_, menu)) = &mut self.menu {
            match menu.key(key) {
                MenuKey::Chosen(i) => self.choose(i),
                MenuKey::Closed => self.menu = None,
                MenuKey::Moved => {}
                MenuKey::Ignored => return false,
            }
            return true;
        }
        self.model.key(&ORDER, key, shift)
    }
}

// --- Dibujo -------------------------------------------------------------------------

fn card(c: &Canvas<'_>, r: Rect) {
    c.fill(r, 14.0, PANEL_CARD);
}

impl Panel {
    fn status(&self) -> Option<&'static str> {
        let s = &self.model.state;
        match s.dac {
            DacLink::Searching => Some("Buscando la base…"),
            DacLink::Connected => match s.headset {
                Some(h) if h.connected => None,
                _ => Some("Auriculares apagados"),
            },
        }
    }

    /// Devuelve dónde quedaron las píldoras de perfil y EQ.
    fn paint_header(&self, c: &Canvas<'_>) -> [Option<Rect>; 2] {
        let open = self.menu.as_ref().map(|(p, _)| *p);
        let lit = |p: Pill| open == Some(p) || self.pill_hover == Some(p);
        let s = &self.model.state;
        let cy = 36.0;
        // Batería o estado, a la derecha.
        let right = SIZE.0 - PAD;
        let (text, color) = match (self.status(), s.headset) {
            (None, Some(h)) => (
                format!("{} %", h.headset_battery.percent()),
                if h.headset_battery.is_low() {
                    CHAT
                } else {
                    TEXT_2
                },
            ),
            (Some(st), _) => (st.to_string(), TEXT_3),
            _ => (String::new(), TEXT_3),
        };
        let tw = c.text_width(&text, Font::Small);
        c.text(
            &text,
            Rect::new(right - tw - 1.0, cy - 9.0, tw + 2.0, 18.0),
            Font::Small,
            color,
            Align::Right,
        );
        c.icon(
            &icon::HEADPHONES,
            Rect::centered(right - tw - 14.0, cy, 16.0, 16.0),
            color,
        );

        // EQ, a la izquierda de la batería (pulsable solo con la base).
        let connected = self.model.connected();
        let eq = s.eq_preset.name();
        let eq_right = right - tw - 30.0;
        let eq_w = (12.0 + 14.0 + 8.0 + c.text_width(eq, Font::Small) + 12.0).min(130.0);
        let eq_r = Rect::new(eq_right - eq_w, cy - 18.0, eq_w, 36.0);
        let eq_lit = connected && lit(Pill::Eq);
        c.fill(eq_r, 18.0, if eq_lit { PANEL_BORDER } else { PANEL_CARD });
        c.stroke(eq_r, 18.0, 1.0, PANEL_BORDER);
        let eq_fg = if connected { TEXT_2 } else { DIM };
        c.icon(
            &icon::EQUALIZER,
            Rect::centered(eq_r.x + 19.0, cy, 14.0, 14.0),
            eq_fg,
        );
        c.text(
            eq,
            Rect::new(eq_r.x + 33.0, eq_r.y, eq_r.w - 41.0, eq_r.h),
            Font::Small,
            eq_fg,
            Align::Left,
        );

        // Perfil, a la izquierda.
        let name = s.profile.as_str();
        if name.is_empty() {
            return [None, Some(eq_r)];
        }
        {
            let max_w = eq_r.x - 8.0 - PAD;
            let w = (5.0 + 26.0 + 8.0 + c.text_width(name, Font::Label) + 14.0).min(max_w);
            let r = Rect::new(PAD, cy - 18.0, w, 36.0);
            let lit = lit(Pill::Profile);
            c.fill(r, 18.0, if lit { PANEL_BORDER } else { PANEL_CARD });
            c.stroke(r, 18.0, 1.0, PANEL_BORDER);
            let avatar = Rect::centered(r.x + 18.0, cy, 26.0, 26.0);
            c.fill(avatar, 13.0, soft(ACCENT));
            let initial: String = name.chars().take(1).collect::<String>().to_uppercase();
            c.text(&initial, avatar, Font::SmallBold, ACCENT, Align::Center);
            c.text(
                name,
                Rect::new(r.x + 39.0, r.y, r.w - 45.0, r.h),
                Font::Label,
                TEXT,
                Align::Left,
            );
            [Some(r), Some(eq_r)]
        }
    }

    fn paint_general(&self, c: &Canvas<'_>) {
        let s = &self.model.state;
        let r = general_card();
        card(c, r);
        c.text(
            "General",
            Rect::new(r.x + 14.0, r.y + 12.0, 120.0, 20.0),
            Font::Label,
            TEXT,
            Align::Left,
        );
        let value = match s.master.filter(|_| self.model.connected()) {
            Some(v) => format!("{} %", v.percent()),
            None => "—".to_string(),
        };
        let b = master_mute_button();
        c.text(
            &value,
            Rect::new(b.x - 8.0 - 100.0, r.y + 10.0, 100.0, 24.0),
            Font::Brand,
            TEXT,
            Align::Right,
        );
        if self.model.enabled(Control::MasterMute) {
            let hover = self.model.hover == Some(Control::MasterMute);
            mute_icon_button(c, b, s.master_muted, hover);
        }

        let m = meter();
        let n = f32::from(METER_SEGMENTS);
        let seg_w = (m.w - (n - 1.0) * 2.0) / n;
        let on = meter_lit(s);
        let active = matches!(self.model.hover.or(self.model.drag), Some(Control::Master));
        for k in 0..METER_SEGMENTS {
            let x = m.x + f32::from(k) * (seg_w + 2.0);
            let color = match (k < on, active) {
                (true, true) => THUMB,
                (true, false) => TEXT,
                (false, _) => PANEL_TRACK,
            };
            c.fill(Rect::new(x, m.y, seg_w, m.h), 2.0, color);
        }
    }

    fn paint_row(&self, c: &Canvas<'_>, i: usize) {
        if i == 0 {
            card(c, channels_card());
        }
        let ch = Channel::ALL[i];
        let color = channel_color(ch);
        let level = self.model.state.channels[i];
        let r = row(i);
        let name_color = if level.muted { DIM } else { TEXT };

        let ib = Rect::new(r.x, r.center_y() - 12.0, 24.0, 24.0);
        c.fill(ib, 8.0, soft(color));
        c.icon(
            channel_icon(ch),
            Rect::centered(ib.center_x(), ib.center_y(), 14.0, 14.0),
            color,
        );
        c.text(
            channel_name(ch),
            Rect::new(r.x + 34.0, r.y, 54.0, r.h),
            Font::Label,
            name_color,
            Align::Left,
        );

        let t = slider(i);
        c.fill(t, 3.0, PANEL_TRACK);
        let fill_w = t.w * f32::from(level.level) / 100.0;
        if fill_w > 0.5 {
            let fill = if level.muted {
                Color::hex(0x4A505A)
            } else {
                color
            };
            c.fill(Rect::new(t.x, t.y, fill_w, t.h), 3.0, fill);
        }
        let thumb = Rect::centered(t.x + fill_w, t.center_y(), 18.0, 18.0);
        c.fill(
            thumb.inset(-1.0),
            10.0,
            Color::hex(0x000000).with_alpha(0.35),
        );
        c.fill(thumb, 9.0, THUMB);

        c.text(
            &format!("{} %", level.level),
            value_rect(i),
            Font::Small,
            name_color,
            Align::Right,
        );

        let hover = self.model.hover == Some(Control::Mute(i));
        mute_icon_button(c, mute_button(i), level.muted, hover);
    }

    fn paint_chatmix(&self, c: &Canvas<'_>) {
        let s = &self.model.state;
        let on = self.model.connected();
        let r = chatmix_card();
        card(c, r);
        c.text(
            "ChatMix",
            Rect::new(r.x + 14.0, r.y + 12.0, 120.0, 20.0),
            Font::Label,
            TEXT,
            Align::Left,
        );
        let detail = if on {
            format!("Game {} · Chat {}", s.chatmix.game(), s.chatmix.chat())
        } else {
            "sin la base".to_string()
        };
        c.text(
            &detail,
            Rect::new(r.right() - 174.0, r.y + 12.0, 160.0, 20.0),
            Font::Small,
            TEXT_2,
            Align::Right,
        );

        let t = cross_track();
        c.fill(t, 3.0, PANEL_TRACK);
        for p in 0..=CROSSFADER_MAX {
            let size = if p == 12 { 10.0 } else { 4.0 };
            let color = if p == 12 { TEXT_2 } else { DETENT };
            c.fill(
                Rect::centered(crossfader_x(t, p), t.center_y(), size, size),
                size / 2.0,
                color,
            );
        }
        let x = crossfader_x(t, self.model.pos());
        let thumb = Rect::centered(x, t.center_y(), 24.0, 22.0);
        if on {
            c.fill(
                thumb.inset(-1.0),
                12.0,
                Color::hex(0x000000).with_alpha(0.35),
            );
            c.fill(thumb, 11.0, THUMB);
            c.fill(Rect::centered(x, t.center_y(), 7.0, 7.0), 3.5, ACCENT);
        } else {
            c.stroke(thumb, 11.0, 1.0, DETENT);
        }
        // D17: Game a la izquierda.
        let labels = Rect::new(t.x, r.y + 64.0, t.w, 16.0);
        c.text("Game", labels, Font::Tiny, GAME, Align::Left);
        c.text("Chat", labels, Font::Tiny, CHAT, Align::Right);
    }
}

#[cfg(test)]
mod tests {
    use protocol::values::{ChatMix, HeadphoneVolume};

    use super::*;

    fn conectado() -> MixState {
        MixState {
            dac: DacLink::Connected,
            master: Some(HeadphoneVolume::clamped(28)),
            chatmix: ChatMix::CENTER,
            ..MixState::default()
        }
    }

    #[test]
    fn el_perfil_se_cambia_desde_su_pildora() {
        let mut st = conectado();
        st.profile = "Predeterminado".into();
        st.profiles = vec!["Predeterminado".into(), "Juego".into()];
        let mut p = Panel::new(st);
        p.pills = [
            Some(Rect::new(PAD, 18.0, 150.0, 36.0)),
            Some(Rect::new(180.0, 18.0, 110.0, 36.0)),
        ];
        let pill = p.pills[0].unwrap();
        assert!(p.mouse_down(pill.center_x(), pill.center_y()));
        let menu = &p.menu.as_ref().unwrap().1;
        assert_eq!(menu.sel, 0);
        // La lista cabe en el panel.
        let rows = menu.rows(Panel::window());
        assert!(rows.iter().all(|r| r.y >= 0.0 && r.bottom() <= SIZE.1));
        p.key(Key::Down, false);
        p.key(Key::Enter, false);
        assert_eq!(p.take_commands(), [MixCmd::LoadProfile("Juego".into())]);
        assert!(p.menu.is_none());
        // Al reabrir el panel no queda abierta.
        p.mouse_down(pill.center_x(), pill.center_y());
        p.reset();
        assert!(p.menu.is_none());
    }

    #[test]
    fn el_eq_se_cambia_desde_su_pildora_solo_con_la_base() {
        let mut p = Panel::new(conectado());
        p.pills = [None, Some(Rect::new(200.0, 18.0, 110.0, 36.0))];
        let pill = p.pills[1].unwrap();
        p.mouse_down(pill.center_x(), pill.center_y());
        let menu = &p.menu.as_ref().unwrap().1;
        assert_eq!(menu.options.len(), 19);
        // Lista ancha para los nombres largos, dentro del panel.
        let rows = menu.rows(Panel::window());
        assert!(rows[0].w >= EQ_MENU_W - 30.0);
        assert!(rows.iter().all(|r| r.x >= 0.0 && r.right() <= SIZE.0));
        assert!(rows.iter().all(|r| r.y >= 0.0 && r.bottom() <= SIZE.1));
        let fila = rows[2];
        p.mouse_down(fila.center_x(), fila.center_y());
        assert_eq!(
            p.take_commands(),
            [MixCmd::Device(Setting::EqPreset(EqPreset::clamped(2)))]
        );
        // Sin base no se abre.
        let mut st = conectado();
        st.dac = DacLink::Searching;
        let mut p = Panel::new(st);
        p.pills = [None, Some(pill)];
        p.mouse_down(pill.center_x(), pill.center_y());
        assert!(p.menu.is_none());
    }

    #[test]
    fn todo_cabe_en_el_panel() {
        let bloques = [
            general_card(),
            channels_card(),
            chatmix_card(),
            open_button(),
        ];
        for w in bloques.windows(2) {
            assert!(w[0].bottom() + 10.0 <= w[1].y, "{:?} pisa {:?}", w[0], w[1]);
        }
        assert!((open_button().bottom() + PAD - SIZE.1).abs() < 0.01);
        for i in 0..4 {
            assert!(row(i).bottom() <= channels_card().bottom() - 10.0);
            assert!(slider(i).w > 120.0);
            assert!(slider(i).right() < value_rect(i).x);
        }
    }

    #[test]
    fn sliders_horizontales_y_silencio() {
        let mut p = Panel::new(conectado());
        let t = slider(2);
        assert!(p.mouse_down(t.x + t.w / 2.0, t.center_y()));
        p.mouse_up(0.0, 0.0);
        assert_eq!(p.take_commands(), [MixCmd::Level(Channel::Media, 50)]);
        let b = mute_button(2);
        p.mouse_down(b.center_x(), b.center_y());
        assert_eq!(p.take_commands(), [MixCmd::Mute(Channel::Media, true)]);
    }

    #[test]
    fn general_por_escalones_y_chatmix_game_a_la_izquierda() {
        let mut p = Panel::new(conectado());
        let m = meter();
        p.mouse_down(m.right(), m.center_y());
        p.mouse_up(0.0, 0.0);
        assert_eq!(
            p.take_commands(),
            [MixCmd::Master(HeadphoneVolume::clamped(0))]
        );
        let t = cross_track();
        p.mouse_down(t.x, t.center_y());
        p.mouse_up(0.0, 0.0);
        let [MixCmd::ChatMix(c)] = p.take_commands()[..] else {
            panic!()
        };
        assert_eq!((c.game(), c.chat()), (100, 0));
    }

    #[test]
    fn abrir_desde_el_boton_o_el_teclado() {
        let mut p = Panel::new(MixState::default());
        let b = open_button();
        p.mouse_down(b.center_x(), b.center_y());
        assert_eq!(p.take_commands(), [MixCmd::OpenMain]);
        // Sin base, Tab salta general y ChatMix; Mayús+Tab desde el principio llega al botón.
        p.reset();
        p.key(Key::Tab, true);
        p.key(Key::Enter, false);
        assert_eq!(p.take_commands(), [MixCmd::OpenMain]);
    }

    #[test]
    fn el_general_del_panel_tiene_silencio() {
        let mut p = Panel::new(conectado());
        let b = master_mute_button();
        assert!(
            general_card().contains(b.x, b.y) && general_card().contains(b.right(), b.bottom())
        );
        assert!(b.bottom() < meter().y); // no pisa el medidor
        p.mouse_down(b.center_x(), b.center_y());
        assert_eq!(p.take_commands(), [MixCmd::MasterMute(true)]);
        p.model.focus = Control::Master;
        p.key(Key::Tab, false);
        assert_eq!(p.model.focus, Control::MasterMute);
        // Sin base no hace nada.
        let mut p = Panel::new(MixState::default());
        p.mouse_down(b.center_x(), b.center_y());
        assert!(p.take_commands().is_empty());
    }
}
