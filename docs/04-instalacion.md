# 04 — Instalación del entorno (Windows)

Objetivo: dejar la máquina lista para compilar una app de Rust + Slint con acceso HID y
CoreAudio. Todo se hace una sola vez.

## 1. Herramientas de compilación de Microsoft (obligatorio)

Rust en Windows usa el enlazador de MSVC. Necesitas **Visual Studio Build Tools** (o
Visual Studio Community) con:

- Carga de trabajo **"Desarrollo para el escritorio con C++"**, o como mínimo:
  - *MSVC v143 – VS 2022 C++ x64/x86 build tools (Latest)*
  - *Windows 11 SDK*
- Paquete de idioma **inglés** (lo pide rustup para que los mensajes del enlazador se
  entiendan).

Con winget (PowerShell como administrador), según la guía oficial de rustup:

```powershell
winget install --id Microsoft.VisualStudio.2022.Community --source winget --force --override "--add Microsoft.VisualStudio.Component.VC.Tools.x86.x64 --add Microsoft.VisualStudio.Component.Windows11SDK.22621 --addProductLang En-us"
```

Si ya tienes Visual Studio instalado, abre el *Visual Studio Installer* → Modificar →
marca "Desarrollo para el escritorio con C++".

> ⚠️ Es la parte que más se complica: si falta el SDK de Windows o MSVC, el error sale
> al compilar (`link.exe not found` / `kernel32.lib`). Si lo ves, vuelve aquí.

## 2. Rust (rustup)

```powershell
winget install --id Rustlang.Rustup
```

Cierra y abre la terminal, y comprueba:

```powershell
rustup default stable-x86_64-pc-windows-msvc
rustup update
rustc --version
cargo --version
```

Componentes útiles:

```powershell
rustup component add clippy rustfmt rust-analyzer
```

## 3. Editor

- **VS Code** con las extensiones:
  - `rust-analyzer` (autocompletado, errores en vivo)
  - **Slint** (resaltado y *vista previa en vivo* de los archivos `.slint`; muy útil
    para diseñar la interfaz sin recompilar)
  - `Even Better TOML` (para `Cargo.toml`)
  - `CodeLLDB` (depurador)

## 4. Herramientas de cargo recomendadas

```powershell
cargo install cargo-watch     # recompila/testea al guardar
cargo install slint-viewer    # abre un .slint suelto para previsualizar
```

Opcionales para el experimento de medición (ver doc 05):

```powershell
cargo install cargo-bloat     # qué ocupa espacio en el .exe
winget install Microsoft.Sysinternals.ProcessExplorer
```

## 5. Comprobación rápida

```powershell
cargo new hola_slint
cd hola_slint
cargo add slint
```

Reemplaza `src/main.rs` por:

```rust
slint::slint! {
    export component App inherits Window {
        title: "Hola Slint";
        Text { text: "Funciona"; }
    }
}

fn main() {
    App::new().unwrap().run().unwrap();
}
```

```powershell
cargo run
```

Si se abre una ventana con "Funciona", el entorno está listo. La primera compilación de
Slint tarda varios minutos; las siguientes son incrementales.

## 6. Claude Code

Ya lo usas. Para este proyecto: abre la terminal **en la carpeta `NovaDeck`** y lanza
`claude`. Leerá `CLAUDE.md` automáticamente y desde ahí los documentos de `docs/`.

> Recordatorio de la versión Python: Claude Code no podía hacer `git push` porque el
> login de Git Credential Manager necesita navegador. Mismo flujo: Claude hace commit y tú
> haces `git push` en tu propia terminal. Para el repo nuevo puedes instalar
> `gh` (`winget install GitHub.cli`) y hacer `gh auth login` una vez.

## 7. Usar NovaDeck

- Compilar: `cargo build --release -p novadeck-app` → `target\release\novadeck.exe`.
- En release no abre consola. El log va a `%APPDATA%\NovaDeck\novadeck.log` (al pasar de
  1 MB, el anterior queda como `novadeck.old.log`). La configuración está en la misma
  carpeta (`novadeck.ini`).
- Vive en la bandeja: la X oculta la ventana; clic derecho en el icono → **Salir** para
  cerrarla de verdad (devuelve el volumen original a las apps y apaga el modo Sonar).
- **Iniciar con Windows**: casilla del menú del clic derecho. Registra el ejecutable con
  `--oculto` en `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (valor `NovaDeck`);
  si el .exe cambia de sitio, la ruta se corrige sola al abrirlo.
- Opciones: `--oculto` (arranca solo en la bandeja), `--segundos N` (cierre limpio
  automático, para pruebas).
