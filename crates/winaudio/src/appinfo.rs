//! Nombre legible e icono de un ejecutable, para mostrar las apps en la interfaz.
//!
//! - Nombre: la "descripción" del archivo (`FileDescription` de su versión: "Discord",
//!   "Google Chrome"); si no tiene, el nombre del archivo sin `.exe`.
//! - Icono: el primero del ejecutable, al tamaño pedido, en BGRA premultiplicado (lo que
//!   espera Direct2D).
//!
//! Lento comparado con listar sesiones (lee el archivo): llamar una vez por app y guardar.

#![allow(unsafe_code)]

use std::ffi::c_void;

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
    GetObjectW, HBITMAP, HGDIOBJ, ReleaseDC,
};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetIconInfo, HICON, ICONINFO, PrivateExtractIconsW,
};
use windows::core::HSTRING;

/// Icono en píxeles: BGRA premultiplicado, filas de arriba abajo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppIcon {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// Lo que se muestra de una app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppDetails {
    pub name: String,
    pub icon: Option<AppIcon>,
}

/// Nombre e icono (de `size`×`size` px) del ejecutable en `path`.
pub fn app_details(path: &str, size: u32) -> AppDetails {
    let description = if path.is_empty() {
        None
    } else {
        file_description(path)
    };
    AppDetails {
        name: display_name(description.as_deref(), path),
        icon: if path.is_empty() {
            None
        } else {
            icon(path, size)
        },
    }
}

/// Nombre para mostrar: la descripción si es razonable, si no el archivo sin extensión.
fn display_name(description: Option<&str>, path: &str) -> String {
    if let Some(d) = description.map(str::trim)
        && !d.is_empty()
        && d.chars().count() <= 32
    {
        return d.to_string();
    }
    let file = path.rsplit(['\\', '/']).next().unwrap_or_default();
    let stem = file
        .strip_suffix(".exe")
        .or_else(|| file.strip_suffix(".EXE"))
        .unwrap_or(file);
    stem.to_string()
}

/// `FileDescription` del recurso de versión, en el primer idioma que declare el archivo.
fn file_description(path: &str) -> Option<String> {
    let wpath = HSTRING::from(path);
    // SAFETY: `data` vive durante todas las consultas; los punteros que devuelve
    // `VerQueryValueW` apuntan dentro de `data` y se leen con la longitud que da la API.
    unsafe {
        let size = GetFileVersionInfoSizeW(&wpath, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&wpath, None, size, data.as_mut_ptr().cast()).ok()?;

        let query = |sub: &str| -> Option<(*const c_void, u32)> {
            let mut ptr: *mut c_void = std::ptr::null_mut();
            let mut len = 0u32;
            let sub = HSTRING::from(sub);
            VerQueryValueW(data.as_ptr().cast(), &sub, &mut ptr, &mut len)
                .as_bool()
                .then_some((ptr as *const c_void, len))
                .filter(|(p, l)| !p.is_null() && *l > 0)
        };

        // Idiomas declarados (pares idioma/página de códigos); si no hay, inglés Unicode.
        let mut langs = Vec::new();
        if let Some((p, len)) = query("\\VarFileInfo\\Translation") {
            let pairs = std::slice::from_raw_parts(p as *const u16, len as usize / 2);
            for pair in pairs.as_chunks::<2>().0 {
                langs.push(format!("{:04x}{:04x}", pair[0], pair[1]));
            }
        }
        langs.push("040904b0".into());
        for lang in langs {
            let key = format!("\\StringFileInfo\\{lang}\\FileDescription");
            if let Some((p, len)) = query(&key) {
                // `len` en caracteres, contando el nulo final.
                let chars = std::slice::from_raw_parts(p as *const u16, len as usize);
                let end = chars.iter().position(|&c| c == 0).unwrap_or(chars.len());
                let s = String::from_utf16_lossy(&chars[..end]);
                if !s.trim().is_empty() {
                    return Some(s);
                }
            }
        }
        None
    }
}

fn icon(path: &str, size: u32) -> Option<AppIcon> {
    let mut name = [0u16; 260];
    let wide: Vec<u16> = path.encode_utf16().collect();
    if wide.len() >= name.len() {
        return None;
    }
    name[..wide.len()].copy_from_slice(&wide);
    let mut icons = [HICON::default()];
    let side = size as i32;
    // SAFETY: `name` acaba en nulo; el icono devuelto se destruye siempre.
    unsafe {
        let n = PrivateExtractIconsW(&name, 0, side, side, Some(&mut icons), None, 0);
        if n == 0 || n == u32::MAX || icons[0].is_invalid() {
            return None;
        }
        let result = icon_pixels(icons[0]);
        let _ = DestroyIcon(icons[0]);
        result
    }
}

