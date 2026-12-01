//! Hilo del dispositivo: único dueño de los handles HID (D3, doc 02 §4.5 y §6).
//!
//! - **Hilo del dispositivo**: conecta, sincroniza, escribe (agrupando por ajuste),
//!   reafirma el modo Sonar cada 60 s y reintenta cada 2 s si se pierde la base.
//! - **Hilo de escucha**: lee COL02 y pasa los eventos al hilo del dispositivo.
//!
//! Se comunica con el resto de la app por canales de `std` (D5): órdenes con
//! [`Device::write`] y avisos por [`Device::events`].

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use protocol::consts::PACKET_LEN;
use protocol::{
    Event, HeadsetStatus, ParseError, Query, Setting, StateDump, SystemDump, VersionInfo,
};

use crate::connector::{Connector, Ports};
use crate::{Transport, coalesce, query};

/// Tiempos del hilo.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    /// Espera entre intentos de conexión.
    pub reconnect: Duration,
    /// Cada cuánto se reafirma el modo Sonar (doc 02 §4.6).
    pub sonar_refresh: Duration,
    /// Timeout de cada lectura de COL02: lo que tarda la escucha en ver que debe parar.
    pub listen_timeout_ms: i32,
    /// Espera antes de una relectura pedida: con el headset recién conectado el DAC aún
    /// devuelve sus versiones a cero (verificado el 2026-12-01).
    pub resync_delay: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            reconnect: Duration::from_secs(2),
            sonar_refresh: Duration::from_secs(60),
            listen_timeout_ms: 250,
            resync_delay: Duration::from_secs(3),
        }
    }
}

/// Estado del DAC leído al conectar.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub version: VersionInfo,
    pub state: StateDump,
    pub system: SystemDump,
    pub headset: HeadsetStatus,
}

/// Avisos del hilo del dispositivo.
#[derive(Debug, PartialEq)]
pub enum DeviceEvent {
    /// Conectado y sincronizado; el modo Sonar ya está activo.
    Connected(Box<Snapshot>),
    /// Respuesta a [`Device::resync`]: el aparato releído (sigue conectado).
    Resynced(Box<Snapshot>),
    /// La base no está o se perdió. Las escrituras se descartan hasta reconectar.
    Disconnected,
    /// Evento de COL02.
    Event(Event),
    /// Reporte de COL02 que no se pudo interpretar (para el log).
    BadReport(ParseError),
    /// Fallo al abrir o sincronizar (para el log). Se reintenta solo.
    Error(String),
}

enum Input {
    Write(Setting),
    /// Releer el aparato (p. ej. al encenderse los auriculares).
    Resync,
    Shutdown,
    /// Reporte de la escucha de la conexión `u64`.
    Report(u64, Result<Event, ParseError>),
    /// La escucha de la conexión `u64` perdió el aparato.
    Lost(u64),
}

/// Receptor de avisos: lo llama el hilo del dispositivo, desde ese hilo.
pub type Sink = Box<dyn FnMut(DeviceEvent) + Send>;

/// Manejador del hilo. Al soltarlo, desactiva el modo Sonar y cierra.
pub struct Device {
    tx: Sender<Input>,
    thread: Option<JoinHandle<()>>,
}

impl Device {
    /// Arranca el hilo. Cada aviso se entrega a `sink` (p. ej. reenviándolo al canal de
    /// la app o a la interfaz).
    pub fn spawn<C>(
        connector: C,
        timing: Timing,
        sink: impl FnMut(DeviceEvent) + Send + 'static,
    ) -> io::Result<Self>
    where
        C: Connector + Send + 'static,
    {
        let (tx, rx) = mpsc::channel();
        let worker = Worker {
            connector,
            timing,
            rx,
            tx: tx.clone(),
            sink: Box::new(sink),
            generation: 0,
            reported: None,
        };
        let thread = thread::Builder::new()
            .name("novadeck-device".into())
            .spawn(move || worker.run())?;
        Ok(Self {
            tx,
            thread: Some(thread),
        })
    }

    /// Encola una escritura. Si el aparato no está conectado, se descarta.
    pub fn write(&self, setting: Setting) {
        let _ = self.tx.send(Input::Write(setting));
    }

