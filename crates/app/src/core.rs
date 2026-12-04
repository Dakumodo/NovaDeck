//! Lógica de la orquestación, sin hilos ni I/O: recibe avisos del DAC y decide qué
//! hacer ([`Action`]). `main` ejecuta las acciones.
//!
//! - Al conectar: el ChatMix del DAC pasa a la mezcla y el perfil se aplica al DAC
//!   (o, si `aplicar_perfil_al_conectar = no`, el perfil adopta lo que tiene el DAC).
//! - Cambios hechos en el aparato: el ChatMix mueve la mezcla de apps; micro, Stream Mix
//!   y EQ se guardan en el perfil activo. El master no se guarda nunca.
//! - Batería baja: un aviso por descarga, solo con el headset conectado.
//! - Órdenes de la pantalla ([`MixCmd`]): sliders y silencios mueven la mezcla y se
//!   guardan; general, ChatMix y micro se escriben en el DAC (solo con la base); mover
//!   una app de canal cambia las reglas, que van al hilo de audio y se guardan.
//! - Guarda lo que hay que mostrar del aparato ([`Link`], [`DacLive`]).

use device::DeviceEvent;
use mixer::{Channel, Mix, Rules};
use protocol::values::{ChatMix, HeadphoneVolume};
use protocol::{Event, HeadsetStatus, Setting, StateDump, SystemDump};
use store::{Config, Profile, ScreenSettings};
use ui::device::{device_setting, profile_setting, screen_setting};
use ui::mezcla::{AppCmd, DeviceSettings, Firmware, MixCmd};

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Escribir en el DAC.
    Dac(Setting),
    /// Nueva mezcla para las apps.
    Mix(Mix),
    /// Asignaciones nuevas para el hilo de audio.
    Rules(Rules),
    /// Releer el aparato (al encenderse los auriculares).
    Resync,
    /// Guardar la configuración (con retardo).
    Save,
    Log(String),
    /// Globo de aviso de la bandeja (D15).
    Notify {
        title: String,
        text: String,
        warning: bool,
    },
}

fn notify(title: &str, text: &str, warning: bool) -> Action {
    Action::Notify {
        title: title.into(),
        text: text.into(),
        warning,
    }
}

/// Estado de la conexión con la base.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Searching,
    Connected,
}

/// Lo que se sabe del aparato mientras está conectado (no se guarda).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DacLive {
    pub master: HeadphoneVolume,
    pub mic_muted: bool,
    pub headset: HeadsetStatus,
    /// Ajustes del aparato (sección Auriculares); la pantalla sale de `config.screen`.
    pub settings: DeviceSettings,
}

pub struct Core {
    pub config: Config,
    pub mix: Mix,
    pub link: Link,
    /// `Some` solo con la base conectada.
    pub dac: Option<DacLive>,
    /// Ya se avisó de batería baja en esta descarga.
    low_battery_warned: bool,
    /// No había configuración guardada: al conectar, el perfil adopta el DAC en vez de
    /// escribirle valores por defecto.
    first_run: bool,
    /// Ya hubo una conexión: las siguientes se avisan como "vuelve a estar conectada".
    was_connected: bool,
    /// General silenciado desde NovaDeck: el volumen que había, para devolverlo. El DAC
    /// no tiene comando de silencio; se le manda el mínimo.
    master_saved: Option<HeadphoneVolume>,
    /// Versiones de firmware de la última lectura.
    pub firmware: Firmware,
    /// Giro de la rueda que empezó en silencio: mientras dure, el DAC sigue mandando su
    /// propia cuenta desde el mínimo y se traduce a "lo guardado + lo subido".
    wheel_rebase: Option<Rebase>,
}

/// Traducción de un giro que empezó en silencio (valores crudos; la escala va invertida).
#[derive(Clone, Copy, Debug)]
struct Rebase {
    /// Lo que hay que restar a lo que dice el DAC: mínimo − guardado.
    offset: u8,
    /// Último valor que mandó el DAC en este giro.
    last_dac: u8,
    /// Último valor que le escribió NovaDeck.
    last_target: u8,
}

/// Un clic que salta más que esto respecto al anterior ya no es el mismo giro.
const WHEEL_STEP_MAX: u8 = 5;
/// En silencio, solo cuenta como "subir desde el mínimo" un valor así de cerca de él;
/// más lejos, el DAC no estaba en el mínimo y el valor se toma tal cual.
const WHEEL_FROM_SILENT_MAX: u8 = 8;

/// Lo que se manda al DAC para silenciar el general: su escalón más bajo (0 %).
const MASTER_SILENT: HeadphoneVolume = HeadphoneVolume::MIN;

impl Core {
    pub fn new(config: Config, first_run: bool) -> Self {
        let mut mix = Mix::default();
        config.active().apply_to(&mut mix);
        Self {
            config,
            mix,
            link: Link::Searching,
            dac: None,
            low_battery_warned: false,
            was_connected: false,
            first_run,
            master_saved: None,
            firmware: Firmware::default(),
            wheel_rebase: None,
        }
    }

    /// Ajustes del aparato desde los volcados, con la pantalla recordada.
    fn settings_from(&self, state: &StateDump, system: &SystemDump) -> DeviceSettings {
        let mut d = DeviceSettings::from_dumps(state, system);
        let ScreenSettings {
            brightness,
            dim,
            home,
        } = self.config.screen;
        d.screen_brightness = brightness;
        d.screen_dim = dim;
        d.home_screen = home;
        d
    }

    /// Si `s` es de la pantalla del DAC, lo recuerda. Devuelve si cambió lo guardado.
    fn remember_screen(&mut self, s: Setting) -> bool {
        if !screen_setting(&s) {
            return false;
        }
        let before = self.config.screen;
        let screen = &mut self.config.screen;
        match s {
            Setting::ScreenBrightness(v) => screen.brightness = Some(v),
            Setting::ScreenDim(v) => screen.dim = Some(v),
            Setting::HomeScreen(v) => screen.home = Some(v),
            _ => {}
        }
        self.config.screen != before
    }

    pub fn master_muted(&self) -> bool {
        self.master_saved.is_some()
    }

    /// Al salir: si el general está silenciado, devolverle su volumen (no dejar el DAC
    /// callado).
    pub fn on_shutdown(&mut self) -> Vec<Action> {
        match self.master_saved.take() {
            Some(v) if self.dac.is_some() => vec![Action::Dac(Setting::HeadphoneVolume(v))],
            _ => Vec::new(),
        }
    }

    /// Acciones al arrancar, antes de tener el DAC: aplicar los sliders del perfil.
    pub fn startup(&self) -> Vec<Action> {
        vec![
            Action::Log(format!("perfil activo: {}", self.config.active().name)),
            Action::Mix(self.mix),
        ]
    }

