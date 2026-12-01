//! Protocolo HID de la base / DAC del SteelSeries Arctis Nova Pro Wireless.
//!
//! Crate **sans-IO** y sin dependencias: construye paquetes y parsea reportes, pero
//! no abre ningún handle. El I/O real vive en otra crate (`device`).
//!
//! Referencia: `docs/02-protocolo-hid.md`.
//!
//! - [`consts`]: identidad USB, transporte y opcodes.
//! - [`values`]: valores válidos para el DAC (rangos y escaleras).
//! - [`Setting`]: escrituras (comandos por COL01), y su eco como evento.
//! - [`report`]: lecturas por COL01 (`Query` + dumps).
//! - [`Event`]: eventos asíncronos de COL02.

#![forbid(unsafe_code)]

pub mod consts;
mod event;
mod parse;
pub mod report;
mod setting;
pub mod values;

pub use event::Event;
pub use parse::ParseError;
pub use report::{BtStatus, HeadsetLink, HeadsetStatus, Query, StateDump, SystemDump, VersionInfo};
pub use setting::{Setting, eq_sequence};
