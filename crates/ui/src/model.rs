//! Lo que comparten la pantalla Mezcla y el panel de la bandeja: el estado que se muestra,
//! las órdenes del usuario y la lógica de los controles (valores, foco, arrastre, teclado
//! y rueda). Cada vista pone su distribución y su dibujo encima.
//!
//! - Entra un [`MixState`] (lo que hay: DAC, perfil, apps).
//! - Sale lo que pidió el usuario como [`MixCmd`]. La vista aplica el cambio en su copia
//!   al momento (respuesta inmediata) y quien la usa lo ejecuta y le devuelve el estado.
//! - Mientras se arrastra un control, el estado que llega no lo pisa (el DAC puede
//!   devolver valores intermedios con retraso).

#![forbid(unsafe_code)]

use std::sync::Arc;

use mixer::{Channel, ChannelLevel};
use protocol::values::{ChatMix, EqPreset, HeadphoneVolume, MicVolume, StreamMix};
use protocol::{HeadsetStatus, Setting};

use crate::Key;
pub use crate::device::{DeviceSettings, Firmware};
use crate::geom::Pixels;
use crate::icon::{self, Icon};
use crate::theme::{AUX, CHAT, Color, GAME, MEDIA};
use crate::widgets::{CROSSFADER_MAX, chatmix_index, crossfader_key, fader_key, fader_wheel};

/// Estado de la conexión con la base.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DacLink {
    /// Sin base (desenchufada o aún no encontrada).
    Searching,
    Connected,
}

/// Una app en una tira: su ejecutable (lo que identifica la regla), nombre legible y su
/// icono (si el ejecutable tiene).
#[derive(Clone, Debug)]
pub struct AppChip {
    pub exe: String,
    pub name: String,
    pub icon: Option<Arc<Pixels>>,
}

impl AppChip {
    /// Sin icono y con el nombre también como exe (para pruebas): se dibuja la inicial.
    pub fn named(name: impl Into<String>) -> Self {
        let name = name.into();
        Self {
            exe: name.clone(),
            name,
            icon: None,
        }
    }
}

/// Iguales si tienen el mismo exe, el mismo nombre y el mismo icono (la misma imagen
/// compartida, sin comparar píxeles).
impl PartialEq for AppChip {
    fn eq(&self, other: &Self) -> bool {
        self.exe == other.exe
            && self.name == other.name
            && match (&self.icon, &other.icon) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
    }
}

/// Lo que muestran las vistas.
#[derive(Clone, Debug, PartialEq)]
pub struct MixState {
    pub dac: DacLink,
    /// Volumen de los auriculares (la rueda del DAC). `None` sin base.
    pub master: Option<HeadphoneVolume>,
    /// General silenciado desde NovaDeck (el DAC está al mínimo).
    pub master_muted: bool,
    /// Último ChatMix conocido.
    pub chatmix: ChatMix,
    /// En el orden de [`Channel::ALL`].
    pub channels: [ChannelLevel; 4],
    /// Apps que suenan en cada canal, en el orden de [`Channel::ALL`].
    pub apps: [Vec<AppChip>; 4],
    pub mic_volume: MicVolume,
    /// Botón de mute del headset. `None` = desconocido.
    pub mic_muted: Option<bool>,
    pub stream_mix: StreamMix,
    pub headset: Option<HeadsetStatus>,
    /// Perfil activo.
    pub profile: String,
    /// Todos los perfiles, en su orden.
    pub profiles: Vec<String>,
    pub eq_preset: EqPreset,
    /// Ajustes del aparato (sección Auriculares). `None` sin base.
    pub device: Option<DeviceSettings>,
    pub firmware: Firmware,
    /// Opciones de la app (sección Ajustes).
    pub app: AppSettings,
}

/// Opciones de la app que muestra la sección Ajustes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppSettings {
    pub autostart: bool,
    pub apply_on_connect: bool,
    pub close_to_tray: bool,
    pub notify_battery: bool,
    pub notify_connection: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            autostart: false,
            apply_on_connect: true,
            close_to_tray: true,
            notify_battery: true,
            notify_connection: true,
        }
    }
}

