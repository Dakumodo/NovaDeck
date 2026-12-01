//! Abrir los dos handles del DAC. Trait para poder testear el hilo con aparatos falsos.

use std::io;

use hidapi::HidApi;

use crate::Transport;
use crate::hid::{self, HidTransport};

/// Los dos handles abiertos de la base.
pub struct Ports<P> {
    /// COL01: petición / respuesta y escrituras.
    pub commands: P,
    /// COL02: eventos.
    pub events: P,
}

/// Sabe abrir la base.
pub trait Connector {
    type Port: Transport + Send + 'static;

    /// `Ok(None)` = la base no está conectada.
    fn open(&mut self) -> io::Result<Option<Ports<Self::Port>>>;
}

/// Conector real con `hidapi`.
#[derive(Default)]
pub struct HidConnector {
    api: Option<HidApi>,
}

impl Connector for HidConnector {
    type Port = HidTransport;

    fn open(&mut self) -> io::Result<Option<Ports<HidTransport>>> {
        let api = match &mut self.api {
            Some(api) => {
                api.refresh_devices()
                    .map_err(|e| io::Error::other(e.to_string()))?;
                api
            }
            none => none.insert(hid::api()?),
        };
        if hid::present(api) != (true, true) {
            return Ok(None);
        }
        Ok(Some(Ports {
            commands: HidTransport::open_commands(api)?,
            events: HidTransport::open_events(api)?,
        }))
    }
}
