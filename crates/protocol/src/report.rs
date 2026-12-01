//! Lecturas por COL01 (doc 02 §2): peticiones y parseo de sus respuestas.

use crate::consts::{PACKET_LEN, REPORT_ID_COMMAND, opcode};
use crate::parse::{
    ParseError, chatmix_at, expect_header, field, flag, require_len, stream_mix_at,
};
use crate::values::{
    AmbientMode, Battery, BtAutoMute, ChatMix, EqLevel, EqPreset, Gain, HeadphoneVolume, LineOut,
    MicLed, MicVolume, Sidetone, StreamMix, Timeout, Transparency, WirelessMode,
};

/// Petición de lectura.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Query {
    Version,
    State,
    System,
    Headset,
}

impl Query {
    /// Orden de sincronización al conectar (doc 02 §6).
    pub const SYNC_ORDER: [Self; 4] = [Self::Version, Self::State, Self::System, Self::Headset];

    pub const fn opcode(self) -> u8 {
        match self {
            Self::Version => opcode::VERSION_INFO,
            Self::State => opcode::STATE_DUMP,
            Self::System => opcode::SYSTEM_DUMP,
            Self::Headset => opcode::HEADSET_QUERY,
        }
    }

    /// Paquete `[0x06, opcode, 0x00]` + ceros.
    pub fn encode(self) -> [u8; PACKET_LEN] {
        let mut packet = [0u8; PACKET_LEN];
        packet[0] = REPORT_ID_COMMAND;
        packet[1] = self.opcode();
        packet
    }

    /// ¿Es `buf` la respuesta a esta petición? Lo que no lo sea se descarta.
    pub fn is_response(self, buf: &[u8]) -> bool {
        buf.starts_with(&[REPORT_ID_COMMAND, self.opcode()])
    }
}

/// `STATE_DUMP` (opcode `0x20`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateDump {
    pub headphone_volume: HeadphoneVolume,
    pub gain: Gain,
    pub eq_preset: EqPreset,
    pub eq_bands: [EqLevel; 10],
    pub mic_volume: MicVolume,
    pub sidetone: Sidetone,
    pub line_out: LineOut,
    pub chatmix: ChatMix,
    pub stream_mix: StreamMix,
}

impl StateDump {
    pub const MIN_LEN: usize = 26;

    pub fn parse(buf: &[u8]) -> Result<Self, ParseError> {
        expect_header(buf, REPORT_ID_COMMAND, Some(opcode::STATE_DUMP))?;
        require_len(buf, Self::MIN_LEN)?;
        let mut eq_bands = [EqLevel::FLAT; 10];
        for (i, band) in eq_bands.iter_mut().enumerate() {
            *band = field(buf, 7 + i, EqLevel::new)?;
        }
        Ok(Self {
            headphone_volume: field(buf, 3, HeadphoneVolume::new)?,
            gain: field(buf, 4, Gain::from_raw)?,
            eq_preset: field(buf, 6, EqPreset::new)?,
            eq_bands,
            mic_volume: field(buf, 17, MicVolume::new)?,
            sidetone: field(buf, 18, Sidetone::from_raw)?,
            line_out: field(buf, 19, LineOut::from_raw)?,
            chatmix: chatmix_at(buf, 20)?,
            stream_mix: stream_mix_at(buf, 22)?,
        })
    }
}

/// Estado del Bluetooth (bytes 4–5 de `SYSTEM_DUMP` o evento `0xB5`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BtStatus {
    Off,
    Pairing,
    Searching,
    Connected,
    /// Par no documentado: se conserva para registrarlo.
    Unknown(u8, u8),
}

impl BtStatus {
    pub const fn from_pair(a: u8, b: u8) -> Self {
        match (a, b) {
            (1, 0) => Self::Off,
            (2, 0) => Self::Pairing,
            (4, 2) | (4, 4) => Self::Searching,
            (4, 1) => Self::Connected,
            _ => Self::Unknown(a, b),
        }
    }
}

/// Enlace con el headset (bytes 14–15 de `SYSTEM_DUMP`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HeadsetLink {
    Connected,
    Reconnecting,
    Off,
    /// Par no documentado: se conserva para registrarlo.
    Unknown(u8, u8),
}

impl HeadsetLink {
    pub const fn from_pair(a: u8, b: u8) -> Self {
        match (a, b) {
            (8, 8) => Self::Connected,
            (0, 1) => Self::Reconnecting,
            (4, 1) => Self::Off,
            _ => Self::Unknown(a, b),
        }
    }
}

