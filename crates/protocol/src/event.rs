//! Eventos asíncronos de COL02 (doc 02 §3–4). Solo llegan en modo Sonar.

use crate::consts::{REPORT_ID_EVENT, opcode};
use crate::parse::{ParseError, expect_header, field, flag};
use crate::report::{BtStatus, HeadsetStatus};
use crate::setting::Setting;

/// Un reporte `[0x07, opcode, payload...]` de COL02.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    /// Un ajuste cambió (desde el propio aparato o como eco de una escritura).
    /// Nota: tras `WirelessMode`, el headset se reconecta.
    Setting(Setting),
    /// `0xB5`: estado del Bluetooth.
    BtStatus(BtStatus),
    /// `0xB7`: conexión / batería del headset.
    Headset(HeadsetStatus),
    /// `0xBB`: mute del micro por el botón físico.
    MicMuted(bool),
    /// Opcode no documentado: se conserva para registrarlo, nunca es un error.
    Unknown { opcode: u8 },
}

impl Event {
    /// Interpreta un reporte de COL02. Nunca hace `panic`, sea cual sea `buf`.
    pub fn parse(buf: &[u8]) -> Result<Self, ParseError> {
        expect_header(buf, REPORT_ID_EVENT, None)?;
        let op = buf[1];
        if let Some(setting) = Setting::decode(op, buf) {
            return setting.map(Self::Setting);
        }
        Ok(match op {
            opcode::BT_STATUS => Self::BtStatus(BtStatus::from_pair(
                field(buf, 2, Some)?,
                field(buf, 3, Some)?,
            )),
            opcode::HEADSET_QUERY => Self::Headset(HeadsetStatus::parse_body(buf)?),
            opcode::MIC_MUTED => Self::MicMuted(field(buf, 2, flag)?),
            _ => Self::Unknown { opcode: op },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::consts::PACKET_LEN;
    use crate::values::*;

    fn evento(bytes: &[u8]) -> [u8; PACKET_LEN] {
        let mut p = [0u8; PACKET_LEN];
        p[..bytes.len()].copy_from_slice(bytes);
        p
    }

    /// Un ajuste de cada tipo, con valores no triviales.
    fn muestras() -> Vec<Setting> {
        vec![
            Setting::HeadphoneVolume(HeadphoneVolume::clamped(29)),
            Setting::Gain(Gain::Low),
            Setting::EqPreset(EqPreset::clamped(12)),
            Setting::EqBand {
                band: EqBandIndex::clamped(10),
                level: EqLevel::clamped(40),
            },
            Setting::MicVolume(MicVolume::clamped(4)),
            Setting::Sidetone(Sidetone::High),
            Setting::LineOut(LineOut::Stream),
            Setting::ChatMix(ChatMix::from_pair(41, 100)),
            Setting::StreamMix(StreamMix::new(5, 50, 95)),
            Setting::SonarChatMix(true),
            Setting::ScreenDim(Timeout::clamped(3)),
            Setting::ScreenBrightness(ScreenBrightness::clamped(9)),
            Setting::HomeScreen(HomeScreen::Detailed),
            Setting::SonarIcon(true),
            Setting::BtOnPower(false),
            Setting::BtAutoMute(BtAutoMute::Minus12Db),
            Setting::Transparency(Transparency::clamped(0)),
            Setting::AmbientMode(AmbientMode::Transparency),
            Setting::MicLed(MicLed::clamped(10)),
            Setting::AutoOff(Timeout::clamped(6)),
            Setting::WirelessMode(WirelessMode::Speed),
        ]
    }

    #[test]
    fn sintetico_eco_de_cada_escritura() {
        // El eco usa el mismo formato que la escritura, con report ID 0x07.
        for s in muestras() {
            let mut p = s.encode();
            p[0] = REPORT_ID_EVENT;
            assert_eq!(Event::parse(&p), Ok(Event::Setting(s)), "{s:?}");
        }
    }

    #[test]
    fn sintetico_eventos_propios() {
        assert_eq!(
            Event::parse(&evento(&[0x07, 0xB5, 4, 1])),
            Ok(Event::BtStatus(BtStatus::Connected))
        );
        assert_eq!(
            Event::parse(&evento(&[0x07, 0xBB, 1])),
            Ok(Event::MicMuted(true))
        );
        assert_eq!(
            Event::parse(&evento(&[0x07, 0xB7, 6, 0, 8])),
            Ok(Event::Headset(HeadsetStatus {
                headset_battery: Battery::clamped(6),
                dock_battery: None,
                connected: true,
            }))
        );
    }

    #[test]
    fn opcode_desconocido_no_es_error() {
        assert_eq!(
            Event::parse(&evento(&[0x07, 0x01])),
            Ok(Event::Unknown { opcode: 0x01 })
        );
    }

    #[test]
    fn errores() {
        assert_eq!(
            Event::parse(&evento(&[0x06, 0x25, 10])),
            Err(ParseError::WrongReportId {
                expected: 0x07,
                got: 0x06
            })
        );
        assert_eq!(
            Event::parse(&evento(&[0x07, 0x25, 57])),
            Err(ParseError::OutOfRange {
                offset: 2,
                value: 57
            })
        );
        assert_eq!(
            Event::parse(&evento(&[0x07, 0x45, 100, 30])),
            Err(ParseError::OutOfRange {
                offset: 2,
                value: 100
            })
        );
        assert_eq!(
            Event::parse(&evento(&[0x07, 0x47, 100, 0, 42, 0])),
            Err(ParseError::OutOfRange {
                offset: 2,
                value: 100
            })
        );
        assert_eq!(
            Event::parse(&[0x07, 0x25]),
            Err(ParseError::TooShort { needed: 3, got: 2 })
        );
    }

    #[test]
    fn nunca_hace_panic() {
        // Todos los opcodes, varios rellenos y todas las longitudes.
        for op in 0..=255u8 {
            for relleno in [0u8, 1, 8, 100, 0xFF] {
                let mut p = [relleno; PACKET_LEN];
                p[0] = REPORT_ID_EVENT;
                p[1] = op;
                for len in 0..=PACKET_LEN {
                    let _ = Event::parse(&p[..len]);
                }
            }
        }
    }
}
