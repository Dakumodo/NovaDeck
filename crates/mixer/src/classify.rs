//! Clasificación de procesos en canales (doc 03 §1):
//! 1. regla explícita `exe → canal` (o `exe → sin asignar`), si existe;
//! 2. si está en la lista de ignorados, no se toca nunca;
//! 3. si no, la política por defecto.
//!
//! Los nombres de ejecutable se comparan sin distinguir mayúsculas (Windows).

use std::collections::{HashMap, HashSet};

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

/// Qué hacer con la sesión de audio de un proceso.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Classification {
    /// La app fija su volumen según el canal.
    Channel(Channel),
    /// La app no lo toca y le devuelve su volumen original.
    Unassigned,
    /// En la lista de ignorados: no se toca nunca.
    Ignored,
}

impl Classification {
    /// ¿Debe la app fijar el volumen de esta sesión?
    pub fn channel(self) -> Option<Channel> {
        match self {
            Self::Channel(c) => Some(c),
            Self::Unassigned | Self::Ignored => None,
        }
    }
}

/// Canal de las apps sin regla: Game, el audio principal del DAC (Jose, 2026-11-30).
pub const DEFAULT_CHANNEL: Channel = Channel::Game;

/// Reglas de asignación.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rules {
    /// `None` = "sin asignar" explícito para ese exe.
    explicit: HashMap<String, Option<Channel>>,
    ignored: HashSet<String>,
    /// Canal para los procesos sin regla; `None` = no tocarlos.
    default: Option<Channel>,
}

/// Reglas vacías con las apps sin regla en [`DEFAULT_CHANNEL`].
impl Default for Rules {
    fn default() -> Self {
        Self::new(Some(DEFAULT_CHANNEL))
    }
}

fn key(exe: &str) -> String {
    exe.trim().to_lowercase()
}

impl Rules {
    /// Reglas vacías con esta política por defecto.
    pub fn new(default: Option<Channel>) -> Self {
        Self {
            explicit: HashMap::new(),
            ignored: HashSet::new(),
            default,
        }
    }

    pub fn default_channel(&self) -> Option<Channel> {
        self.default
    }

    pub fn set_default_channel(&mut self, default: Option<Channel>) {
        self.default = default;
    }

    /// Asigna `exe` a un canal, o a "sin asignar" con `None`.
    pub fn assign(&mut self, exe: &str, channel: Option<Channel>) {
        self.explicit.insert(key(exe), channel);
    }

    /// Quita la regla explícita: vuelve a la política por defecto.
    pub fn clear(&mut self, exe: &str) {
        self.explicit.remove(&key(exe));
    }

    pub fn ignore(&mut self, exe: &str) {
        self.ignored.insert(key(exe));
    }

    pub fn unignore(&mut self, exe: &str) {
        self.ignored.remove(&key(exe));
    }

    /// "Todo a Sin asignar": regla explícita `None` para cada exe dado.
    pub fn unassign_all<'a>(&mut self, exes: impl IntoIterator<Item = &'a str>) {
        for exe in exes {
            self.assign(exe, None);
        }
    }

    pub fn classify(&self, exe: &str) -> Classification {
        let k = key(exe);
        if let Some(&rule) = self.explicit.get(&k) {
            return rule.map_or(Classification::Unassigned, Classification::Channel);
        }
        if self.ignored.contains(&k) {
            return Classification::Ignored;
        }
        self.default
            .map_or(Classification::Unassigned, Classification::Channel)
    }

    /// Reglas explícitas, ordenadas por exe (para guardarlas de forma estable).
    pub fn assignments(&self) -> Vec<(&str, Option<Channel>)> {
        let mut v: Vec<_> = self
            .explicit
            .iter()
            .map(|(exe, &ch)| (exe.as_str(), ch))
            .collect();
        v.sort_unstable_by_key(|&(exe, _)| exe);
        v
    }

    /// Lista de ignorados, ordenada.
    pub fn ignored(&self) -> Vec<&str> {
        let mut v: Vec<_> = self.ignored.iter().map(String::as_str).collect();
        v.sort_unstable();
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orden_regla_ignorados_defecto() {
        let mut r = Rules::new(Some(Channel::Game));
        r.assign("Discord.exe", Some(Channel::Chat));
        r.ignore("obs64.exe");
        r.ignore("discord.exe"); // la regla explícita gana
        assert_eq!(
            r.classify("discord.exe"),
            Classification::Channel(Channel::Chat)
        );
        assert_eq!(r.classify("OBS64.EXE"), Classification::Ignored);
        assert_eq!(
            r.classify("game.exe"),
            Classification::Channel(Channel::Game)
        );
    }

    #[test]
    fn sin_asignar_explicito_y_por_defecto() {
        let mut r = Rules::new(None);
        assert_eq!(r.classify("x.exe"), Classification::Unassigned);
        r.set_default_channel(Some(Channel::Media));
        r.assign("x.exe", None);
        assert_eq!(r.classify("x.exe"), Classification::Unassigned);
        assert_eq!(r.classify("x.exe").channel(), None);
        r.clear("X.exe");
        assert_eq!(r.classify("x.exe"), Classification::Channel(Channel::Media));
    }

    #[test]
    fn todo_a_sin_asignar() {
        let mut r = Rules::new(Some(Channel::Game));
        r.assign("spotify.exe", Some(Channel::Media));
        r.unassign_all(["spotify.exe", "game.exe"]);
        assert_eq!(r.classify("spotify.exe"), Classification::Unassigned);
        assert_eq!(r.classify("game.exe"), Classification::Unassigned);
        assert_eq!(
            r.classify("otro.exe"),
            Classification::Channel(Channel::Game)
        );
    }

    #[test]
    fn recorrer_reglas_ordenadas() {
        let mut r = Rules::default();
        r.assign("Zoom.exe", Some(Channel::Chat));
        r.assign("app.exe", None);
        r.ignore("obs64.exe");
        r.ignore("b.exe");
        assert_eq!(
            r.assignments(),
            [("app.exe", None), ("zoom.exe", Some(Channel::Chat))]
        );
        assert_eq!(r.ignored(), ["b.exe", "obs64.exe"]);
    }

    #[test]
    fn por_defecto_va_a_game() {
        let r = Rules::default();
        assert_eq!(r.default_channel(), Some(Channel::Game));
        assert_eq!(
            r.classify("cualquiera.exe"),
            Classification::Channel(Channel::Game)
        );
    }

    #[test]
    fn dejar_de_ignorar() {
        let mut r = Rules::new(None);
        r.ignore("a.exe");
        r.unignore(" A.EXE ");
        assert_eq!(r.classify("a.exe"), Classification::Unassigned);
    }
}
