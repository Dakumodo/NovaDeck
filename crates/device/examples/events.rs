//! Captura de eventos de COL02 durante N segundos (por defecto 45).
//!
//! **Escribe en el DAC**, de forma reversible: tras sincronizar activa el modo Sonar
//! (`0x8D = 1`, luego `0x49 = 1`, doc 02 §4.6) y al terminar lo desactiva
//! (`0x49 = 0`, `0x8D = 0`), igual que hace la app al salir. No toca ningún otro ajuste
//! ni centra el ChatMix. La desactivación va en un `Drop`: se ejecuta también si hay un
//! error a mitad. **No interrumpir con Ctrl+C** (eso sí dejaría el modo Sonar activo).
//!
//! Uso: `cargo run -p novadeck-device --example events -- [segundos]`

use std::fmt::Write as _;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{env, fs, path::PathBuf, process::ExitCode};

use device::hid::{self, HidTransport};
use device::{Transport, query};
use protocol::consts::PACKET_LEN;
use protocol::{Event, Query, Setting};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ERROR: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Mantiene el modo Sonar activo mientras vive; al soltarse lo desactiva.
struct ModoSonar<'a> {
    dac: &'a mut HidTransport,
}

impl<'a> ModoSonar<'a> {
    fn activar(dac: &'a mut HidTransport) -> std::io::Result<Self> {
        // Se crea primero para que, si falla la segunda escritura, se deshaga la primera.
        let modo = Self { dac };
        modo.dac.write(&Setting::SonarIcon(true).encode())?;
        modo.dac.write(&Setting::SonarChatMix(true).encode())?;
        println!("Modo Sonar ACTIVADO (0x8D = 1, 0x49 = 1)");
        Ok(modo)
    }
}

impl Drop for ModoSonar<'_> {
    fn drop(&mut self) {
        for s in [Setting::SonarChatMix(false), Setting::SonarIcon(false)] {
            if let Err(e) = self.dac.write(&s.encode()) {
                eprintln!("ERROR desactivando {s:?}: {e}");
            }
        }
        println!("Modo Sonar DESACTIVADO (0x49 = 0, 0x8D = 0)");
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let segundos: u64 = match env::args().nth(1) {
        Some(s) => s.parse()?,
        None => 45,
    };

    let api = hid::api()?;
    let mut dac = HidTransport::open_commands(&api)?;
    let mut eventos = HidTransport::open_events(&api)?;

    // Sincronización completa antes de activar el modo Sonar (doc 02 §6).
    for q in Query::SYNC_ORDER {
        query(&mut dac, q)?;
    }
    println!("Sincronizado.");

    let mut capturados: Vec<(u128, Vec<u8>)> = Vec::new();
    {
        let _sonar = ModoSonar::activar(&mut dac)?;
        println!(">>> Escuchando {segundos} s: gira la rueda, pulsa botones, usa el menú…");
        let inicio = Instant::now();
        let fin = inicio + Duration::from_secs(segundos);
        let mut buf = [0u8; PACKET_LEN];
        while Instant::now() < fin {
            let n = eventos.read(&mut buf, 100)?;
            if n == 0 {
                continue;
            }
            let ms = inicio.elapsed().as_millis();
            let raw = buf[..n].to_vec();
            let fin_util = raw
                .iter()
                .rposition(|&b| b != 0)
                .map_or(2, |i| i + 1)
                .max(2);
            println!(
                "{ms:>6} ms  {:<24} → {:?}",
                hex(&raw[..fin_util]),
                Event::parse(&raw)
            );
            capturados.push((ms, raw));
        }
    } // ← aquí se desactiva el modo Sonar

    let secs = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let mut json = String::from("{\n");
    writeln!(
        json,
        "  \"_nota\": \"Eventos COL02 en modo Sonar, {segundos} s (unix {secs}), examples/events.rs\","
    )?;
    writeln!(json, "  \"total\": {},", capturados.len())?;
    for (i, (ms, raw)) in capturados.iter().enumerate() {
        let bytes: Vec<String> = raw.iter().map(u8::to_string).collect();
        writeln!(json, "  \"evento_{i:03}\": [{}],", bytes.join(", "))?;
        writeln!(json, "  \"_ms_{i:03}\": {ms},")?;
    }
    json.push_str("  \"_fin\": 0\n}\n");

    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/capturas");
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("eventos_{secs}.json"));
    fs::write(&path, json)?;
    println!(
        "\n{} eventos. Guardado en {}",
        capturados.len(),
        path.canonicalize()?.display()
    );
    Ok(())
}

fn hex(raw: &[u8]) -> String {
    raw.iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}