    /// Pide releer el aparato; con base responde con [`DeviceEvent::Resynced`] pasado
    /// [`Timing::resync_delay`]. Varias peticiones seguidas se juntan en una.
    pub fn resync(&self) {
        let _ = self.tx.send(Input::Resync);
    }

    /// Escribe lo pendiente, desactiva el modo Sonar, cierra y espera al hilo.
    pub fn shutdown(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        if let Some(thread) = self.thread.take() {
            let _ = self.tx.send(Input::Shutdown);
            let _ = thread.join();
        }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(PartialEq)]
enum Flow {
    Continue,
    Stop,
}

/// Último aviso de estado emitido, para no repetirlo en cada reintento.
#[derive(PartialEq)]
enum Reported {
    Disconnected,
    Error(String),
}

struct Link<P> {
    cmd: P,
    generation: u64,
    stop: Arc<AtomicBool>,
    listener: Option<JoinHandle<()>>,
}

impl<P> Link<P> {
    fn stop_listener(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.listener.take() {
            let _ = h.join();
        }
    }
}

struct Worker<C: Connector> {
    connector: C,
    timing: Timing,
    rx: Receiver<Input>,
    tx: Sender<Input>,
    sink: Sink,
    generation: u64,
    reported: Option<Reported>,
}

impl<C: Connector> Worker<C> {
    fn run(mut self) {
        loop {
            let flow = match self.connect() {
                Some(link) => self.serve(link),
                None => self.wait_disconnected(),
            };
            if flow == Flow::Stop {
                return;
            }
        }
    }

    fn emit(&mut self, e: DeviceEvent) {
        (self.sink)(e);
    }

    /// Emite un aviso de estado solo si cambia.
    fn report(&mut self, r: Reported) {
        if self.reported.as_ref() == Some(&r) {
            return;
        }
        self.emit(match &r {
            Reported::Disconnected => DeviceEvent::Disconnected,
            Reported::Error(msg) => DeviceEvent::Error(msg.clone()),
        });
        self.reported = Some(r);
    }

    /// Abre, sincroniza, arranca la escucha y activa el modo Sonar (doc 02 §6).
    fn connect(&mut self) -> Option<Link<C::Port>> {
        let Ports {
            commands: mut cmd,
            events,
        } = match self.connector.open() {
            Ok(Some(ports)) => ports,
            Ok(None) => {
                self.report(Reported::Disconnected);
                return None;
            }
            Err(e) => {
                self.report(Reported::Error(format!("no se pudo abrir la base: {e}")));
                return None;
            }
        };
        let snapshot = match sync(&mut cmd) {
            Ok(s) => s,
            Err(e) => {
                self.report(Reported::Error(format!("fallo al sincronizar: {e}")));
                return None;
            }
        };

        self.generation += 1;
        let stop = Arc::new(AtomicBool::new(false));
        let listener = {
            let (generation, tx, stop) = (self.generation, self.tx.clone(), stop.clone());
            let timeout = self.timing.listen_timeout_ms;
            thread::Builder::new()
                .name("novadeck-col02".into())
                .spawn(move || listen(events, generation, tx, stop, timeout))
        };
        let listener = match listener {
            Ok(h) => h,
            Err(e) => {
                self.report(Reported::Error(format!("no se pudo crear la escucha: {e}")));
                return None;
            }
        };
        let mut link = Link {
            cmd,
            generation: self.generation,
            stop,
            listener: Some(listener),
        };
        if let Err(e) = sonar(&mut link.cmd, true) {
            link.stop_listener();
            self.report(Reported::Error(format!(
                "no se pudo activar el modo Sonar: {e}"
            )));
            return None;
        }
        self.reported = None;
        self.emit(DeviceEvent::Connected(Box::new(snapshot)));
        Some(link)
    }

    /// Sin aparato: descarta escrituras y espera hasta el próximo intento.
    fn wait_disconnected(&mut self) -> Flow {
        let deadline = Instant::now() + self.timing.reconnect;
        loop {
            let wait = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(wait) {
                Ok(Input::Shutdown) | Err(RecvTimeoutError::Disconnected) => return Flow::Stop,
                Ok(_) => {} // escrituras descartadas; reportes de una conexión vieja
                Err(RecvTimeoutError::Timeout) => return Flow::Continue,
            }
        }
    }