/// Cambio pedido en la sección Ajustes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppCmd {
    Autostart(bool),
    ApplyOnConnect(bool),
    CloseToTray(bool),
    NotifyBattery(bool),
    NotifyConnection(bool),
    /// Abrir la carpeta de configuración en el Explorador.
    OpenDataFolder,
}

impl Default for MixState {
    fn default() -> Self {
        Self {
            dac: DacLink::Searching,
            master: None,
            master_muted: false,
            chatmix: ChatMix::CENTER,
            channels: [ChannelLevel::default(); 4],
            apps: Default::default(),
            mic_volume: MicVolume::clamped(10),
            mic_muted: None,
            stream_mix: StreamMix::new(100, 100, 100),
            headset: None,
            profile: String::new(),
            profiles: Vec::new(),
            eq_preset: EqPreset::clamped(0),
            device: None,
            firmware: Firmware::default(),
            app: AppSettings::default(),
        }
    }
}

/// Lo que pidió el usuario.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MixCmd {
    Master(HeadphoneVolume),
    /// Silenciar el general (el DAC no tiene comando: se manda el mínimo y se recuerda
    /// el volumen para devolverlo).
    MasterMute(bool),
    Level(Channel, u8),
    Mute(Channel, bool),
    ChatMix(ChatMix),
    Mic(MicVolume),
    /// Abrir la ventana principal (botón del panel).
    OpenMain,
    /// Llevar la app `exe` a `channel` (D18).
    Assign {
        exe: String,
        channel: Channel,
    },
    /// Botón "+" de `channel`: pedir la lista de apps abiertas (la vista la muestra con
    /// `Mezcla::open_picker`).
    PickExe(Channel),
    /// En esa lista se eligió `exe` para `channel`.
    PickedApp {
        exe: String,
        channel: Channel,
    },
    /// En esa lista se pidió buscar el `.exe` a mano (diálogo de archivos).
    BrowseExe(Channel),
    /// Cambiar un ajuste del aparato (sección Auriculares).
    Device(Setting),
    /// Se abrió otra sección de la ventana (para recordarla).
    ShowSection(&'static str),
    /// Cargar el perfil: pasa a ser el activo y se aplica al DAC y a la mezcla.
    LoadProfile(String),
    /// Guardar lo actual como un perfil nuevo con ese nombre, que pasa a ser el activo.
    SaveProfile(String),
    RenameProfile {
        old: String,
        new: String,
    },
    /// Borrar el perfil. Si era el activo, se carga el primero que quede.
    DeleteProfile(String),
    /// Sección Ajustes.
    App(AppCmd),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Control {
    Master,
    /// Botón de silencio del general (Mezcla).
    MasterMute,
    Fader(usize),
    Mute(usize),
    Crossfader,
    Mic,
    /// Botón "Abrir NovaDeck" del panel.
    OpenMain,
    /// Las apps del canal `i` (Mezcla): ←/→ mueven la marcada de canal, ↑/↓ cambian
    /// cuál está marcada.
    Apps(usize),
    /// Botón "+" del canal `i` (Mezcla): meter un `.exe` aunque no suene.
    AddApp(usize),
}

impl Control {
    /// Necesita la base para hacer algo.
    pub(crate) fn needs_dac(self) -> bool {
        matches!(
            self,
            Self::Master | Self::MasterMute | Self::Crossfader | Self::Mic
        )
    }
}

/// Escalones del volumen de auriculares (raw 0 = el más alto, doc 02 §5.2).
pub(crate) const MASTER_STEPS: u8 = 56;
/// Segmentos del medidor del volumen general (2 escalones cada uno).
pub(crate) const METER_SEGMENTS: u8 = 28;

pub(crate) fn loudness(v: HeadphoneVolume) -> u8 {
    MASTER_STEPS - v.get()
}

pub(crate) fn from_loudness(steps: u8) -> HeadphoneVolume {
    HeadphoneVolume::clamped(MASTER_STEPS - steps.min(MASTER_STEPS))
}

/// Segmentos encendidos del medidor del general (0 sin base).
pub(crate) fn meter_lit(state: &MixState) -> u8 {
    state
        .master
        .filter(|_| state.dac == DacLink::Connected)
        .map_or(0, |v| loudness(v).div_ceil(2))
}

pub(crate) fn channel_color(c: Channel) -> Color {
    match c {
        Channel::Game => GAME,
        Channel::Chat => CHAT,
        Channel::Media => MEDIA,
        Channel::Aux => AUX,
    }
}

pub(crate) fn channel_icon(c: Channel) -> &'static Icon {
    match c {
        Channel::Game => &icon::GAMEPAD,
        Channel::Chat => &icon::CHAT,
        Channel::Media => &icon::MUSIC,
        Channel::Aux => &icon::PLUG,
    }
}

