//! Colores del diseño B "Consola de mezcla" (lienzo de propuestas).

#![forbid(unsafe_code)]

/// Color sRGB `0xRRGGBB` con opacidad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub rgb: u32,
    pub alpha: f32,
}

impl Color {
    pub const fn hex(rgb: u32) -> Self {
        Self { rgb, alpha: 1.0 }
    }

    pub const fn with_alpha(self, alpha: f32) -> Self {
        Self { alpha, ..self }
    }
}

pub const BG: Color = Color::hex(0x111318);
/// Barra lateral, un punto más oscura que el fondo.
pub const SIDEBAR: Color = Color::hex(0x0D0F13);
pub const SURFACE: Color = Color::hex(0x181B21);
pub const BORDER: Color = Color::hex(0x262A32);
pub const TRACK: Color = Color::hex(0x23272F);
pub const RAISED: Color = Color::hex(0x1F232A);
pub const TEXT: Color = Color::hex(0xECEEF1);
pub const TEXT_2: Color = Color::hex(0xA3A9B2);
pub const TEXT_3: Color = Color::hex(0x8C929B);
pub const DIM: Color = Color::hex(0x6E747D);
pub const DETENT: Color = Color::hex(0x3A404A);
pub const THUMB: Color = Color::hex(0xF4F6F8);
pub const GRIP: Color = Color::hex(0xB8BEC6);
pub const MUTED: Color = Color::hex(0xFF9A8F);
pub const ACCENT: Color = Color::hex(0x46D9B5);
/// Texto sobre el color de acento (botón principal).
pub const ON_ACCENT: Color = Color::hex(0x0B0D10);

/// Panel de la bandeja: un punto más claro que la ventana, para flotar sobre el escritorio.
pub const PANEL: Color = Color::hex(0x14171C);
pub const PANEL_CARD: Color = Color::hex(0x1A1E24);
pub const PANEL_BORDER: Color = Color::hex(0x2A2F38);
pub const PANEL_TRACK: Color = Color::hex(0x262B33);

pub const GAME: Color = Color::hex(0x5AB8FF);
pub const CHAT: Color = Color::hex(0xFFA24C);
pub const MEDIA: Color = Color::hex(0xB494FF);
pub const AUX: Color = Color::hex(0x6FD69A);

/// Fondo suave de un color (iconos, avatares, botón activo).
pub const fn soft(c: Color) -> Color {
    c.with_alpha(0.14)
}
