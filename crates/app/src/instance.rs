//! Instancia única: un archivo de bloqueo abierto sin compartir. Una segunda instancia
//! no puede abrirlo. El sistema lo libera solo si la app muere, así que nunca queda un
//! bloqueo colgado. Sin `unsafe` ni dependencias.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;

/// `ERROR_SHARING_VIOLATION`: el archivo ya está abierto por otro proceso.
const SHARING_VIOLATION: i32 = 32;

/// Mantener vivo mientras corre la app.
pub struct InstanceLock {
    _file: File,
}

/// `Ok(None)` = ya hay otra instancia.
pub fn acquire(dir: &Path) -> io::Result<Option<InstanceLock>> {
    fs::create_dir_all(dir)?;
    match OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(dir.join("novadeck.lock"))
    {
        Ok(file) => Ok(Some(InstanceLock { _file: file })),
        Err(e) if e.raw_os_error() == Some(SHARING_VIOLATION) => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segunda_instancia_rechazada_y_liberada_al_soltar() {
        let dir = std::env::temp_dir().join(format!("novadeck-lock-{}", std::process::id()));
        let first = acquire(&dir).unwrap();
        assert!(first.is_some());
        assert!(acquire(&dir).unwrap().is_none());
        drop(first);
        assert!(acquire(&dir).unwrap().is_some());
        let _ = fs::remove_dir_all(&dir);
    }
}
