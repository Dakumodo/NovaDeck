//! Sesiones de audio de Windows (doc 03 §1, §4, §5).
//!
//! - [`AudioSessions`]: trait fino sobre CoreAudio, para testear con implementaciones falsas.
//! - [`Applier`]: lógica pura que aplica la mezcla y recuerda los volúmenes originales
//!   para devolverlos (doc 03 §4).
//! - [`pick_apps`]: apps abiertas con ventana (botón "+" de Mezcla).
//! - [`CoreAudio`]: implementación real. **Usarla siempre desde el mismo hilo** (COM se
//!   inicializa por hilo y sus objetos no son `Send`).
//!
//! La app no procesa audio: solo fija el volumen de cada sesión (decisión D14).

mod appinfo;
mod apply;
mod com;
mod running;

use std::io;

pub use appinfo::{AppDetails, AppIcon, app_details};
pub use apply::{Applier, ApplyReport, Original, restore_by_exe};
pub use com::CoreAudio;
pub use running::{TopWindow, pick_apps, running_apps};

/// Una sesión de audio de una app.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionInfo {
    /// Identificador único de la sesión (`GetSessionInstanceIdentifier`).
    pub key: String,
    pub pid: u32,
    /// Nombre del ejecutable, p. ej. `Discord.exe`. Vacío si no se pudo leer.
    pub exe: String,
    /// Ruta completa del ejecutable (para su nombre e icono). Vacía si no se pudo leer.
    pub path: String,
    /// Volumen actual de la sesión (0–1).
    pub volume: f32,
}

/// Acceso a las sesiones de audio.
pub trait AudioSessions {
    /// Sesiones actuales (sin la de sonidos del sistema ni las caducadas).
    fn sessions(&mut self) -> io::Result<Vec<SessionInfo>>;

    /// Fija el volumen (0–1) de una sesión listada por [`sessions`](Self::sessions).
    fn set_volume(&mut self, key: &str, volume: f32) -> io::Result<()>;
}
