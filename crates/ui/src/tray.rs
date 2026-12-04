//! Bandeja del sistema: icono, globos de aviso (D15), menú contextual, icono de la app
//! (HICON) y dónde colocar el panel junto al icono.
//!
//! `unsafe` aislado aquí, como en `win` y `gfx`: llamadas Win32 documentadas con
//! estructuras locales.

#![allow(unsafe_code)]

use std::os::windows::ffi::OsStrExt;

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, DeleteObject, GetMonitorInfoW, HGDIOBJ, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromPoint,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_INFO, NIIF_WARNING, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NOTIFYICON_VERSION_4, NOTIFYICONDATAW,
    NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect, Shell_NotifyIconW, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    HICON, ICONINFO, MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, PostMessageW,
    SetForegroundWindow, TPM_BOTTOMALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_NULL,
};
use windows::core::PCWSTR;

use crate::appicon;

const ICON_ID: u32 = 1;

/// Copia `s` en un búfer UTF-16 de tamaño fijo, cortando si no cabe y acabando en nulo.
fn fill<const N: usize>(dst: &mut [u16; N], s: &str) {
    let mut i = 0;
    for u in s.encode_utf16() {
        if i + 1 >= N {
            break;
        }
        dst[i] = u;
        i += 1;
    }
    dst[i] = 0;
}

/// Icono de la app de `size` px. Quien lo recibe lo destruye con [`destroy_icon`].
pub(crate) fn app_hicon(size: u32) -> Option<HICON> {
    let px = appicon::pixels(size);
    let side = size as i32;
    // SAFETY: `px` tiene `size*size` píxeles de 32 bits; los bitmaps temporales se borran
    // tras crear el icono (que guarda su propia copia).
    unsafe {
        let color = CreateBitmap(side, side, 1, 32, Some(px.as_ptr().cast()));
        let mask = CreateBitmap(side, side, 1, 1, None);
        let icon = CreateIconIndirect(&ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        })
        .ok();
        let _ = DeleteObject(HGDIOBJ(color.0));
        let _ = DeleteObject(HGDIOBJ(mask.0));
        icon
    }
}

pub(crate) fn destroy_icon(icon: HICON) {
    // SAFETY: icono creado por `app_hicon`, destruido una sola vez.
    unsafe {
        let _ = DestroyIcon(icon);
    }
}

fn base(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        ..Default::default()
    }
}

/// Pone el icono en la bandeja. `callback` es el mensaje que recibirá `hwnd`.
pub(crate) fn add(hwnd: HWND, callback: u32, icon: HICON, tip: &str) -> bool {
    let mut d = base(hwnd);
    d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
    d.uCallbackMessage = callback;
    d.hIcon = icon;
    fill(&mut d.szTip, tip);
    // SAFETY: estructura local completa.
    unsafe {
        if !Shell_NotifyIconW(NIM_ADD, &d).as_bool() {
            return false;
        }
        // Versión 4: clic, menú y teclado llegan como NIN_SELECT / WM_CONTEXTMENU.
        d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        Shell_NotifyIconW(NIM_SETVERSION, &d).as_bool()
    }
}

pub(crate) fn set_tip(hwnd: HWND, tip: &str) {
    let mut d = base(hwnd);
    d.uFlags = NIF_TIP | NIF_SHOWTIP;
    fill(&mut d.szTip, tip);
    // SAFETY: estructura local completa.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
    }
}

pub(crate) fn remove(hwnd: HWND) {
    let d = base(hwnd);
    // SAFETY: estructura local completa.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &d);
    }
}

/// Globo de aviso (Windows 10/11 lo muestra como notificación).
/// Abre la carpeta `path` en el Explorador. Devuelve si Windows la abrió.
pub(crate) fn open_folder(path: &std::path::Path) -> bool {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: cadenas locales acabadas en nulo que viven durante la llamada.
    let r = unsafe {
        ShellExecuteW(
            None,
            windows::core::w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        )
    };
    // Más de 32 = éxito (documentación de ShellExecute).
    r.0 as isize > 32
}

