# NovaDeck

App de escritorio para Windows que controla la base / DAC de los **SteelSeries Arctis Nova
Pro Wireless** sin SteelSeries GG ni Sonar, y mezcla el volumen por aplicación.

Escrita en Rust, con la interfaz directamente sobre Win32 + Direct2D/DirectWrite: un solo
ejecutable pequeño, sin runtimes ni dependencias que instalar.

## Qué hace

- **Mezcla por aplicación** en cuatro canales (Game, Chat, Media, Aux), con el **ChatMix**
  de la rueda del DAC aplicado encima. Las apps se cambian de canal arrastrando su icono
  entre tiras, o con las flechas del teclado; también se puede asignar un `.exe` que aún
  no suena.
- **Volumen general** del DAC, con silencio que recuerda el volumen anterior, y
  **micrófono**.
- **Ecualizador**: los 19 presets del DAC y la curva CUSTOM de 10 bandas, arrastrable.
- **Auriculares**: sonido ambiente (ANC / transparencia), sidetone, LED del micro,
  ganancia, Line Out y Stream Mix, Bluetooth, modo wireless, auto-apagado, pantalla del
  DAC, baterías y firmware.
- **Perfiles** con guardado automático, y cambio rápido de perfil y de EQ desde la
  cabecera, el panel de la bandeja o el menú del icono.
- Vive en la **bandeja del sistema**, con un panel rápido junto al icono; puede iniciarse
  con Windows directamente en la bandeja.
- Los cambios hechos en el propio DAC (rueda, botones, menú) se reflejan al momento.
- Al salir, devuelve a cada app su volumen original y deja el DAC como estaba.

## Descarga e instalación

1. Descarga `NovaDeck-x.y.z.zip` de la última
   [release](https://github.com/Dakumodo/NovaDeck/releases/latest).
2. Descomprímelo en una carpeta fija (por ejemplo `%LOCALAPPDATA%\Programs\NovaDeck`).
3. Abre `novadeck.exe`. No necesita instalador, permisos de administrador ni runtimes.

Para que arranque con Windows, activa **Iniciar con Windows** en Ajustes o en el menú del
clic derecho del icono: se abrirá directamente en la bandeja. Si luego mueves el `.exe`,
vuelve a abrirlo desde su nuevo sitio.

Requisitos: Windows 10 u 11 (x64) y la base del Arctis Nova Pro Wireless conectada por
USB. Cierra SteelSeries GG / Sonar u otras herramientas que controlen la base: solo puede
haber una a la vez.

Para desinstalar: desactiva *Iniciar con Windows*, sal desde el menú del icono y borra la
carpeta del programa y `%APPDATA%\NovaDeck`.

## Compilar desde el código

Hace falta [Rust](https://rustup.rs) (toolchain MSVC) y las Build Tools de Visual Studio;
detalles en [`docs/04-instalacion.md`](docs/04-instalacion.md).

```powershell
cargo build --release -p novadeck-app
.\target\release\novadeck.exe
```

Opciones:

- `--oculto`: arranca solo en la bandeja (lo usa el inicio con Windows).
- `--salir`: cierra la NovaDeck abierta con su cierre limpio.
- `--segundos N`: cierre limpio automático tras N segundos (para pruebas).

La configuración se guarda en `%APPDATA%\NovaDeck\novadeck.ini` (texto, editable a mano con
la app cerrada).

## Documentación

- [`docs/01-vision-y-decisiones.md`](docs/01-vision-y-decisiones.md): objetivos y
  decisiones de diseño.
- [`docs/02-protocolo-hid.md`](docs/02-protocolo-hid.md): protocolo HID de la base,
  verificado en hardware.
- [`docs/03-audio-y-lecciones.md`](docs/03-audio-y-lecciones.md): mezcla por aplicación.
- [`docs/04-instalacion.md`](docs/04-instalacion.md): entorno para compilar.
- [`CHANGELOG.md`](CHANGELOG.md): cambios de cada versión.

## Origen

Rehace desde cero [Nova Pro Reloaded](https://github.com/Dakumodo/Nova_pro_reloaded), la
versión anterior en Python, de la que hereda solo el protocolo del aparato.

No está afiliada a SteelSeries.

## Licencia

[MIT](LICENSE) © 2026 Jose Arrieta.