    pub fn on_device(&mut self, e: DeviceEvent) -> Vec<Action> {
        match e {
            DeviceEvent::Connected(s) => {
                let reconnected = self.was_connected;
                self.was_connected = true;
                self.link = Link::Connected;
                self.dac = Some(DacLive {
                    master: s.state.headphone_volume,
                    mic_muted: s.system.mic_muted,
                    headset: s.headset,
                    settings: self.settings_from(&s.state, &s.system),
                });
                self.firmware = Firmware::from_version(&s.version);
                let mut out = vec![Action::Log(format!(
                    "DAC conectado. DSP {} MCU {} | headset {} {}",
                    s.version.dsp().unwrap_or("?"),
                    s.version.mcu().unwrap_or("?"),
                    if s.headset.connected { "on" } else { "off" },
                    s.version.headset().unwrap_or("?"),
                ))];
                self.set_chatmix(s.state.chatmix, &mut out);
                if self.first_run || !self.config.apply_on_connect {
                    self.adopt(&s.state, &mut out);
                } else {
                    self.apply_profile(&s.state, &mut out);
                }
                // La pantalla del DAC no se puede leer: lo recordado se aplica siempre
                // (no es del perfil).
                out.extend(
                    self.config
                        .screen
                        .dac_settings()
                        .into_iter()
                        .map(Action::Dac),
                );
                self.check_battery(&s.headset, &mut out);
                if reconnected && self.config.notify_connection {
                    out.push(notify(
                        "Base conectada",
                        "NovaDeck vuelve a controlar el DAC.",
                        false,
                    ));
                }
                out
            }
            DeviceEvent::Event(e) => self.on_event(e),
            DeviceEvent::Disconnected => {
                let was = std::mem::replace(&mut self.link, Link::Searching);
                self.dac = None;
                self.wheel_rebase = None;
                self.firmware = Firmware::default();
                let mut out = vec![Action::Log("DAC desconectado".into())];
                if was == Link::Connected && self.config.notify_connection {
                    out.push(notify(
                        "Base desconectada",
                        "Se perdió la conexión con el DAC. NovaDeck volverá a conectar sola.",
                        true,
                    ));
                }
                out
            }
            // Relectura (auriculares encendidos): solo se actualiza lo mostrado.
            DeviceEvent::Resynced(s) => {
                let settings = self.settings_from(&s.state, &s.system);
                if let Some(d) = &mut self.dac {
                    d.settings = settings;
                    d.headset = s.headset;
                    d.mic_muted = s.system.mic_muted;
                }
                self.firmware = Firmware::from_version(&s.version);
                vec![Action::Log(format!(
                    "DAC releído | headset {}",
                    s.version.headset().unwrap_or("?")
                ))]
            }
            DeviceEvent::BadReport(e) => vec![Action::Log(format!("reporte no válido: {e}"))],
            DeviceEvent::Error(e) => vec![Action::Log(format!("DAC: {e}"))],
        }
    }

    fn on_event(&mut self, e: Event) -> Vec<Action> {
        let mut out = Vec::new();
        match e {
            Event::Setting(s) => {
                if let Some(d) = &mut self.dac {
                    d.settings.apply(s);
                }
                if self.remember_screen(s) {
                    out.push(Action::Save);
                }
                self.on_setting(s, &mut out);
            }
            Event::Headset(h) => {
                out.push(Action::Log(format!(
                    "headset {} (batería {} %)",
                    if h.connected {
                        "conectado"
                    } else {
                        "desconectado"
                    },
                    h.headset_battery.percent()
                )));
                if let Some(d) = &mut self.dac {
                    // Encender o apagar los auriculares es de los avisos que importan.
                    d.settings.dock_battery = h.dock_battery;
                    // Al encenderse, releer: lo que no guardó el DAC con ellos apagados y
                    // sus versiones de firmware.
                    if h.connected && !d.headset.connected {
                        out.push(Action::Resync);
                    }
                    if d.headset.connected != h.connected && self.config.notify_connection {
                        // Windows no muestra un globo sin texto.
                        out.push(if h.connected {
                            let pct = h.headset_battery.percent();
                            notify(
                                "Auriculares conectados",
                                &format!("Batería al {pct} %."),
                                false,
                            )
                        } else {
                            notify(
                                "Auriculares desconectados",
                                "Apagados o fuera de alcance.",
                                false,
                            )
                        });
                    }
                    d.headset = h;
                }
                self.check_battery(&h, &mut out);
            }
            Event::BtStatus(b) => {
                if let Some(d) = &mut self.dac {
                    d.settings.bt_status = b;
                }
                out.push(Action::Log(format!("Bluetooth: {b:?}")));
            }
            Event::MicMuted(m) => {
                if let Some(d) = &mut self.dac {
                    d.mic_muted = m;
                }
                out.push(Action::Log(format!(
                    "micro {}",
                    if m { "muteado" } else { "abierto" }
                )));
            }
            Event::Unknown { opcode } => {
                out.push(Action::Log(format!("evento desconocido {opcode:#04x}")));
            }
        }
        out
    }

    fn on_setting(&mut self, s: Setting, out: &mut Vec<Action>) {
        // Curva CUSTOM del aparato (ya con `s` aplicado), por si el perfil no la conoce.
        let live_eq = self.dac.map(|d| d.settings.eq_bands);
        let profile = self.config.active_mut();
        let changed = match s {
            Setting::ChatMix(m) => {
                self.set_chatmix(m, out);
                false
            }
            Setting::MicVolume(v) => replace(&mut profile.mic_volume, v),
            Setting::StreamMix(v) => replace(&mut profile.stream_mix, v),
            Setting::EqPreset(v) => replace(&mut profile.eq_preset, v),
            // Las bandas son siempre de la curva CUSTOM, sea cual sea el preset.
            Setting::EqBand { band, level } => {
                let i = usize::from(band.get() - 1);
                match (&mut profile.eq_custom, live_eq) {
                    (Some(custom), _) => replace(&mut custom[i], level),
                    (None, Some(live)) => {
                        profile.eq_custom = Some(live);
                        true
                    }
                    (None, None) => false, // sin base: se aprende al conectar
                }
            }
            // El master no se guarda nunca: solo se muestra.
            Setting::HeadphoneVolume(v) => {
                let v = self.wheel_value(v, out);
                if let Some(d) = &mut self.dac {
                    d.master = v;
                }
                false
            }
            Setting::WirelessMode(m) => {
                out.push(Action::Log(format!(
                    "modo wireless {m:?}: el headset se reconecta"
                )));
                false
            }
            // El resto lo recuerda el propio DAC.
            _ => false,
        };
        if changed {
            out.push(Action::Save);
        }
    }

