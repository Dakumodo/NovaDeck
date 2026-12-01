//! Tests contra eventos **reales** de COL02 (`fixtures/capturas/2026-11-30_eventos_rueda_mute.json`):
//! 60 s en modo Sonar girando la rueda de volumen, la de ChatMix y pulsando el mute.

mod common;

use std::collections::BTreeSet;

use protocol::{Event, Setting};

const F: &str = common::EVENTOS_RUEDA_MUTE;

fn eventos() -> Vec<Event> {
    let total = common::uno(F, "total");
    (0..total)
        .map(|i| {
            let raw = common::bytes(F, &format!("evento_{i:03}"));
            Event::parse(&raw).unwrap_or_else(|e| panic!("evento {i}: {e}"))
        })
        .collect()
}

#[test]
fn todos_los_eventos_reales_se_parsean() {
    let ev = eventos();
    assert_eq!(ev.len(), 112);
    assert!(!ev.iter().any(|e| matches!(e, Event::Unknown { .. })));
}

#[test]
fn rueda_de_volumen_cubre_los_extremos() {
    let raws: Vec<u8> = eventos()
        .iter()
        .filter_map(|e| match e {
            Event::Setting(Setting::HeadphoneVolume(v)) => Some(v.get()),
            _ => None,
        })
        .collect();
    assert_eq!(raws.len(), 46);
    assert!(raws.contains(&0) && raws.contains(&56));
    // Girando deprisa el DAC se salta escalones: no hay que suponer pasos de 1.
    assert!(raws.windows(2).any(|w| w[0].abs_diff(w[1]) > 1));
}

#[test]
fn rueda_de_chatmix_recorre_los_25_estados() {
    let indices: BTreeSet<u8> = eventos()
        .iter()
        .filter_map(|e| match e {
            Event::Setting(Setting::ChatMix(m)) => Some(m.index()),
            _ => None,
        })
        .collect();
    assert_eq!(indices, (0..=24).collect());
}

#[test]
fn boton_de_mute_del_micro() {
    let mute: Vec<bool> = eventos()
        .iter()
        .filter_map(|e| match e {
            Event::MicMuted(m) => Some(*m),
            _ => None,
        })
        .collect();
    // El botón es físico y rebota: el evento trae el estado, no un "conmutar".
    assert_eq!(mute, [false, false, true, false, true]);
}
