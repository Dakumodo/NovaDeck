//! Aplicar la mezcla a las sesiones y no dejar el sistema tocado (doc 03 §4).
//!
//! - Antes de tocar una sesión por primera vez se guarda su volumen original.
//! - Si una sesión pasa a "sin asignar" o a ignorados, se le devuelve el original.
//! - [`Applier::restore_all`] devuelve todos los originales (al salir).
//!
//! Persistir los originales en disco (marca "sucio" para restaurar tras un cierre
//! inesperado) es cosa de la crate `store`: [`Applier::originals`] da lo que hay que guardar.

use std::collections::{BTreeMap, HashMap};
use std::io;

use mixer::{Mix, Rules};

use crate::{AudioSessions, SessionInfo};

/// Cambios menores que esto no se escriben (evita escrituras inútiles).
const EPSILON: f32 = 1e-4;

/// Qué hizo una pasada de [`Applier::apply`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ApplyReport {
    /// Sesiones a las que se les cambió el volumen.
    pub changed: usize,
    /// Sesiones a las que se les devolvió su volumen original.
    pub restored: usize,
    /// Escrituras que fallaron (p. ej. la app se cerró justo entonces). No paran la pasada.
    pub failed: usize,
}

/// Volumen original de una sesión tocada.
#[derive(Clone, Debug, PartialEq)]
pub struct Original {
    pub exe: String,
    pub volume: f32,
}

#[derive(Debug, Default)]
pub struct Applier {
    originals: HashMap<String, Original>,
}

impl Applier {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sesiones tocadas y su volumen original (clave = id de sesión).
    pub fn originals(&self) -> &HashMap<String, Original> {
        &self.originals
    }

    /// Vuelve a listar las sesiones y aplica la mezcla (ver [`apply_to`](Self::apply_to)).
    pub fn apply(
        &mut self,
        audio: &mut impl AudioSessions,
        rules: &Rules,
        mix: &Mix,
    ) -> io::Result<ApplyReport> {
        let mut sessions = audio.sessions()?;
        Ok(self.apply_to(&mut sessions, audio, rules, mix))
    }

    /// Fija el volumen de cada sesión de `sessions` según su canal y devuelve el original
    /// a las que ya no tienen canal. Actualiza `sessions[i].volume` con lo escrito, así la
    /// lista se puede reutilizar sin volver a enumerar (útil con el ChatMix a ~31 eventos/s).
    /// Una escritura fallida se cuenta y se sigue con las demás.
    pub fn apply_to(
        &mut self,
        sessions: &mut [SessionInfo],
        audio: &mut impl AudioSessions,
        rules: &Rules,
        mix: &Mix,
    ) -> ApplyReport {
        let mut report = ApplyReport::default();

        // Las sesiones que ya no existen no se pueden restaurar: se olvidan.
        self.originals
            .retain(|key, _| sessions.iter().any(|s| &s.key == key));

        for s in sessions.iter_mut() {
            let target = match rules.classify(&s.exe).channel() {
                Some(channel) => {
                    self.originals.entry(s.key.clone()).or_insert(Original {
                        exe: s.exe.clone(),
                        volume: s.volume,
                    });
                    let target = mix.volume(channel);
                    if (s.volume - target).abs() <= EPSILON {
                        continue;
                    }
                    report.changed += 1;
                    target
                }
                None => match self.originals.remove(&s.key) {
                    Some(original) => {
                        report.restored += 1;
                        original.volume
                    }
                    None => continue,
                },
            };
            match audio.set_volume(&s.key, target) {
                Ok(()) => s.volume = target,
                Err(_) => report.failed += 1,
            }
        }
        report
    }

    /// Devuelve el volumen original a todas las sesiones tocadas que sigan existiendo.
    /// Intenta todas aunque alguna falle y devuelve el primer error.
    pub fn restore_all(&mut self, audio: &mut impl AudioSessions) -> io::Result<usize> {
        let sessions = audio.sessions()?;
        let mut restored = 0;
        let mut first_err = None;
        for (key, original) in self.originals.drain() {
            if !sessions.iter().any(|s| s.key == key) {
                continue;
            }
            match audio.set_volume(&key, original.volume) {
                Ok(()) => restored += 1,
                Err(e) => {
                    first_err.get_or_insert(e);
                }
            }
        }
        first_err.map_or(Ok(restored), Err)
    }
}