/// Píxeles de un HICON. Libera los bitmaps que crea `GetIconInfo`.
unsafe fn icon_pixels(hicon: HICON) -> Option<AppIcon> {
    // SAFETY: `hicon` es válido (lo da el llamador); `info` es local y sus bitmaps se
    // borran antes de salir.
    unsafe {
        let mut info = ICONINFO::default();
        GetIconInfo(hicon, &mut info).ok()?;
        let result = if info.hbmColor.is_invalid() {
            None // icono monocromo antiguo: se usa la inicial
        } else {
            let color = bitmap_bgra(info.hbmColor);
            let mask = bitmap_bgra(info.hbmMask);
            color.map(|(w, h, mut px)| {
                let mask = mask.filter(|(mw, mh, _)| (*mw, *mh) == (w, h)).map(|m| m.2);
                fix_alpha(&mut px, mask.as_deref());
                premultiply(&mut px);
                AppIcon {
                    width: w,
                    height: h,
                    bgra: px,
                }
            })
        };
        if !info.hbmColor.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(info.hbmColor.0));
        }
        if !info.hbmMask.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(info.hbmMask.0));
        }
        result
    }
}

/// Bitmap → BGRA de 32 bits, filas de arriba abajo.
unsafe fn bitmap_bgra(hbm: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    // SAFETY: `hbm` es válido; `bm`, `bmi` y `px` son locales del tamaño que pide la API.
    unsafe {
        let mut bm = BITMAP::default();
        let got = GetObjectW(
            HGDIOBJ(hbm.0),
            size_of::<BITMAP>() as i32,
            Some((&mut bm as *mut BITMAP).cast()),
        );
        if got == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 || bm.bmWidth > 512 {
            return None;
        }
        let (w, h) = (bm.bmWidth, bm.bmHeight);
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // negativo = de arriba abajo
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut px = vec![0u8; (w * h * 4) as usize];
        let dc = GetDC(None);
        let lines = GetDIBits(
            dc,
            hbm,
            0,
            h as u32,
            Some(px.as_mut_ptr().cast()),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, dc);
        (lines == h).then_some((w as u32, h as u32, px))
    }
}

/// Iconos antiguos sin canal alfa (todo 0): la opacidad sale de la máscara (negro =
/// opaco).
fn fix_alpha(px: &mut [u8], mask: Option<&[u8]>) {
    if px.as_chunks::<4>().0.iter().any(|p| p[3] != 0) {
        return;
    }
    for (i, p) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let transparent = mask.is_some_and(|m| m.get(i * 4).is_some_and(|&v| v != 0));
        p[3] = if transparent { 0 } else { 255 };
    }
}

/// Direct2D quiere el color multiplicado por la opacidad.
fn premultiply(px: &mut [u8]) {
    for p in px.as_chunks_mut::<4>().0 {
        let a = u16::from(p[3]);
        for c in &mut p[..3] {
            *c = ((u16::from(*c) * a + 127) / 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nombre_para_mostrar() {
        assert_eq!(
            display_name(Some("Discord"), r"C:\x\Discord.exe"),
            "Discord"
        );
        assert_eq!(display_name(Some("  "), r"C:\x\steam.exe"), "steam");
        assert_eq!(display_name(None, r"C:\x\R5APEX.EXE"), "R5APEX");
        let larga = "Una descripción larguísima que nadie quiere ver en una tira";
        assert_eq!(display_name(Some(larga), r"C:\x\app.exe"), "app");
        assert_eq!(display_name(None, ""), "");
    }

    #[test]
    fn alfa_de_la_mascara_y_premultiplicado() {
        // Dos píxeles sin alfa: el primero opaco en la máscara, el segundo transparente.
        let mut px = vec![10, 20, 30, 0, 40, 50, 60, 0];
        let mask = [0, 0, 0, 0, 255, 255, 255, 0];
        fix_alpha(&mut px, Some(&mask));
        assert_eq!((px[3], px[7]), (255, 0));
        premultiply(&mut px);
        assert_eq!(px, [10, 20, 30, 255, 0, 0, 0, 0]);
        // Con alfa propio no se toca.
        let mut px = vec![200, 100, 50, 128];
        fix_alpha(&mut px, None);
        premultiply(&mut px);
        assert_eq!(px, [100, 50, 25, 128]);
    }

    /// Con un ejecutable real de Windows (siempre presente).
    #[test]
    fn notepad_tiene_nombre_e_icono() {
        let path = r"C:\Windows\System32\notepad.exe";
        if !std::path::Path::new(path).exists() {
            return;
        }
        let d = app_details(path, 48);
        assert!(!d.name.is_empty());
        let icon = d.icon.expect("notepad tiene icono");
        assert_eq!((icon.width, icon.height), (48, 48));
        assert_eq!(icon.bgra.len(), 48 * 48 * 4);
        assert!(icon.bgra.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
        assert!(app_details("", 48).icon.is_none());
        assert!(app_details(r"C:\no\existe.exe", 48).icon.is_none());
    }
}
