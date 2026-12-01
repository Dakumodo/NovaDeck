//! I/O con la base del Arctis Nova Pro Wireless.
//!
//! - [`Device`]: hilo único dueño del HID (conexión, sincronización, escrituras agrupadas,
//!   escucha de COL02, modo Sonar, reconexión). Es lo que usa la app.
//! - [`Transport`] y [`Connector`]: traits finos, para testear con aparatos falsos.
//! - [`query`]: petición / respuesta por COL01 (doc 02 §1).
//! - [`hid`] y [`HidConnector`]: implementación real con `hidapi`.

#![forbid(unsafe_code)]

mod coalesce;
mod connector;
pub mod hid;
mod query;
mod transport;
mod worker;

pub use connector::{Connector, HidConnector, Ports};
pub use query::{QueryError, READ_TIMEOUT_MS, RESPONSE_TIMEOUT, query, query_within};
pub use transport::Transport;
pub use worker::{Device, DeviceEvent, Sink, Snapshot, Timing};
