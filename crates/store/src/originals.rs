//! Volúmenes originales de las apps tocadas (doc 03 §4).
//!
//! Se guardan **por ejecutable**, no por sesión: Windows recuerda el volumen de cada app
//! entre reinicios, así que tras un cierre inesperado hay que devolvérselo aunque la app
//! se haya reabierto con otra sesión. El archivo existe = "sucio".

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::ini;

/// `exe` (en minúsculas) → volumen original (0–1).
pub type Originals = BTreeMap<String, f32>;

/// Construye el mapa a partir de pares `(exe, volumen)`. Si un exe aparece varias veces,
/// gana el primero (el original más antiguo).
pub fn collect_originals<'a>(pairs: impl IntoIterator<Item = (&'a str, f32)>) -> Originals {
    let mut map = Originals::new();
    for (exe, volume) in pairs {
        let exe = exe.trim().to_lowercase();
        if !exe.is_empty() {
            map.entry(exe).or_insert(volume.clamp(0.0, 1.0));
        }
    }
    map
}

pub fn originals_to_text(originals: &Originals) -> String {
    let mut out = String::from(
        "# Volúmenes originales de apps tocadas por NovaDeck.\n\
         # Si este archivo existe al arrancar, la app no se cerró bien: se restauran.\n",
    );
    for (exe, volume) in originals {
        let _ = writeln!(out, "{exe} = {volume}");
    }
    out
}

/// Tolerante: líneas inválidas se ignoran; volúmenes fuera de 0–1 se ajustan.
pub fn parse_originals(text: &str) -> Originals {
    let pairs: Vec<(&str, f32)> = ini::parse(text)
        .iter()
        .flat_map(|s| s.pairs())
        .filter_map(|(exe, v)| {
            let v: f32 = v.parse().ok()?;
            v.is_finite().then_some((exe, v))
        })
        .collect();
    collect_originals(pairs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ida_y_vuelta() {
        let m = collect_originals([("Firefox.exe", 0.37), ("steam.exe", 1.0)]);
        assert_eq!(parse_originals(&originals_to_text(&m)), m);
    }

    #[test]
    fn gana_el_primero_y_se_ajusta() {
        let m = collect_originals([("a.exe", 0.5), ("A.EXE", 0.9), ("b.exe", 7.0), ("", 0.1)]);
        assert_eq!(m.len(), 2);
        assert_eq!(m["a.exe"], 0.5);
        assert_eq!(m["b.exe"], 1.0);
    }

    #[test]
    fn tolerante() {
        let m = parse_originals("basura\na.exe = x\nb.exe = NaN\nc.exe = -1\nd.exe = 0.25\n");
        assert_eq!(m.len(), 2);
        assert_eq!(m["c.exe"], 0.0);
        assert_eq!(m["d.exe"], 0.25);
    }
}
