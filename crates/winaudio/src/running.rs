//! Apps abiertas con ventana, como las de la barra de tareas: para el botón "+" de Mezcla
//! (D18), que ofrece meter en un canal una app que aún no suena.
//!
//! - [`pick_apps`]: lógica pura (qué ventanas cuentan como app), testeable.
//! - [`running_apps`]: recorre las ventanas de verdad (`unsafe` aislado aquí).

#![allow(unsafe_code)]

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongW, GetWindowTextLengthW,
    GetWindowThreadProcessId, IsWindowVisible, WS_EX_TOOLWINDOW,
};
use windows::core::BOOL;

use crate::com::exe_path;

/// Una ventana de nivel superior visible y lo que hace falta para decidir si es una app.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TopWindow {
    pub pid: u32,
    /// Ruta del ejecutable del proceso (vacía si no se pudo leer).
    pub path: String,
    pub has_title: bool,
    /// Tiene ventana dueña (diálogos, ventanas auxiliares).
    pub owned: bool,
    /// `WS_EX_TOOLWINDOW`: paletas y ventanas que no salen en la barra de tareas.
    pub tool: bool,
    /// Oculta por el gestor de ventanas (apps de la Tienda en segundo plano, otros
    /// escritorios).
    pub cloaked: bool,
}

/// Rutas de las apps de `windows` (en su orden, sin repetir ejecutable), quitando las
/// ventanas que no saldrían en la barra de tareas y las del proceso `own_pid`.
pub fn pick_apps(windows: &[TopWindow], own_pid: u32) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in windows {
        let is_app = w.pid != own_pid
            && !w.path.is_empty()
            && w.has_title
            && !w.owned
            && !w.tool
            && !w.cloaked;
        if is_app && !out.iter().any(|p| same_exe(p, &w.path)) {
            out.push(w.path.clone());
        }
    }
    out
}

/// Rutas de las apps abiertas con ventana visible, de la usada más recientemente a la
/// que menos (orden de las ventanas en pantalla), sin la propia NovaDeck.
pub fn running_apps() -> Vec<String> {
    let mut found: Vec<TopWindow> = Vec::new();
    // SAFETY: `found` vive durante toda la enumeración, que es síncrona; el callback solo
    // la usa a través del puntero de `lparam`.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut found as isize)) };
    pick_apps(&found, std::process::id())
}

unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` es el `&mut Vec<TopWindow>` de `running_apps`, vivo mientras dura
    // `EnumWindows`; las consultas sobre `hwnd` no retienen nada.
    unsafe {
        let found = &mut *(lparam.0 as *mut Vec<TopWindow>);
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let mut cloaked = 0u32;
        let cloaked = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        )
        .is_ok()
            && cloaked != 0;
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        found.push(TopWindow {
            pid,
            path: exe_path(pid),
            has_title: GetWindowTextLengthW(hwnd) > 0,
            owned: GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.is_invalid()),
            tool: ex_style & WS_EX_TOOLWINDOW.0 != 0,
            cloaked,
        });
    }
    BOOL(1) // seguir
}

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

fn same_exe(a: &str, b: &str) -> bool {
    file_name(a).eq_ignore_ascii_case(file_name(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(pid: u32, path: &str) -> TopWindow {
        TopWindow {
            pid,
            path: path.into(),
            has_title: true,
            ..TopWindow::default()
        }
    }

    #[test]
    fn solo_lo_que_saldria_en_la_barra_de_tareas() {
        let ventanas = [
            app(10, r"C:\Discord\Discord.exe"),
            TopWindow {
                has_title: false,
                ..app(11, r"C:\sin\titulo.exe")
            },
            TopWindow {
                owned: true,
                ..app(12, r"C:\dialogo\dialogo.exe")
            },
            TopWindow {
                tool: true,
                ..app(13, r"C:\paleta\paleta.exe")
            },
            TopWindow {
                cloaked: true,
                ..app(14, r"C:\oculta\oculta.exe")
            },
            app(15, ""),                          // ruta ilegible
            app(99, r"C:\NovaDeck\novadeck.exe"), // la propia app
            app(16, r"C:\Spotify\Spotify.exe"),
        ];
        assert_eq!(
            pick_apps(&ventanas, 99),
            [r"C:\Discord\Discord.exe", r"C:\Spotify\Spotify.exe"]
        );
    }

    #[test]
    fn un_exe_con_varias_ventanas_sale_una_vez_en_su_primer_puesto() {
        let ventanas = [
            app(20, r"C:\Chrome\chrome.exe"),
            app(21, r"C:\Discord\Discord.exe"),
            app(22, r"C:\Chrome\CHROME.EXE"), // otra ventana, otro proceso
        ];
        assert_eq!(
            pick_apps(&ventanas, 1),
            [r"C:\Chrome\chrome.exe", r"C:\Discord\Discord.exe"]
        );
    }
}
