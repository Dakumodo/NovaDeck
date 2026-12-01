//! Escrituras (doc 02 §3). El mismo tipo sirve para decodificar su eco en COL02:
//! el DAC anuncia cada cambio con el mismo opcode y el valor en `byte[2..]`.

use crate::consts::{PACKET_LEN, REPORT_ID_COMMAND, opcode as op};
use crate::parse::{ParseError, chatmix_at, field, flag, stream_mix_at};
use crate::values::{
    AmbientMode, BtAutoMute, ChatMix, EqBandIndex, EqLevel, EqPreset, Gain, HeadphoneVolume,
    HomeScreen, LineOut, MicLed, MicVolume, ScreenBrightness, Sidetone, StreamMix, Timeout,
    Transparency, WirelessMode,
};

/// Un ajuste del DAC con su valor ya validado.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Setting {
    HeadphoneVolume(HeadphoneVolume),
    Gain(Gain),
    EqPreset(EqPreset),
    EqBand {
        band: EqBandIndex,
        level: EqLevel,
    },
    MicVolume(MicVolume),
    Sidetone(Sidetone),
    LineOut(LineOut),
    ChatMix(ChatMix),
    /// Siempre los tres faders en un solo comando.
    StreamMix(StreamMix),
    /// ChatMix on/off: parte del modo Sonar (doc 02 §4.6).
    SonarChatMix(bool),
    /// Solo escritura: no aparece en los dumps.
    ScreenDim(Timeout),
    /// Solo escritura: no aparece en los dumps.
    ScreenBrightness(ScreenBrightness),
    /// Solo escritura: no aparece en los dumps.
    HomeScreen(HomeScreen),
    /// Icono Sonar: parte del modo Sonar (doc 02 §4.6).
    SonarIcon(bool),
    BtOnPower(bool),
    BtAutoMute(BtAutoMute),
    Transparency(Transparency),
    AmbientMode(AmbientMode),
    MicLed(MicLed),
    AutoOff(Timeout),
    /// Al cambiarlo el headset se reconecta.
    WirelessMode(WirelessMode),
}

impl Setting {
    /// Opcode de escritura (y de su eco en COL02).
    pub const fn opcode(&self) -> u8 {
        match self {
            Self::HeadphoneVolume(_) => op::HEADPHONE_VOLUME,
            Self::Gain(_) => op::GAIN,
            Self::EqPreset(_) => op::EQ_PRESET,
            Self::EqBand { .. } => op::EQ_BAND,
            Self::MicVolume(_) => op::MIC_VOLUME,
            Self::Sidetone(_) => op::SIDETONE,
            Self::LineOut(_) => op::LINE_OUT,
            Self::ChatMix(_) => op::CHATMIX,
            Self::StreamMix(_) => op::STREAM_MIX,
            Self::SonarChatMix(_) => op::SONAR_CHATMIX,
            Self::ScreenDim(_) => op::SCREEN_DIM,
            Self::ScreenBrightness(_) => op::SCREEN_BRIGHTNESS,
            Self::HomeScreen(_) => op::HOME_SCREEN,
            Self::SonarIcon(_) => op::SONAR_ICON,
            Self::BtOnPower(_) => op::BT_ON_POWER,
            Self::BtAutoMute(_) => op::BT_AUTO_MUTE,
            Self::Transparency(_) => op::TRANSPARENCY,
            Self::AmbientMode(_) => op::AMBIENT_MODE,
            Self::MicLed(_) => op::MIC_LED,
            Self::AutoOff(_) => op::AUTO_OFF,
            Self::WirelessMode(_) => op::WIRELESS_MODE,
        }
    }

