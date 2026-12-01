//! Error de parseo y utilidades internas para leer reportes sin indexar a ciegas.

use std::fmt;

use crate::values::{ChatMix, StreamMix};

/// Por qué un reporte no se pudo interpretar. Nunca hay `panic`: un reporte malo
/// produce un error y quien escucha decide (normalmente, registrarlo y seguir).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseError {
    /// El reporte es más corto de lo necesario.
    TooShort { needed: usize, got: usize },
    /// El byte 0 no es el report ID esperado.
    WrongReportId { expected: u8, got: u8 },
    /// El byte 1 no es el opcode esperado.
    WrongOpcode { expected: u8, got: u8 },
    /// El byte `offset` trae un valor fuera de rango o de escalera.
    /// Para pares (ChatMix) y tríos (Stream Mix), `offset` es el primer byte del grupo.
    OutOfRange { offset: usize, value: u8 },
    /// Texto de versión con un byte no ASCII.
    NotAscii { offset: usize },
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::TooShort { needed, got } => {
                write!(
                    f,
                    "reporte demasiado corto: {got} bytes, se necesitan {needed}"
                )
            }
            Self::WrongReportId { expected, got } => {
                write!(f, "report ID {got:#04x}, se esperaba {expected:#04x}")
            }
            Self::WrongOpcode { expected, got } => {
                write!(f, "opcode {got:#04x}, se esperaba {expected:#04x}")
            }
            Self::OutOfRange { offset, value } => {
                write!(f, "valor {value} fuera de rango en el byte {offset}")
            }
            Self::NotAscii { offset } => write!(f, "byte no ASCII en el texto (byte {offset})"),
        }
    }
}

impl std::error::Error for ParseError {}

pub(crate) fn require_len(buf: &[u8], needed: usize) -> Result<(), ParseError> {
    if buf.len() < needed {
        return Err(ParseError::TooShort {
            needed,
            got: buf.len(),
        });
    }
    Ok(())
}

/// Comprueba report ID y, si se da, opcode.
pub(crate) fn expect_header(
    buf: &[u8],
    report_id: u8,
    opcode: Option<u8>,
) -> Result<(), ParseError> {
    require_len(buf, 2)?;
    if buf[0] != report_id {
        return Err(ParseError::WrongReportId {
            expected: report_id,
            got: buf[0],
        });
    }
    if let Some(expected) = opcode
        && buf[1] != expected
    {
        return Err(ParseError::WrongOpcode {
            expected,
            got: buf[1],
        });
    }
    Ok(())
}

/// Lee el byte `offset` y lo convierte con `parse`; fuera de rango → error.
pub(crate) fn field<T>(
    buf: &[u8],
    offset: usize,
    parse: impl FnOnce(u8) -> Option<T>,
) -> Result<T, ParseError> {
    let value = *buf.get(offset).ok_or(ParseError::TooShort {
        needed: offset + 1,
        got: buf.len(),
    })?;
    parse(value).ok_or(ParseError::OutOfRange { offset, value })
}

pub(crate) fn flag(raw: u8) -> Option<bool> {
    match raw {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// ChatMix como par `(game, chat)` en `offset`, `offset + 1`. Debe estar en la escalera.
pub(crate) fn chatmix_at(buf: &[u8], offset: usize) -> Result<ChatMix, ParseError> {
    let game = field(buf, offset, Some)?;
    let chat = field(buf, offset + 1, Some)?;
    ChatMix::from_pair_exact(game, chat).ok_or(ParseError::OutOfRange {
        offset,
        value: game,
    })
}

/// Stream Mix como `main, _, aux, mic` desde `offset`. Deben ser múltiplos de 5 ≤ 100.
pub(crate) fn stream_mix_at(buf: &[u8], offset: usize) -> Result<StreamMix, ParseError> {
    let main = field(buf, offset, Some)?;
    let aux = field(buf, offset + 2, Some)?;
    let mic = field(buf, offset + 3, Some)?;
    StreamMix::exact(main, aux, mic).ok_or(ParseError::OutOfRange {
        offset,
        value: main,
    })
}
