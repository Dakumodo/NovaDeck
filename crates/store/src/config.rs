//! Configuración completa: perfiles, perfil activo, asignaciones.
//!
//! Siempre hay al menos un perfil y el activo existe (invariante de [`Config`]).

use std::fmt;
use std::fmt::Write as _;

use mixer::{Channel, Rules};

use crate::ini::{self, Section};
use crate::profile::Profile;
use crate::screen::ScreenSettings;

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
    /// Asignaciones, globales. Sin regla, la app va a Game.
    pub rules: Rules,
    /// Al conectar la base, escribir el perfil activo en el DAC. Si no, el perfil adopta
    /// lo que tenga el DAC.
    pub apply_on_connect: bool,
    /// Ya se avisó una vez de que cerrar la ventana deja NovaDeck en la bandeja.
    pub tray_hint_seen: bool,
    /// Pantalla del DAC: lo último conocido, para aplicarlo al conectar.
    pub screen: ScreenSettings,
    /// Sección abierta en la ventana (`mezcla`, `auriculares`…).
    pub section: String,
    /// La X de la ventana la oculta en la bandeja (`true`) o cierra NovaDeck.
    pub close_to_tray: bool,
    /// Globo de batería baja del headset.
    pub notify_battery: bool,
    /// Globos de base y auriculares conectados o desconectados.
    pub notify_connection: bool,
}

/// Sección con la que abre la ventana si no hay otra guardada.
pub const DEFAULT_SECTION: &str = "mezcla";

impl Default for Config {
    fn default() -> Self {
        Self {
            profiles: vec![Profile::new(DEFAULT_PROFILE)],
            active: 0,
            rules: Rules::default(),
            apply_on_connect: true,
            tray_hint_seen: false,
            screen: ScreenSettings::default(),
            section: DEFAULT_SECTION.to_string(),
            close_to_tray: true,
            notify_battery: true,
            notify_connection: true,
        }
    }
}

/// Canal escrito en el INI. Lo que no es un canal (p. ej. "sin asignar", que ya no
/// existe, D18) da `None` y la regla se descarta: esa app queda en Game.
fn channel_from(s: &str) -> Option<Channel> {
    match s.trim().to_lowercase().as_str() {
        "game" => Some(Channel::Game),
        "chat" => Some(Channel::Chat),
        "media" => Some(Channel::Media),
        "aux" => Some(Channel::Aux),
        _ => None,
    }
}