    /// Argumentos tras el opcode; el resto del paquete va a cero.
    fn args(self) -> [u8; 4] {
        let one = |v: u8| [v, 0, 0, 0];
        match self {
            Self::HeadphoneVolume(v) => one(v.get()),
            Self::Gain(v) => one(v.raw()),
            Self::EqPreset(v) => one(v.get()),
            Self::EqBand { band, level } => [band.get(), level.get(), 0, 0],
            Self::MicVolume(v) => one(v.get()),
            Self::Sidetone(v) => one(v.raw()),
            Self::LineOut(v) => one(v.raw()),
            Self::ChatMix(m) => [m.game(), m.chat(), 0, 0],
            Self::StreamMix(s) => [s.main(), 0, s.aux(), s.mic()],
            Self::SonarChatMix(on) | Self::SonarIcon(on) | Self::BtOnPower(on) => one(u8::from(on)),
            Self::ScreenDim(v) | Self::AutoOff(v) => one(v.get()),
            Self::ScreenBrightness(v) => one(v.get()),
            Self::HomeScreen(v) => one(v.raw()),
            Self::BtAutoMute(v) => one(v.raw()),
            Self::Transparency(v) => one(v.get()),
            Self::AmbientMode(v) => one(v.raw()),
            Self::MicLed(v) => one(v.get()),
            Self::WirelessMode(v) => one(v.raw()),
        }
    }

    /// Paquete de 64 bytes listo para escribir por COL01:
    /// `[0x06, opcode, args...]` + ceros.
    pub fn encode(self) -> [u8; PACKET_LEN] {
        let mut packet = [0u8; PACKET_LEN];
        packet[0] = REPORT_ID_COMMAND;
        packet[1] = self.opcode();
        packet[2..6].copy_from_slice(&self.args());
        packet
    }

    /// Decodifica el valor de un reporte cuyo opcode (`buf[1]`) es `opcode`.
    /// `None` si el opcode no corresponde a ningún ajuste. No mira el report ID.
    pub(crate) fn decode(opcode: u8, buf: &[u8]) -> Option<Result<Self, ParseError>> {
        let setting = match opcode {
            op::HEADPHONE_VOLUME => field(buf, 2, HeadphoneVolume::new).map(Self::HeadphoneVolume),
            op::GAIN => field(buf, 2, Gain::from_raw).map(Self::Gain),
            op::EQ_PRESET => field(buf, 2, EqPreset::new).map(Self::EqPreset),
            op::EQ_BAND => eq_band_at(buf),
            op::MIC_VOLUME => field(buf, 2, MicVolume::new).map(Self::MicVolume),
            op::SIDETONE => field(buf, 2, Sidetone::from_raw).map(Self::Sidetone),
            op::LINE_OUT => field(buf, 2, LineOut::from_raw).map(Self::LineOut),
            op::CHATMIX => chatmix_at(buf, 2).map(Self::ChatMix),
            op::STREAM_MIX => stream_mix_at(buf, 2).map(Self::StreamMix),
            op::SONAR_CHATMIX => field(buf, 2, flag).map(Self::SonarChatMix),
            op::SCREEN_DIM => field(buf, 2, Timeout::new).map(Self::ScreenDim),
            op::SCREEN_BRIGHTNESS => {
                field(buf, 2, ScreenBrightness::new).map(Self::ScreenBrightness)
            }
            op::HOME_SCREEN => field(buf, 2, HomeScreen::from_raw).map(Self::HomeScreen),
            op::SONAR_ICON => field(buf, 2, flag).map(Self::SonarIcon),
            op::BT_ON_POWER => field(buf, 2, flag).map(Self::BtOnPower),
            op::BT_AUTO_MUTE => field(buf, 2, BtAutoMute::from_raw).map(Self::BtAutoMute),
            op::TRANSPARENCY => field(buf, 2, Transparency::new).map(Self::Transparency),
            op::AMBIENT_MODE => field(buf, 2, AmbientMode::from_raw).map(Self::AmbientMode),
            op::MIC_LED => field(buf, 2, MicLed::new).map(Self::MicLed),
            op::AUTO_OFF => field(buf, 2, Timeout::new).map(Self::AutoOff),
            op::WIRELESS_MODE => field(buf, 2, WirelessMode::from_raw).map(Self::WirelessMode),
            _ => return None,
        };
        Some(setting)
    }
}

fn eq_band_at(buf: &[u8]) -> Result<Setting, ParseError> {
    Ok(Setting::EqBand {
        band: field(buf, 2, EqBandIndex::new)?,
        level: field(buf, 3, EqLevel::new)?,
    })
}

