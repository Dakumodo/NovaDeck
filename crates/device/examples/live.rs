//! Prueba del hilo del dispositivo con la base real durante N segundos (por defecto 60).
//!
//! Hace lo mismo que hará la app: conectar, sincronizar, activar el modo Sonar (escribe
//! `0x8D = 1`, `0x49 = 1`), escuchar eventos, reconectar si se desenchufa y, al terminar,
//! desactivar el modo Sonar. No escribe ningún otro ajuste.
//!
//! Uso: `cargo run -p novadeck-device --example live -- [segundos]`

use std::time::{Duration, Instant};

use device::{Device, DeviceEvent, HidConnector, Timing};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let segundos: u64 = std::env::args().nth(1).map_or(Ok(60), |s| s.parse())?;
    let inicio = Instant::now();
    let fin = inicio + Duration::from_secs(segundos);
    let (tx, rx) = std::sync::mpsc::channel();
    let device = Device::spawn(HidConnector::default(), Timing::default(), move |e| {
        let _ = tx.send(e);
    })?;
    println!(">>> {segundos} s escuchando. Gira ruedas, desenchufa y vuelve a enchufar la base…");

    while let Some(resta) = fin.checked_duration_since(Instant::now()) {
        let Ok(e) = rx.recv_timeout(resta) else {
            continue;
        };
        let ms = inicio.elapsed().as_millis();
        match e {
            DeviceEvent::Connected(s) => println!(
                "{ms:>6} ms  CONECTADO  DSP {:?} | volumen raw {} | ChatMix {}/{} | headset {} ({} %)",
                s.version.dsp(),
                s.state.headphone_volume.get(),
                s.state.chatmix.game(),
                s.state.chatmix.chat(),
                if s.headset.connected { "on" } else { "off" },
                s.headset.headset_battery.percent(),
            ),
            other => println!("{ms:>6} ms  {other:?}"),
        }
    }

    let t = Instant::now();
    device.shutdown();
    println!(
        "Cerrado en {} ms (modo Sonar desactivado).",
        t.elapsed().as_millis()
    );
    Ok(())
}
