//! Identidad USB, transporte y opcodes (doc 02 §1–3).

/// Vendor ID de SteelSeries.
pub const VENDOR_ID: u16 = 0x1038;
/// Product ID de la base del Arctis Nova Pro Wireless.
pub const PRODUCT_ID: u16 = 0x12E0;
/// `interface_number` de la interfaz de control.
pub const CONTROL_INTERFACE: i32 = 4;
/// COL01: petición / respuesta síncrona. Se escribe y se lee por este handle.
pub const USAGE_PAGE_COMMANDS: u16 = 0xFFC0;
/// COL02: eventos asíncronos que emite el DAC. Solo lectura.
pub const USAGE_PAGE_EVENTS: u16 = 0xFF00;
/// Report ID de los comandos y de las respuestas de COL01.
pub const REPORT_ID_COMMAND: u8 = 0x06;
/// Report ID de los eventos de COL02.
pub const REPORT_ID_EVENT: u8 = 0x07;
/// Tamaño de paquete; los comandos se rellenan con ceros.
pub const PACKET_LEN: usize = 64;

/// Opcodes (byte 1 de cada paquete).
pub mod opcode {
    // Lecturas (COL01)
    pub const VERSION_INFO: u8 = 0x10;
    pub const STATE_DUMP: u8 = 0x20;
    pub const SYSTEM_DUMP: u8 = 0xB0;
    /// También llega como evento por COL02 al conectar/desconectar el headset.
    pub const HEADSET_QUERY: u8 = 0xB7;

    // Escrituras (COL01); su eco llega por COL02 con el mismo opcode
    pub const HEADPHONE_VOLUME: u8 = 0x25;
    pub const GAIN: u8 = 0x27;
    pub const EQ_PRESET: u8 = 0x2E;
    pub const EQ_BAND: u8 = 0x31;
    pub const MIC_VOLUME: u8 = 0x37;
    pub const SIDETONE: u8 = 0x39;
    pub const LINE_OUT: u8 = 0x43;
    pub const CHATMIX: u8 = 0x45;
    pub const STREAM_MIX: u8 = 0x47;
    pub const SONAR_CHATMIX: u8 = 0x49;
    pub const SCREEN_DIM: u8 = 0x83;
    pub const SCREEN_BRIGHTNESS: u8 = 0x85;
    pub const HOME_SCREEN: u8 = 0x89;
    pub const SONAR_ICON: u8 = 0x8D;
    pub const BT_ON_POWER: u8 = 0xB2;
    pub const BT_AUTO_MUTE: u8 = 0xB3;
    pub const TRANSPARENCY: u8 = 0xB9;
    pub const AMBIENT_MODE: u8 = 0xBD;
    pub const MIC_LED: u8 = 0xBF;
    pub const AUTO_OFF: u8 = 0xC1;
    pub const WIRELESS_MODE: u8 = 0xC3;

    // Solo eventos (COL02)
    pub const BT_STATUS: u8 = 0xB5;
    pub const MIC_MUTED: u8 = 0xBB;
}
