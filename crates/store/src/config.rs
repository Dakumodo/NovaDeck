//! Configuración completa: perfiles, perfil activo, asignaciones e ignorados.
//!
//! Siempre hay al menos un perfil y el activo existe (invariante de [`Config`]).

use std::fmt;
use std::fmt::Write as _;

use mixer::{Channel, Rules};

use crate::ini::{self, Section};
use crate::profile::Profile;

/// Nombre del perfil que se crea si no hay ninguno.
pub const DEFAULT_PROFILE: &str = "Predeterminado";
/// Longitud máxima de un nombre de perfil, en caracteres.
pub const MAX_NAME_LEN: usize = 40;

const PROFILE_PREFIX: &str = "perfil ";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProfileError {
    /// Vacío, demasiado largo o con `[`, `]` o saltos de línea.
    InvalidName,
    NameTaken,
    NotFound,
    /// No se puede borrar el único perfil.
    LastProfile,
}

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidName => "nombre de perfil no válido",
            Self::NameTaken => "ya existe un perfil con ese nombre",
            Self::NotFound => "no existe ese perfil",
            Self::LastProfile => "no se puede borrar el único perfil",
        })
    }
}

impl std::error::Error for ProfileError {}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    profiles: Vec<Profile>,
    active: usize,
    /// Asignaciones e ignorados, globales. Sin regla, la app va a Game.
    pub rules: Rules,
    /// Al conectar la base, escribir el perfil activo en el DAC. Si no, el perfil adopta
    /// lo que tenga el DAC.
    pub apply_on_connect: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            profiles: vec![Profile::new(DEFAULT_PROFILE)],
            active: 0,
            rules: Rules::default(),
            apply_on_connect: true,
        }
    }
}

fn channel_from(s: &str) -> Option<Option<Channel>> {
    match s.trim().to_lowercase().as_str() {
        "game" => Some(Some(Channel::Game)),
        "chat" => Some(Some(Channel::Chat)),
        "media" => Some(Some(Channel::Media)),
        "aux" => Some(Some(Channel::Aux)),
        "sin asignar" => Some(None),
        _ => None,
    }
}

fn channel_text(c: Option<Channel>) -> &'static str {
    match c {
        Some(Channel::Game) => "game",
        Some(Channel::Chat) => "chat",
        Some(Channel::Media) => "media",
        Some(Channel::Aux) => "aux",
        None => "sin asignar",
    }
}

fn clean_name(name: &str) -> Result<String, ProfileError> {
    let name = name.trim();
    let invalid = name.is_empty()
        || name.chars().count() > MAX_NAME_LEN
        || name.contains(['[', ']', '\n', '\r']);
    if invalid {
        Err(ProfileError::InvalidName)
    } else {
        Ok(name.to_string())
    }
}

impl Config {
    pub fn profiles(&self) -> &[Profile] {
        &self.profiles
    }

    pub fn active(&self) -> &Profile {
        &self.profiles[self.active]
    }

    pub fn active_mut(&mut self) -> &mut Profile {
        &mut self.profiles[self.active]
    }

    fn find(&self, name: &str) -> Option<usize> {
        let name = name.trim();
        self.profiles.iter().position(|p| p.name == name)
    }

    pub fn set_active(&mut self, name: &str) -> Result<(), ProfileError> {
        self.active = self.find(name).ok_or(ProfileError::NotFound)?;
        Ok(())
    }

    fn check_new_name(&self, name: &str) -> Result<String, ProfileError> {
        let name = clean_name(name)?;
        if self.find(&name).is_some() {
            return Err(ProfileError::NameTaken);
        }
        Ok(name)
    }

    /// Añade un perfil nuevo (no lo activa).
    pub fn add(&mut self, profile: Profile) -> Result<(), ProfileError> {
        let name = self.check_new_name(&profile.name)?;
        self.profiles.push(Profile { name, ..profile });
        Ok(())
    }

