//! Hilo de audio: único que toca CoreAudio (COM es por hilo, doc 03 §5).
//!
//! - Al arrancar, si quedó la marca "sucio" (cierre inesperado), devuelve los volúmenes
//!   originales por ejecutable y la borra.
//! - Aplica la mezcla con cada cambio, reutilizando la lista de sesiones; la vuelve a
//!   enumerar cada [`REFRESH`] para recoger apps nuevas.
//! - Mantiene en disco los originales de lo que toca (marca "sucio").
//! - Al cerrar, devuelve todos los originales y borra la marca.
//! - Avisa de qué apps suenan en cada canal cuando eso cambia (para la pantalla), con
//!   su nombre legible e icono, que se sacan del ejecutable una sola vez por app.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use mixer::{Channel, Mix, Rules};
use store::{Originals, Store, collect_originals};
use ui::geom::Pixels;
use ui::mezcla::AppChip;
use winaudio::{
    Applier, AudioSessions, CoreAudio, SessionInfo, app_details, restore_by_exe, running_apps,
};

use crate::log;

/// Cada cuánto se vuelven a enumerar las sesiones (apps que empiezan a sonar).
pub const REFRESH: Duration = Duration::from_secs(5);

/// Órdenes al hilo de audio.
pub enum AudioCmd {
    Mix(Mix),
    /// Asignaciones nuevas (el usuario movió una app de canal).
    Rules(Rules),
    /// Listar las apps abiertas con ventana (botón "+"): responde con
    /// [`AudioEvent::Running`].
    ListRunning,
}

/// Avisos del hilo de audio.
pub enum AudioEvent {
    /// Apps que suenan en cada canal (cada vez que cambia).
    Apps(AppsByChannel),
    /// Apps abiertas con ventana, de la más reciente a la menos, con nombre e icono.
    Running(Vec<AppChip>),
}

/// Lo que había en cola: solo cuentan la última mezcla y las últimas reglas; listar las
/// apps abiertas, una vez aunque se pidiera varias.
#[derive(Debug, Default)]
struct Pending {
    mix: Option<Mix>,
    rules: Option<Rules>,
    list_running: bool,
}

/// Junta `first` con lo que ya esté en cola, sin esperar.
fn drain(first: AudioCmd, rx: &Receiver<AudioCmd>) -> Pending {
    let mut p = Pending::default();
    let mut next = Some(first);
    while let Some(cmd) = next {
        match cmd {
            AudioCmd::Mix(m) => p.mix = Some(m),
            AudioCmd::Rules(r) => p.rules = Some(r),
            AudioCmd::ListRunning => p.list_running = true,
        }
        next = rx.try_recv().ok();
    }
    p
}

/// Apps con sesión de audio en cada canal, en el orden de [`Channel::ALL`].
pub type AppsByChannel = [Vec<AppChip>; 4];

/// Lado de los iconos que se extraen: nítidos a 16–20 DIP hasta escala 150–200 %.
const ICON_PX: u32 = 32;

pub struct Audio {
    tx: Option<Sender<AudioCmd>>,
    thread: Option<JoinHandle<()>>,
}

impl Audio {
    /// `on_event` recibe los avisos del hilo ([`AudioEvent`]).
    pub fn spawn(
        store: Store,
        rules: Rules,
        on_event: impl FnMut(AudioEvent) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("novadeck-audio".into())
            .spawn(move || run(&store, rules, &rx, on_event))?;
        Ok(Self {
            tx: Some(tx),
            thread: Some(thread),
        })
    }

