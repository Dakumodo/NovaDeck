use std::io;

/// Un handle HID: escribir un paquete y leer uno con timeout.
pub trait Transport {
    /// Escribe un paquete completo (byte 0 = report ID).
    fn write(&mut self, packet: &[u8]) -> io::Result<()>;

    /// Lee un reporte en `buf` esperando como mucho `timeout_ms`.
    /// Devuelve los bytes leídos; `0` = no llegó nada a tiempo.
    fn read(&mut self, buf: &mut [u8], timeout_ms: i32) -> io::Result<usize>;
}