/// `SYSTEM_DUMP` (opcode `0xB0`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SystemDump {
    pub bt_on_power: bool,
    pub bt_auto_mute: BtAutoMute,
    pub bt_status: BtStatus,
    pub headset_battery: Battery,
    /// `None` = la base no tiene batería puesta (raw 0).
    pub dock_battery: Option<Battery>,
    pub transparency: Transparency,
    /// Mute por el botón físico.
    pub mic_muted: bool,
    pub ambient_mode: AmbientMode,
    pub mic_led: MicLed,
    pub auto_off: Timeout,
    pub wireless_mode: WirelessMode,
    pub headset_link: HeadsetLink,
}

impl SystemDump {
    pub const MIN_LEN: usize = 16;

    pub fn parse(buf: &[u8]) -> Result<Self, ParseError> {
        expect_header(buf, REPORT_ID_COMMAND, Some(opcode::SYSTEM_DUMP))?;
        require_len(buf, Self::MIN_LEN)?;
        Ok(Self {
            bt_on_power: field(buf, 2, flag)?,
            bt_auto_mute: field(buf, 3, BtAutoMute::from_raw)?,
            bt_status: BtStatus::from_pair(buf[4], buf[5]),
            headset_battery: field(buf, 6, Battery::new)?,
            dock_battery: dock_battery_at(buf, 7)?,
            transparency: field(buf, 8, Transparency::new)?,
            mic_muted: field(buf, 9, flag)?,
            ambient_mode: field(buf, 10, AmbientMode::from_raw)?,
            mic_led: field(buf, 11, MicLed::new)?,
            auto_off: field(buf, 12, Timeout::new)?,
            wireless_mode: field(buf, 13, WirelessMode::from_raw)?,
            headset_link: HeadsetLink::from_pair(buf[14], buf[15]),
        })
    }
}

fn dock_battery_at(buf: &[u8], offset: usize) -> Result<Option<Battery>, ParseError> {
    let battery = field(buf, offset, Battery::new)?;
    Ok((battery.get() != 0).then_some(battery))
}

/// Respuesta a `HEADSET_QUERY` (opcode `0xB7`); llega igual como evento por COL02.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HeadsetStatus {
    pub headset_battery: Battery,
    /// `None` = la base no tiene batería puesta (raw 0).
    pub dock_battery: Option<Battery>,
    pub connected: bool,
}

impl HeadsetStatus {
    pub const MIN_LEN: usize = 5;

    /// Respuesta por COL01 (report ID `0x06`).
    pub fn parse(buf: &[u8]) -> Result<Self, ParseError> {
        expect_header(buf, REPORT_ID_COMMAND, Some(opcode::HEADSET_QUERY))?;
        Self::parse_body(buf)
    }

    /// Cuerpo sin comprobar la cabecera (compartido con el evento).
    pub(crate) fn parse_body(buf: &[u8]) -> Result<Self, ParseError> {
        require_len(buf, Self::MIN_LEN)?;
        Ok(Self {
            headset_battery: field(buf, 2, Battery::new)?,
            dock_battery: dock_battery_at(buf, 3)?,
            connected: buf[4] == 8,
        })
    }
}

/// `VERSION_INFO` (opcode `0x10`): ASCII desde el byte 2 hasta el primer `0x00`,
/// cuatro campos de 12 caracteres (DSP, MCU, headset, Bluetooth).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionInfo {
    text: String,
}

impl VersionInfo {
    const FIELD_LEN: usize = 12;

    pub fn parse(buf: &[u8]) -> Result<Self, ParseError> {
        expect_header(buf, REPORT_ID_COMMAND, Some(opcode::VERSION_INFO))?;
        let body = &buf[2..];
        let end = body.iter().position(|&b| b == 0).unwrap_or(body.len());
        let body = &body[..end];
        if let Some(i) = body.iter().position(|b| !b.is_ascii()) {
            return Err(ParseError::NotAscii { offset: 2 + i });
        }
        Ok(Self {
            text: body.iter().map(|&b| char::from(b)).collect(),
        })
    }

    /// Texto completo tal como llegó.
    pub fn raw_text(&self) -> &str {
        &self.text
    }

    /// Campo `index` (0–3), sin espacios a los lados. `None` si el texto no llega.
    fn field(&self, index: usize) -> Option<&str> {
        let start = index * Self::FIELD_LEN;
        let end = (start + Self::FIELD_LEN).min(self.text.len());
        self.text
            .get(start..end)
            .filter(|s| !s.is_empty())
            .map(str::trim)
    }