pub(crate) fn balloon(hwnd: HWND, title: &str, text: &str, warning: bool) {
    let mut d = base(hwnd);
    d.uFlags = NIF_INFO;
    fill(&mut d.szInfoTitle, title);
    fill(&mut d.szInfo, text);
    d.dwInfoFlags = if warning { NIIF_WARNING } else { NIIF_INFO };
    // SAFETY: estructura local completa.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
    }
}

/// Opciones del menú contextual.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MenuChoice {
    Open,
    /// Cambiar "Iniciar con Windows".
    Autostart,
    /// Cargar el perfil con este índice (de la lista que se pasó al menú).
    Profile(usize),
    Quit,
}

/// Menú del clic derecho en `(x, y)` (pantalla). Bloquea hasta que se elige o se cierra.
/// `autostart`: si la casilla "Iniciar con Windows" sale marcada. `profiles`: nombres y
/// el índice del activo (sale marcado).
pub(crate) fn context_menu(
    hwnd: HWND,
    x: i32,
    y: i32,
    autostart: bool,
    profiles: (&[String], Option<usize>),
) -> Option<MenuChoice> {
    const OPEN: usize = 1;
    const QUIT: usize = 2;
    const AUTOSTART: usize = 3;
    /// Los perfiles van desde aquí (uno por id).
    const PROFILE_0: usize = 100;
    let (names, active) = profiles;
    let names: Vec<Vec<u16>> = names
        .iter()
        // `&` marca el atajo en un menú: doblado se ve tal cual.
        .map(|n| n.replace('&', "&&").encode_utf16().chain([0]).collect())
        .collect();
    let open: Vec<u16> = "Abrir NovaDeck\0".encode_utf16().collect();
    let start: Vec<u16> = "Iniciar con Windows\0".encode_utf16().collect();
    let quit: Vec<u16> = "Salir\0".encode_utf16().collect();
    let check = if autostart { MF_CHECKED } else { MF_UNCHECKED };
    // SAFETY: menú local destruido al final; los textos viven durante la llamada.
    // SetForegroundWindow + WM_NULL: lo que pide la documentación para que el menú se
    // cierre al hacer clic fuera.
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        let _ = AppendMenuW(menu, MF_STRING, OPEN, PCWSTR(open.as_ptr()));
        if !names.is_empty() {
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            for (i, name) in names.iter().enumerate() {
                let mark = if active == Some(i) {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                };
                let _ = AppendMenuW(menu, MF_STRING | mark, PROFILE_0 + i, PCWSTR(name.as_ptr()));
            }
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        }
        let _ = AppendMenuW(menu, MF_STRING | check, AUTOSTART, PCWSTR(start.as_ptr()));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, QUIT, PCWSTR(quit.as_ptr()));
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            x,
            y,
            None,
            hwnd,
            None,
        );
        let _ = PostMessageW(Some(hwnd), WM_NULL, Default::default(), Default::default());
        let _ = DestroyMenu(menu);
        match cmd.0 as usize {
            OPEN => Some(MenuChoice::Open),
            AUTOSTART => Some(MenuChoice::Autostart),
            QUIT => Some(MenuChoice::Quit),
            n if (PROFILE_0..PROFILE_0 + names.len()).contains(&n) => {
                Some(MenuChoice::Profile(n - PROFILE_0))
            }
            _ => None,
        }
    }
}

/// Rectángulo del icono en la bandeja, o un punto bajo el cursor si no se puede saber
/// (p. ej. dentro del desplegable de iconos ocultos).
fn icon_rect(hwnd: HWND) -> RECT {
    let id = NOTIFYICONIDENTIFIER {
        cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        ..Default::default()
    };
    // SAFETY: estructura local; el cursor se escribe en un local.
    unsafe {
        Shell_NotifyIconGetRect(&id).unwrap_or_else(|_| {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            RECT {
                left: p.x,
                top: p.y,
                right: p.x + 1,
                bottom: p.y + 1,
            }
        })
    }
}