pub fn channel_name(c: Channel) -> &'static str {
    match c {
        Channel::Game => "Game",
        Channel::Chat => "Chat",
        Channel::Media => "Media",
        Channel::Aux => "Aux",
    }
}

/// Estado y lógica de los controles, sin distribución ni dibujo.
pub(crate) struct Model {
    pub state: MixState,
    pub focus: Control,
    pub drag: Option<Control>,
    pub hover: Option<Control>,
    /// El anillo de foco solo se ve al usar el teclado (como `:focus-visible`).
    pub show_focus: bool,
    /// Exe de la app marcada (Mezcla), tal cual viene en [`AppChip::exe`].
    pub selected: Option<String>,
    cmds: Vec<MixCmd>,
}

impl Model {
    pub fn new(state: MixState) -> Self {
        Self {
            state,
            focus: Control::Fader(0),
            drag: None,
            hover: None,
            show_focus: false,
            selected: None,
            cmds: Vec::new(),
        }
    }

    /// Estado nuevo desde fuera. Devuelve si cambia lo que se ve. El control que se está
    /// arrastrando conserva su valor local.
    pub fn set_state(&mut self, mut new: MixState) -> bool {
        match self.drag {
            Some(Control::Master) => new.master = self.state.master.or(new.master),
            Some(Control::Fader(i)) => new.channels[i].level = self.state.channels[i].level,
            Some(Control::Crossfader) => new.chatmix = self.state.chatmix,
            Some(Control::Mic) => new.mic_volume = self.state.mic_volume,
            _ => {}
        }
        if new == self.state {
            return false;
        }
        self.state = new;
        self.follow_selected();
        if !self.enabled(self.focus) {
            self.focus = Control::Fader(0);
        }
        true
    }

    /// Orden de la vista que no pasa por un control (listas emergentes).
    pub fn push(&mut self, cmd: MixCmd) {
        self.cmds.push(cmd);
    }

    pub fn take_commands(&mut self) -> Vec<MixCmd> {
        std::mem::take(&mut self.cmds)
    }

    pub fn connected(&self) -> bool {
        self.state.dac == DacLink::Connected
    }

    pub fn enabled(&self, c: Control) -> bool {
        if let Control::Apps(i) = c {
            return !self.state.apps[i].is_empty();
        }
        !c.needs_dac()
            || (self.connected()
                && (!matches!(c, Control::Master | Control::MasterMute)
                    || self.state.master.is_some()))
    }

    // Apps marcadas y movidas de canal.

    /// Canal y posición de la app `exe` en el estado.
    pub fn find_app(&self, exe: &str) -> Option<(usize, usize)> {
        self.state.apps.iter().enumerate().find_map(|(i, list)| {
            list.iter()
                .position(|a| a.exe.eq_ignore_ascii_case(exe))
                .map(|k| (i, k))
        })
    }

    /// Marca la app `exe` y pone el foco en las apps de su canal.
    pub fn select(&mut self, exe: &str) {
        if let Some((i, _)) = self.find_app(exe) {
            self.selected = Some(exe.to_string());
            self.focus = Control::Apps(i);
        }
    }

    /// Tras un estado nuevo, la marcada sigue a su app (puede haber cambiado de canal); si
    /// ya no suena, se desmarca y el foco vuelve al fader de su canal.
    fn follow_selected(&mut self) {
        let Some(exe) = &self.selected else { return };
        match (self.find_app(exe), self.focus) {
            (Some((i, _)), Control::Apps(_)) => self.focus = Control::Apps(i),
            (Some(_), _) => {}
            (None, focus) => {
                self.selected = None;
                if let Control::Apps(i) = focus {
                    self.focus = Control::Fader(i);
                }
            }
        }
    }