fn channel_text(c: Channel) -> &'static str {
    match c {
        Channel::Game => "game",
        Channel::Chat => "chat",
        Channel::Media => "media",
        Channel::Aux => "aux",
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
        let mut tray_hint_seen = false;
        let mut screen = ScreenSettings::default();
        let mut section_name = DEFAULT_SECTION.to_string();
        let mut close_to_tray = true;
        let mut notify_battery = true;
        let mut notify_connection = true;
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
                    tray_hint_seen = section
                        .get("aviso_bandeja_visto")
                        .and_then(ini::boolean)
                        .unwrap_or(false);
                    if let Some(name) = section.get("seccion").map(str::trim)
                        && !name.is_empty()
                    {
                        section_name = name.to_lowercase();
                    }
                    if let Some(v) = section.get("al_cerrar") {
                        close_to_tray = v.trim().to_lowercase() != "salir";
                    }
                    if let Some(b) = section.get("avisar_bateria").and_then(ini::boolean) {
                        notify_battery = b;
                    }
                    if let Some(b) = section.get("avisar_conexion").and_then(ini::boolean) {
                        notify_connection = b;
                    }
                }
                "pantalla" => screen = ScreenSettings::from_section(section),
                // `[ignorados]` de versiones anteriores cae en el brazo de abajo y se
                // descarta (D18).
                "asignaciones" => read_assignments(section, &mut rules),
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
            tray_hint_seen,
            screen,
            section: section_name,
            close_to_tray,
            notify_battery,
            notify_connection,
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
             aplicar_perfil_al_conectar = {}\n\
             # si: ya se avisó de que cerrar la ventana deja NovaDeck en la bandeja.\n\
             aviso_bandeja_visto = {}\n\
             # sección abierta en la ventana\n\
             seccion = {}\n\
             # bandeja: la X oculta la ventana. salir: la X cierra NovaDeck.\n\
             al_cerrar = {}\n\
             # globos de la bandeja\n\
             avisar_bateria = {}\n\
             avisar_conexion = {}\n",
            self.active().name,
            ini::yes_no(self.apply_on_connect),
            ini::yes_no(self.tray_hint_seen),
            self.section,
            if self.close_to_tray {
                "bandeja"
            } else {
                "salir"
            },
            ini::yes_no(self.notify_battery),
            ini::yes_no(self.notify_connection),
        );
        out.push_str("# exe = game | chat | media | aux. Sin regla: game.\n");
        out.push_str("[asignaciones]\n");
        for (exe, channel) in self.rules.assignments() {
            let _ = writeln!(out, "{exe} = {}", channel_text(channel));
        }
        self.screen.write_section(&mut out);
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
    use protocol::Setting;
    use protocol::values::{HomeScreen, ScreenBrightness};

    use super::*;

    #[test]
    fn por_defecto_un_perfil_activo() {
        let c = Config::default();
        assert_eq!(c.profiles().len(), 1);
        assert_eq!(c.active().name, DEFAULT_PROFILE);
    }

    #[test]
    fn ida_y_vuelta_completa() {
        let mut c = Config::default();
        c.add(Profile::new("Juego")).unwrap();
        c.active_mut().channel_mut(Channel::Aux).level = 12;
        c.set_active("Juego").unwrap();
        c.rules.assign("Discord.exe", Channel::Chat);
        c.rules.assign("raro=nombre.exe", Channel::Aux);
        c.apply_on_connect = false;
        c.tray_hint_seen = true;
        c.close_to_tray = false;
        c.notify_battery = false;
        let text = c.to_text();
        assert!(text.contains("al_cerrar = salir"));
        assert_eq!(Config::parse(&text), c);
        c.notify_connection = false;
        c.close_to_tray = true;
        assert_eq!(Config::parse(&c.to_text()), c);
    }

    #[test]
    fn un_ini_viejo_sin_las_opciones_nuevas_las_deja_por_defecto() {
        let c = Config::parse("[general]\nperfil_activo = x\n");
        assert!(c.close_to_tray && c.notify_battery && c.notify_connection);
    }

    #[test]
    fn el_aviso_de_la_bandeja_empieza_sin_ver() {
        assert!(!Config::default().tray_hint_seen);
        assert!(
            !Config::parse(
                "[general]
perfil_activo = x
"
            )
            .tray_hint_seen
        );
        assert!(
            Config::parse(
                "[general]
aviso_bandeja_visto = si
"
            )
            .tray_hint_seen
        );
    }

    #[test]
    fn pantalla_ida_y_vuelta_y_desconocidos() {
        let mut c = Config::default();
        assert_eq!(c.screen, ScreenSettings::default());
        assert_eq!(c.section, "mezcla");
        c.screen.brightness = Some(ScreenBrightness::clamped(7));
        c.screen.home = Some(HomeScreen::Simple);
        c.section = "auriculares".into();
        let leido = Config::parse(&c.to_text());
        assert_eq!(leido, c);
        assert_eq!(leido.screen.dim, None);
        assert_eq!(
            leido.screen.dac_settings(),
            [
                Setting::ScreenBrightness(ScreenBrightness::clamped(7)),
                Setting::HomeScreen(HomeScreen::Simple)
            ]
        );
    }

    #[test]
    fn pantalla_invalida_se_lee_como_desconocida() {
        let c = Config::parse(
            "[pantalla]
brillo = 99
atenuar = x
inicio = rara
",
        );
        assert_eq!(c.screen, ScreenSettings::default());
        assert!(c.screen.dac_settings().is_empty());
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
    fn ini_viejo_con_ignorados_y_sin_asignar_queda_en_game() {
        let c = Config::parse(
            "[asignaciones]
a.exe = chat
b.exe = altavoz
c.exe = Sin Asignar
d.exe = game
             [ignorados]
obs64.exe
",
        );
        assert_eq!(c.rules.classify("a.exe"), Channel::Chat);
        for exe in ["b.exe", "c.exe", "d.exe", "obs64.exe"] {
            assert_eq!(c.rules.classify(exe), Channel::Game);
        }
        assert_eq!(c.rules.assignments(), [("a.exe", Channel::Chat)]);
        assert!(!c.to_text().contains("[ignorados]"));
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