    pub fn dsp(&self) -> Option<&str> {
        self.field(0)
    }

    pub fn mcu(&self) -> Option<&str> {
        self.field(1)
    }

    pub fn headset(&self) -> Option<&str> {
        self.field(2)
    }

    pub fn bluetooth(&self) -> Option<&str> {
        self.field(3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paquete(bytes: &[u8]) -> [u8; PACKET_LEN] {
        let mut p = [0u8; PACKET_LEN];
        p[..bytes.len()].copy_from_slice(bytes);
        p
    }

    #[test]
    fn peticiones() {
        for q in Query::SYNC_ORDER {
            let p = q.encode();
            assert_eq!(&p[..2], &[0x06, q.opcode()]);
            assert!(p[2..].iter().all(|&b| b == 0));
            assert!(q.is_response(&paquete(&[0x06, q.opcode(), 1, 2])));
            assert!(!q.is_response(&paquete(&[0x07, q.opcode()])));
            assert!(!q.is_response(&[0x06]));
        }
        assert_eq!(
            Query::SYNC_ORDER.map(Query::opcode),
            [0x10, 0x20, 0xB0, 0xB7]
        );
    }

    // Formato confirmado con una captura real: ver tests/capturas.rs.
    #[test]
    fn sintetico_version_info() {
        let mut bytes = vec![0x06, 0x10];
        bytes.extend_from_slice(b"DSP 1.2.3   MCU 4.5.6   HS 7.8.9    BT 0.1.2");
        let v = VersionInfo::parse(&paquete(&bytes)).unwrap();
        assert_eq!(v.dsp(), Some("DSP 1.2.3"));
        assert_eq!(v.mcu(), Some("MCU 4.5.6"));
        assert_eq!(v.headset(), Some("HS 7.8.9"));
        assert_eq!(v.bluetooth(), Some("BT 0.1.2"));
    }

    #[test]
    fn sintetico_version_info_corta_o_no_ascii() {
        let v = VersionInfo::parse(&paquete(&[0x06, 0x10, b'A', b'B'])).unwrap();
        assert_eq!(v.dsp(), Some("AB"));
        assert_eq!(v.mcu(), None);
        let v = VersionInfo::parse(&[0x06, 0x10]).unwrap();
        assert_eq!(v.raw_text(), "");
        assert_eq!(
            VersionInfo::parse(&paquete(&[0x06, 0x10, b'A', 0xC3])),
            Err(ParseError::NotAscii { offset: 3 })
        );
    }

    #[test]
    fn sintetico_headset_query() {
        let h = HeadsetStatus::parse(&paquete(&[0x06, 0xB7, 3, 0, 8])).unwrap();
        assert_eq!(h.headset_battery.get(), 3);
        assert_eq!(h.dock_battery, None);
        assert!(h.connected);
        let h = HeadsetStatus::parse(&paquete(&[0x06, 0xB7, 8, 5, 0])).unwrap();
        assert_eq!(h.dock_battery.map(Battery::get), Some(5));
        assert!(!h.connected);
        assert_eq!(
            HeadsetStatus::parse(&paquete(&[0x06, 0xB7, 9, 0, 8])),
            Err(ParseError::OutOfRange {
                offset: 2,
                value: 9
            })
        );
    }

    #[test]
    fn estados_bt_y_enlace() {
        assert_eq!(BtStatus::from_pair(4, 4), BtStatus::Searching);
        assert_eq!(BtStatus::from_pair(9, 9), BtStatus::Unknown(9, 9));
        assert_eq!(HeadsetLink::from_pair(0, 1), HeadsetLink::Reconnecting);
        assert_eq!(HeadsetLink::from_pair(4, 1), HeadsetLink::Off);
    }

    #[test]
    fn cabecera_incorrecta() {
        assert_eq!(
            StateDump::parse(&paquete(&[0x06, 0xB0])),
            Err(ParseError::WrongOpcode {
                expected: 0x20,
                got: 0xB0
            })
        );
        assert_eq!(
            SystemDump::parse(&paquete(&[0x07, 0xB0])),
            Err(ParseError::WrongReportId {
                expected: 0x06,
                got: 0x07
            })
        );
        assert_eq!(
            StateDump::parse(&[]),
            Err(ParseError::TooShort { needed: 2, got: 0 })
        );
    }
}
