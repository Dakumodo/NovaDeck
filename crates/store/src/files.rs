//! Archivos en disco, con guardado atómico.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::originals::{Originals, originals_to_text, parse_originals};

/// Carpeta de datos de NovaDeck.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub const CONFIG_FILE: &str = "novadeck.ini";
    pub const ORIGINALS_FILE: &str = "volumenes_originales.ini";

    /// `%APPDATA%\NovaDeck` (D7).
    pub fn in_appdata() -> io::Result<Self> {
        let appdata = std::env::var_os("APPDATA")
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "APPDATA no está definida"))?;
        Ok(Self::at(PathBuf::from(appdata).join("NovaDeck")))
    }

    /// Carpeta concreta (tests, diagnóstico).
    pub fn at(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Configuración guardada; si no hay archivo, la de por defecto.
    pub fn load_config(&self) -> io::Result<Config> {
        Ok(read_optional(&self.dir.join(Self::CONFIG_FILE))?
            .map(|t| Config::parse(&t))
            .unwrap_or_default())
    }

    pub fn save_config(&self, config: &Config) -> io::Result<()> {
        write_atomic(&self.dir.join(Self::CONFIG_FILE), &config.to_text())
    }

    /// `Some` si hay volúmenes originales pendientes de restaurar (cierre inesperado).
    pub fn load_originals(&self) -> io::Result<Option<Originals>> {
        Ok(read_optional(&self.dir.join(Self::ORIGINALS_FILE))?.map(|t| parse_originals(&t)))
    }

    /// Marca "sucio": guarda los originales de las apps que se van a tocar.
    pub fn save_originals(&self, originals: &Originals) -> io::Result<()> {
        write_atomic(
            &self.dir.join(Self::ORIGINALS_FILE),
            &originals_to_text(originals),
        )
    }

    /// Quita la marca "sucio" (tras restaurar al salir).
    pub fn clear_originals(&self) -> io::Result<()> {
        match fs::remove_file(self.dir.join(Self::ORIGINALS_FILE)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
}

/// Contenido del archivo, o `None` si no existe. UTF-8 inválido se reemplaza.
fn read_optional(path: &Path) -> io::Result<Option<String>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Escribe en `<archivo>.tmp`, lo vuelca a disco y lo renombra encima del original.
fn write_atomic(path: &Path, contents: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    {
        let mut f = File::create(&tmp)?;
        f.write_all(contents.as_bytes())?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::originals::collect_originals;

    /// Carpeta temporal propia de cada test, borrada al terminar.
    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("novadeck-test-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            Self(dir)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn sin_archivos_valores_por_defecto() {
        let t = Temp::new("vacio");
        let s = Store::at(&t.0);
        assert_eq!(s.load_config().unwrap(), Config::default());
        assert_eq!(s.load_originals().unwrap(), None);
        s.clear_originals().unwrap();
    }

    #[test]
    fn guardar_y_cargar_config() {
        let t = Temp::new("config");
        let s = Store::at(t.0.join("sub"));
        let mut c = Config::default();
        c.active_mut().mic_volume = protocol::values::MicVolume::clamped(3);
        s.save_config(&c).unwrap();
        s.save_config(&c).unwrap(); // sobrescribir también funciona
        assert_eq!(s.load_config().unwrap(), c);
        assert!(!t.0.join("sub").join("novadeck.tmp").exists());
    }

    #[test]
    fn marca_sucio() {
        let t = Temp::new("originales");
        let s = Store::at(&t.0);
        let m = collect_originals([("firefox.exe", 0.8)]);
        s.save_originals(&m).unwrap();
        assert_eq!(s.load_originals().unwrap(), Some(m));
        s.clear_originals().unwrap();
        assert_eq!(s.load_originals().unwrap(), None);
    }

    #[test]
    fn utf8_invalido_no_falla() {
        let t = Temp::new("utf8");
        fs::create_dir_all(&t.0).unwrap();
        fs::write(
            t.0.join(Store::CONFIG_FILE),
            b"[perfil A\xFF]\n[perfil B]\n",
        )
        .unwrap();
        let c = Store::at(&t.0).load_config().unwrap();
        assert_eq!(c.active().name, "A\u{fffd}");
    }
}
