//! Interfaz de NovaDeck con Win32 + Direct2D/DirectWrite (decisión D2).
//!
//! - [`geom`], [`widgets`], [`theme`], [`icon`]: lógica pura (geometría, valores de los
//!   controles, colores, trazados de iconos), sin `unsafe` y testeable.
//! - `gfx`: dibujo con Direct2D/DirectWrite (`unsafe` aislado aquí).
//! - `win`: ventana, bucle de mensajes, DPI, ratón, teclado y [`Waker`] (`unsafe` aislado
//!   aquí).
//! - [`View`]: lo que una pantalla implementa; no toca Win32.
//! - `tray`: icono de bandeja, globos y menú (`unsafe` aislado aquí).
//! - `filedlg`: diálogo para elegir un `.exe` (`unsafe` aislado aquí).
//! - `quit`: cerrar desde fuera la app abierta (`--salir`; `unsafe` aislado aquí).
//! - [`model`]: lógica de los controles compartida por [`mezcla`] (ventana, etapa 1a) y
//!   [`panel`] (panel de la bandeja, etapa 1b).

mod ajustes;
mod appicon;
pub mod auriculares;
mod autostart;
mod controls;
pub mod device;
pub mod ecualizador;
mod filedlg;
pub mod geom;
mod gfx;
pub mod icon;
pub mod mezcla;
pub mod model;
pub mod panel;
pub mod perfiles;
pub mod principal;
mod quit;
mod sidebar;
pub mod textfield;
pub mod theme;
mod tray;
pub mod widgets;
mod win;

pub use gfx::{Align, Canvas, Font};
pub use quit::request_quit;
pub use win::{Key, Shell, TrayOptions, View, Waker, activate_existing, run, run_tray};
