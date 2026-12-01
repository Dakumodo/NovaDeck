//! Hilo de guardado: escribe la configuración ~0,5 s después del último cambio
//! (los eventos del DAC llegan en ráfagas) y vacía lo pendiente al cerrar.

use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use store::{Config, Store};

use crate::log;

/// Espera tras el último cambio antes de escribir.
pub const DEBOUNCE: Duration = Duration::from_millis(500);

pub struct Saver {
    tx: Option<Sender<Config>>,
    thread: Option<JoinHandle<()>>,
}

impl Saver {
    pub fn spawn(store: Store) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel::<Config>();
        let thread = thread::Builder::new()
            .name("novadeck-save".into())
            .spawn(move || {
                let mut pending: Option<Config> = None;
                loop {
                    let msg = match pending {
                        Some(_) => rx.recv_timeout(DEBOUNCE),
                        None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                    };
                    match msg {
                        Ok(config) => pending = Some(config),
                        Err(RecvTimeoutError::Timeout) => write(&store, pending.take()),
                        Err(RecvTimeoutError::Disconnected) => {
                            write(&store, pending.take());
                            return;
                        }
                    }
                }
            })?;
        Ok(Self {
            tx: Some(tx),
            thread: Some(thread),
        })
    }

    /// Programa el guardado de `config`.
    pub fn save(&self, config: Config) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(config);
        }
    }

    /// Escribe lo pendiente y termina el hilo.
    pub fn finish(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        self.tx = None; // cerrar el canal hace que el hilo escriba lo pendiente y salga
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        self.stop();
    }
}

fn write(store: &Store, config: Option<Config>) {
    if let Some(config) = config
        && let Err(e) = store.save_config(&config)
    {
        log::info(format!("ERROR guardando la configuración: {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agrupa_y_vacia_al_cerrar() {
        let dir = std::env::temp_dir().join(format!("novadeck-saver-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Store::at(&dir);
        let saver = Saver::spawn(store.clone()).unwrap();
        let mut c = Config::default();
        for v in 1..=10 {
            c.active_mut().mic_volume = protocol::values::MicVolume::clamped(v);
            saver.save(c.clone());
        }
        saver.finish(); // sin esperar al debounce: se escribe al cerrar
        assert_eq!(store.load_config().unwrap(), c);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
