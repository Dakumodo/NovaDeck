//! Clasificación de procesos en canales (doc 03 §1, D18): regla explícita `exe → canal`
//! si existe; si no, Game. No hay "sin asignar" ni ignorados: toda app está en uno de
//! los 4 canales.
//!
//! Los nombres de ejecutable se comparan sin distinguir mayúsculas (Windows).

use std::collections::HashMap;

/// Canal de la mezcla.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Channel {
    Game,
    Chat,
    Media,
    Aux,
}

impl Channel {
    pub const ALL: [Self; 4] = [Self::Game, Self::Chat, Self::Media, Self::Aux];
}

/// Canal de las apps sin regla: Game, el audio principal del DAC (Jose, 2026-11-30).
pub const DEFAULT_CHANNEL: Channel = Channel::Game;

/// Reglas de asignación: solo las apps que no van a [`DEFAULT_CHANNEL`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    explicit: HashMap<String, Channel>,
}

fn key(exe: &str) -> String {
    exe.trim().to_lowercase()
}

impl Rules {
    /// Asigna `exe` a un canal. A [`DEFAULT_CHANNEL`] borra la regla (es lo de por
    /// defecto y así el archivo queda limpio).
    pub fn assign(&mut self, exe: &str, channel: Channel) {
        if channel == DEFAULT_CHANNEL {
            self.explicit.remove(&key(exe));
        } else {
            self.explicit.insert(key(exe), channel);
        }
    }

    pub fn classify(&self, exe: &str) -> Channel {
        self.explicit
            .get(&key(exe))
            .copied()
            .unwrap_or(DEFAULT_CHANNEL)
    }

    /// Reglas explícitas, ordenadas por exe (para guardarlas de forma estable).
    pub fn assignments(&self) -> Vec<(&str, Channel)> {
        let mut v: Vec<_> = self
            .explicit
            .iter()
            .map(|(exe, &ch)| (exe.as_str(), ch))
            .collect();
        v.sort_unstable_by_key(|&(exe, _)| exe);
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sin_regla_va_a_game_y_la_regla_gana() {
        let mut r = Rules::default();
        assert_eq!(r.classify("x.exe"), Channel::Game);
        r.assign("Discord.exe", Channel::Chat);
        assert_eq!(r.classify("DISCORD.EXE"), Channel::Chat);
    }

    #[test]
    fn asignar_a_game_borra_la_regla() {
        let mut r = Rules::default();
        r.assign("spotify.exe", Channel::Media);
        r.assign("Spotify.exe", Channel::Game);
        assert!(r.assignments().is_empty());
        assert_eq!(r.classify("spotify.exe"), Channel::Game);
    }

    #[test]
    fn mayusculas_distintas_son_la_misma_regla() {
        let mut r = Rules::default();
        r.assign("discord.exe", Channel::Chat);
        r.assign(" Discord.exe ", Channel::Aux);
        assert_eq!(r.assignments(), [("discord.exe", Channel::Aux)]);
    }

    #[test]
    fn recorrer_reglas_ordenadas() {
        let mut r = Rules::default();
        r.assign("Zoom.exe", Channel::Chat);
        r.assign("app.exe", Channel::Media);
        assert_eq!(
            r.assignments(),
            [("app.exe", Channel::Media), ("zoom.exe", Channel::Chat)]
        );
    }
}
