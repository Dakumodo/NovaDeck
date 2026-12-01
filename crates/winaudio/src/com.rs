//! Implementación real de [`AudioSessions`] con CoreAudio.
//!
//! Único módulo del proyecto con `unsafe`: las llamadas COM de la crate `windows` lo son.
//! Cada bloque `unsafe` envuelve llamadas a la API documentada, con punteros que vienen
//! de la propia API o de buffers locales.

#![allow(unsafe_code)]

use std::collections::HashMap;
use std::io;

use windows::Win32::Foundation::{CloseHandle, S_OK};
use windows::Win32::Media::Audio::{
    AudioSessionStateExpired, DEVICE_STATE_ACTIVE, IAudioSessionControl, IAudioSessionControl2,
    IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::{Interface, PWSTR};

use crate::{AudioSessions, SessionInfo};

fn io_err(e: windows::core::Error) -> io::Error {
    io::Error::other(e)
}

/// Balancea el `CoInitializeEx` del hilo al soltarse.
struct ComGuard;

impl Drop for ComGuard {
    fn drop(&mut self) {
        // SAFETY: solo se crea tras un `CoInitializeEx` correcto en este mismo hilo.
        unsafe { CoUninitialize() };
    }
}

/// Sesiones de audio de todos los dispositivos de salida activos.
///
/// No es `Send`: crearla y usarla en el hilo de audio.
pub struct CoreAudio {
    // El orden importa: los objetos COM se sueltan antes que `_com`.
    enumerator: IMMDeviceEnumerator,
    volumes: HashMap<String, ISimpleAudioVolume>,
    _com: ComGuard,
}

impl CoreAudio {
    /// Inicializa COM en el hilo actual (MTA) y abre el enumerador de dispositivos.
    pub fn new() -> io::Result<Self> {
        // SAFETY: llamada estándar; el guard la balancea en este hilo.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .map_err(io_err)?;
        let com = ComGuard;
        // SAFETY: CLSID e interfaz correctos; COM ya está inicializado.
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.map_err(io_err)?;
        Ok(Self {
            enumerator,
            volumes: HashMap::new(),
            _com: com,
        })
    }

    /// Lee una sesión; `None` si es la de sonidos del sistema o está caducada.
    fn read_session(control: &IAudioSessionControl) -> windows::core::Result<Option<Session>> {
        // SAFETY: `control` es un objeto COM válido devuelto por el enumerador.
        unsafe {
            if control.GetState()? == AudioSessionStateExpired {
                return Ok(None);
            }
            let control2: IAudioSessionControl2 = control.cast()?;
            if control2.IsSystemSoundsSession() == S_OK {
                return Ok(None);
            }
            // Sesiones de varios procesos devuelven un código de éxito con el primero.
            let pid = control2.GetProcessId().unwrap_or(0);
            let key = take_pwstr(control2.GetSessionInstanceIdentifier()?);
            let volume: ISimpleAudioVolume = control.cast()?;
            let level = volume.GetMasterVolume()?;
            let path = exe_path(pid);
            Ok(Some(Session {
                info: SessionInfo {
                    key,
                    pid,
                    exe: file_name(&path),
                    path,
                    volume: level,
                },
                volume,
            }))
        }
    }
}

struct Session {
    info: SessionInfo,
    volume: ISimpleAudioVolume,
}

impl AudioSessions for CoreAudio {
    fn sessions(&mut self) -> io::Result<Vec<SessionInfo>> {
        self.volumes.clear();
        let mut out = Vec::new();
        // SAFETY: llamadas COM sobre objetos válidos obtenidos de la propia API.
        unsafe {
            let devices = self
                .enumerator
                .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
                .map_err(io_err)?;
            for i in 0..devices.GetCount().map_err(io_err)? {
                let Ok(device) = devices.Item(i) else {
                    continue;
                };
                let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                    continue;
                };
                let Ok(list) = manager.GetSessionEnumerator() else {
                    continue;
                };
                for j in 0..list.GetCount().unwrap_or(0) {
                    let Ok(control) = list.GetSession(j) else {
                        continue;
                    };
                    // Una sesión rara no impide listar las demás.
                    if let Ok(Some(s)) = Self::read_session(&control) {
                        self.volumes.insert(s.info.key.clone(), s.volume);
                        out.push(s.info);
                    }
                }
            }
        }
        Ok(out)
    }

    fn set_volume(&mut self, key: &str, volume: f32) -> io::Result<()> {
        let v = self.volumes.get(key).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("sesión desconocida: {key}"),
            )
        })?;
        // SAFETY: `v` es un ISimpleAudioVolume válido; contexto de evento nulo permitido.
        unsafe { v.SetMasterVolume(volume.clamp(0.0, 1.0), std::ptr::null()) }.map_err(io_err)
    }
}

/// Convierte y libera una cadena reservada por COM.
///
/// # Safety
/// `p` debe venir de una API COM que la reserve con `CoTaskMemAlloc`.
unsafe fn take_pwstr(p: PWSTR) -> String {
    // SAFETY: ver el contrato de la función.
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

/// Ruta completa del ejecutable de un proceso; vacía si no se puede leer.
pub(crate) fn exe_path(pid: u32) -> String {
    if pid == 0 {
        return String::new();
    }
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` y `len` son locales y válidos durante la llamada; el handle se cierra.
    let ok = unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        ok
    };
    if !ok {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

/// `C:\...\Discord.exe` → `Discord.exe`.
fn file_name(path: &str) -> String {
    path.rsplit('\\').next().unwrap_or_default().to_string()
}
