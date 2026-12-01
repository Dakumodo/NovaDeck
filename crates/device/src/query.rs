//! Petición / respuesta por COL01 (doc 02 §1): enviar `[0x06, opcode, 0x00]` y leer
//! hasta ~0,8 s, con lecturas de 100 ms, descartando lo que no sea la respuesta.

use std::fmt;
use std::io;
use std::time::{Duration, Instant};

use protocol::Query;
use protocol::consts::PACKET_LEN;

use crate::Transport;

/// Tiempo máximo esperando una respuesta.
pub const RESPONSE_TIMEOUT: Duration = Duration::from_millis(800);
/// Timeout de cada lectura individual.
pub const READ_TIMEOUT_MS: i32 = 100;

#[derive(Debug)]
pub enum QueryError {
    Io(io::Error),
    /// No llegó la respuesta a tiempo.
    Timeout(Query),
}

impl fmt::Display for QueryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "error de E/S HID: {e}"),
            Self::Timeout(q) => write!(f, "sin respuesta a {q:?} (opcode {:#04x})", q.opcode()),
        }
    }
}

impl std::error::Error for QueryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Timeout(_) => None,
        }
    }
}

impl From<io::Error> for QueryError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// Hace la petición `q` y devuelve el reporte de respuesta tal cual (con report ID).
pub fn query(t: &mut impl Transport, q: Query) -> Result<Vec<u8>, QueryError> {
    query_within(t, q, RESPONSE_TIMEOUT)
}

/// Como [`query`], con un límite de tiempo propio. Siempre hace al menos una lectura.
pub fn query_within(
    t: &mut impl Transport,
    q: Query,
    limit: Duration,
) -> Result<Vec<u8>, QueryError> {
    t.write(&q.encode())?;
    let deadline = Instant::now() + limit;
    let mut buf = [0u8; PACKET_LEN];
    loop {
        let n = t.read(&mut buf, READ_TIMEOUT_MS)?;
        if q.is_response(&buf[..n]) {
            return Ok(buf[..n].to_vec());
        }
        if Instant::now() >= deadline {
            return Err(QueryError::Timeout(q));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;

    /// Transporte falso: devuelve los reportes en cola; luego "nada".
    #[derive(Default)]
    struct Falso {
        escritos: Vec<Vec<u8>>,
        cola: VecDeque<Vec<u8>>,
    }

    impl Transport for Falso {
        fn write(&mut self, packet: &[u8]) -> io::Result<()> {
            self.escritos.push(packet.to_vec());
            Ok(())
        }

        fn read(&mut self, buf: &mut [u8], _timeout_ms: i32) -> io::Result<usize> {
            match self.cola.pop_front() {
                Some(r) => {
                    buf[..r.len()].copy_from_slice(&r);
                    Ok(r.len())
                }
                None => Ok(0),
            }
        }
    }

    #[test]
    fn escribe_la_peticion_y_descarta_lo_ajeno() {
        let mut t = Falso::default();
        t.cola.push_back(vec![0x07, 0x25, 10]); // evento
        t.cola.push_back(vec![0x06, 0xB0, 1]); // otra respuesta
        t.cola.push_back(vec![0x06, 0x20, 0, 29]); // la buena
        let r = query(&mut t, Query::State).unwrap();
        assert_eq!(r, [0x06, 0x20, 0, 29]);
        assert_eq!(t.escritos, [Query::State.encode().to_vec()]);
    }

    #[test]
    fn sin_respuesta_da_timeout() {
        let mut t = Falso::default();
        t.cola.push_back(vec![0x06, 0xB0]);
        let r = query_within(&mut t, Query::Version, Duration::ZERO);
        assert!(matches!(r, Err(QueryError::Timeout(Query::Version))));
    }

    #[test]
    fn error_de_io_se_propaga() {
        struct Roto;
        impl Transport for Roto {
            fn write(&mut self, _: &[u8]) -> io::Result<()> {
                Err(io::Error::other("desconectado"))
            }
            fn read(&mut self, _: &mut [u8], _: i32) -> io::Result<usize> {
                unreachable!()
            }
        }
        assert!(matches!(
            query(&mut Roto, Query::State),
            Err(QueryError::Io(_))
        ));
    }
}
