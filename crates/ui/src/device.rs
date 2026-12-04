//! Estado del aparato que muestran las secciones Auriculares y Ecualizador, y qué
//! ajustes se pueden cambiar desde cada una.

#![forbid(unsafe_code)]

use protocol::values::{
    AmbientMode, Battery, BtAutoMute, EqLevel, EqPreset, Gain, HomeScreen, LineOut, MicLed,
    ScreenBrightness, Sidetone, StreamMix, Timeout, Transparency, WirelessMode,
};
use protocol::{BtStatus, HeadsetLink, Setting, StateDump, SystemDump, VersionInfo};

/// Ajustes del aparato. `Copy`: viaja barato entre el Core y las vistas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceSettings {
    pub ambient: AmbientMode,
    pub transparency: Transparency,
    pub sidetone: Sidetone,
    pub mic_led: MicLed,
    pub gain: Gain,
    pub line_out: LineOut,
    pub bt_on_power: bool,
    pub bt_auto_mute: BtAutoMute,
    pub bt_status: BtStatus,
    pub wireless: WirelessMode,
    pub auto_off: Timeout,
    /// Pantalla del DAC: no se puede leer del aparato; `None` = desconocido.
    pub screen_brightness: Option<ScreenBrightness>,
    pub screen_dim: Option<Timeout>,
    pub home_screen: Option<HomeScreen>,
    /// `None` = la base no tiene batería puesta.
    pub dock_battery: Option<Battery>,
    pub headset_link: HeadsetLink,
    /// Preset de EQ en uso.
    pub eq_preset: EqPreset,
    /// Curva CUSTOM: el DAC la da siempre, sea cual sea el preset (doc 02 §4.11).
    pub eq_bands: [EqLevel; 10],
    /// Stream Mix (Line Out en modo Stream): los tres niveles van siempre juntos.
    pub stream_mix: StreamMix,
}

impl DeviceSettings {
    /// Desde los volcados de la sincronización (la pantalla queda desconocida).
    pub fn from_dumps(state: &StateDump, system: &SystemDump) -> Self {
        Self {
            ambient: system.ambient_mode,
            transparency: system.transparency,
            sidetone: state.sidetone,
            mic_led: system.mic_led,
            gain: state.gain,
            line_out: state.line_out,
            bt_on_power: system.bt_on_power,
            bt_auto_mute: system.bt_auto_mute,
            bt_status: system.bt_status,
            wireless: system.wireless_mode,
            auto_off: system.auto_off,
            screen_brightness: None,
            screen_dim: None,
            home_screen: None,
            dock_battery: system.dock_battery,
            headset_link: system.headset_link,
            eq_preset: state.eq_preset,
            eq_bands: state.eq_bands,
            stream_mix: state.stream_mix,
        }
    }

    /// Aplica `s` si es de este estado. `false` si no lo es o no cambia nada.
    pub fn apply(&mut self, s: Setting) -> bool {
        fn set<T: PartialEq>(slot: &mut T, v: T) -> bool {
            if *slot == v {
                false
            } else {
                *slot = v;
                true
            }
        }
        match s {
            Setting::AmbientMode(v) => set(&mut self.ambient, v),
            Setting::Transparency(v) => set(&mut self.transparency, v),
            Setting::Sidetone(v) => set(&mut self.sidetone, v),
            Setting::MicLed(v) => set(&mut self.mic_led, v),
            Setting::Gain(v) => set(&mut self.gain, v),
            Setting::LineOut(v) => set(&mut self.line_out, v),
            Setting::BtOnPower(v) => set(&mut self.bt_on_power, v),
            Setting::BtAutoMute(v) => set(&mut self.bt_auto_mute, v),
            Setting::WirelessMode(v) => set(&mut self.wireless, v),
            Setting::AutoOff(v) => set(&mut self.auto_off, v),
            Setting::ScreenBrightness(v) => set(&mut self.screen_brightness, Some(v)),
            Setting::ScreenDim(v) => set(&mut self.screen_dim, Some(v)),
            Setting::HomeScreen(v) => set(&mut self.home_screen, Some(v)),
            Setting::EqPreset(v) => set(&mut self.eq_preset, v),
            Setting::EqBand { band, level } => {
                set(&mut self.eq_bands[usize::from(band.get() - 1)], level)
            }
            Setting::StreamMix(v) => set(&mut self.stream_mix, v),
            _ => false,
        }
    }
}

/// Los ajustes que se cambian desde la sección Auriculares.
pub fn device_setting(s: &Setting) -> bool {
    matches!(
        s,
        Setting::AmbientMode(_)
            | Setting::Transparency(_)
            | Setting::Sidetone(_)
            | Setting::MicLed(_)
            | Setting::Gain(_)
            | Setting::LineOut(_)
            | Setting::BtOnPower(_)
            | Setting::BtAutoMute(_)
            | Setting::WirelessMode(_)
            | Setting::AutoOff(_)
    ) || screen_setting(s)
}

/// Los ajustes que se cambian desde la sección Ecualizador.
pub fn eq_setting(s: &Setting) -> bool {
    matches!(s, Setting::EqPreset(_) | Setting::EqBand { .. })
}

/// Ajustes de las secciones que además se guardan en el perfil activo: EQ y Stream Mix.
pub fn profile_setting(s: &Setting) -> bool {
    eq_setting(s) || matches!(s, Setting::StreamMix(_))
}

/// Ajustes de la pantalla del DAC (los que NovaDeck recuerda).
pub fn screen_setting(s: &Setting) -> bool {
    matches!(
        s,
        Setting::ScreenBrightness(_) | Setting::ScreenDim(_) | Setting::HomeScreen(_)
    )
}