/// Orden para aplicar una curva de EQ: las 10 bandas **antes** que el preset, para que
/// un perfil CUSTOM conserve su curva y uno con preset con nombre acabe en él
/// (doc 02 §4.10).
pub fn eq_sequence(bands: [EqLevel; 10], preset: EqPreset) -> [Setting; 11] {
    std::array::from_fn(|i| match bands.get(i) {
        Some(&level) => Setting::EqBand {
            band: EqBandIndex::clamped(i as u8 + 1),
            level,
        },
        None => Setting::EqPreset(preset),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cabecera_y_ceros(packet: &[u8; PACKET_LEN], args: &[u8]) {
        assert_eq!(packet[0], REPORT_ID_COMMAND);
        assert_eq!(&packet[2..2 + args.len()], args);
        assert!(packet[2 + args.len()..].iter().all(|&b| b == 0));
    }

    #[test]
    fn stream_mix_manda_los_tres_faders() {
        let p = Setting::StreamMix(StreamMix::new(80, 45, 100)).encode();
        assert_eq!(p[1], 0x47);
        cabecera_y_ceros(&p, &[80, 0, 45, 100]);
    }

    #[test]
    fn chatmix_manda_el_par() {
        let p = Setting::ChatMix(ChatMix::from_pair(100, 58)).encode();
        assert_eq!(p[1], 0x45);
        cabecera_y_ceros(&p, &[100, 58]);
    }

    #[test]
    fn banda_eq() {
        let s = Setting::EqBand {
            band: EqBandIndex::clamped(3),
            level: EqLevel::clamped(27),
        };
        let p = s.encode();
        assert_eq!(p[1], 0x31);
        cabecera_y_ceros(&p, &[3, 27]);
    }

    #[test]
    fn opcodes_de_un_argumento() {
        let casos = [
            (
                Setting::HeadphoneVolume(HeadphoneVolume::clamped(29)),
                0x25,
                29,
            ),
            (Setting::Gain(Gain::High), 0x27, 2),
            (Setting::EqPreset(EqPreset::clamped(18)), 0x2E, 18),
            (Setting::MicVolume(MicVolume::clamped(10)), 0x37, 10),
            (Setting::Sidetone(Sidetone::Medium), 0x39, 2),
            (Setting::LineOut(LineOut::Speakers), 0x43, 1),
            (Setting::SonarChatMix(true), 0x49, 1),
            (Setting::ScreenDim(Timeout::clamped(6)), 0x83, 6),
            (
                Setting::ScreenBrightness(ScreenBrightness::clamped(7)),
                0x85,
                7,
            ),
            (Setting::HomeScreen(HomeScreen::Simple), 0x89, 1),
            (Setting::SonarIcon(false), 0x8D, 0),
            (Setting::BtOnPower(true), 0xB2, 1),
            (Setting::BtAutoMute(BtAutoMute::Mute), 0xB3, 2),
            (Setting::Transparency(Transparency::clamped(10)), 0xB9, 10),
            (Setting::AmbientMode(AmbientMode::Anc), 0xBD, 2),
            (Setting::MicLed(MicLed::clamped(1)), 0xBF, 1),
            (Setting::AutoOff(Timeout::clamped(4)), 0xC1, 4),
            (Setting::WirelessMode(WirelessMode::Range), 0xC3, 1),
        ];
        for (setting, opcode, arg) in casos {
            let p = setting.encode();
            assert_eq!(p[1], opcode, "{setting:?}");
            cabecera_y_ceros(&p, &[arg]);
        }
    }

    #[test]
    fn eq_bandas_antes_que_preset() {
        let bands: [EqLevel; 10] = std::array::from_fn(|i| EqLevel::clamped(i as u8 * 4));
        let seq = eq_sequence(bands, EqPreset::CUSTOM);
        for (i, s) in seq[..10].iter().enumerate() {
            assert_eq!(
                *s,
                Setting::EqBand {
                    band: EqBandIndex::clamped(i as u8 + 1),
                    level: bands[i]
                }
            );
        }
        assert_eq!(seq[10], Setting::EqPreset(EqPreset::CUSTOM));
    }
}
