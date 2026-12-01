//! Captura **solo lectura** de los cuatro reportes de sincronización.
//!
//! No escribe ningún ajuste en el DAC: solo envía las peticiones de lectura
//! (VERSION_INFO, STATE_DUMP, SYSTEM_DUMP, HEADSET_QUERY) y guarda las respuestas en
//! `fixtures/capturas/captura_<unix>.json` para usarlas como fixtures.
//!
//! Uso: `cargo run -p novadeck-device --example capture`

use std::fmt::Write as _;
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs, path::PathBuf, process::ExitCode};

use device::hid::{self, HidTransport};
use device::query;
use protocol::{HeadsetStatus, Query, StateDump, SystemDump, VersionInfo};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ERROR: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let api = hid::api()?;
    let (col01, col02) = hid::present(&api);
    println!("COL01 (comandos): {}", si_no(col01));
    println!("COL02 (eventos):  {}", si_no(col02));
    let mut dac = HidTransport::open_commands(&api)?;

    let mut json = String::from("{\n");
    let secs = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    writeln!(
        json,
        "  \"_nota\": \"Captura solo lectura (unix {secs}) con examples/capture.rs\","
    )?;

    for (i, q) in Query::SYNC_ORDER.into_iter().enumerate() {
        let raw = query(&mut dac, q)?;
        println!("\n{q:?} ({} bytes): {}", raw.len(), hex(&raw));
        println!("  → {}", interpretar(q, &raw));
        let coma = if i + 1 < Query::SYNC_ORDER.len() {
            ","
        } else {
            ""
        };
        let bytes: Vec<String> = raw.iter().map(u8::to_string).collect();
        writeln!(json, "  \"{}\": [{}]{coma}", clave(q), bytes.join(", "))?;
    }
    json.push_str("}\n");

    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/capturas");
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("captura_{secs}.json"));
    fs::write(&path, json)?;
    println!("\nGuardado en {}", path.canonicalize()?.display());
    Ok(())
}

fn interpretar(q: Query, raw: &[u8]) -> String {
    match q {
        Query::Version => match VersionInfo::parse(raw) {
            Ok(v) => format!(
                "texto {:?} | DSP {:?} MCU {:?} headset {:?} BT {:?}",
                v.raw_text(),
                v.dsp(),
                v.mcu(),
                v.headset(),
                v.bluetooth()
            ),
            Err(e) => format!("ERROR de parseo: {e}"),
        },
        Query::State => format!("{:?}", StateDump::parse(raw)),
        Query::System => format!("{:?}", SystemDump::parse(raw)),
        Query::Headset => format!("{:?}", HeadsetStatus::parse(raw)),
    }
}

fn clave(q: Query) -> &'static str {
    match q {
        Query::Version => "version_info",
        Query::State => "state_dump",
        Query::System => "system_dump",
        Query::Headset => "headset_query",
    }
}

fn hex(raw: &[u8]) -> String {
    raw.iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn si_no(b: bool) -> &'static str {
    if b { "encontrada" } else { "NO encontrada" }
}