    /// Orden de la pantalla.
    pub fn on_ui(&mut self, cmd: MixCmd) -> Vec<Action> {
        let mut out = Vec::new();
        let connected = self.dac.is_some();
        match cmd {
            MixCmd::Master(v) => {
                if let Some(d) = &mut self.dac {
                    self.master_saved = None; // mover el medidor quita el silencio
                    self.wheel_rebase = None;
                    if replace(&mut d.master, v) {
                        out.push(Action::Dac(Setting::HeadphoneVolume(v)));
                    }
                }
            }
            MixCmd::MasterMute(mute) => {
                self.wheel_rebase = None;
                if let Some(d) = &mut self.dac {
                    let target = match (mute, self.master_saved) {
                        (true, None) => {
                            self.master_saved = Some(d.master);
                            Some(MASTER_SILENT)
                        }
                        (false, Some(v)) => {
                            self.master_saved = None;
                            Some(v)
                        }
                        _ => None,
                    };
                    if let Some(v) = target {
                        d.master = v;
                        out.push(Action::Dac(Setting::HeadphoneVolume(v)));
                    }
                }
            }
            MixCmd::Level(c, level) => {
                if replace(&mut self.config.active_mut().channel_mut(c).level, level) {
                    self.mix.channel_mut(c).level = level;
                    out.extend([Action::Mix(self.mix), Action::Save]);
                }
            }
            MixCmd::Mute(c, muted) => {
                if replace(&mut self.config.active_mut().channel_mut(c).muted, muted) {
                    self.mix.channel_mut(c).muted = muted;
                    out.extend([Action::Mix(self.mix), Action::Save]);
                }
            }
            // Sin base no se escribe: al volver, manda el ChatMix del DAC.
            MixCmd::ChatMix(m) if connected => {
                let before = out.len();
                self.set_chatmix(m, &mut out);
                if out.len() > before {
                    out.insert(before, Action::Dac(Setting::ChatMix(m)));
                }
            }
            MixCmd::Mic(v) if connected => {
                if replace(&mut self.config.active_mut().mic_volume, v) {
                    out.extend([Action::Dac(Setting::MicVolume(v)), Action::Save]);
                }
            }
            MixCmd::Assign { exe, channel } => self.assign(&exe, channel, &mut out),
            // EQ (Ecualizador) y Stream Mix (Auriculares): al DAC, a lo mostrado y al perfil.
            MixCmd::Device(s) if profile_setting(&s) => {
                if let Some(d) = &mut self.dac {
                    out.push(Action::Dac(s));
                    // El DAC pasa a FLAT al recibir la banda 10: se reafirma el preset en
                    // uso justo detrás (doc 02 §4.12).
                    if matches!(s, Setting::EqBand { band, .. } if band.get() == 10) {
                        out.push(Action::Dac(Setting::EqPreset(d.settings.eq_preset)));
                    }
                    d.settings.apply(s);
                    self.on_setting(s, &mut out);
                }
            }
            MixCmd::Device(s) if device_setting(&s) => {
                if let Some(d) = &mut self.dac {
                    out.push(Action::Dac(s));
                    d.settings.apply(s);
                    if self.remember_screen(s) {
                        out.push(Action::Save);
                    }
                }
            }
            MixCmd::LoadProfile(name) => {
                if name != self.config.active().name && self.config.set_active(&name).is_ok() {
                    self.load_active(&mut out);
                }
            }
            // Copia del activo (ya suena así: no se escribe nada) que pasa a ser el activo.
            MixCmd::SaveProfile(name) => {
                let source = self.config.active().name.clone();
                let name = name.trim();
                if self.config.duplicate(&source, name).is_ok() {
                    let _ = self.config.set_active(name);
                    out.extend([Action::Log(format!("perfil {name} guardado")), Action::Save]);
                }
            }
            MixCmd::RenameProfile { old, new } => {
                if old.trim() != new.trim() && self.config.rename(&old, &new).is_ok() {
                    out.push(Action::Save);
                }
            }
            MixCmd::DeleteProfile(name) => {
                let was_active = name == self.config.active().name;
                if self.config.delete(&name).is_ok() {
                    if was_active {
                        self.load_active(&mut out);
                    } else {
                        out.push(Action::Save);
                    }
                }
            }
            MixCmd::App(cmd) => {
                let c = &mut self.config;
                let changed = match cmd {
                    AppCmd::ApplyOnConnect(v) => replace(&mut c.apply_on_connect, v),
                    AppCmd::CloseToTray(v) => replace(&mut c.close_to_tray, v),
                    AppCmd::NotifyBattery(v) => replace(&mut c.notify_battery, v),
                    AppCmd::NotifyConnection(v) => replace(&mut c.notify_connection, v),
                    // Registro y Explorador: los atiende la app.
                    AppCmd::Autostart(_) | AppCmd::OpenDataFolder => false,
                };
                if changed {
                    out.push(Action::Save);
                }
            }
            MixCmd::ShowSection(name) => {
                if self.config.section != name {
                    self.config.section = name.to_string();
                    out.push(Action::Save);
                }
            }
            // Abrir la ventana y el diálogo de archivos los atiende la app, no el Core.
            MixCmd::ChatMix(_)
            | MixCmd::Mic(_)
            | MixCmd::OpenMain
            | MixCmd::PickExe(_)
            | MixCmd::PickedApp { .. }
            | MixCmd::BrowseExe(_)
            | MixCmd::Device(_) => {}
        }
        out
    }

    /// Lleva `exe` a `channel` si no estaba ya: reglas al hilo de audio y guardar.
    fn assign(&mut self, exe: &str, channel: Channel, out: &mut Vec<Action>) {
        if self.config.rules.classify(exe) == channel {
            return;
        }
        self.config.rules.assign(exe, channel);
        out.extend([Action::Rules(self.config.rules.clone()), Action::Save]);
    }

    /// Se mostró el aviso de que cerrar la ventana deja NovaDeck en la bandeja: no vuelve a
    /// salir nunca (se guarda).
    pub fn on_tray_hint_shown(&mut self) -> Vec<Action> {
        if std::mem::replace(&mut self.config.tray_hint_seen, true) {
            Vec::new()
        } else {
            vec![Action::Save]
        }
    }

    /// Valor de la rueda que manda el DAC, visto desde el silencio del general (Jose,
    /// 2026-12-01): si el giro empezó en silencio, vuelve a lo guardado más lo subido.
    /// Durante el giro el DAC sigue mandando su propia cuenta desde el mínimo aunque se le
    /// haya escrito otro valor, así que cada clic se traduce y se escribe, hasta que el
    /// DAC confirma el último valor escrito o llega un salto que ya no es ese giro.
    fn wheel_value(&mut self, v: HeadphoneVolume, out: &mut Vec<Action>) -> HeadphoneVolume {
        let raw = v.get();
        let start = match (self.wheel_rebase, self.master_saved) {
            (Some(r), _) => {
                if raw == r.last_target || raw.abs_diff(r.last_dac) > WHEEL_STEP_MAX {
                    self.wheel_rebase = None; // el DAC ya va por su cuenta desde nuestro valor
                    return v;
                }
                r
            }
            // El mínimo en silencio es el eco de lo que mandó NovaDeck.
            (None, Some(_)) if v == MASTER_SILENT => return v,
            (None, Some(saved)) => {
                self.master_saved = None;
                if MASTER_SILENT.get() - raw > WHEEL_FROM_SILENT_MAX {
                    return v; // no venía del mínimo: tal cual, sin saltar al máximo
                }
                Rebase {
                    offset: MASTER_SILENT.get() - saved.get(),
                    last_dac: MASTER_SILENT.get(),
                    last_target: u8::MAX,
                }
            }
            (None, None) => return v,
        };
        let target = HeadphoneVolume::clamped(raw.saturating_sub(start.offset));
        if target.get() != start.last_target && self.dac.is_some() {
            out.push(Action::Dac(Setting::HeadphoneVolume(target)));
        }
        self.wheel_rebase = Some(Rebase {
            last_dac: raw,
            last_target: target.get(),
            ..start
        });
        target
    }

    /// El usuario eligió `path` (o solo el nombre del exe) con el botón "+" de `channel`.
    /// Solo vale un `.exe`. Sin globo: solo se avisa de lo crítico (Jose, 2026-12-01).
    pub fn on_exe_picked(&mut self, path: &str, channel: Channel) -> Vec<Action> {
        let exe = path.rsplit(['\\', '/']).next().unwrap_or_default().trim();
        let is_exe = exe.len() > 4
            && exe
                .get(exe.len() - 4..)
                .is_some_and(|ext| ext.eq_ignore_ascii_case(".exe"));
        if !is_exe {
            return Vec::new();
        }
        let mut out = Vec::new();
        self.assign(exe, channel, &mut out);
        out
    }

    /// El perfil activo toma micro, Stream Mix, preset y curva CUSTOM del DAC. Los
    /// sliders se conservan.
    fn adopt(&mut self, state: &StateDump, out: &mut Vec<Action>) {
        let p = self.config.active();
        let from_dac = Profile::from_state(p.name.clone(), state);
        let adopted = Profile {
            channels: p.channels,
            ..from_dac
        };
        if *p != adopted {
            *self.config.active_mut() = adopted;
            out.push(Action::Save);
        }
        out.push(Action::Log(if self.first_run {
            "primer arranque: el perfil adopta los ajustes del DAC (no se escribe nada)".into()
        } else {
            "el perfil adopta los ajustes del DAC".into()
        }));
        self.first_run = false;
    }

    /// Escribe el perfil activo en el DAC. Si el perfil aún no conoce la curva CUSTOM,
    /// primero la aprende del DAC (así no se pisa con nada).
    fn apply_profile(&mut self, state: &StateDump, out: &mut Vec<Action>) {
        let p = self.config.active_mut();
        if p.eq_custom.is_none() {
            p.eq_custom = Some(state.eq_bands);
            out.push(Action::Save);
        }
        out.extend(p.dac_settings().into_iter().map(Action::Dac));
        out.push(Action::Log(format!("perfil {} aplicado al DAC", p.name)));
    }

