//! Tests contra reportes **reales** del aparato (`fixtures/dumps_reales.json`).

mod common;

use protocol::values::{CHATMIX_LADDER, ChatMix, EqLevel, HeadphoneVolume};
use protocol::{BtStatus, HeadsetLink, StateDump, SystemDump};

fn bytes(clave: &str) -> Vec<u8> {
    common::bytes(common::DUMPS_REALES, clave)
}

fn numeros(clave: &str) -> Vec<i64> {
    common::numeros(common::DUMPS_REALES, clave)
}

fn uno(clave: &str) -> i64 {
    common::uno(common::DUMPS_REALES, clave)
}

fn u(v: i64) -> u8 {
    u8::try_from(v).unwrap()
}

#[test]
fn state_dump_real() {
    let raw = bytes("state_dump");
    assert_eq!(raw.len(), 64);
    let d = StateDump::parse(&raw).unwrap();

    assert_eq!(i64::from(d.headphone_volume.get()), uno("headphone_raw"));
    assert_eq!(i64::from(d.gain.raw()), uno("gain"));
    assert_eq!(i64::from(d.eq_preset.get()), uno("eq_preset"));
    let bandas: Vec<i64> = d.eq_bands.iter().map(|b| i64::from(b.get())).collect();
    assert_eq!(bandas, numeros("eq_bands"));
    assert_eq!(i64::from(d.mic_volume.get()), uno("mic_volume"));
    assert_eq!(i64::from(d.sidetone.raw()), uno("sidetone"));
    assert_eq!(i64::from(d.line_out.raw()), uno("line_out"));
    assert_eq!(i64::from(d.chatmix.game()), uno("chatmix_game"));
    assert_eq!(i64::from(d.chatmix.chat()), uno("chatmix_chat"));
    assert_eq!(i64::from(d.stream_mix.main()), uno("stream_main"));
    assert_eq!(i64::from(d.stream_mix.aux()), uno("stream_aux"));
    assert_eq!(i64::from(d.stream_mix.mic()), uno("stream_mic"));
}

#[test]
fn system_dump_real() {
    let raw = bytes("system_dump");
    assert_eq!(raw.len(), 64);
    let d = SystemDump::parse(&raw).unwrap();

    assert_eq!(i64::from(d.bt_on_power), uno("bt_default"));
    assert_eq!(i64::from(d.bt_auto_mute.raw()), uno("bt_auto_mute"));
    let bt = numeros("bt_status");
    assert_eq!(d.bt_status, BtStatus::from_pair(u(bt[0]), u(bt[1])));
    assert_eq!(d.bt_status, BtStatus::Connected);
    assert_eq!(
        i64::from(d.headset_battery.get()),
        uno("headset_battery_raw")
    );
    assert_eq!(
        i64::from(d.dock_battery.map_or(0, |b| b.get())),
        uno("dock_battery_raw")
    );
    assert_eq!(i64::from(d.transparency.get()), uno("transparency"));
    assert_eq!(i64::from(d.mic_muted), uno("mic_muted"));
    assert_eq!(i64::from(d.ambient_mode.raw()), uno("ambient_mode"));
    assert_eq!(i64::from(d.mic_led.get()), uno("mic_led"));
    assert_eq!(i64::from(d.auto_off.get()), uno("auto_off"));
    assert_eq!(i64::from(d.wireless_mode.raw()), uno("wireless_mode"));
    let link = numeros("headset_link");
    assert_eq!(
        d.headset_link,
        HeadsetLink::from_pair(u(link[0]), u(link[1]))
    );
    assert_eq!(d.headset_link, HeadsetLink::Connected);
}

#[test]
fn escalera_chatmix_del_fixture() {
    let fixture: Vec<u8> = numeros("escalera_chatmix").into_iter().map(u).collect();
    assert_eq!(fixture, CHATMIX_LADDER);
    // Recorrido completo = 25 estados.
    assert_eq!(usize::from(ChatMix::STATES), fixture.len() * 2 - 1);
}

#[test]
fn volumen_auriculares_del_fixture() {
    let min = u(uno("raw_min"));
    let max = u(uno("raw_max"));
    assert!(HeadphoneVolume::new(min).is_some());
    assert!(HeadphoneVolume::new(max).is_some());
    assert!(HeadphoneVolume::new(max + 1).is_none());
    assert_eq!(i64::from(HeadphoneVolume::STEPS), uno("escalones"));
    // Invertido: raw mínimo = volumen máximo.
    assert_eq!(HeadphoneVolume::new(min).unwrap().percent(), 100);
    assert_eq!(HeadphoneVolume::new(max).unwrap().percent(), 0);
}

#[test]
fn dumps_reales_truncados_dan_error_sin_panic() {
    let state = bytes("state_dump");
    for len in 0..StateDump::MIN_LEN {
        assert!(StateDump::parse(&state[..len]).is_err(), "len {len}");
    }
    assert!(StateDump::parse(&state[..StateDump::MIN_LEN]).is_ok());

    let system = bytes("system_dump");
    for len in 0..SystemDump::MIN_LEN {
        assert!(SystemDump::parse(&system[..len]).is_err(), "len {len}");
    }
    assert!(SystemDump::parse(&system[..SystemDump::MIN_LEN]).is_ok());
}

#[test]
fn dump_real_con_un_byte_corrupto_da_error() {
    let mut state = bytes("state_dump");
    state[7] = 41; // banda 1 fuera de 0–40
    assert!(StateDump::parse(&state).is_err());
    assert_eq!(EqLevel::new(41), None);
}