/// Versiones de firmware; `None` = no hay (p. ej. auriculares apagados).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Firmware {
    pub dsp: Option<String>,
    pub mcu: Option<String>,
    pub headset: Option<String>,
    pub bluetooth: Option<String>,
}

impl Firmware {
    pub fn from_version(v: &VersionInfo) -> Self {
        let known = |f: Option<&str>| {
            f.filter(|f| !f.is_empty() && f.chars().any(|c| c.is_ascii_digit() && c != '0'))
                .map(str::to_string)
        };
        Self {
            dsp: known(v.dsp()),
            mcu: known(v.mcu()),
            headset: known(v.headset()),
            bluetooth: known(v.bluetooth()),
        }
    }
}

#[cfg(test)]
mod tests {
    use protocol::consts::PACKET_LEN;
    use protocol::values::{EqBandIndex, EqLevel, EqPreset, MicVolume};

    use super::*;

    fn packet(bytes: &[u8]) -> Vec<u8> {
        let mut p = bytes.to_vec();
        p.resize(PACKET_LEN, 0);
        p
    }

    fn dumps() -> (StateDump, SystemDump) {
        // Ganancia High, sidetone Medio (2), Line Out Stream (2).
        let mut state = vec![6, 0x20, 0, 29, 2, 0, 0];
        state.extend([20; 10]);
        state.extend([7, 2, 2, 100, 58, 80, 0, 45, 100]);
        // BT al encender sí, auto-silencio −12, BT conectado (4,1), batería 6/8, base 8,
        // transparencia 5, micro abierto, ANC, LED 4, auto-apagado 3, Alcance, enlace (8,8).
        let system = [6, 0xB0, 1, 1, 4, 1, 6, 8, 5, 0, 2, 4, 3, 1, 8, 8];
        (
            StateDump::parse(&packet(&state)).unwrap(),
            SystemDump::parse(&packet(&system)).unwrap(),
        )
    }

    #[test]
    fn ajustes_del_aparato_desde_los_volcados_y_los_avisos() {
        let (state, system) = dumps();
        let mut d = DeviceSettings::from_dumps(&state, &system);
        assert_eq!(d.gain, Gain::High);
        assert_eq!(d.sidetone, Sidetone::Medium);
        assert_eq!(d.line_out, LineOut::Stream);
        assert_eq!(d.ambient, AmbientMode::Anc);
        assert_eq!(d.transparency.get(), 5);
        assert_eq!(d.mic_led.get(), 4);
        assert!(d.bt_on_power);
        assert_eq!(d.bt_auto_mute, BtAutoMute::Minus12Db);
        assert_eq!(d.bt_status, BtStatus::Connected);
        assert_eq!(d.wireless, WirelessMode::Range);
        assert_eq!(d.auto_off.get(), 3);
        assert_eq!(d.dock_battery.map(Battery::get), Some(8));
        assert_eq!(d.headset_link, HeadsetLink::Connected);
        assert_eq!(
            (d.screen_brightness, d.screen_dim, d.home_screen),
            (None, None, None)
        );

        assert!(d.apply(Setting::AmbientMode(AmbientMode::Transparency)));
        assert_eq!(d.ambient, AmbientMode::Transparency);
        assert!(!d.apply(Setting::AmbientMode(AmbientMode::Transparency)));
        assert!(!d.apply(Setting::MicVolume(MicVolume::clamped(3))));
        assert!(d.apply(Setting::ScreenBrightness(ScreenBrightness::clamped(7))));
        assert_eq!(d.screen_brightness.map(ScreenBrightness::get), Some(7));
    }

    #[test]
    fn eq_desde_el_dump_y_los_avisos() {
        let (state, system) = dumps();
        let mut d = DeviceSettings::from_dumps(&state, &system);
        assert_eq!(d.eq_preset, state.eq_preset);
        assert_eq!(d.eq_bands, state.eq_bands);
        assert!(d.apply(Setting::EqPreset(EqPreset::clamped(2))));
        assert_eq!(d.eq_preset.get(), 2);
        assert!(d.apply(Setting::EqBand {
            band: EqBandIndex::clamped(10),
            level: EqLevel::clamped(0),
        }));
        assert_eq!(d.eq_bands[9].get(), 0);
        let custom = Setting::EqPreset(EqPreset::CUSTOM);
        assert!(eq_setting(&custom) && !device_setting(&custom));
        assert!(!eq_setting(&Setting::MicVolume(MicVolume::clamped(3))));
    }

    #[test]
    fn que_ajustes_son_de_la_seccion_y_cuales_de_pantalla() {
        let dim = Setting::ScreenDim(Timeout::clamped(2));
        assert!(device_setting(&dim) && screen_setting(&dim));
        let ambient = Setting::AmbientMode(AmbientMode::Off);
        assert!(device_setting(&ambient) && !screen_setting(&ambient));
        let mic = Setting::MicVolume(MicVolume::clamped(3));
        assert!(!device_setting(&mic) && !screen_setting(&mic));
    }

    #[test]
    fn firmware_sin_auriculares_queda_vacio() {
        let mut bytes = vec![6, 0x10];
        bytes.extend(b"0000.003.0820001.029.0270000.000.0000000.000.000");
        let f = Firmware::from_version(&VersionInfo::parse(&packet(&bytes)).unwrap());
        assert_eq!(f.dsp.as_deref(), Some("0000.003.082"));
        assert_eq!(f.mcu.as_deref(), Some("0001.029.027"));
        assert_eq!((f.headset, f.bluetooth), (None, None));
    }
}
