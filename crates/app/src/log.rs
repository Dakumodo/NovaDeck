//! Log mínimo con el tiempo desde el arranque: a la salida estándar (si la hay: en
//! release no hay consola y se descarta) y a `novadeck.log` en la carpeta de datos.
//!
//! - Al abrirse, si el archivo pasa de [`MAX_BYTES`], el anterior queda como
//!   `novadeck.old.log` y se empieza otro: el disco no se llena.
//! - Los fallos inesperados (`panic`) también quedan en el archivo.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub const FILE: &str = "novadeck.log";
const OLD_FILE: &str = "novadeck.old.log";
/// Tamaño a partir del cual se rota al arrancar.
pub const MAX_BYTES: u64 = 1024 * 1024;

static START: OnceLock<Instant> = OnceLock::new();
static OUT: Mutex<Option<File>> = Mutex::new(None);

/// Fija el instante cero. Llamar al principio de `main`.
pub fn init() {
    START.get_or_init(Instant::now);
}

/// Empieza a escribir también en `dir/novadeck.log` (rotándolo si hace falta) y deja
/// los `panic` en él.
pub fn to_file(dir: &Path) {
    let _ = fs::create_dir_all(dir); // primer arranque: la carpeta aún no existe
    let path = dir.join(FILE);
    if fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = fs::rename(&path, dir.join(OLD_FILE));
    }
    let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) else {
        return;
    };
    let _ = writeln!(file, "\n=== {} (UTC) ===", utc_now());
    if let Ok(mut out) = OUT.lock() {
        *out = Some(file);
    }
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        info(format!("FALLO INESPERADO: {p}"));
        default(p);
    }));
}

pub fn info(msg: impl AsRef<str>) {
    let t = START.get_or_init(Instant::now).elapsed();
    let line = format!("[{:>8.3} s] {}", t.as_secs_f64(), msg.as_ref());
    // Sin consola (release) stdout no existe; escribir así no falla ni se bloquea.
    let _ = writeln!(std::io::stdout(), "{line}");
    if let Ok(mut out) = OUT.lock()
        && let Some(f) = out.as_mut()
    {
        let _ = writeln!(f, "{line}");
        let _ = f.flush();
    }
}

/// Fecha y hora UTC actuales, `AAAA-MM-DD hh:mm:ss`.
fn utc_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    format_utc(secs)
}

/// Segundos Unix → `AAAA-MM-DD hh:mm:ss` (calendario civil, algoritmo de días de H. Hinnant).
fn format_utc(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fecha_utc() {
        assert_eq!(format_utc(0), "1970-01-01 00:00:00");
        assert_eq!(format_utc(951_782_400), "2000-02-29 00:00:00"); // bisiesto
        assert_eq!(format_utc(1_796_041_445), "2026-11-30 12:24:05");
    }
}
