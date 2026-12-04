# 04 — Compilar NovaDeck (Windows)

Lo necesario para compilar NovaDeck desde el código. Para usarlo basta con descargar el
ejecutable de las [releases](https://github.com/Dakumodo/NovaDeck/releases).

## 1. Herramientas de compilación de Microsoft

Rust en Windows usa el enlazador de MSVC. Hace falta **Visual Studio Build Tools** (o
Visual Studio Community) con:

- *MSVC v143 – VS 2022 C++ x64/x86 build tools (Latest)*
- *Windows 11 SDK* (también aporta `rc.exe`, que incrusta el icono y la versión en el
  ejecutable)
- Paquete de idioma **inglés** (lo pide rustup para que los mensajes del enlazador se
  entiendan)

Con winget (PowerShell como administrador):

```powershell
winget install --id Microsoft.VisualStudio.2022.BuildTools --source winget --override "--quiet --wait --add Microsoft.VisualStudio.Component.VC.Tools.x86.x64 --add Microsoft.VisualStudio.Component.Windows11SDK.22621 --addProductLang En-us"
```

Si ya tienes Visual Studio, abre el *Visual Studio Installer* → Modificar → marca
"Desarrollo para el escritorio con C++".

> Si falta el SDK de Windows o MSVC, el error sale al compilar (`link.exe not found`,
> `kernel32.lib` o `rc.exe`). Si lo ves, vuelve a este paso.

## 2. Rust

```powershell
winget install --id Rustlang.Rustup
```

Cierra y abre la terminal, y comprueba:

```powershell
rustup default stable-x86_64-pc-windows-msvc
rustup component add clippy rustfmt
cargo --version
```

## 3. Compilar

```powershell
cargo build --release -p novadeck-app
```

El ejecutable queda en `target\release\novadeck.exe`: un solo archivo, sin dependencias
que instalar.

Antes de cada commit, todo limpio:

```powershell
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Los tests de protocolo y mezcla no necesitan el aparato: usan los volcados reales de
`fixtures/`.

## 4. Empaquetar una release

1. Sube la versión en `Cargo.toml` (`[workspace.package] version`) y añade la entrada en
   `CHANGELOG.md`.
2. `cargo build --release -p novadeck-app`.
3. Comprime en `NovaDeck-x.y.z.zip`: `novadeck.exe`, `LICENSE` y `README.md`.
4. Publica la release en GitHub con la etiqueta `vx.y.z` y las notas del CHANGELOG.

## 5. Funcionamiento

- En release no abre consola. El log va a `%APPDATA%\NovaDeck\novadeck.log` (al pasar de
  1 MB, el anterior queda como `novadeck.old.log`). La configuración está en la misma
  carpeta (`novadeck.ini`).
- Vive en la bandeja: según Ajustes, la X oculta la ventana o cierra NovaDeck; clic
  derecho en el icono → **Salir** para cerrarla del todo (devuelve el volumen original a
  las apps y apaga el modo Sonar).
- **Iniciar con Windows** registra el ejecutable con `--oculto` en
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (valor `NovaDeck`); si el `.exe`
  cambia de sitio, la ruta se corrige sola al abrirlo.
- Opciones: `--oculto` (arranca solo en la bandeja), `--salir` (cierra la abierta),
  `--segundos N` (cierre limpio automático, para pruebas).
