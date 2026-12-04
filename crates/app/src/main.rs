//! NovaDeck (etapa 1b): app de bandeja. Ventana Mezcla y panel rápido conectados al
//! DAC y al audio reales, con log en la consola.
//!
//! - La X oculta la ventana; se sale desde el menú del icono (clic derecho → Salir),
//!   que hace el cierre limpio: guardar → devolver volúmenes de apps → desactivar modo
//!   Sonar (doc 02 §6).
//! - `--oculto`: arranca solo en la bandeja. `--segundos N`: cierre limpio automático.
//! - Abrir NovaDeck otra vez trae al frente la ventana del que ya corre.
//!
//! Hilos: ventanas (aquí vive el [`Core`]: decide y pinta), dispositivo (+ escucha
//! COL02), audio y guardado. Los hilos de dispositivo y audio dejan sus avisos en un
//! canal y despiertan la ventana con un [`Waker`]; nada de locks. Ventana y panel
//! comparten la app (`Rc<RefCell>`, mismo hilo).
//!
//! En release no abre consola: el log va a `%APPDATA%\NovaDeck\novadeck.log`.

// Sin consola en release (en debug se deja para ver el log al desarrollar).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod core;
mod instance;
mod log;
mod saver;

use std::cell::RefCell;
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use device::{Device, DeviceEvent, HidConnector, Timing};
use mixer::Channel;
use protocol::values::ChatMix;
use store::Store;
use ui::mezcla::{AppCmd, AppSettings, DacLink, MixCmd, MixState};
use ui::panel::Panel;
use ui::principal::Principal;
use ui::{Canvas, Key, Shell, TrayOptions, View, Waker};

use crate::audio::{AppsByChannel, Audio, AudioCmd, AudioEvent};
use crate::core::{Action, Core, Link};
use crate::saver::Saver;

enum AppMsg {
    Device(DeviceEvent),
    Audio(AudioEvent),
}

fn main() -> ExitCode {
    log::init();
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            log::info(format!("ERROR: {e}"));
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let store = Store::in_appdata()?;
    // `--salir`: cerrar la NovaDeck abierta (cierre limpio) y esperar a que termine.
    if std::env::args().any(|a| a == "--salir") {
        return quit_running(&store);
    }
    log::to_file(store.dir());
    log::info(format!("NovaDeck {}", env!("CARGO_PKG_VERSION")));
    let Some(_lock) = instance::acquire(store.dir())? else {
        if ui::activate_existing() {
            log::info("NovaDeck ya está corriendo: se trae su ventana al frente.");
        } else {
            log::info("NovaDeck ya está corriendo.");
        }
        return Ok(());
    };
    // Sin archivo de configuración = primer arranque: el perfil adoptará el DAC.
    let first_run = !store.dir().join(Store::CONFIG_FILE).exists();
    let config = store.load_config()?;
    log::info(format!("configuración: {}", store.dir().display()));

    let waker = Waker::new();
    let shell = Shell::new();
    let (tx, rx) = mpsc::channel();
    let saver = Saver::spawn(store.clone())?;
    saver.save(config.clone()); // deja el archivo creado y normalizado
    let audio = {
        let (tx, waker) = (tx.clone(), waker.clone());
        Audio::spawn(store.clone(), config.rules.clone(), move |e| {
            let _ = tx.send(AppMsg::Audio(e));
            waker.wake();
        })?
    };
    let device = {
        let waker = waker.clone();
        Device::spawn(HidConnector::default(), Timing::default(), move |e| {
            let _ = tx.send(AppMsg::Device(e));
            waker.wake();
        })?
    };

    // `--segundos N`: cierre limpio automático (pruebas sin interacción).
    let seconds = std::env::args()
        .skip_while(|a| a != "--segundos")
        .nth(1)
        .map(|s| s.parse::<u64>())
        .transpose()?;
    if let Some(s) = seconds {
        let waker = waker.clone();
        thread::Builder::new()
            .name("novadeck-quit".into())
            .spawn(move || {
                thread::sleep(Duration::from_secs(s));
                waker.close();
            })?;
        log::info(format!("Cierre limpio automático en {s} s."));
    }
    let start_hidden = std::env::args().any(|a| a == "--oculto");
    let tray_hint_seen = config.tray_hint_seen;

    let app = Rc::new(RefCell::new(App::new(
        Core::new(config, first_run),
        store.dir().to_path_buf(),
        rx,
        Handles {
            device,
            audio,
            saver,
        },
        shell.clone(),
    )));
    {
        let mut a = app.borrow_mut();
        let actions = a.core.startup();
        a.execute(actions);
        a.refresh();
    }
    let views = ui::run_tray(
        Window::<false>(app.clone()),
        Window::<true>(app.clone()),
        &waker,
        &shell,
        TrayOptions {
            start_hidden,
            close_hint: !tray_hint_seen,
        },
    );
    // Cierre limpio también si las ventanas fallaron.
    app.borrow_mut().shutdown();
    views?;
    Ok(())
}