    pub fn send(&self, cmd: AudioCmd) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(cmd);
        }
    }

    /// Devuelve los volúmenes originales y termina el hilo.
    pub fn finish(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        self.tx = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run(
    store: &Store,
    mut rules: Rules,
    rx: &Receiver<AudioCmd>,
    mut on_event: impl FnMut(AudioEvent),
) {
    let mut audio = match CoreAudio::new() {
        Ok(a) => a,
        Err(e) => {
            log::info(format!(
                "ERROR: sin CoreAudio, no habrá mezcla por app: {e}"
            ));
            return;
        }
    };
    restore_leftovers(store, &mut audio);

    let mut applier = Applier::new();
    let mut sessions: Vec<SessionInfo> = Vec::new();
    let mut mix: Option<Mix> = None;
    let mut saved = Originals::new();
    let mut next_refresh = Instant::now();
    let mut apps = AppsByChannel::default();
    // Hay que recalcular qué apps suenan en cada canal (lista o reglas nuevas).
    let mut regroup = false;
    let mut chips = Chips::default();

    loop {
        let wait = next_refresh.saturating_duration_since(Instant::now());
        match rx.recv_timeout(wait) {
            Ok(first) => {
                let p = drain(first, rx);
                mix = p.mix.or(mix);
                if let Some(r) = p.rules {
                    rules = r;
                    regroup = true; // la pantalla lo ve ya, sin esperar al refresco
                }
                if p.list_running {
                    let running = running_apps()
                        .iter()
                        .map(|path| chips.get(file_name(path), path))
                        .collect();
                    on_event(AudioEvent::Running(running));
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if next_refresh <= Instant::now() {
            next_refresh = Instant::now() + REFRESH;
            match audio.sessions() {
                Ok(s) => sessions = s,
                Err(e) => log::info(format!("ERROR listando sesiones: {e}")),
            }
            regroup = true;
        }
        if std::mem::take(&mut regroup) {
            let now = apps_by_channel(&sessions, &rules, &mut |s: &SessionInfo| {
                chips.get(&s.exe, &s.path)
            });
            if now != apps {
                apps = now;
                on_event(AudioEvent::Apps(apps.clone()));
            }
        }
        // Hasta recibir la primera mezcla no se toca nada.
        let Some(m) = mix else { continue };
        let r = applier.apply_to(&mut sessions, &mut audio, &rules, &m);
        // Los cambios normales no se anotan (con la rueda llegan decenas por segundo).
        if r.failed > 0 {
            log::info(format!(
                "audio: {} cambiadas, {} fallidas",
                r.changed, r.failed
            ));
        }
        sync_dirty(store, &applier, &mut saved);
    }

    match applier.restore_all(&mut audio) {
        Ok(n) => log::info(format!("audio: {n} apps con su volumen original")),
        Err(e) => log::info(format!("ERROR restaurando volúmenes: {e}")),
    }
    if let Err(e) = store.clear_originals() {
        log::info(format!("ERROR borrando la marca de volúmenes: {e}"));
    }
}

/// Nombre e icono por ejecutable (en minúsculas): se extraen la primera vez y se guardan.
#[derive(Default)]
struct Chips(HashMap<String, AppChip>);

impl Chips {
    fn get(&mut self, exe: &str, path: &str) -> AppChip {
        self.0
            .entry(exe.to_lowercase())
            .or_insert_with(|| chip(exe, path))
            .clone()
    }
}

fn chip(exe: &str, path: &str) -> AppChip {
    let d = app_details(path, ICON_PX);
    AppChip {
        exe: exe.to_string(),
        name: if d.name.is_empty() {
            exe.trim_end_matches(".exe").to_string()
        } else {
            d.name
        },
        icon: d.icon.map(|i| {
            Arc::new(Pixels {
                width: i.width,
                height: i.height,
                bgra: i.bgra,
            })
        }),
    }
}

/// `C:\...\Discord.exe` → `Discord.exe`.
fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// Apps (una por ejecutable, por orden alfabético de nombre) que suenan en cada canal.
/// `chip_for` da el nombre e icono de una sesión.
fn apps_by_channel(
    sessions: &[SessionInfo],
    rules: &Rules,
    chip_for: &mut impl FnMut(&SessionInfo) -> AppChip,
) -> AppsByChannel {
    let mut exes: [Vec<&SessionInfo>; 4] = Default::default();
    for s in sessions.iter().filter(|s| !s.exe.is_empty()) {
        let c = rules.classify(&s.exe);
        let i = Channel::ALL.iter().position(|&x| x == c).unwrap_or(0);
        if !exes[i].iter().any(|e| e.exe.eq_ignore_ascii_case(&s.exe)) {
            exes[i].push(s);
        }
    }
    exes.map(|list| {
        let mut chips: Vec<AppChip> = list.into_iter().map(&mut *chip_for).collect();
        chips.sort_by_key(|c| c.name.to_lowercase());
        chips
    })
}

/// Cierre inesperado anterior: devolver volúmenes y borrar la marca.
fn restore_leftovers(store: &Store, audio: &mut impl AudioSessions) {
    match store.load_originals() {
        Ok(Some(originals)) => {
            match restore_by_exe(audio, &originals) {
                Ok(n) => log::info(format!(
                    "cierre inesperado anterior: {n} apps recuperan su volumen"
                )),
                Err(e) => log::info(format!("ERROR restaurando el cierre anterior: {e}")),
            }
            let _ = store.clear_originals();
        }
        Ok(None) => {}
        Err(e) => log::info(format!("ERROR leyendo volúmenes originales: {e}")),
    }
}

/// Mantiene el archivo de originales igual a lo que hay tocado.
fn sync_dirty(store: &Store, applier: &Applier, saved: &mut Originals) {
    let now = collect_originals(
        applier
            .originals()
            .values()
            .map(|o| (o.exe.as_str(), o.volume)),
    );
    if now == *saved {
        return;
    }
    let result = if now.is_empty() {
        store.clear_originals()
    } else {
        store.save_originals(&now)
    };
    match result {
        Ok(()) => *saved = now,
        Err(e) => log::info(format!("ERROR guardando volúmenes originales: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(exe: &str) -> SessionInfo {
        SessionInfo {
            path: String::new(),
            key: exe.into(),
            pid: 1,
            exe: exe.into(),
            volume: 1.0,
        }
    }

    #[test]
    fn apps_agrupadas_por_canal_sin_repetir() {
        let mut rules = Rules::default(); // sin regla: Game
        rules.assign("Discord.exe", Channel::Chat);
        let sessions = [
            session("steam.exe"),
            session("Discord.exe"),
            session("chrome.exe"),
            session("chrome.exe"), // dos pestañas, una app
            session("System.exe"),
            session(""),
        ];
        let mut extraidas = 0;
        let mut chip_for = |s: &SessionInfo| {
            extraidas += 1;
            AppChip::named(s.exe.trim_end_matches(".exe"))
        };
        let apps = apps_by_channel(&sessions, &rules, &mut chip_for);
        let names = |i: usize| apps[i].iter().map(|c| c.name.as_str()).collect::<Vec<_>>();
        assert_eq!(names(0), ["chrome", "steam", "System"]); // sin regla: Game
        assert_eq!(names(1), ["Discord"]);
        assert!(apps[2].is_empty() && apps[3].is_empty());
        assert_eq!(extraidas, 4); // chrome una sola vez aunque tenga dos sesiones
    }

    #[test]
    fn la_cola_se_junta_en_la_ultima_mezcla_y_las_ultimas_reglas() {
        let (tx, rx) = mpsc::channel();
        let mut m1 = Mix::default();
        m1.game.level = 10;
        let mut m2 = Mix::default();
        m2.game.level = 20;
        let mut r = Rules::default();
        r.assign("discord.exe", Channel::Chat);
        tx.send(AudioCmd::Rules(Rules::default())).unwrap();
        tx.send(AudioCmd::Mix(m2)).unwrap();
        tx.send(AudioCmd::Rules(r.clone())).unwrap();
        let p = drain(AudioCmd::Mix(m1), &rx);
        assert_eq!(p.mix, Some(m2));
        assert_eq!(p.rules, Some(r));
        assert!(!p.list_running);
    }

    #[test]
    fn pedir_las_apps_abiertas_se_junta_con_lo_demas() {
        let (tx, rx) = mpsc::channel();
        tx.send(AudioCmd::ListRunning).unwrap();
        tx.send(AudioCmd::ListRunning).unwrap();
        let p = drain(AudioCmd::Mix(Mix::default()), &rx);
        assert!(p.list_running);
        assert_eq!(p.mix, Some(Mix::default()));
    }
}
