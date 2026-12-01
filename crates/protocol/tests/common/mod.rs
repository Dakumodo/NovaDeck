//! Lectura mínima de los fixtures JSON sin dependencias.
//!
//! No es un parser JSON general: localiza `"clave":` y lee el número o el array plano
//! de números que le sigue. Basta para estos fixtures (claves únicas por fichero, sin
//! anidar arrays).

#![allow(dead_code)] // cada fichero de tests usa solo una parte

/// Reportes reales heredados de la versión Python (2026-09).
pub const DUMPS_REALES: &str = include_str!("../../../../fixtures/dumps_reales.json");
/// Captura de NovaDeck con el headset apagado (2026-11-30).
pub const HEADSET_APAGADO: &str =
    include_str!("../../../../fixtures/capturas/2026-11-30_headset_apagado.json");
/// Captura de NovaDeck con el headset conectado (2026-11-30).
pub const HEADSET_CONECTADO: &str =
    include_str!("../../../../fixtures/capturas/2026-11-30_headset_conectado.json");
/// Eventos COL02 reales en modo Sonar: rueda de volumen, ChatMix y mute (2026-11-30).
pub const EVENTOS_RUEDA_MUTE: &str =
    include_str!("../../../../fixtures/capturas/2026-11-30_eventos_rueda_mute.json");

/// Números que siguen a `"clave":` en `fuente` (uno solo o un array plano).
pub fn numeros(fuente: &str, clave: &str) -> Vec<i64> {
    let patron = format!("\"{clave}\":");
    let inicio = fuente
        .find(&patron)
        .unwrap_or_else(|| panic!("el fixture no tiene la clave {clave:?}"))
        + patron.len();
    let resto = fuente[inicio..].trim_start();
    let texto = match resto.strip_prefix('[') {
        Some(array) => &array[..array.find(']').expect("array sin cerrar")],
        None => {
            let fin = resto
                .find(|c: char| c != '-' && !c.is_ascii_digit())
                .unwrap_or(resto.len());
            &resto[..fin]
        }
    };
    texto
        .split(',')
        .map(|n| {
            n.trim()
                .parse()
                .unwrap_or_else(|_| panic!("número inválido en {clave:?}: {n:?}"))
        })
        .collect()
}

/// Un único número.
pub fn uno(fuente: &str, clave: &str) -> i64 {
    let v = numeros(fuente, clave);
    assert_eq!(v.len(), 1, "{clave:?} debería ser un solo número");
    v[0]
}

/// Array de bytes (un reporte capturado).
pub fn bytes(fuente: &str, clave: &str) -> Vec<u8> {
    numeros(fuente, clave)
        .into_iter()
        .map(|n| u8::try_from(n).expect("byte fuera de rango en el fixture"))
        .collect()
}
