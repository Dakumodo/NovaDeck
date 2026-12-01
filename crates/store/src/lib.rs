//! Configuración y perfiles de NovaDeck en `%APPDATA%\NovaDeck\`.
//!
//! Formato de texto propio tipo INI, sin dependencias (decisión de Jose, 2026-11-30),
//! editable a mano con la app cerrada. Guardado **atómico**: se escribe un `.tmp` y se
//! renombra encima, así un corte a mitad nunca deja un archivo a medias.
//!
//! - [`Profile`]: sliders de apps, micro, Stream Mix, preset de EQ y curva personalizada.
//!   No guarda el ChatMix ni el master de auriculares: su fuente de verdad es el DAC.
//! - [`Config`]: perfiles + perfil activo + asignaciones (globales).
//! - [`Store`]: lectura y escritura de archivos, incluidos los volúmenes originales de
//!   las apps (marca "sucio" para restaurar tras un cierre inesperado, doc 03 §4).
//!
//! La carga es **tolerante**: líneas mal formadas se ignoran y los valores fuera de las
//! escaleras del DAC se ajustan (doc 03 §6). Nunca falla por el contenido.

#![forbid(unsafe_code)]

mod config;
mod files;
mod ini;
mod originals;
mod profile;
mod screen;

pub use config::{Config, ProfileError};
pub use files::Store;
pub use originals::{Originals, collect_originals, originals_to_text, parse_originals};
pub use profile::Profile;
pub use screen::ScreenSettings;