    /// Mueve la app marcada del canal `from` al `to`: cambia la copia local, manda la
    /// orden y la deja marcada en su nueva tira.
    pub fn move_selected(&mut self, from: usize, to: usize) -> bool {
        let Some(exe) = self.selected.clone() else {
            return false;
        };
        if from == to || to >= Channel::ALL.len() {
            return false;
        }
        let Some(k) = self.state.apps[from]
            .iter()
            .position(|a| a.exe.eq_ignore_ascii_case(&exe))
        else {
            return false;
        };
        let chip = self.state.apps[from].remove(k);
        let list = &mut self.state.apps[to];
        list.push(chip);
        list.sort_by_key(|a| a.name.to_lowercase());
        self.cmds.push(MixCmd::Assign {
            exe,
            channel: Channel::ALL[to],
        });
        self.focus = Control::Apps(to);
        true
    }

    /// La app marcada está en el canal `i` pero fuera de las `visible` primeras (no cabe
    /// en su tira).
    pub fn selected_hidden(&self, i: usize, visible: usize) -> bool {
        self.selected.as_deref().is_some_and(|exe| {
            self.state.apps[i]
                .iter()
                .position(|a| a.exe.eq_ignore_ascii_case(exe))
                .is_some_and(|k| k >= visible)
        })
    }

    /// ↑/↓ en las apps del canal `i`: marca la anterior o la siguiente (sin salir).
    fn step_selected(&mut self, i: usize, back: bool) -> bool {
        let list = &self.state.apps[i];
        let cur = self
            .selected
            .as_deref()
            .and_then(|exe| list.iter().position(|a| a.exe.eq_ignore_ascii_case(exe)));
        let next = match (cur, back) {
            (None, _) => 0,
            (Some(k), true) => k.saturating_sub(1),
            (Some(k), false) => (k + 1).min(list.len().saturating_sub(1)),
        };
        let Some(app) = list.get(next) else {
            return false;
        };
        let changed = cur != Some(next);
        self.selected = Some(app.exe.clone());
        changed
    }

    // Cambios de valor: se aplican en la copia local y se encola la orden.

    pub fn set_master(&mut self, steps: u8) -> bool {
        let Some(cur) = self.state.master else {
            return false;
        };
        let v = from_loudness(steps);
        if v == cur {
            return false;
        }
        self.state.master = Some(v);
        self.cmds.push(MixCmd::Master(v));
        true
    }

    pub fn set_level(&mut self, i: usize, level: u8) -> bool {
        let c = &mut self.state.channels[i];
        if c.level == level {
            return false;
        }
        c.level = level;
        self.cmds.push(MixCmd::Level(Channel::ALL[i], level));
        true
    }

    pub fn toggle_mute(&mut self, i: usize) -> bool {
        let c = &mut self.state.channels[i];
        c.muted = !c.muted;
        self.cmds.push(MixCmd::Mute(Channel::ALL[i], c.muted));
        true
    }

    /// Posición 0–24 del crossfader (0 = todo Game, a la izquierda).
    pub fn pos(&self) -> u8 {
        self.state.chatmix.index()
    }

    pub fn set_pos(&mut self, pos: u8) -> bool {
        let Some(m) = ChatMix::from_index(chatmix_index(pos)) else {
            return false;
        };
        if m == self.state.chatmix {
            return false;
        }
        self.state.chatmix = m;
        self.cmds.push(MixCmd::ChatMix(m));
        true
    }

    pub fn set_mic(&mut self, v: u8) -> bool {
        let v = MicVolume::clamped(v);
        if v == self.state.mic_volume {
            return false;
        }
        self.state.mic_volume = v;
        self.cmds.push(MixCmd::Mic(v));
        true
    }

    /// Clic en un botón (silencio o abrir). Devuelve si era un botón.
    pub fn press(&mut self, c: Control) -> bool {
        match c {
            Control::Mute(i) => self.toggle_mute(i),
            Control::MasterMute => {
                let muted = !self.state.master_muted;
                self.state.master_muted = muted;
                self.cmds.push(MixCmd::MasterMute(muted));
                true
            }
            Control::OpenMain => {
                self.cmds.push(MixCmd::OpenMain);
                true
            }
            Control::AddApp(i) => {
                self.cmds.push(MixCmd::PickExe(Channel::ALL[i]));
                true
            }
            _ => false,
        }
    }