/// `--salir`: pide a la NovaDeck abierta que salga y espera (hasta 20 s) a que suelte el
/// bloqueo de instancia, es decir, a que termine su cierre limpio.
fn quit_running(store: &Store) -> Result<(), Box<dyn std::error::Error>> {
    if !ui::request_quit() {
        println!("NovaDeck no está abierta.");
        return Ok(());
    }
    for _ in 0..200 {
        if instance::acquire(store.dir())?.is_some() {
            println!("NovaDeck cerrada.");
            return Ok(());
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err("NovaDeck no terminó de cerrarse en 20 s".into())
}

/// Mandos de los demás hilos.
struct Handles {
    device: Device,
    audio: Audio,
    saver: Saver,
}

/// La app en el hilo de las ventanas: Core + las dos vistas + mandos de los demás hilos.
struct App {
    core: Core,
    principal: Principal,
    panel: Panel,
    rx: Receiver<AppMsg>,
    apps: AppsByChannel,
    /// Canal del botón "+" pulsado, mientras el diálogo de archivos está abierto.
    pick_for: Option<Channel>,
    /// `None` tras el cierre ordenado.
    handles: Option<Handles>,
    shell: Shell,
    /// Carpeta de configuración (`%APPDATA%\NovaDeck`), para el botón de Ajustes.
    data_dir: PathBuf,
}

impl App {
    fn new(
        core: Core,
        data_dir: PathBuf,
        rx: Receiver<AppMsg>,
        handles: Handles,
        shell: Shell,
    ) -> Self {
        let principal = Principal::new(MixState::default(), &core.config.section);
        Self {
            core,
            data_dir,
            principal,
            panel: Panel::new(MixState::default()),
            rx,
            apps: AppsByChannel::default(),
            pick_for: None,
            handles: Some(handles),
            shell,
        }
    }

    fn execute(&mut self, actions: Vec<Action>) {
        for a in actions {
            match a {
                Action::Log(msg) => log::info(msg),
                Action::Notify {
                    title,
                    text,
                    warning,
                } => self.shell.notify(&title, &text, warning),
                a => {
                    let Some(h) = &self.handles else { continue };
                    match a {
                        Action::Dac(s) => h.device.write(s),
                        Action::Mix(m) => h.audio.send(AudioCmd::Mix(m)),
                        Action::Rules(r) => h.audio.send(AudioCmd::Rules(r)),
                        Action::Resync => h.device.resync(),
                        Action::Save => h.saver.save(self.core.config.clone()),
                        Action::Log(_) | Action::Notify { .. } => {}
                    }
                }
            }
        }
    }

    /// Pasa la app `exe` a la lista de `to` en la copia local (por orden de nombre, como
    /// la manda el hilo de audio).
    fn move_chip(&mut self, exe: &str, to: Channel) {
        let mut moved = None;
        for list in &mut self.apps {
            if let Some(k) = list.iter().position(|c| c.exe.eq_ignore_ascii_case(exe)) {
                moved = Some(list.remove(k));
            }
        }
        let Some(chip) = moved else { return };
        let i = Channel::ALL.iter().position(|&c| c == to).unwrap_or(0);
        let list = &mut self.apps[i];
        list.push(chip);
        list.sort_by_key(|c| c.name.to_lowercase());
    }

    /// Lo que muestran las vistas, sacado del Core.
    fn view_state(&self) -> MixState {
        let core = &self.core;
        let p = core.config.active();
        MixState {
            dac: match core.link {
                Link::Searching => DacLink::Searching,
                Link::Connected => DacLink::Connected,
            },
            master: core.dac.map(|d| d.master),
            master_muted: core.master_muted(),
            chatmix: ChatMix::from_pair(core.mix.chatmix_game, core.mix.chatmix_chat),
            channels: Channel::ALL.map(|c| p.channel(c)),
            apps: self.apps.clone(),
            mic_volume: p.mic_volume,
            mic_muted: core.dac.map(|d| d.mic_muted),
            stream_mix: p.stream_mix,
            headset: core.dac.map(|d| d.headset),
            profile: p.name.clone(),
            profiles: core
                .config
                .profiles()
                .iter()
                .map(|p| p.name.clone())
                .collect(),
            eq_preset: p.eq_preset,
            device: core.dac.map(|d| d.settings),
            firmware: core.firmware.clone(),
            app: AppSettings {
                autostart: self.shell.autostart(),
                apply_on_connect: core.config.apply_on_connect,
                close_to_tray: core.config.close_to_tray,
                notify_battery: core.config.notify_battery,
                notify_connection: core.config.notify_connection,
            },
        }
    }

    /// Texto del icono de la bandeja.
    fn tip(&self) -> String {
        match (self.core.link, self.core.dac) {
            (Link::Connected, Some(d)) if d.headset.connected => format!(
                "NovaDeck · general {} % · auriculares {} %",
                d.master.percent(),
                d.headset.headset_battery.percent()
            ),
            (Link::Connected, Some(d)) => {
                format!("NovaDeck · general {} %", d.master.percent())
            }
            _ => "NovaDeck · buscando la base".into(),
        }
    }

    fn refresh(&mut self) -> bool {
        let state = self.view_state();
        self.shell.set_tip(&self.tip());
        self.shell.set_close_to_tray(state.app.close_to_tray);
        self.shell.set_profiles(&state.profiles, &state.profile);
        let a = self.principal.set_state(state.clone());
        let b = self.panel.set_state(state);
        a || b
    }

    /// Tras una entrada: ejecutar lo que pidió el usuario y repintar si hace falta.
    fn after_input(&mut self, changed: bool) -> bool {
        let mut cmds = self.principal.take_commands();
        cmds.extend(self.panel.take_commands());
        if cmds.is_empty() {
            return changed;
        }
        for cmd in cmds {
            match &cmd {
                MixCmd::OpenMain => {
                    self.shell.show_main();
                    continue;
                }
                // "+": primero la lista de apps abiertas (la prepara el hilo de audio).
                MixCmd::PickExe(c) => {
                    self.pick_for = Some(*c);
                    if let Some(h) = &self.handles {
                        h.audio.send(AudioCmd::ListRunning);
                    }
                    continue;
                }
                // Registro de Windows y Explorador: aquí, no en el Core.
                MixCmd::App(AppCmd::Autostart(on)) => {
                    self.shell.set_autostart(*on);
                    continue;
                }
                MixCmd::App(AppCmd::OpenDataFolder) => {
                    self.shell.open_folder(&self.data_dir);
                    continue;
                }
                MixCmd::BrowseExe(c) => {
                    self.pick_for = Some(*c);
                    self.shell.pick_exe();
                    continue;
                }
                MixCmd::PickedApp { exe, channel } => {
                    self.pick_for = None;
                    self.move_chip(exe, *channel);
                    let actions = self.core.on_exe_picked(exe, *channel);
                    self.execute(actions);
                    continue;
                }
                // La copia de apps cambia ya: el hilo de audio tarda en confirmarlo y
                // el siguiente `refresh` no debe devolverla a su tira anterior.
                MixCmd::Assign { exe, channel } => self.move_chip(exe, *channel),
                _ => {}
            }
            let actions = self.core.on_ui(cmd);
            self.execute(actions);
        }
        self.refresh() || changed
    }

    fn wake(&mut self) -> bool {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                AppMsg::Device(e) => {
                    let actions = self.core.on_device(e);
                    self.execute(actions);
                }
                AppMsg::Audio(AudioEvent::Apps(apps)) => self.apps = apps,
                AppMsg::Audio(AudioEvent::Running(running)) => {
                    // Solo si el botón "+" sigue esperando la lista.
                    if let Some(channel) = self.pick_for {
                        self.principal.mezcla_mut().open_picker(channel, running);
                    }
                }
            }
        }
        if self.shell.close_hint_shown() {
            let actions = self.core.on_tray_hint_shown();
            self.execute(actions);
        }
        // Perfil elegido en el menú de la bandeja.
        if let Some(name) = self.shell.take_profile_choice() {
            let actions = self.core.on_ui(MixCmd::LoadProfile(name));
            self.execute(actions);
        }
        // Se cerró el diálogo del botón "+" (cancelar no deja ruta).
        if let Some(path) = self.shell.take_picked()
            && let Some(channel) = self.pick_for.take()
        {
            let actions = self.core.on_exe_picked(&path, channel);
            self.execute(actions);
        }
        self.refresh()
    }

    /// Cierre limpio (una sola vez): guardar → devolver volúmenes → modo Sonar fuera.
    fn shutdown(&mut self) {
        let Some(h) = self.handles.take() else {
            return;
        };
        log::info("Cerrando…");
        h.saver.save(self.core.config.clone());
        h.saver.finish();
        h.audio.finish();
        // General silenciado: devolverle su volumen antes de soltar el DAC.
        for a in self.core.on_shutdown() {
            if let Action::Dac(s) = a {
                h.device.write(s);
            }
        }
        h.device.shutdown();
        log::info("Cerrado limpio.");
    }
}