    /// Aplica el perfil activo recién elegido: sliders a la mezcla y, con la base, sus
    /// ajustes al DAC (sin base, los recibe al conectar). Se guarda cuál es el activo.
    fn load_active(&mut self, out: &mut Vec<Action>) {
        self.config.active().apply_to(&mut self.mix);
        out.push(Action::Mix(self.mix));
        if let Some(d) = &mut self.dac {
            let p = self.config.active_mut();
            if p.eq_custom.is_none() {
                p.eq_custom = Some(d.settings.eq_bands);
            }
            for s in p.dac_settings() {
                d.settings.apply(s);
                out.push(Action::Dac(s));
            }
        }
        out.extend([
            Action::Log(format!("perfil {} cargado", self.config.active().name)),
            Action::Save,
        ]);
    }

    fn set_chatmix(&mut self, m: ChatMix, out: &mut Vec<Action>) {
        let (game, chat) = (m.game(), m.chat());
        if (self.mix.chatmix_game, self.mix.chatmix_chat) != (game, chat) {
            self.mix.chatmix_game = game;
            self.mix.chatmix_chat = chat;
            out.push(Action::Mix(self.mix));
        }
    }

    fn check_battery(&mut self, h: &HeadsetStatus, out: &mut Vec<Action>) {
        if !h.connected {
            return;
        }
        if h.headset_battery.is_low() {
            if !self.low_battery_warned {
                self.low_battery_warned = true;
                out.push(Action::Log(format!(
                    "AVISO: batería del headset baja ({} %)",
                    h.headset_battery.percent()
                )));
                if self.config.notify_battery {
                    out.push(notify(
                        "Batería baja",
                        &format!(
                            "Al headset le queda un {} % de batería.",
                            h.headset_battery.percent()
                        ),
                        true,
                    ));
                }
            }
        } else {
            self.low_battery_warned = false;
        }
    }
}

/// Sustituye y dice si cambió.
fn replace<T: PartialEq>(slot: &mut T, value: T) -> bool {
    if *slot == value {
        return false;
    }
    *slot = value;
    true
}

#[cfg(test)]
mod tests {
    use device::Snapshot;
    use mixer::Channel;
    use protocol::consts::PACKET_LEN;
    use protocol::values::{
        AmbientMode, Battery, EqBandIndex, EqLevel, EqPreset, HomeScreen, MicVolume,
        ScreenBrightness, Timeout,
    };
    use protocol::{SystemDump, VersionInfo};

    use super::*;

    fn packet(bytes: &[u8]) -> Vec<u8> {
        let mut p = bytes.to_vec();
        p.resize(PACKET_LEN, 0);
        p
    }

    /// Estado con preset `preset`, micro 7 y ChatMix (100, 58).
    fn snapshot(preset: u8) -> Snapshot {
        let mut state = vec![6, 0x20, 0, 29, 2, 0, preset];
        state.extend([20, 26, 21, 21, 21, 20, 20, 29, 19, 23]);
        state.extend([7, 0, 2, 100, 58, 80, 0, 45, 100]);
        Snapshot {
            version: VersionInfo::parse(&packet(&[6, 0x10])).unwrap(),
            state: StateDump::parse(&packet(&state)).unwrap(),
            system: SystemDump::parse(&packet(&[
                6, 0xB0, 0, 0, 4, 1, 6, 8, 10, 0, 0, 1, 4, 1, 8, 8,
            ]))
            .unwrap(),
            headset: HeadsetStatus {
                headset_battery: Battery::clamped(6),
                dock_battery: Some(Battery::clamped(8)),
                connected: true,
            },
        }
    }

    fn dac(actions: &[Action]) -> Vec<Setting> {
        actions
            .iter()
            .filter_map(|a| match a {
                Action::Dac(s) => Some(*s),
                _ => None,
            })
            .collect()
    }

    fn evento(s: Setting) -> DeviceEvent {
        DeviceEvent::Event(Event::Setting(s))
    }

    #[test]
    fn arranque_aplica_los_sliders_del_perfil() {
        let mut config = Config::default();
        config.active_mut().channel_mut(Channel::Chat).level = 40;
        let core = Core::new(config, false);
        let a = core.startup();
        let Some(Action::Mix(m)) = a.iter().find(|a| matches!(a, Action::Mix(_))) else {
            panic!()
        };
        assert_eq!(m.chat.level, 40);
    }

    #[test]
    fn al_conectar_chatmix_del_dac_y_perfil_al_dac() {
        let mut core = Core::new(Config::default(), false);
        let a = core.on_device(DeviceEvent::Connected(Box::new(snapshot(0))));
        assert!(a.contains(&Action::Mix(core.mix)));
        assert_eq!((core.mix.chatmix_game, core.mix.chatmix_chat), (100, 58));
        let writes = dac(&a);
        assert_eq!(writes, core.config.active().dac_settings());
        // El perfil por defecto no conocía la curva CUSTOM: la aprende del DAC y guarda.
        assert!(a.contains(&Action::Save));
        // La siguiente conexión ya no tiene nada que aprender.
        let a = core.on_device(DeviceEvent::Connected(Box::new(snapshot(0))));
        assert!(!a.contains(&Action::Save));
    }

    #[test]
    fn sin_aplicar_al_conectar_el_perfil_adopta_el_dac() {
        let mut config = Config::default();
        config.apply_on_connect = false;
        config.active_mut().channel_mut(Channel::Media).level = 30;
        let mut core = Core::new(config, false);
        let a = core.on_device(DeviceEvent::Connected(Box::new(snapshot(4))));
        assert!(dac(&a).is_empty());
        assert!(a.contains(&Action::Save));
        let p = core.config.active();
        assert_eq!(p.mic_volume.get(), 7);
        assert_eq!(p.stream_mix.main(), 80);
        assert_eq!(p.eq_preset, EqPreset::CUSTOM);
        assert_eq!(p.eq_custom.unwrap()[1].get(), 26); // preset CUSTOM: las bandas son la curva propia
        assert_eq!(p.channel(Channel::Media).level, 30); // los sliders no se tocan
    }

    #[test]
    fn primer_arranque_no_escribe_nada_y_aprende_la_curva() {
        let mut core = Core::new(Config::default(), true);
        let a = core.on_device(DeviceEvent::Connected(Box::new(snapshot(7))));
        assert!(dac(&a).is_empty());
        assert!(a.contains(&Action::Save));
        let p = core.config.active();
        assert_eq!(p.eq_preset.get(), 7);
        assert_eq!(p.eq_custom.unwrap()[1].get(), 26);
        // Siguiente conexión: las bandas (las del DAC) y luego el preset 7.
        let w = dac(&core.on_device(DeviceEvent::Connected(Box::new(snapshot(7)))));
        let eq: Vec<_> = w
            .iter()
            .filter(|s| matches!(s, Setting::EqBand { .. } | Setting::EqPreset(_)))
            .collect();
        assert_eq!(eq.len(), 11);
        assert_eq!(*eq[10], Setting::EqPreset(EqPreset::clamped(7)));
    }

    #[test]
    fn adoptar_toma_la_curva_del_dac_aunque_el_perfil_tuviera_otra() {
        let mut config = Config::default();
        config.apply_on_connect = false;
        config.active_mut().eq_custom = Some([EqLevel::clamped(30); 10]);
        let mut core = Core::new(config, false);
        core.on_device(DeviceEvent::Connected(Box::new(snapshot(12))));
        assert_eq!(core.config.active().eq_custom.unwrap()[1].get(), 26);
    }

    #[test]
    fn al_aplicar_sin_curva_conocida_y_preset_con_nombre_la_aprende_antes() {
        let mut core = Core::new(Config::default(), false); // eq_custom None
        let a = core.on_device(DeviceEvent::Connected(Box::new(snapshot(12))));
        let custom = core.config.active().eq_custom.unwrap();
        assert_eq!(custom[1].get(), 26);
        let bands: Vec<_> = dac(&a)
            .into_iter()
            .filter_map(|s| match s {
                Setting::EqBand { level, .. } => Some(level),
                _ => None,
            })
            .collect();
        assert_eq!(bands, custom); // lo que ya tenía el DAC: no se pisa con planos
        assert!(a.contains(&Action::Save));
    }