    /// Siguiente control habilitado en `order`.
    pub fn tab(&mut self, order: &[Control], back: bool) {
        let n = order.len();
        let mut i = order.iter().position(|&c| c == self.focus).unwrap_or(0);
        for _ in 0..n {
            i = if back { (i + n - 1) % n } else { (i + 1) % n };
            if self.enabled(order[i]) {
                self.focus = order[i];
                // Entrar en las apps de un canal marca la primera; salir desmarca.
                self.selected = match self.focus {
                    Control::Apps(c) => self.state.apps[c].first().map(|a| a.exe.clone()),
                    _ => None,
                };
                return;
            }
        }
    }

    /// Tecla sobre el control `c`.
    pub fn key_on(&mut self, c: Control, key: Key, shift: bool) -> bool {
        match c {
            Control::Master => {
                let Some(v) = self.state.master else {
                    return false;
                };
                let cur = loudness(v);
                let step = if shift { 5 } else { 1 };
                let next = match key {
                    Key::Up | Key::Right => cur.saturating_add(step),
                    Key::Down | Key::Left => cur.saturating_sub(step),
                    Key::PageUp => cur.saturating_add(5),
                    Key::PageDown => cur.saturating_sub(5),
                    Key::Home => MASTER_STEPS,
                    Key::End => 0,
                    _ => return false,
                };
                self.set_master(next.min(MASTER_STEPS))
            }
            Control::Fader(i) => fader_key(self.state.channels[i].level, key, shift)
                .is_some_and(|v| self.set_level(i, v)),
            Control::Mute(_) | Control::MasterMute | Control::OpenMain | Control::AddApp(_) => {
                matches!(key, Key::Space | Key::Enter) && self.press(c)
            }
            Control::Crossfader => crossfader_key(self.pos(), key).is_some_and(|p| self.set_pos(p)),
            Control::Apps(i) => match key {
                Key::Left => i > 0 && self.move_selected(i, i - 1),
                Key::Right => self.move_selected(i, i + 1),
                Key::Up => self.step_selected(i, true),
                Key::Down => self.step_selected(i, false),
                Key::Escape => self.selected.take().is_some(),
                _ => false,
            },
            Control::Mic => {
                let cur = self.state.mic_volume.get();
                let next = match key {
                    Key::Up | Key::Right | Key::PageUp => cur + 1,
                    Key::Down | Key::Left | Key::PageDown => cur.saturating_sub(1),
                    Key::Home => 10,
                    Key::End => 1,
                    _ => return false,
                };
                self.set_mic(next.clamp(1, 10))
            }
        }
    }

    /// Rueda del ratón sobre el control `c`.
    pub fn wheel_on(&mut self, c: Control, notches: i32) -> bool {
        match c {
            Control::Master => {
                let Some(v) = self.state.master else {
                    return false;
                };
                let next = (i32::from(loudness(v)) + notches).clamp(0, i32::from(MASTER_STEPS));
                self.set_master(next as u8)
            }
            Control::Fader(i) => {
                self.set_level(i, fader_wheel(self.state.channels[i].level, notches))
            }
            // Rueda arriba = hacia la derecha (Chat), como girar a la derecha.
            Control::Crossfader => {
                let p = (i32::from(self.pos()) + notches).clamp(0, i32::from(CROSSFADER_MAX));
                self.set_pos(p as u8)
            }
            Control::Mic => {
                let v = (i32::from(self.state.mic_volume.get()) + notches).clamp(1, 10);
                self.set_mic(v as u8)
            }
            Control::Mute(_)
            | Control::MasterMute
            | Control::OpenMain
            | Control::Apps(_)
            | Control::AddApp(_) => false,
        }
    }

    /// Tecla en la vista: Tab mueve el foco por `order`; el resto va al control con foco.
    /// La primera tecla además muestra el anillo de foco.
    pub fn key(&mut self, order: &[Control], key: Key, shift: bool) -> bool {
        let reveal = !self.show_focus;
        self.show_focus = true;
        if key == Key::Tab {
            self.tab(order, shift);
            return true;
        }
        if !self.enabled(self.focus) {
            return reveal;
        }
        self.key_on(self.focus, key, shift) || reveal
    }
}
