//! Agrupar escrituras pendientes (doc 01 §7): de cada ajuste solo sale el último valor.
//!
//! Un valor repetido se quita de su sitio y se pone **al final**, así se respeta el orden
//! en que el último valor de cada ajuste llegó (p. ej. bandas de EQ antes que el preset,
//! doc 02 §4.10).

use protocol::Setting;

/// Qué ajuste escribe: el opcode, y para las bandas de EQ, además la banda.
fn key(s: &Setting) -> (u8, u8) {
    match s {
        Setting::EqBand { band, .. } => (s.opcode(), band.get()),
        _ => (s.opcode(), 0),
    }
}

/// Añade `new` a la cola, sustituyendo cualquier valor anterior del mismo ajuste.
pub(crate) fn push(pending: &mut Vec<Setting>, new: Setting) {
    let k = key(&new);
    pending.retain(|s| key(s) != k);
    pending.push(new);
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::values::{EqBandIndex, EqLevel, EqPreset, HeadphoneVolume};

    fn vol(raw: u8) -> Setting {
        Setting::HeadphoneVolume(HeadphoneVolume::clamped(raw))
    }

    fn band(b: u8, v: u8) -> Setting {
        Setting::EqBand {
            band: EqBandIndex::clamped(b),
            level: EqLevel::clamped(v),
        }
    }

    #[test]
    fn solo_el_ultimo_valor() {
        let mut p = Vec::new();
        for raw in 10..20 {
            push(&mut p, vol(raw));
        }
        assert_eq!(p, [vol(19)]);
    }

    #[test]
    fn bandas_distintas_no_se_pisan() {
        let mut p = Vec::new();
        push(&mut p, band(1, 10));
        push(&mut p, band(2, 20));
        push(&mut p, band(1, 30));
        assert_eq!(p, [band(2, 20), band(1, 30)]);
    }

    #[test]
    fn el_preset_queda_despues_de_las_bandas() {
        let preset = |n| Setting::EqPreset(EqPreset::clamped(n));
        let mut p = Vec::new();
        push(&mut p, preset(1));
        push(&mut p, band(1, 30));
        push(&mut p, preset(4));
        assert_eq!(p, [band(1, 30), preset(4)]);
    }
}