    #[test]
    fn al_aplicar_aprende_la_curva_custom_del_dac_antes_de_escribir() {
        let mut core = Core::new(Config::default(), false);
        core.config.active_mut().eq_preset = EqPreset::CUSTOM;
        let a = core.on_device(DeviceEvent::Connected(Box::new(snapshot(4))));
        let custom = core.config.active().eq_custom.unwrap();
        assert_eq!(custom[1].get(), 26);
        // Las bandas que se escriben son las que ya tenía el DAC: no se pisa nada.
        let bands: Vec<_> = dac(&a)
            .into_iter()
            .filter_map(|s| match s {
                Setting::EqBand { level, .. } => Some(level),
                _ => None,
            })
            .collect();
        assert_eq!(bands, custom);
        assert!(a.contains(&Action::Save));
    }

    #[test]
    fn la_rueda_de_chatmix_mueve_la_mezcla_sin_guardar() {
        let mut core = Core::new(Config::default(), false);
        let m = ChatMix::from_pair(100, 33);
        let a = core.on_device(evento(Setting::ChatMix(m)));
        assert_eq!(core.mix.chatmix_chat, 33);
        assert_eq!(a, [Action::Mix(core.mix)]);
        // El mismo valor otra vez: nada que hacer.
        assert!(core.on_device(evento(Setting::ChatMix(m))).is_empty());
    }

    #[test]
    fn cambios_del_dac_se_guardan_en_el_perfil() {
        let mut core = Core::new(Config::default(), false);
        let a = core.on_device(evento(Setting::MicVolume(MicVolume::clamped(3))));
        assert_eq!(a, [Action::Save]);
        assert_eq!(core.config.active().mic_volume.get(), 3);
        assert!(
            core.on_device(evento(Setting::MicVolume(MicVolume::clamped(3))))
                .is_empty()
        );
    }

    #[test]
    fn las_bandas_del_dac_se_guardan_con_cualquier_preset() {
        let band = |v| Setting::EqBand {
            band: EqBandIndex::clamped(2),
            level: EqLevel::clamped(v),
        };
        let mut core = Core::new(Config::default(), false); // preset FLAT
        core.config.active_mut().eq_custom = Some([EqLevel::FLAT; 10]);
        assert_eq!(core.on_device(evento(band(30))), [Action::Save]);
        assert_eq!(core.config.active().eq_custom.unwrap()[1].get(), 30);
    }

    #[test]
    fn orden_de_banda_va_al_dac_y_al_perfil() {
        let mut core = Core::new(Config::default(), false);
        core.on_device(DeviceEvent::Connected(Box::new(snapshot(12))));
        let s = Setting::EqBand {
            band: EqBandIndex::clamped(3),
            level: EqLevel::clamped(33),
        };
        let a = core.on_ui(MixCmd::Device(s));
        assert_eq!(a, [Action::Dac(s), Action::Save]);
        assert_eq!(core.dac.unwrap().settings.eq_bands[2].get(), 33);
        assert_eq!(core.config.active().eq_custom.unwrap()[2].get(), 33);
        let p = Setting::EqPreset(EqPreset::CUSTOM);
        assert_eq!(
            core.on_ui(MixCmd::Device(p)),
            [Action::Dac(p), Action::Save]
        );
        assert_eq!(core.config.active().eq_preset, EqPreset::CUSTOM);
        assert_eq!(core.dac.unwrap().settings.eq_preset, EqPreset::CUSTOM);
    }

    #[test]
    fn tras_la_banda_de_16k_se_reafirma_el_preset() {
        // El DAC pasa a FLAT al recibir la banda 10 (doc 02 §4.12).
        let mut core = Core::new(Config::default(), false);
        core.on_device(DeviceEvent::Connected(Box::new(snapshot(4))));
        let s = Setting::EqBand {
            band: EqBandIndex::clamped(10),
            level: EqLevel::clamped(30),
        };
        let a = core.on_ui(MixCmd::Device(s));
        assert_eq!(dac(&a), [s, Setting::EqPreset(EqPreset::CUSTOM)]);
        assert_eq!(core.dac.unwrap().settings.eq_preset, EqPreset::CUSTOM);
    }

    #[test]
    fn el_stream_mix_va_al_dac_a_lo_mostrado_y_al_perfil() {
        let mut core = Core::new(Config::default(), false);
        core.on_device(DeviceEvent::Connected(Box::new(snapshot(4))));
        let s = Setting::StreamMix(protocol::values::StreamMix::new(60, 100, 45));
        let a = core.on_ui(MixCmd::Device(s));
        assert_eq!(a, [Action::Dac(s), Action::Save]);
        assert_eq!(core.dac.unwrap().settings.stream_mix.main(), 60);
        assert_eq!(core.config.active().stream_mix.mic(), 45);
    }

    #[test]
    fn sin_base_las_ordenes_de_eq_no_hacen_nada() {
        let mut core = Core::new(Config::default(), false);
        let p = Setting::EqPreset(EqPreset::CUSTOM);
        assert!(core.on_ui(MixCmd::Device(p)).is_empty());
    }

    #[test]
    fn una_banda_con_la_curva_desconocida_la_crea_desde_el_aparato() {
        let mut core = Core::new(Config::default(), false);
        core.on_device(DeviceEvent::Connected(Box::new(snapshot(12))));
        core.config.active_mut().eq_custom = None;
        let s = Setting::EqBand {
            band: EqBandIndex::clamped(1),
            level: EqLevel::clamped(5),
        };
        assert_eq!(core.on_device(evento(s)), [Action::Save]);
        let c = core.config.active().eq_custom.unwrap();
        assert_eq!((c[0].get(), c[1].get()), (5, 26));
    }

    #[test]
    fn el_master_no_se_guarda() {
        let mut core = Core::new(Config::default(), false);
        let a = core.on_device(evento(Setting::HeadphoneVolume(
            protocol::values::HeadphoneVolume::clamped(10),
        )));
        assert!(a.is_empty());
    }

    #[test]
    fn estado_de_la_conexion_para_la_pantalla() {
        let mut core = Core::new(Config::default(), false);
        assert_eq!((core.link, core.dac), (Link::Searching, None));
        core.on_device(DeviceEvent::Connected(Box::new(snapshot(0))));
        assert_eq!(core.link, Link::Connected);
        let d = core.dac.unwrap();
        assert_eq!(d.master.get(), 29);
        assert!(d.headset.connected);
        core.on_device(evento(Setting::HeadphoneVolume(HeadphoneVolume::clamped(
            10,
        ))));
        core.on_device(DeviceEvent::Event(Event::MicMuted(true)));
        let d = core.dac.unwrap();
        assert_eq!((d.master.get(), d.mic_muted), (10, true));
        core.on_device(DeviceEvent::Disconnected);
        assert_eq!((core.link, core.dac), (Link::Searching, None));
    }

    #[test]
    fn la_pantalla_mueve_canales_y_se_guarda() {
        let mut core = Core::new(Config::default(), false);
        let a = core.on_ui(MixCmd::Level(Channel::Media, 40));
        assert_eq!(core.mix.media.level, 40);
        assert_eq!(core.config.active().channel(Channel::Media).level, 40);
        assert_eq!(a, [Action::Mix(core.mix), Action::Save]);
        assert!(core.on_ui(MixCmd::Level(Channel::Media, 40)).is_empty());
        let a = core.on_ui(MixCmd::Mute(Channel::Chat, true));
        assert!(core.mix.chat.muted && a.contains(&Action::Save));
    }

