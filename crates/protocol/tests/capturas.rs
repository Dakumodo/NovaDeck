//! Tests contra capturas **reales** de NovaDeck (`fixtures/capturas/`).
//!
//! 2026-11-30, headset apagado y conectado: confirman `VERSION_INFO` y `HEADSET_QUERY`,
//! que antes solo tenían tests sintéticos.

mod common;

use protocol::values::Battery;
use protocol::{BtStatus, HeadsetLink, HeadsetStatus, StateDump, SystemDump, VersionInfo};

fn bytes(clave: &str) -> Vec<u8> {
    common::bytes(common::HEADSET_APAGADO, clave)
}

fn conectado(clave: &str) -> Vec<u8> {
    common::bytes(common::HEADSET_CONECTADO, clave)
}

#[test]
fn version_info_real_headset_conectado() {
    let v = VersionInfo::parse(&conectado("version_info")).unwrap();
    assert_eq!(v.dsp(), Some("0000.003.082"));
    assert_eq!(v.mcu(), Some("0001.029.027"));
    assert_eq!(v.headset(), Some("0002.002.001"));
    assert_eq!(v.bluetooth(), Some("0002.001.000"));
}

#[test]
fn headset_query_real_conectado() {
    let h = HeadsetStatus::parse(&conectado("headset_query")).unwrap();
    assert!(h.connected);
    assert_eq!(h.headset_battery.get(), 6);
    assert_eq!(h.headset_battery.percent(), 75);
    assert!(!h.headset_battery.is_low());
    assert_eq!(h.dock_battery.map(Battery::get), Some(8));
}

#[test]
fn system_dump_real_headset_conectado() {
    let d = SystemDump::parse(&conectado("system_dump")).unwrap();
    assert_eq!(d.headset_link, HeadsetLink::Connected);
    assert_eq!(d.headset_battery.get(), 6);
    // HEADSET_QUERY y SYSTEM_DUMP coinciden en las baterías.
    let h = HeadsetStatus::parse(&conectado("headset_query")).unwrap();
    assert_eq!(d.headset_battery, h.headset_battery);
    assert_eq!(d.dock_battery, h.dock_battery);
}

#[test]
fn state_dump_real_chatmix_fuera_del_centro() {
    let d = StateDump::parse(&conectado("state_dump")).unwrap();
    // (91, 100): un tope de la escalera, lado Chat.
    assert_eq!((d.chatmix.game(), d.chatmix.chat()), (91, 100));
    assert_eq!(d.chatmix.index(), 13);
}

#[test]
fn version_info_real_cuatro_campos_de_12() {
    let v = VersionInfo::parse(&bytes("version_info")).unwrap();
    assert_eq!(v.raw_text().len(), 48);
    assert_eq!(v.dsp(), Some("0000.003.082"));
    assert_eq!(v.mcu(), Some("0001.029.027"));
    // Con el headset apagado sus versiones llegan a cero.
    assert_eq!(v.headset(), Some("0000.000.000"));
    assert_eq!(v.bluetooth(), Some("0000.000.000"));
}

#[test]
fn headset_query_real_apagado() {
    let h = HeadsetStatus::parse(&bytes("headset_query")).unwrap();
    assert!(!h.connected);
    assert_eq!(h.headset_battery.get(), 0);
    assert_eq!(h.dock_battery.map(Battery::get), Some(8));
}

#[test]
fn system_dump_real_headset_apagado() {
    let d = SystemDump::parse(&bytes("system_dump")).unwrap();
    assert_eq!(d.headset_link, HeadsetLink::Off);
    assert_eq!(d.bt_status, BtStatus::Off);
    assert_eq!(d.headset_battery.get(), 0);
    // Batería 0 con el headset apagado: `is_low()` es cierto, así que el aviso de
    // batería baja debe exigir además que el headset esté conectado.
    assert!(d.headset_battery.is_low());
    assert_eq!(d.auto_off.minutes(), Some(30));
}

#[test]
fn state_dump_real_eq_no_plana() {
    let d = StateDump::parse(&bytes("state_dump")).unwrap();
    assert_eq!(d.headphone_volume.get(), 35);
    assert_eq!(d.headphone_volume.percent(), 38);
    assert_eq!(d.eq_preset.get(), 7);
    let bandas: Vec<u8> = d.eq_bands.iter().map(|b| b.get()).collect();
    assert_eq!(bandas, [20, 26, 21, 21, 21, 20, 20, 29, 19, 23]);
    assert_eq!(d.eq_bands[1].db(), 3.0);
}
