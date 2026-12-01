//! Diálogo de Windows para elegir un `.exe` (botón "+" de Mezcla, D18). `unsafe`
//! aislado aquí.

#![allow(unsafe_code)]

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::core::{PCWSTR, PWSTR, w};

/// Rutas de Windows: más que suficiente para un exe.
const MAX_PATH_CHARS: usize = 1024;

/// Abre el diálogo de abrir archivo filtrado a programas, con `owner` como dueña (queda
/// bloqueada mientras está abierto). Devuelve la ruta elegida, o `None` si se cancela.
pub(crate) fn open_exe(owner: HWND) -> Option<String> {
    let mut buf = vec![0u16; MAX_PATH_CHARS];
    let mut ofn = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: w!("Programas (*.exe)\0*.exe\0"),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: MAX_PATH_CHARS as u32,
        lpstrTitle: w!("Añadir app al canal"),
        lpstrDefExt: PCWSTR::null(),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // El diálogo carga extensiones del shell que esperan COM en modo STA. Solo mientras
    // está abierto: si el hilo ya tenía COM (de otro modo), se usa tal cual.
    // SAFETY: llamada sin punteros; se equilibra con `CoUninitialize` solo si tuvo éxito.
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    // SAFETY: `ofn` apunta a `buf`, que vive hasta el final de la función, y declara su
    // tamaño real; las cadenas de filtro y título son estáticas con doble nulo/nulo final.
    // El diálogo es modal y vuelve antes de que nada de esto se libere.
    let ok = unsafe { GetOpenFileNameW(&mut ofn) }.as_bool();
    if com {
        // SAFETY: equilibra el `CoInitializeEx` correcto de arriba, en el mismo hilo.
        unsafe { CoUninitialize() };
    }
    if !ok {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}