    #[test]
    fn la_pantalla_escribe_en_el_dac_solo_con_base() {
        let mut core = Core::new(Config::default(), false);
        let m = ChatMix::from_index(3).unwrap();
        let mic = MicVolume::clamped(4);
        let vol = HeadphoneVolume::clamped(20);
        // Sin base: nada.
        assert!(core.on_ui(MixCmd::ChatMix(m)).is_empty());
        assert!(core.on_ui(MixCmd::Mic(mic)).is_empty());
        assert!(core.on_ui(MixCmd::Master(vol)).is_empty());
        core.on_device(DeviceEvent::Connected(Box::new(snapshot(0))));
        let a = core.on_ui(MixCmd::ChatMix(m));
        assert_eq!(a, [Action::Dac(Setting::ChatMix(m)), Action::Mix(core.mix)]);
        assert_eq!(core.mix.chatmix_game, m.game());
        assert_eq!(
            core.on_ui(MixCmd::Mic(mic)),
            [Action::Dac(Setting::MicVolume(mic)), Action::Save]
        );
        assert_eq!(
            core.on_ui(MixCmd::Master(vol)),
            [Action::Dac(Setting::HeadphoneVolume(vol))]
        );
        // El general no se guarda; repetir el mismo valor no escribe.
        assert!(core.on_ui(MixCmd::Master(vol)).is_empty());
    }