    /// Conectado: atiende órdenes y eventos hasta perder el aparato o salir.
    fn serve(&mut self, mut link: Link<C::Port>) -> Flow {
        let mut pending: Vec<Setting> = Vec::new();
        let mut next_refresh = Instant::now() + self.timing.sonar_refresh;
        // Relectura pedida y cuándo toca (varias peticiones se juntan en una).
        let mut resync_at: Option<Instant> = None;
        loop {
            let now = Instant::now();
            if resync_at.is_some_and(|t| t <= now) {
                resync_at = None;
                match sync(&mut link.cmd) {
                    Ok(s) => self.emit(DeviceEvent::Resynced(Box::new(s))),
                    Err(e) => self.emit(DeviceEvent::Error(format!("fallo al releer: {e}"))),
                }
            }
            let due = resync_at.map_or(next_refresh, |t| t.min(next_refresh));
            let wait = due.saturating_duration_since(Instant::now());
            let first = match self.rx.recv_timeout(wait) {
                Ok(input) => input,
                Err(RecvTimeoutError::Timeout) => {
                    if next_refresh <= Instant::now() {
                        next_refresh = Instant::now() + self.timing.sonar_refresh;
                        if sonar(&mut link.cmd, true).is_err() {
                            return self.lose(link);
                        }
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => {
                    close(link);
                    return Flow::Stop;
                }
            };
            // Lo que ya esté en cola se atiende de una vez: así se agrupan las escrituras.
            let mut next = Some(first);
            while let Some(input) = next {
                match input {
                    Input::Write(s) => coalesce::push(&mut pending, s),
                    Input::Resync => {
                        resync_at.get_or_insert(Instant::now() + self.timing.resync_delay);
                    }
                    Input::Report(g, r) if g == link.generation => self.emit(match r {
                        Ok(e) => DeviceEvent::Event(e),
                        Err(e) => DeviceEvent::BadReport(e),
                    }),
                    Input::Lost(g) if g == link.generation => return self.lose(link),
                    Input::Report(..) | Input::Lost(..) => {}
                    Input::Shutdown => {
                        let _ = flush(&mut link.cmd, &mut pending);
                        close(link);
                        return Flow::Stop;
                    }
                }
                next = self.rx.try_recv().ok();
            }
            if flush(&mut link.cmd, &mut pending).is_err() {
                return self.lose(link);
            }
        }
    }

    fn lose(&mut self, mut link: Link<C::Port>) -> Flow {
        link.stop_listener();
        self.report(Reported::Disconnected);
        Flow::Continue
    }
}

/// Las cuatro lecturas de sincronización (doc 02 §6).
fn sync(cmd: &mut impl Transport) -> Result<Snapshot, Box<dyn std::error::Error>> {
    Ok(Snapshot {
        version: VersionInfo::parse(&query(cmd, Query::Version)?)?,
        state: StateDump::parse(&query(cmd, Query::State)?)?,
        system: SystemDump::parse(&query(cmd, Query::System)?)?,
        headset: HeadsetStatus::parse(&query(cmd, Query::Headset)?)?,
    })
}

/// Modo Sonar on (`0x8D` y luego `0x49`) u off (en orden inverso).
fn sonar(cmd: &mut impl Transport, on: bool) -> io::Result<()> {
    let order = if on {
        [Setting::SonarIcon(true), Setting::SonarChatMix(true)]
    } else {
        [Setting::SonarChatMix(false), Setting::SonarIcon(false)]
    };
    for s in order {
        cmd.write(&s.encode())?;
    }
    Ok(())
}

fn flush(cmd: &mut impl Transport, pending: &mut Vec<Setting>) -> io::Result<()> {
    for s in pending.drain(..) {
        cmd.write(&s.encode())?;
    }
    Ok(())
}

/// Salida limpia: modo Sonar off (sin centrar el ChatMix, doc 02 §6) y escucha parada.
fn close<P: Transport>(mut link: Link<P>) {
    let _ = sonar(&mut link.cmd, false);
    link.stop_listener();
}

fn listen<P: Transport>(
    mut port: P,
    generation: u64,
    tx: Sender<Input>,
    stop: Arc<AtomicBool>,
    timeout_ms: i32,
) {
    let mut buf = [0u8; PACKET_LEN];
    while !stop.load(Ordering::Relaxed) {
        match port.read(&mut buf, timeout_ms) {
            Ok(0) => {}
            Ok(n) => {
                let report = Input::Report(generation, Event::parse(&buf[..n]));
                if tx.send(report).is_err() {
                    return;
                }
            }
            Err(_) => {
                let _ = tx.send(Input::Lost(generation));
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use protocol::values::HeadphoneVolume;

    use super::*;

    /// Respuesta de 64 bytes.
    fn packet(bytes: &[u8]) -> Vec<u8> {
        let mut p = bytes.to_vec();
        p.resize(PACKET_LEN, 0);
        p
    }

    fn response(opcode: u8) -> Option<Vec<u8>> {
        let mut state = vec![6, 0x20, 0, 29, 2, 0, 0];
        state.extend([20; 10]);
        state.extend([10, 0, 2, 100, 100, 100, 0, 100, 100]);
        let mut version = vec![6, 0x10];
        version.extend(b"0000.003.0820001.029.0270002.002.0010002.001.000");
        Some(packet(&match opcode {
            0x10 => version,
            0x20 => state,
            0xB0 => vec![6, 0xB0, 0, 0, 4, 1, 2, 8, 10, 0, 0, 1, 4, 1, 8, 8],
            0xB7 => vec![6, 0xB7, 6, 8, 8],
            _ => return None,
        }))
    }

    type Log = Arc<Mutex<Vec<Vec<u8>>>>;

    /// Puerto falso: COL01 responde a las lecturas y apunta lo escrito; COL02 lee de un
    /// canal (`None` = aparato desenchufado).
    enum Port {
        Cmd {
            log: Log,
            replies: VecDeque<Vec<u8>>,
        },
        Events(Receiver<Option<Vec<u8>>>),
    }

    impl Transport for Port {
        fn write(&mut self, packet: &[u8]) -> io::Result<()> {
            match self {
                Port::Cmd { log, replies } => {
                    log.lock().unwrap().push(packet.to_vec());
                    if packet[2..].iter().all(|&b| b == 0)
                        && let Some(r) = response(packet[1])
                    {
                        replies.push_back(r);
                    }
                    Ok(())
                }
                Port::Events(_) => unreachable!(),
            }
        }

        fn read(&mut self, buf: &mut [u8], timeout_ms: i32) -> io::Result<usize> {
            match self {
                Port::Cmd { replies, .. } => Ok(replies.pop_front().map_or(0, |r| {
                    buf[..r.len()].copy_from_slice(&r);
                    r.len()
                })),
                Port::Events(rx) => {
                    match rx.recv_timeout(Duration::from_millis(timeout_ms as u64)) {
                        Ok(Some(r)) => {
                            buf[..r.len()].copy_from_slice(&r);
                            Ok(r.len())
                        }
                        Ok(None) | Err(RecvTimeoutError::Disconnected) => {
                            Err(io::Error::other("desenchufado"))
                        }
                        Err(RecvTimeoutError::Timeout) => Ok(0),
                    }
                }
            }
        }
    }

    struct Fake {
        results: VecDeque<io::Result<Option<Ports<Port>>>>,
    }

    impl Connector for Fake {
        type Port = Port;
        fn open(&mut self) -> io::Result<Option<Ports<Port>>> {
            self.results.pop_front().unwrap_or(Ok(None))
        }
    }

    /// Un aparato falso: su registro de escrituras y el emisor de sus eventos.
    fn aparato() -> (Log, Sender<Option<Vec<u8>>>, Ports<Port>) {
        let log = Log::default();
        let (tx, rx) = mpsc::channel();
        let ports = Ports {
            commands: Port::Cmd {
                log: log.clone(),
                replies: VecDeque::new(),
            },
            events: Port::Events(rx),
        };
        (log, tx, ports)
    }

    fn timing() -> Timing {
        Timing {
            reconnect: Duration::from_millis(10),
            sonar_refresh: Duration::from_secs(60),
            listen_timeout_ms: 10,
            resync_delay: Duration::from_millis(150),
        }
    }

    /// Arranca el hilo con un conector falso; los avisos llegan por el canal devuelto.
    fn lanzar(
        results: impl IntoIterator<Item = io::Result<Option<Ports<Port>>>>,
    ) -> (Device, Receiver<DeviceEvent>) {
        let (tx, rx) = mpsc::channel();
        let fake = Fake {
            results: results.into_iter().collect(),
        };
        let d = Device::spawn(fake, timing(), move |e| {
            let _ = tx.send(e);
        })
        .unwrap();
        (d, rx)
    }

    fn next(rx: &Receiver<DeviceEvent>) -> DeviceEvent {
        rx.recv_timeout(Duration::from_secs(5))
            .expect("el hilo no avisó a tiempo")
    }

    fn esperar_escritura(log: &Log, p: &[u8]) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if log.lock().unwrap().iter().any(|w| w.starts_with(p)) {
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("no se escribió {p:02X?}");
    }

    fn cabeceras(log: &Log) -> Vec<[u8; 3]> {
        log.lock()
            .unwrap()
            .iter()
            .map(|w| [w[0], w[1], w[2]])
            .collect()
    }

    #[test]
    fn conecta_sincroniza_activa_sonar_y_al_salir_lo_desactiva() {
        let (log, _ev, ports) = aparato();
        let (d, rx) = lanzar([Ok(Some(ports))]);
        let DeviceEvent::Connected(s) = next(&rx) else {
            panic!("se esperaba Connected")
        };
        assert_eq!(s.state.headphone_volume.get(), 29);
        assert_eq!(s.version.headset(), Some("0002.002.001"));
        assert!(s.headset.connected);

        d.shutdown();
        assert_eq!(
            cabeceras(&log),
            [
                [6, 0x10, 0],
                [6, 0x20, 0],
                [6, 0xB0, 0],
                [6, 0xB7, 0],
                [6, 0x8D, 1],
                [6, 0x49, 1],
                [6, 0x49, 0],
                [6, 0x8D, 0],
            ]
        );
    }

    #[test]
    fn escribe_y_reenvia_eventos() {
        let (log, ev, ports) = aparato();
        let (d, rx) = lanzar([Ok(Some(ports))]);
        assert!(matches!(next(&rx), DeviceEvent::Connected(_)));

        d.write(Setting::HeadphoneVolume(HeadphoneVolume::clamped(20)));
        esperar_escritura(&log, &[6, 0x25, 20]);

        ev.send(Some(packet(&[7, 0x25, 10]))).unwrap();
        assert_eq!(
            next(&rx),
            DeviceEvent::Event(Event::Setting(Setting::HeadphoneVolume(
                HeadphoneVolume::clamped(10)
            )))
        );
        ev.send(Some(packet(&[7, 0x25, 99]))).unwrap();
        assert!(matches!(next(&rx), DeviceEvent::BadReport(_)));
    }

    #[test]
    fn relee_el_aparato_a_peticion() {
        let (log, _ev, ports) = aparato();
        let (d, rx) = lanzar([Ok(Some(ports))]);
        assert!(matches!(next(&rx), DeviceEvent::Connected(_)));
        let antes = log.lock().unwrap().len();
        d.resync();
        // Espera antes de releer: el DAC aún no tiene las versiones del headset recién
        // conectado (verificado el 2026-12-01).
        assert!(
            rx.recv_timeout(Duration::from_millis(60)).is_err(),
            "releyó sin esperar"
        );
        let DeviceEvent::Resynced(s) = next(&rx) else {
            panic!("se esperaba Resynced")
        };
        assert_eq!(s.version.headset(), Some("0002.002.001"));
        // Una relectura = las cuatro consultas de la sincronización, sin tocar Sonar.
        let nuevas: Vec<_> = cabeceras(&log)[antes..].to_vec();
        assert_eq!(
            nuevas,
            [[6, 0x10, 0], [6, 0x20, 0], [6, 0xB0, 0], [6, 0xB7, 0]]
        );
    }

    #[test]
    fn reconecta_tras_desenchufar() {
        let (_log1, ev1, ports1) = aparato();
        let (_log2, _ev2, ports2) = aparato();
        let (_d, rx) = lanzar([Ok(Some(ports1)), Ok(None), Ok(Some(ports2))]);
        assert!(matches!(next(&rx), DeviceEvent::Connected(_)));
        ev1.send(None).unwrap();
        assert_eq!(next(&rx), DeviceEvent::Disconnected);
        assert!(matches!(next(&rx), DeviceEvent::Connected(_)));
    }

    #[test]
    fn sin_aparato_las_escrituras_se_descartan() {
        let (d, rx) = lanzar([]);
        assert_eq!(next(&rx), DeviceEvent::Disconnected);
        d.write(Setting::SonarIcon(true));
        d.shutdown(); // no se cuelga
    }
}
