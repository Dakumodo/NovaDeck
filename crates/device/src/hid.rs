//! Implementación real de [`Transport`] con `hidapi`.

use std::io;

use hidapi::{DeviceInfo, HidApi, HidDevice, HidError};
use protocol::consts::{
    CONTROL_INTERFACE, PRODUCT_ID, USAGE_PAGE_COMMANDS, USAGE_PAGE_EVENTS, VENDOR_ID,
};

use crate::Transport;

fn io_err(e: HidError) -> io::Error {
    io::Error::other(e.to_string())
}

/// Crea el contexto de `hidapi` (enumera los dispositivos).
pub fn api() -> io::Result<HidApi> {
    HidApi::new().map_err(io_err)
}

/// Busca la colección de la interfaz de control con ese `usage_page`.
pub fn find(api: &HidApi, usage_page: u16) -> Option<&DeviceInfo> {
    api.device_list().find(|d| {
        d.vendor_id() == VENDOR_ID
            && d.product_id() == PRODUCT_ID
            && d.interface_number() == CONTROL_INTERFACE
            && d.usage_page() == usage_page
    })
}

/// ¿Están las dos colecciones (COL01, COL02)?
pub fn present(api: &HidApi) -> (bool, bool) {
    (
        find(api, USAGE_PAGE_COMMANDS).is_some(),
        find(api, USAGE_PAGE_EVENTS).is_some(),
    )
}

/// Un handle HID abierto.
pub struct HidTransport(HidDevice);

impl HidTransport {
    /// Abre COL01 (petición / respuesta).
    pub fn open_commands(api: &HidApi) -> io::Result<Self> {
        Self::open(api, USAGE_PAGE_COMMANDS, "COL01")
    }

    /// Abre COL02 (eventos).
    pub fn open_events(api: &HidApi) -> io::Result<Self> {
        Self::open(api, USAGE_PAGE_EVENTS, "COL02")
    }

    fn open(api: &HidApi, usage_page: u16, name: &str) -> io::Result<Self> {
        let info = find(api, usage_page).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("no se encontró la base del Nova Pro ({name})"),
            )
        })?;
        api.open_path(info.path()).map(Self).map_err(io_err)
    }
}

impl Transport for HidTransport {
    fn write(&mut self, packet: &[u8]) -> io::Result<()> {
        self.0.write(packet).map(drop).map_err(io_err)
    }

    fn read(&mut self, buf: &mut [u8], timeout_ms: i32) -> io::Result<usize> {
        self.0.read_timeout(buf, timeout_ms).map_err(io_err)
    }
}
