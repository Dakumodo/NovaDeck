//! Arranque con Windows: valor `NovaDeck` en
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` con este ejecutable y `--oculto`
//! (empieza solo en la bandeja). Por usuario: no pide permisos de administrador.
//!
//! `unsafe` aislado aquí: llamadas al registro con búferes locales.

#![allow(unsafe_code)]

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::core::{PCWSTR, w};

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const VALUE: PCWSTR = w!("NovaDeck");

/// Línea de comandos que se registra: este ejecutable entre comillas y `--oculto`.
fn command() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\" --oculto", exe.display()))
}

/// Lo que hay registrado ahora, si hay algo.
fn registered() -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut bytes = (buf.len() * 2) as u32;
    // SAFETY: `buf` y `bytes` son locales; la API escribe como mucho `bytes` bytes.
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            VALUE,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if r != ERROR_SUCCESS {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

/// ¿Arranca con Windows?
pub(crate) fn enabled() -> bool {
    registered().is_some()
}

/// Activa o desactiva el arranque con Windows. Devuelve si se pudo.
pub(crate) fn set(on: bool) -> bool {
    // SAFETY: cadenas locales acabadas en nulo; el tamaño se da en bytes con el nulo.
    unsafe {
        if !on {
            let r = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, VALUE);
            return r == ERROR_SUCCESS || !enabled();
        }
        let Some(cmd) = command() else {
            return false;
        };
        let wide: Vec<u16> = cmd.encode_utf16().chain([0]).collect();
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            VALUE,
            REG_SZ.0,
            Some(wide.as_ptr().cast()),
            (wide.len() * 2) as u32,
        ) == ERROR_SUCCESS
    }
}

/// Si está activado pero apunta a otro ejecutable (se movió la app), lo corrige.
pub(crate) fn refresh() {
    if let (Some(now), Some(cmd)) = (registered(), command())
        && now != cmd
    {
        set(true);
    }
}