    /// Copia `source` con otro nombre (no lo activa).
    pub fn duplicate(&mut self, source: &str, new_name: &str) -> Result<(), ProfileError> {
        let i = self.find(source).ok_or(ProfileError::NotFound)?;
        let name = self.check_new_name(new_name)?;
        let copy = Profile {
            name,
            ..self.profiles[i].clone()
        };
        self.profiles.push(copy);
        Ok(())
    }

    pub fn rename(&mut self, old: &str, new_name: &str) -> Result<(), ProfileError> {
        let i = self.find(old).ok_or(ProfileError::NotFound)?;
        let name = clean_name(new_name)?;
        if self.find(&name).is_some_and(|j| j != i) {
            return Err(ProfileError::NameTaken);
        }
        self.profiles[i].name = name;
        Ok(())
    }

    /// Borra un perfil. Si era el activo, pasa a serlo el primero.
    pub fn delete(&mut self, name: &str) -> Result<(), ProfileError> {
        let i = self.find(name).ok_or(ProfileError::NotFound)?;
        if self.profiles.len() == 1 {
            return Err(ProfileError::LastProfile);
        }
        self.profiles.remove(i);
        if self.active == i {
            self.active = 0;
        } else if self.active > i {
            self.active -= 1;
        }
        Ok(())
    }

    /// Lee la configuración. Tolerante: nunca falla.
    pub fn parse(text: &str) -> Self {
        let sections = ini::parse(text);
        let mut profiles: Vec<Profile> = Vec::new();
        let mut active_name = None;
        let mut rules = Rules::default();
        let mut apply_on_connect = true;
        for section in &sections {
            match section.name {
                "general" => {
                    active_name = section.get("perfil_activo");
                    if let Some(b) = section
                        .get("aplicar_perfil_al_conectar")
                        .and_then(ini::boolean)
                    {
                        apply_on_connect = b;
                    }
                }
                "asignaciones" => read_assignments(section, &mut rules),
                "ignorados" => {
                    for exe in &section.lines {
                        rules.ignore(exe);
                    }
                }
                name => {
                    let Some(profile_name) = name.strip_prefix(PROFILE_PREFIX) else {
                        continue;
                    };
                    let Ok(profile_name) = clean_name(profile_name) else {
                        continue;
                    };
                    // Un nombre repetido: gana el primero.
                    if profiles.iter().all(|p| p.name != profile_name) {
                        profiles.push(Profile::from_section(&profile_name, section));
                    }
                }
            }
        }
        if profiles.is_empty() {
            profiles.push(Profile::new(DEFAULT_PROFILE));
        }
        let active = active_name
            .and_then(|n| profiles.iter().position(|p| p.name == n.trim()))
            .unwrap_or(0);
        Self {
            profiles,
            active,
            rules,
            apply_on_connect,
        }
    }

    /// Texto completo del archivo.
    pub fn to_text(&self) -> String {
        let mut out = String::from(
            "# NovaDeck — configuración. Se puede editar a mano con la app cerrada.\n\n",
        );
        let _ = writeln!(
            out,
            "[general]\nperfil_activo = {}\n\
             # si: al conectar la base se escribe el perfil en el DAC. no: el perfil adopta el DAC.\n\
             aplicar_perfil_al_conectar = {}\n",
            self.active().name,
            ini::yes_no(self.apply_on_connect)
        );
        out.push_str("# exe = game | chat | media | aux | sin asignar. Sin regla: game.\n");
        out.push_str("[asignaciones]\n");
        for (exe, channel) in self.rules.assignments() {
            let _ = writeln!(out, "{exe} = {}", channel_text(channel));
        }
        out.push_str("\n# Apps que NovaDeck no toca nunca, una por línea.\n[ignorados]\n");
        for exe in self.rules.ignored() {
            let _ = writeln!(out, "{exe}");
        }
        for p in &self.profiles {
            out.push('\n');
            p.write_section(&mut out);
        }
        out
    }
}