    fn globos(a: &[Action]) -> Vec<&str> {
        a.iter()
            .filter_map(|a| match a {
                Action::Notify { title, .. } => Some(title.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn globos_de_conexion_sin_repetir() {
        let mut core = Core::new(Config::default(), false);
        // Primera conexión: sin globo (es lo normal al arrancar).
        let a = core.on_device(DeviceEvent::Connected(Box::new(snapshot(0))));
        assert!(globos(&a).is_empty());
        assert_eq!(
            globos(&core.on_device(DeviceEvent::Disconnected)),
            ["Base desconectada"]
        );
        // Reintentos sin base: no se repite.
        assert!(globos(&core.on_device(DeviceEvent::Disconnected)).is_empty());
        let a = core.on_device(DeviceEvent::Connected(Box::new(snapshot(0))));
        assert_eq!(globos(&a), ["Base conectada"]);
    }

    #[test]
    fn bateria_baja_un_aviso_por_descarga() {
        let mut core = Core::new(Config::default(), false);
        let h = |raw, connected| {
            DeviceEvent::Event(Event::Headset(HeadsetStatus {
                headset_battery: Battery::clamped(raw),
                dock_battery: None,
                connected,
            }))
        };
        let avisos = |a: Vec<Action>| {
            a.iter()
                .filter(|a| matches!(a, Action::Log(m) if m.starts_with("AVISO")))
                .count()
        };
        assert_eq!(avisos(core.on_device(h(0, false))), 0); // apagado: no cuenta
        assert_eq!(avisos(core.on_device(h(1, true))), 1);
        assert_eq!(avisos(core.on_device(h(1, true))), 0);
        assert_eq!(avisos(core.on_device(h(8, true))), 0); // cargado: se rearma
        assert_eq!(avisos(core.on_device(h(1, true))), 1);
    }

    #[test]
    fn asignar_guarda_y_manda_reglas() {
        let mut core = Core::new(Config::default(), false);
        let cmd = MixCmd::Assign {
            exe: "Discord.exe".into(),
            channel: Channel::Chat,
        };
        let a = core.on_ui(cmd.clone());
        assert_eq!(a, [Action::Rules(core.config.rules.clone()), Action::Save]);
        assert_eq!(core.config.rules.classify("discord.exe"), Channel::Chat);
        assert!(core.on_ui(cmd).is_empty()); // ya estaba
    }

    #[test]
    fn exe_elegido_asigna_sin_globo() {
        // Solo avisos críticos (Jose, 2026-12-01): asignar una app no avisa.
        let mut core = Core::new(Config::default(), false);
        let a = core.on_exe_picked(r"C:\Apps\Discord\Discord.exe", Channel::Chat);
        assert_eq!(a, [Action::Rules(core.config.rules.clone()), Action::Save]);
        assert_eq!(core.config.rules.classify("discord.exe"), Channel::Chat);
        assert!(core.on_exe_picked("Discord.exe", Channel::Chat).is_empty());
    }

    #[test]
    fn el_aviso_de_la_bandeja_se_guarda_como_visto_una_vez() {
        let mut core = Core::new(Config::default(), false);
        assert_eq!(core.on_tray_hint_shown(), [Action::Save]);
        assert!(core.config.tray_hint_seen);
        assert!(core.on_tray_hint_shown().is_empty());
    }

    #[test]
    fn globos_al_encender_y_apagar_los_auriculares() {
        let mut core = Core::new(Config::default(), false);
        let h = |connected| {
            DeviceEvent::Event(Event::Headset(HeadsetStatus {
                headset_battery: Battery::clamped(6),
                dock_battery: None,
                connected,
            }))
        };
        // Sin base no se sabe nada de los auriculares: sin globo.
        assert!(globos(&core.on_device(h(false))).is_empty());
        // Al conectar la base con los auriculares encendidos: es lo normal, sin globo.
        assert!(globos(&core.on_device(DeviceEvent::Connected(Box::new(snapshot(0))))).is_empty());
        assert_eq!(
            globos(&core.on_device(h(false))),
            ["Auriculares desconectados"]
        );
        assert!(globos(&core.on_device(h(false))).is_empty()); // repetido
        assert_eq!(globos(&core.on_device(h(true))), ["Auriculares conectados"]);
        assert!(globos(&core.on_device(h(true))).is_empty());
    }

    #[test]
    fn lo_que_no_es_exe_no_se_asigna() {
        let mut core = Core::new(Config::default(), false);
        assert!(
            core.on_exe_picked(r"C:\notas.txt", Channel::Media)
                .is_empty()
        );
        assert!(core.on_exe_picked("", Channel::Media).is_empty());
        assert!(core.config.rules.assignments().is_empty());
    }

    // --- Silencio del general (no hay comando: volumen al mínimo y se recuerda) ---

    fn conectado(raw: u8) -> Core {
        let mut core = Core::new(Config::default(), false);
        core.on_device(DeviceEvent::Connected(Box::new(snapshot(0))));
        core.on_device(evento(Setting::HeadphoneVolume(HeadphoneVolume::clamped(
            raw,
        ))));
        core
    }

    fn vol(raw: u8) -> Action {
        Action::Dac(Setting::HeadphoneVolume(HeadphoneVolume::clamped(raw)))
    }

    #[test]
    fn silenciar_el_general_manda_el_minimo_y_quitarlo_devuelve_el_volumen() {
        let mut core = conectado(20);
        assert_eq!(core.on_ui(MixCmd::MasterMute(true)), [vol(56)]);
        assert!(core.master_muted());
        assert_eq!(core.dac.unwrap().master.get(), 56);
        assert!(core.on_ui(MixCmd::MasterMute(true)).is_empty()); // ya estaba
        // El DAC confirma el mínimo: sigue en silencio.
        core.on_device(evento(Setting::HeadphoneVolume(HeadphoneVolume::clamped(
            56,
        ))));
        assert!(core.master_muted());
        assert_eq!(core.on_ui(MixCmd::MasterMute(false)), [vol(20)]);
        assert!(!core.master_muted());
        assert!(core.on_ui(MixCmd::MasterMute(false)).is_empty());
    }

    #[test]
    fn mover_la_rueda_o_el_medidor_quita_el_silencio() {
        let mut core = conectado(20);
        core.on_ui(MixCmd::MasterMute(true));
        // La rueda sube 6 escalones desde el mínimo (56 → 50): vuelve a donde estaba más
        // esos 6 (20 → 14; la escala va invertida).
        let rueda = || evento(Setting::HeadphoneVolume(HeadphoneVolume::clamped(50)));
        assert_eq!(core.on_device(rueda()), [vol(14)]);
        assert_eq!(core.dac.unwrap().master.get(), 14);
        assert!(!core.master_muted());
        assert!(core.on_ui(MixCmd::MasterMute(false)).is_empty()); // nada que devolver
        // Sin pasarse del máximo.
        let mut alto = conectado(2);
        alto.on_ui(MixCmd::MasterMute(true));
        assert_eq!(alto.on_device(rueda()), [vol(0)]);
        core.on_ui(MixCmd::MasterMute(true));
        assert_eq!(
            core.on_ui(MixCmd::Master(HeadphoneVolume::clamped(30))),
            [vol(30)]
        );
        assert!(!core.master_muted());
    }

    #[test]
    fn sin_base_no_se_silencia() {
        let mut core = Core::new(Config::default(), false);
        assert!(core.on_ui(MixCmd::MasterMute(true)).is_empty());
        assert!(!core.master_muted());
    }

    #[test]
    fn al_salir_en_silencio_se_devuelve_el_volumen() {
        let mut core = conectado(20);
        assert!(core.on_shutdown().is_empty());
        core.on_ui(MixCmd::MasterMute(true));
        assert_eq!(core.on_shutdown(), [vol(20)]);
    }

    fn ruedas(core: &mut Core, raws: &[u8]) -> Vec<Action> {
        raws.iter()
            .flat_map(|&r| {
                core.on_device(evento(Setting::HeadphoneVolume(HeadphoneVolume::clamped(
                    r,
                ))))
            })
            .collect()
    }

    #[test]
    fn giro_rapido_en_silencio_sigue_sumando_sobre_lo_guardado() {
        // Secuencia real (log del 2026-12-01): guardado 23, el DAC manda 53, 51, 50, 48
        // desde su propia cuenta aunque ya se le escribió 20.
        let mut core = conectado(23);
        core.on_ui(MixCmd::MasterMute(true));
        assert_eq!(
            ruedas(&mut core, &[53, 51, 50, 48]),
            [vol(20), vol(18), vol(17), vol(15)]
        );
        assert_eq!(core.dac.unwrap().master.get(), 15);
        // El DAC confirma nuestro valor: fin del giro; lo que siga es normal.
        assert!(ruedas(&mut core, &[15, 14]).is_empty());
        assert_eq!(core.dac.unwrap().master.get(), 14);
    }

    #[test]
    fn sin_confirmacion_un_salto_termina_el_giro() {
        let mut core = conectado(23);
        core.on_ui(MixCmd::MasterMute(true));
        ruedas(&mut core, &[55, 54]); // escribe 22 y 21
        // El DAC ya está en 21 sin haberlo dicho; el siguiente clic llega desde ahí.
        assert!(ruedas(&mut core, &[20]).is_empty());
        assert_eq!(core.dac.unwrap().master.get(), 20);
    }

    #[test]
    fn un_valor_lejos_del_minimo_en_silencio_no_salta_al_maximo() {
        // El DAC no había llegado al mínimo: el valor se toma tal cual.
        let mut core = conectado(20);
        core.on_ui(MixCmd::MasterMute(true));
        assert!(ruedas(&mut core, &[19]).is_empty());
        assert!(!core.master_muted());
        assert_eq!(core.dac.unwrap().master.get(), 19);
    }

    // --- Estado del aparato (sección Auriculares) ---

    fn con_base() -> Core {
        let mut core = Core::new(Config::default(), false);
        core.on_device(DeviceEvent::Connected(Box::new(snapshot(0))));
        core
    }

    fn brillo(v: u8) -> Setting {
        Setting::ScreenBrightness(ScreenBrightness::clamped(v))
    }

    #[test]
    fn al_conectar_se_aplican_los_ajustes_de_pantalla_conocidos() {
        for aplicar_perfil in [true, false] {
            let mut config = Config::default();
            config.apply_on_connect = aplicar_perfil;
            config.screen.brightness = Some(ScreenBrightness::clamped(7));
            config.screen.home = Some(HomeScreen::Simple);
            let mut core = Core::new(config, false);
            let a = core.on_device(DeviceEvent::Connected(Box::new(snapshot(0))));
            let w = dac(&a);
            assert!(w.contains(&brillo(7)), "{aplicar_perfil}");
            assert!(w.contains(&Setting::HomeScreen(HomeScreen::Simple)));
            assert!(!w.iter().any(|s| matches!(s, Setting::ScreenDim(_)))); // desconocido
            let d = core.dac.unwrap().settings;
            assert_eq!(d.screen_brightness, Some(ScreenBrightness::clamped(7)));
            assert_eq!(d.ambient, AmbientMode::Off); // del volcado
        }
    }

    #[test]
    fn el_dac_anuncia_un_ajuste_de_pantalla_y_se_guarda() {
        let mut core = con_base();
        let dim = Setting::ScreenDim(Timeout::clamped(2));
        assert_eq!(core.on_device(evento(dim)), [Action::Save]);
        assert_eq!(core.config.screen.dim, Some(Timeout::clamped(2)));
        assert_eq!(
            core.dac.unwrap().settings.screen_dim,
            Some(Timeout::clamped(2))
        );
        assert!(core.on_device(evento(dim)).is_empty()); // sin cambio
        // Otro ajuste del aparato anunciado: se muestra, no se guarda.
        assert!(
            core.on_device(evento(Setting::AmbientMode(AmbientMode::Anc)))
                .is_empty()
        );
        assert_eq!(core.dac.unwrap().settings.ambient, AmbientMode::Anc);
    }

    #[test]
    fn cambiar_un_ajuste_del_aparato_lo_escribe_y_lo_muestra() {
        let mut core = con_base();
        let anc = Setting::AmbientMode(AmbientMode::Anc);
        assert_eq!(core.on_ui(MixCmd::Device(anc)), [Action::Dac(anc)]);
        assert_eq!(core.dac.unwrap().settings.ambient, AmbientMode::Anc);
        // Uno de pantalla además se guarda.
        assert_eq!(
            core.on_ui(MixCmd::Device(brillo(4))),
            [Action::Dac(brillo(4)), Action::Save]
        );
        assert_eq!(
            core.config.screen.brightness,
            Some(ScreenBrightness::clamped(4))
        );
    }

    #[test]
    fn solo_se_cambian_los_ajustes_de_la_seccion() {
        let mut core = con_base();
        let mic = Setting::MicVolume(MicVolume::clamped(3));
        assert!(core.on_ui(MixCmd::Device(mic)).is_empty());
    }

    #[test]
    fn sin_base_no_se_cambia_nada() {
        let mut core = Core::new(Config::default(), false);
        assert!(core.on_ui(MixCmd::Device(brillo(4))).is_empty());
        assert_eq!(core.config.screen.brightness, None);
    }

    #[test]
    fn encender_los_auriculares_pide_releer_una_vez() {
        let mut core = con_base(); // conectados
        let h = |connected| {
            DeviceEvent::Event(Event::Headset(HeadsetStatus {
                headset_battery: Battery::clamped(6),
                dock_battery: None,
                connected,
            }))
        };
        let releer = |a: &[Action]| a.iter().filter(|a| **a == Action::Resync).count();
        assert_eq!(releer(&core.on_device(h(true))), 0); // on → on
        assert_eq!(releer(&core.on_device(h(false))), 0);
        assert_eq!(releer(&core.on_device(h(true))), 1);
        // Ráfaga: una relectura por encendido.
        let mut total = 0;
        for on in [false, true, false, true] {
            total += releer(&core.on_device(h(on)));
        }
        assert_eq!(total, 2);
    }

    #[test]
    fn la_relectura_actualiza_sin_reaplicar() {
        let mut core = con_base();
        core.on_ui(MixCmd::Device(brillo(4)));
        let mut s = snapshot(3);
        s.system.ambient_mode = AmbientMode::Transparency;
        let mut v = vec![6, 0x10];
        v.extend(b"0000.003.0820001.029.0270002.002.0010002.001.000");
        s.version = VersionInfo::parse(&packet(&v)).unwrap();
        let a = core.on_device(DeviceEvent::Resynced(Box::new(s)));
        assert!(dac(&a).is_empty());
        assert!(globos(&a).is_empty());
        let d = core.dac.unwrap().settings;
        assert_eq!(d.ambient, AmbientMode::Transparency);
        assert_eq!(d.screen_brightness, Some(ScreenBrightness::clamped(4))); // se conserva
        assert_eq!(core.firmware.headset.as_deref(), Some("0002.002.001"));
    }

    #[test]
    fn desconectar_deja_el_aparato_sin_estado() {
        let mut core = con_base();
        core.firmware.dsp = Some("0000.003.082".into());
        core.on_device(DeviceEvent::Disconnected);
        assert!(core.dac.is_none());
        assert_eq!(core.firmware, Firmware::default()); // sin base, nada que mostrar
        assert!(core.on_ui(MixCmd::Device(brillo(4))).is_empty());
    }

    #[test]
    fn cambiar_de_seccion_se_recuerda() {
        let mut core = Core::new(Config::default(), false);
        assert_eq!(
            core.on_ui(MixCmd::ShowSection("auriculares")),
            [Action::Save]
        );
        assert_eq!(core.config.section, "auriculares");
        assert!(core.on_ui(MixCmd::ShowSection("auriculares")).is_empty());
    }

    // --- Perfiles ---

    /// Conectado con dos perfiles: "Predeterminado" (activo) y "Juego".
    fn con_juego() -> (Core, Profile) {
        let mut config = Config::default();
        let mut juego = Profile::new("Juego");
        juego.channel_mut(Channel::Chat).level = 30;
        juego.mic_volume = MicVolume::clamped(3);
        juego.eq_preset = EqPreset::clamped(2);
        juego.eq_custom = Some([EqLevel::clamped(25); 10]);
        config.add(juego.clone()).unwrap();
        let mut core = Core::new(config, false);
        core.on_device(DeviceEvent::Connected(Box::new(snapshot(4))));
        (core, juego)
    }

    fn nombres(core: &Core) -> Vec<&str> {
        core.config
            .profiles()
            .iter()
            .map(|p| p.name.as_str())
            .collect()
    }

    #[test]
    fn cargar_un_perfil_lo_aplica_al_dac_y_a_la_mezcla() {
        let (mut core, juego) = con_juego();
        let a = core.on_ui(MixCmd::LoadProfile("Juego".into()));
        assert_eq!(core.config.active().name, "Juego");
        assert_eq!(core.mix.channel(Channel::Chat).level, 30);
        assert!(a.contains(&Action::Mix(core.mix)));
        assert!(a.contains(&Action::Save));
        assert_eq!(dac(&a), juego.dac_settings());
        let d = core.dac.unwrap().settings;
        assert_eq!(d.eq_preset.get(), 2);
        assert_eq!(d.eq_bands[9].get(), 25);
        // El activo otra vez: nada.
        assert!(core.on_ui(MixCmd::LoadProfile("Juego".into())).is_empty());
        assert!(core.on_ui(MixCmd::LoadProfile("Nada".into())).is_empty());
    }

    #[test]
    fn sin_base_cargar_cambia_la_mezcla_y_el_dac_lo_recibe_al_conectar() {
        let mut config = Config::default();
        config.add(Profile::new("Juego")).unwrap();
        let mut core = Core::new(config, false);
        let a = core.on_ui(MixCmd::LoadProfile("Juego".into()));
        assert!(dac(&a).is_empty());
        assert_eq!(core.config.active().name, "Juego");
        assert!(a.contains(&Action::Save));
    }

    #[test]
    fn guardar_crea_uno_con_lo_actual_y_lo_activa() {
        let (mut core, _) = con_juego();
        core.on_ui(MixCmd::Level(Channel::Game, 55));
        let antes = core.config.active().clone();
        let a = core.on_ui(MixCmd::SaveProfile("  Noche ".into()));
        assert_eq!(nombres(&core), ["Predeterminado", "Juego", "Noche"]);
        assert_eq!(core.config.active().name, "Noche");
        assert_eq!(core.config.active().channels, antes.channels);
        assert_eq!(core.config.active().eq_custom, antes.eq_custom);
        assert!(dac(&a).is_empty()); // ya suena así
        assert!(a.contains(&Action::Save));
        // Nombre repetido o vacío: nada.
        assert!(core.on_ui(MixCmd::SaveProfile("Juego".into())).is_empty());
        assert!(core.on_ui(MixCmd::SaveProfile("  ".into())).is_empty());
        assert_eq!(core.config.profiles().len(), 3);
    }

    #[test]
    fn renombrar_mantiene_el_activo() {
        let (mut core, _) = con_juego();
        let a = core.on_ui(MixCmd::RenameProfile {
            old: "Predeterminado".into(),
            new: "Diario".into(),
        });
        assert_eq!(a, [Action::Save]);
        assert_eq!(nombres(&core), ["Diario", "Juego"]);
        assert_eq!(core.config.active().name, "Diario");
        let repetido = MixCmd::RenameProfile {
            old: "Diario".into(),
            new: "Juego".into(),
        };
        assert!(core.on_ui(repetido).is_empty());
    }

    #[test]
    fn borrar_el_activo_carga_el_primero_y_el_ultimo_no_se_borra() {
        let (mut core, _) = con_juego();
        core.on_ui(MixCmd::LoadProfile("Juego".into()));
        let a = core.on_ui(MixCmd::DeleteProfile("Juego".into()));
        assert_eq!(nombres(&core), ["Predeterminado"]);
        assert_eq!(core.config.active().name, "Predeterminado");
        assert_eq!(dac(&a), core.config.active().dac_settings());
        assert!(a.contains(&Action::Save));
        assert!(
            core.on_ui(MixCmd::DeleteProfile("Predeterminado".into()))
                .is_empty()
        );
    }

    #[test]
    fn los_ajustes_de_la_app_se_guardan() {
        let mut core = Core::new(Config::default(), false);
        for (cmd, check) in [
            (
                AppCmd::CloseToTray(false),
                (|c: &Config| !c.close_to_tray) as fn(&Config) -> bool,
            ),
            (AppCmd::ApplyOnConnect(false), |c| !c.apply_on_connect),
            (AppCmd::NotifyBattery(false), |c| !c.notify_battery),
            (AppCmd::NotifyConnection(false), |c| !c.notify_connection),
        ] {
            assert_eq!(core.on_ui(MixCmd::App(cmd)), [Action::Save]);
            assert!(check(&core.config));
            assert!(core.on_ui(MixCmd::App(cmd)).is_empty()); // ya estaba
        }
        // Los atiende la app (registro y Explorador), no el Core.
        assert!(core.on_ui(MixCmd::App(AppCmd::Autostart(true))).is_empty());
        assert!(core.on_ui(MixCmd::App(AppCmd::OpenDataFolder)).is_empty());
    }

    #[test]
    fn sin_avisos_no_hay_globos_pero_si_log() {
        let mut config = Config::default();
        config.notify_connection = false;
        config.notify_battery = false;
        let mut core = Core::new(config, false);
        core.on_device(DeviceEvent::Connected(Box::new(snapshot(0))));
        assert!(globos(&core.on_device(DeviceEvent::Disconnected)).is_empty());
        let a = core.on_device(DeviceEvent::Connected(Box::new(snapshot(0))));
        assert!(globos(&a).is_empty());
        let h = |raw, connected| {
            DeviceEvent::Event(Event::Headset(HeadsetStatus {
                headset_battery: Battery::clamped(raw),
                dock_battery: None,
                connected,
            }))
        };
        assert!(globos(&core.on_device(h(6, false))).is_empty());
        let a = core.on_device(h(1, true));
        assert!(globos(&a).is_empty());
        assert!(
            a.iter()
                .any(|a| matches!(a, Action::Log(m) if m.starts_with("AVISO")))
        );
    }

    #[test]
    fn borrar_otro_no_toca_el_dac() {
        let (mut core, _) = con_juego();
        let a = core.on_ui(MixCmd::DeleteProfile("Juego".into()));
        assert_eq!(a, [Action::Save]);
        assert_eq!(core.config.active().name, "Predeterminado");
    }
}