/// Tras un cierre inesperado: devuelve a cada app su volumen original guardado por
/// ejecutable (`exe` en minúsculas → volumen). Devuelve cuántas sesiones se restauraron;
/// las escrituras fallidas se saltan.
pub fn restore_by_exe(
    audio: &mut impl AudioSessions,
    originals: &BTreeMap<String, f32>,
) -> io::Result<usize> {
    let mut restored = 0;
    for s in audio.sessions()? {
        if let Some(&volume) = originals.get(&s.exe.to_lowercase())
            && audio.set_volume(&s.key, volume).is_ok()
        {
            restored += 1;
        }
    }
    Ok(restored)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mixer::Channel;

    #[derive(Default)]
    struct Falso {
        sesiones: Vec<SessionInfo>,
        escrituras: usize,
    }

    impl Falso {
        fn con(apps: &[(&str, &str, f32)]) -> Self {
            Self {
                sesiones: apps
                    .iter()
                    .enumerate()
                    .map(|(i, &(key, exe, volume))| SessionInfo {
                        path: String::new(),
                        key: key.into(),
                        pid: i as u32 + 1,
                        exe: exe.into(),
                        volume,
                    })
                    .collect(),
                escrituras: 0,
            }
        }

        fn volumen(&self, key: &str) -> f32 {
            self.sesiones.iter().find(|s| s.key == key).unwrap().volume
        }
    }

    impl AudioSessions for Falso {
        fn sessions(&mut self) -> io::Result<Vec<SessionInfo>> {
            Ok(self.sesiones.clone())
        }

        fn set_volume(&mut self, key: &str, volume: f32) -> io::Result<()> {
            self.escrituras += 1;
            let s = self
                .sesiones
                .iter_mut()
                .find(|s| s.key == key)
                .ok_or_else(|| io::Error::other("no existe"))?;
            s.volume = volume;
            Ok(())
        }
    }

    fn reglas() -> Rules {
        let mut r = Rules::default(); // sin regla → Game
        r.assign("discord.exe", Some(Channel::Chat));
        r.assign("spotify.exe", Some(Channel::Media));
        r.ignore("obs64.exe");
        r
    }

    #[test]
    fn aplica_por_canal_y_no_toca_ignorados() {
        let mut audio = Falso::con(&[
            ("a", "game.exe", 1.0),
            ("b", "Discord.exe", 1.0),
            ("c", "spotify.exe", 0.8),
            ("d", "obs64.exe", 0.7),
        ]);
        let mut mix = Mix {
            chatmix_game: 50,
            ..Mix::default()
        };
        mix.channel_mut(Channel::Media).level = 25;

        let r = Applier::new().apply(&mut audio, &reglas(), &mix).unwrap();
        assert_eq!(
            r,
            ApplyReport {
                changed: 2,
                restored: 0,
                failed: 0,
            }
        );
        assert_eq!(audio.volumen("a"), 0.5);
        assert_eq!(audio.volumen("b"), 1.0);
        assert_eq!(audio.volumen("c"), 0.25);
        assert_eq!(audio.volumen("d"), 0.7);
    }

    #[test]
    fn guarda_el_original_solo_la_primera_vez() {
        let mut audio = Falso::con(&[("a", "game.exe", 0.9)]);
        let mut ap = Applier::new();
        let mut mix = Mix::default();
        mix.game.level = 40;
        ap.apply(&mut audio, &reglas(), &mix).unwrap();
        mix.game.level = 60;
        ap.apply(&mut audio, &reglas(), &mix).unwrap();
        assert_eq!(audio.volumen("a"), 0.6);
        assert_eq!(ap.originals()["a"].volume, 0.9);
    }

    #[test]
    fn sin_cambios_no_escribe() {
        let mut audio = Falso::con(&[("a", "game.exe", 1.0)]);
        let mut ap = Applier::new();
        ap.apply(&mut audio, &reglas(), &Mix::default()).unwrap();
        ap.apply(&mut audio, &reglas(), &Mix::default()).unwrap();
        assert_eq!(audio.escrituras, 0);
    }

    #[test]
    fn pasar_a_sin_asignar_devuelve_el_original() {
        let mut audio = Falso::con(&[("a", "game.exe", 0.9)]);
        let mut ap = Applier::new();
        let mut mix = Mix::default();
        mix.game.muted = true;
        let mut r = reglas();
        ap.apply(&mut audio, &r, &mix).unwrap();
        assert_eq!(audio.volumen("a"), 0.0);

        r.assign("game.exe", None);
        let rep = ap.apply(&mut audio, &r, &mix).unwrap();
        assert_eq!(rep.restored, 1);
        assert_eq!(audio.volumen("a"), 0.9);
        assert!(ap.originals().is_empty());
    }

    #[test]
    fn pasar_a_ignorados_devuelve_el_original() {
        let mut audio = Falso::con(&[("a", "game.exe", 0.9)]);
        let mut ap = Applier::new();
        let mut mix = Mix::default();
        mix.game.level = 10;
        let mut r = Rules::default();
        ap.apply(&mut audio, &r, &mix).unwrap();
        r.ignore("GAME.EXE");
        ap.apply(&mut audio, &r, &mix).unwrap();
        assert_eq!(audio.volumen("a"), 0.9);
    }

    #[test]
    fn restaurar_todo_al_salir() {
        let mut audio = Falso::con(&[("a", "game.exe", 0.9), ("b", "discord.exe", 0.3)]);
        let mut ap = Applier::new();
        let mix = Mix {
            chatmix_game: 0,
            chatmix_chat: 0,
            ..Mix::default()
        };
        ap.apply(&mut audio, &reglas(), &mix).unwrap();
        assert_eq!(ap.restore_all(&mut audio).unwrap(), 2);
        assert_eq!(audio.volumen("a"), 0.9);
        assert_eq!(audio.volumen("b"), 0.3);
        assert!(ap.originals().is_empty());
    }

    #[test]
    fn lista_reutilizada_sin_volver_a_enumerar() {
        let mut audio = Falso::con(&[("a", "game.exe", 1.0)]);
        let mut lista = audio.sessions().unwrap();
        let mut ap = Applier::new();
        let mut mix = Mix::default();
        mix.game.level = 40;
        ap.apply_to(&mut lista, &mut audio, &reglas(), &mix);
        assert_eq!(lista[0].volume, 0.4);
        // Mismo objetivo: la lista ya refleja lo escrito, no se repite la escritura.
        ap.apply_to(&mut lista, &mut audio, &reglas(), &mix);
        assert_eq!(audio.escrituras, 1);
        assert_eq!(ap.originals()["a"].volume, 1.0);
    }

    #[test]
    fn una_escritura_fallida_no_para_las_demas() {
        let mut audio = Falso::con(&[("a", "game.exe", 1.0), ("b", "otra.exe", 1.0)]);
        let mut lista = audio.sessions().unwrap();
        audio.sesiones.remove(0); // "a" se cerró entre listar y escribir
        let mut mix = Mix::default();
        mix.game.level = 50;
        let r = Applier::new().apply_to(&mut lista, &mut audio, &reglas(), &mix);
        assert_eq!(r.failed, 1);
        assert_eq!(audio.volumen("b"), 0.5);
        assert_eq!(lista[0].volume, 1.0); // no se marcó como escrita
    }

    #[test]
    fn restaurar_por_exe_tras_cierre_inesperado() {
        let mut audio = Falso::con(&[
            ("a", "Firefox.exe", 0.5),
            ("b", "firefox.exe", 0.5),
            ("c", "otra.exe", 0.2),
        ]);
        let originales = BTreeMap::from([("firefox.exe".to_string(), 1.0)]);
        assert_eq!(restore_by_exe(&mut audio, &originales).unwrap(), 2);
        assert_eq!(audio.volumen("a"), 1.0);
        assert_eq!(audio.volumen("b"), 1.0);
        assert_eq!(audio.volumen("c"), 0.2);
    }

    #[test]
    fn sesiones_que_desaparecen_se_olvidan() {
        let mut audio = Falso::con(&[("a", "game.exe", 0.9)]);
        let mut ap = Applier::new();
        let mut mix = Mix::default();
        mix.game.level = 50;
        ap.apply(&mut audio, &reglas(), &mix).unwrap();
        audio.sesiones.clear();
        ap.apply(&mut audio, &reglas(), &mix).unwrap();
        assert!(ap.originals().is_empty());
        assert_eq!(ap.restore_all(&mut audio).unwrap(), 0);
    }
}
