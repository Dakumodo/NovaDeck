//! Diagnóstico de sesiones de audio.
//!
//! - Sin argumentos: **solo lectura**. Lista las sesiones con su app, volumen y el canal
//!   que les tocaría con las reglas por defecto (todo a Game).
//! - `--prueba`: aplica Game al 50 % durante 5 s y luego devuelve los volúmenes
//!   originales. No escribe nada en el DAC.
//!
//! Uso: `cargo run -p novadeck-winaudio --example sessions -- [--prueba]`

use std::process::ExitCode;
use std::thread::sleep;
use std::time::Duration;

use mixer::{Mix, Rules};
use winaudio::{Applier, AudioSessions, CoreAudio};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ERROR: {e}");
            ExitCode::FAILURE
        }
    }
}

fn listar(audio: &mut CoreAudio, rules: &Rules) -> std::io::Result<()> {
    let sesiones = audio.sessions()?;
    println!("{} sesiones:", sesiones.len());
    for s in &sesiones {
        println!(
            "  pid {:>6}  {:<28} vol {:>5.3}  → {:?}",
            s.pid,
            if s.exe.is_empty() {
                "(desconocido)"
            } else {
                &s.exe
            },
            s.volume,
            rules.classify(&s.exe)
        );
    }
    Ok(())
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let prueba = std::env::args().any(|a| a == "--prueba");
    let mut audio = CoreAudio::new()?;
    let rules = Rules::default();
    listar(&mut audio, &rules)?;
    if !prueba {
        return Ok(());
    }

    let mut mix = Mix::default();
    mix.game.level = 50;
    let mut applier = Applier::new();
    let r = applier.apply(&mut audio, &rules, &mix)?;
    println!(
        "\nGame al 50 %: {} sesiones cambiadas. Escuchando 5 s…",
        r.changed
    );
    listar(&mut audio, &rules)?;
    sleep(Duration::from_secs(5));

    let n = applier.restore_all(&mut audio)?;
    println!("\n{n} sesiones restauradas:");
    listar(&mut audio, &rules)?;
    Ok(())
}