fn read_assignments(section: &Section<'_>, rules: &mut Rules) {
    for (exe, value) in section.pairs() {
        if let Some(channel) = channel_from(value) {
            rules.assign(exe, channel);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mixer::Classification;

    #[test]
    fn por_defecto_un_perfil_activo() {
        let c = Config::default();
        assert_eq!(c.profiles().len(), 1);
        assert_eq!(c.active().name, DEFAULT_PROFILE);
        assert_eq!(c.rules.default_channel(), Some(Channel::Game));
    }

    #[test]
    fn ida_y_vuelta_completa() {
        let mut c = Config::default();
        c.add(Profile::new("Juego")).unwrap();
        c.active_mut().channel_mut(Channel::Aux).level = 12;
        c.set_active("Juego").unwrap();
        c.rules.assign("Discord.exe", Some(Channel::Chat));
        c.rules.assign("raro=nombre.exe", None);
        c.rules.ignore("obs64.exe");
        c.apply_on_connect = false;
        let text = c.to_text();
        assert_eq!(Config::parse(&text), c);
    }

    #[test]
    fn texto_vacio_o_basura() {
        assert_eq!(Config::parse(""), Config::default());
        let c = Config::parse("@@@\n[perfil ]\n[perfil a[b]\n[general]\nperfil_activo = x");
        assert_eq!(c, Config::default());
    }

    #[test]
    fn activo_inexistente_y_nombres_repetidos() {
        let text =
            "[general]\nperfil_activo = Nadie\n[perfil A]\ngame = 10\n[perfil A]\ngame = 20\n";
        let c = Config::parse(text);
        assert_eq!(c.profiles().len(), 1);
        assert_eq!(c.active().name, "A");
        assert_eq!(c.active().channel(Channel::Game).level, 10);
    }

    #[test]
    fn asignaciones_invalidas_se_ignoran() {
        let c =
            Config::parse("[asignaciones]\na.exe = chat\nb.exe = altavoz\nc.exe = Sin Asignar\n");
        assert_eq!(
            c.rules.classify("a.exe"),
            Classification::Channel(Channel::Chat)
        );
        assert_eq!(
            c.rules.classify("b.exe"),
            Classification::Channel(Channel::Game)
        );
        assert_eq!(c.rules.classify("c.exe"), Classification::Unassigned);
    }

    #[test]
    fn crear_duplicar_renombrar_borrar() {
        let mut c = Config::default();
        assert_eq!(c.add(Profile::new("  ")), Err(ProfileError::InvalidName));
        assert_eq!(c.add(Profile::new("a]b")), Err(ProfileError::InvalidName));
        assert_eq!(
            c.add(Profile::new("x".repeat(41))),
            Err(ProfileError::InvalidName)
        );
        c.add(Profile::new(" Música ")).unwrap();
        assert_eq!(c.profiles()[1].name, "Música");
        assert_eq!(c.add(Profile::new("Música")), Err(ProfileError::NameTaken));

        c.duplicate("Música", "Música 2").unwrap();
        assert_eq!(c.duplicate("Nada", "z"), Err(ProfileError::NotFound));

        c.set_active("Música 2").unwrap();
        c.rename("Música 2", "Cine").unwrap();
        assert_eq!(c.active().name, "Cine");
        assert_eq!(c.rename("Cine", "Música"), Err(ProfileError::NameTaken));
        c.rename("Cine", "Cine").unwrap();

        c.delete("Cine").unwrap();
        assert_eq!(c.active().name, DEFAULT_PROFILE);
        c.set_active("Música").unwrap();
        c.delete(DEFAULT_PROFILE).unwrap();
        assert_eq!(c.active().name, "Música");
        assert_eq!(c.delete("Música"), Err(ProfileError::LastProfile));
    }
}