/// Dónde va un panel de `size` DIPs junto al icono: `(x, y, ancho, alto, dpi)` en
/// píxeles del monitor del icono.
pub(crate) fn panel_placement(hwnd: HWND, size: (f32, f32)) -> (i32, i32, i32, i32, u32) {
    let icon = icon_rect(hwnd);
    let center = POINT {
        x: (icon.left + icon.right) / 2,
        y: (icon.top + icon.bottom) / 2,
    };
    // SAFETY: locales; la API rellena `info` y los DPI.
    let (work, dpi) = unsafe {
        let monitor = MonitorFromPoint(center, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let _ = GetMonitorInfoW(monitor, &mut info);
        let (mut dx, mut dy) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        (info.rcWork, dx.max(96))
    };
    let px = |dip: f32| (dip * dpi as f32 / 96.0).round() as i32;
    let (w, h) = (px(size.0), px(size.1));
    let gap = px(12.0);
    let (x, y) = place(work, center, (w, h), gap);
    (x, y, w, h, dpi)
}

/// Esquina del panel según en qué lado del área de trabajo esté el icono (barra de
/// tareas abajo, arriba, a la izquierda o a la derecha), sin salirse de ella.
fn place(work: RECT, icon: POINT, (w, h): (i32, i32), gap: i32) -> (i32, i32) {
    let clamp_x = |x: i32| x.clamp(work.left + gap, (work.right - gap - w).max(work.left));
    let clamp_y = |y: i32| y.clamp(work.top + gap, (work.bottom - gap - h).max(work.top));
    if icon.y >= work.bottom {
        (clamp_x(icon.x - w / 2), work.bottom - gap - h)
    } else if icon.y < work.top {
        (clamp_x(icon.x - w / 2), work.top + gap)
    } else if icon.x < work.left {
        (work.left + gap, clamp_y(icon.y - h / 2))
    } else if icon.x >= work.right {
        (work.right - gap - w, clamp_y(icon.y - h / 2))
    } else {
        // Icono dentro del área (desplegable de ocultos): esquina más cercana.
        (clamp_x(icon.x - w / 2), clamp_y(icon.y - h - gap))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: RECT = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1032,
    };

    #[test]
    fn panel_junto_al_icono_segun_la_barra() {
        let size = (380, 530);
        // Barra abajo, icono cerca de la esquina derecha: pegado al borde, sin salirse.
        let (x, y) = place(WORK, POINT { x: 1850, y: 1056 }, size, 12);
        assert_eq!((x, y), (1920 - 12 - 380, 1032 - 12 - 530));
        // Barra arriba (área desplazada hacia abajo).
        let work = RECT {
            top: 48,
            bottom: 1080,
            ..WORK
        };
        assert_eq!(place(work, POINT { x: 900, y: 24 }, size, 12).1, 48 + 12);
        // Barra a la izquierda y a la derecha.
        let work = RECT { left: 60, ..WORK };
        assert_eq!(place(work, POINT { x: 30, y: 900 }, size, 12).0, 72);
        let work = RECT {
            right: 1860,
            ..WORK
        };
        assert_eq!(
            place(work, POINT { x: 1890, y: 900 }, size, 12).0,
            1860 - 12 - 380
        );
    }

    #[test]
    fn textos_que_no_caben_se_cortan_con_nulo() {
        let mut buf = [1u16; 8];
        fill(&mut buf, "NovaDeck sigue aquí");
        assert_eq!(buf[7], 0);
        assert_eq!(String::from_utf16_lossy(&buf[..7]), "NovaDec");
        fill(&mut buf, "ok");
        assert_eq!(&buf[..3], &[u16::from(b'o'), u16::from(b'k'), 0]);
    }
}