/// Una de las dos ventanas sobre la app compartida: `PANEL = false` es la ventana
/// Mezcla, `true` el panel de la bandeja. Cada llamada toma la app un momento y la
/// suelta antes de volver (lo que afecta a otras ventanas va encolado por el `Shell`).
struct Window<const PANEL: bool>(Rc<RefCell<App>>);

impl<const PANEL: bool> Window<PANEL> {
    /// Ejecuta `f` sobre la vista de esta ventana y luego lo que pidió el usuario.
    fn input(&self, f: impl FnOnce(&mut dyn View) -> bool) -> bool {
        let mut app = self.0.borrow_mut();
        let changed = if PANEL {
            f(&mut app.panel)
        } else {
            f(&mut app.principal)
        };
        app.after_input(changed)
    }
}

impl<const PANEL: bool> View for Window<PANEL> {
    fn title(&self) -> &str {
        "NovaDeck"
    }
    fn size(&self) -> (f32, f32) {
        let app = self.0.borrow();
        if PANEL {
            app.panel.size()
        } else {
            app.principal.size()
        }
    }
    fn min_size(&self) -> (f32, f32) {
        let app = self.0.borrow();
        if PANEL {
            app.panel.min_size()
        } else {
            app.principal.min_size()
        }
    }
    fn zoom(&self, w: f32, h: f32) -> f32 {
        let app = self.0.borrow();
        if PANEL {
            app.panel.zoom(w, h)
        } else {
            app.principal.zoom(w, h)
        }
    }
    fn resize(&mut self, w: f32, h: f32) {
        let mut app = self.0.borrow_mut();
        if PANEL {
            app.panel.resize(w, h);
        } else {
            app.principal.resize(w, h);
        }
    }
    fn paint(&mut self, c: &Canvas<'_>, w: f32, h: f32) {
        let mut app = self.0.borrow_mut();
        if PANEL {
            app.panel.paint(c, w, h);
        } else {
            app.principal.paint(c, w, h);
        }
    }
    fn mouse_down(&mut self, x: f32, y: f32) -> bool {
        self.input(|v| v.mouse_down(x, y))
    }
    fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        self.input(|v| v.mouse_move(x, y))
    }
    fn mouse_up(&mut self, x: f32, y: f32) -> bool {
        let r = self.input(|v| v.mouse_up(x, y));
        // Al soltar, el estado del Core vuelve a mandar en el control arrastrado.
        self.0.borrow_mut().refresh() || r
    }
    fn mouse_leave(&mut self) -> bool {
        self.input(|v| v.mouse_leave())
    }
    fn wheel(&mut self, x: f32, y: f32, n: i32) -> bool {
        self.input(|v| v.wheel(x, y, n))
    }
    fn key(&mut self, k: Key, shift: bool) -> bool {
        self.input(|v| v.key(k, shift))
    }
    fn text(&mut self, s: &str) -> bool {
        self.input(|v| v.text(s))
    }
    fn wake(&mut self) -> bool {
        self.0.borrow_mut().wake()
    }
    fn shown(&mut self) {
        if PANEL {
            let mut app = self.0.borrow_mut();
            app.panel.reset();
            app.refresh();
        }
    }
    fn end_session(&mut self) {
        // Windows se apaga: no se vuelve de `run_tray`, hay que cerrar aquí.
        self.0.borrow_mut().shutdown();
    }
}
