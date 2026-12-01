//! Lógica de la mezcla por aplicación (doc 03). Sin dependencias y sin I/O.
//!
//! La app **no procesa audio**: el sonido llega al DAC tal cual y la ecualización la hace
//! el DAC. Lo único que la app decide es el volumen de cada sesión de Windows, de forma
//! lineal (como el mezclador de volumen de Windows) y sin rampas (decisión D14).
//!
//! - [`classify`]: qué canal le toca a cada proceso.
//! - [`Mix`]: niveles de canal + ChatMix → volumen de cada sesión.

#![forbid(unsafe_code)]

pub mod classify;
mod mix;

pub use classify::{Channel, Classification, Rules};
pub use mix::{ChannelLevel, Mix};
