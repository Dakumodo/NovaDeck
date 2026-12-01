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
- **Volumen general** del DAC, con silencio que recuerda el volumen anterior.
- **Micrófono** y Stream Mix.
- **Auriculares**: sonido ambiente (ANC / transparencia), sidetone, LED del micro,
  ganancia, Line Out, Bluetooth, modo wireless, auto-apagado, pantalla del DAC, baterías
  y firmware.
- **Perfiles** con guardado automático.
- Vive en la **bandeja del sistema**, con un panel rápido junto al icono.
- Los cambios hechos en el propio DAC (rueda, botones, menú) se reflejan al momento.
- Al salir, devuelve a cada app su volumen original y deja el DAC como estaba.

## Requisitos

- Windows 10 u 11, x64.
- Para compilar: [Rust](https://rustup.rs) (toolchain MSVC) y las Build Tools de Visual
  Studio. Detalles en [`docs/04-instalacion.md`](docs/04-instalacion.md).

## Compilar y ejecutar

```powershell
cargo build --release -p novadeck-app
.\target\release\novadeck.exe
```

Opciones:

- `--oculto`: arranca solo en la bandeja (lo usa el inicio con Windows).
- `--salir`: cierra la NovaDeck abierta con su cierre limpio.

La configuración se guarda en `%APPDATA%\NovaDeck\novadeck.ini` (texto, editable a mano con
la app cerrada).

## Documentación

- [`docs/01-vision-y-decisiones.md`](docs/01-vision-y-decisiones.md): objetivos y
  decisiones de diseño.
- [`docs/02-protocolo-hid.md`](docs/02-protocolo-hid.md): protocolo HID de la base,
  verificado en hardware.
- [`docs/03-audio-y-lecciones.md`](docs/03-audio-y-lecciones.md): mezcla por aplicación.
- [`docs/05-medicion.md`](docs/05-medicion.md) y [`docs/benchmarks.md`](docs/benchmarks.md):
  consumo medido.

## Origen

Rehace desde cero [Nova Pro Reloaded](https://github.com/Dakumodo/Nova_pro_reloaded), la
versión anterior en Python, de la que hereda solo el protocolo del aparato.

No está afiliada a SteelSeries.

## Licencia

[The Unlicense](https://unlicense.org): dominio público.
