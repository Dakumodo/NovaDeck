//! Ajustes de la pantalla del DAC: el aparato no deja leerlos (doc 02 §4.9), así que
//! NovaDeck recuerda el último valor conocido y lo aplica al conectar (decisión de Jose,
//! 2026-12-01). Desconocido = `None`; nunca se pisa un valor conocido con desconocido.

use std::fmt::Write as _;

use protocol::Setting;
use protocol::values::{HomeScreen, ScreenBrightness, Timeout};

use crate::ini::Section;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScreenSettings {
    pub brightness: Option<ScreenBrightness>,
    pub dim: Option<Timeout>,
    pub home: Option<HomeScreen>,
}

impl ScreenSettings {
    /// Lo que se escribe al DAC al conectar: solo lo conocido (brillo, atenuar, inicio).
    pub fn dac_settings(&self) -> Vec<Setting> {
        [
            self.brightness.map(Setting::ScreenBrightness),
            self.dim.map(Setting::ScreenDim),
            self.home.map(Setting::HomeScreen),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// `[pantalla]`; lo inválido o ausente queda desconocido.
    pub(crate) fn from_section(section: &Section<'_>) -> Self {
        let number = |key| section.get(key).and_then(|v| v.trim().parse::<u8>().ok());
        Self {
            brightness: number("brillo").and_then(ScreenBrightness::new),
            dim: number("atenuar").and_then(Timeout::new),
            home: match section.get("inicio").map(|v| v.trim().to_lowercase()) {
                Some(v) if v == "detallada" => Some(HomeScreen::Detailed),
                Some(v) if v == "simple" => Some(HomeScreen::Simple),
                _ => None,
            },
        }
    }

    /// La sección `[pantalla]` con las claves conocidas.
    pub(crate) fn write_section(&self, out: &mut String) {
        out.push_str(
            "\n# Pantalla del DAC (no se puede leer del aparato): se aplica al conectar.\n\
             # brillo = 1–10, atenuar = 0–6 (nunca, 1, 5, 10, 15, 30, 60 min), \
             inicio = detallada | simple\n[pantalla]\n",
        );
        if let Some(b) = self.brightness {
            let _ = writeln!(out, "brillo = {}", b.get());
        }
        if let Some(d) = self.dim {
            let _ = writeln!(out, "atenuar = {}", d.get());
        }
        if let Some(h) = self.home {
            let text = match h {
                HomeScreen::Detailed => "detallada",
                HomeScreen::Simple => "simple",
            };
            let _ = writeln!(out, "inicio = {text}");
        }
    }
}
