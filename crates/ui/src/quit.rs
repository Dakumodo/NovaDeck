//! Cerrar desde fuera la NovaDeck que está abierta, con su cierre limpio (lo mismo que
//! "Salir" en la bandeja): para pruebas y para `novadeck.exe --salir`.
//!
//! Un evento con nombre del sistema: la app abierta lo espera en un hilo dormido (no
//! gasta CPU) y, al activarse, pide salir como el menú. No depende de encontrar la
//! ventana. `unsafe` aislado aquí.

#![allow(unsafe_code)]

use std::thread;

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{
    CreateEventW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent, WaitForSingleObject,
};
use windows::core::w;

use crate::Waker;

/// Empieza a escuchar la petición de salir: al llegar, `waker.close()`.
pub(crate) fn listen(waker: Waker) {
    // SAFETY: crea (o abre) un evento con nombre; el handle queda vivo en el hilo, que
    // dura lo que el proceso.
    let Ok(event) = (unsafe { CreateEventW(None, true, false, w!("Local\\NovaDeckSalir")) }) else {
        return;
    };
    let event = event.0 as isize; // los HANDLE no son `Send`
    let _ = thread::Builder::new()
        .name("novadeck-salir".into())
        .spawn(move || {
            let h = windows::Win32::Foundation::HANDLE(event as *mut _);
            // SAFETY: `h` es el evento creado arriba, que no se cierra nunca.
            unsafe { WaitForSingleObject(h, INFINITE) };
            waker.close();
        });
}

/// Pide a la NovaDeck abierta que salga. `false` si no hay ninguna escuchando.
pub fn request_quit() -> bool {
    // SAFETY: abre el evento por nombre, lo activa y cierra su handle.
    unsafe {
        let Ok(event) = OpenEventW(EVENT_MODIFY_STATE, false, w!("Local\\NovaDeckSalir")) else {
            return false;
        };
        let ok = SetEvent(event).is_ok();
        let _ = CloseHandle(event);
        ok
    }
}
