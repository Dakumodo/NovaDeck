# 01 — Visión y decisiones de diseño

Fecha: 2026-11-30 · Proyecto de Jose Arrieta · Estado: decisiones base tomadas, algunas
abiertas (§5)

## 1. Qué es y por qué

Una app de escritorio para Windows que controla la base / DAC de los **SteelSeries Arctis
Nova Pro Wireless** sin SteelSeries GG / Sonar, más una mezcla de volumen por aplicación.

Existe una versión anterior en Python (**Nova Pro Reloaded**, v0.1.0-alpha, repo
`Dakumodo/Nova_pro_reloaded`) que funcionaba como experimento de terminal (bandeja + TUI).
Este proyecto **la rehace, no la copia**:

- Se hereda **la idea y el protocolo** (docs 02 y 03): lo que el aparato hace y lo que se
  aprendió a base de errores.
- **No** se hereda la arquitectura, la estructura de archivos, la UI ni los nombres de la
  versión Python. Todo eso se diseña de nuevo.

Es un **experimento**: ver cuánto se puede elevar la app con Rust.

## 2. Objetivos

- **Interfaz gráfica de verdad**, amigable para cualquier usuario. Nada de terminal.
- **Todas las funciones del protocolo**: volumen, EQ (10 bandas + presets), ChatMix,
  Stream Mix, micro, sidetone, ganancia, Line Out, ANC/transparencia, Bluetooth, modo
  wireless, pantalla del DAC, LED del micro, auto-apagado, baterías, versiones de firmware.
- **Mezcla por aplicación** (Game / Chat / Media / Aux) con el ChatMix aplicado encima.
- **Perfiles** con guardado automático.
- Vive en la **bandeja del sistema**, con acceso rápido desde el icono.
- **Eficiente** en RAM, CPU, tamaño y arranque.

## 3. No-objetivos y anti-objetivos

**No-objetivos**: multiplataforma (solo Windows 10/11 x64); modo terminal; API HTTP /
Stream Deck, auto-perfil por app en primer plano y hotkeys globales (descartados por
Jose); instalador MSI, auto-actualización y firma de código en la primera versión.

**Anti-objetivos** (fracaso aunque "funcione"):
- ~~chasquidos al mover volúmenes~~ → riesgo aceptado por D14 (sin rampas);
- valores fuera de las escaleras del DAC;
- perder ajustes (al cerrar, o cuando el cambio vino del propio DAC);
- dos controladores hablando al DAC a la vez;
- dejar volúmenes de apps alterados tras salir.

## 4. Decisiones tomadas

| # | Decisión | Por qué | Alternativas descartadas |
|---|---|---|---|
| D1 | **Rust** | El experimento es justamente medir Rust | — |
| D2 | **UI con Win32 + Direct2D/DirectWrite** directamente sobre la crate `windows` (Jose, 2026-11-30; antes era Slint). Diseño: dirección B "Consola de mezcla" | Es un experimento: máxima eficiencia, sin capas intermedias ni dependencias nuevas (todo viene con Windows); texto con ClearType y fondo Mica posibles de forma nativa. A cambio, todo se hace a mano: controles, foco/teclado, DPI, accesibilidad, bandeja. Accesibilidad v1: teclado completo, foco visible y contraste; lectores de pantalla (UI Automation) después de la v1 | Slint (opción recomendada: casi igual de eficiente y mucho menos trabajo), Tauri (web, más RAM), egui (estética de herramienta), iced (API inestable), WinUI 3 |
| D3 | **Un solo proceso**, un único dueño de los handles HID | Elimina de raíz el traspaso del DAC entre bandeja y TUI que más bugs dio en Python | Servicio + UI separados |
| D4 | Lógica de protocolo y de mezcla en **crates sin dependencias**, separadas del I/O | Se testean en cualquier sitio contra los dumps reales; el I/O (HID, CoreAudio, UI) queda en capas finas | Todo en un crate |
| D5 | **Hilos + canales** de la biblioteca estándar (o `crossbeam-channel`), **sin** runtime async | Es una app de pocos hilos con I/O bloqueante (HID); tokio añadiría peso sin beneficio | tokio / async-std |
| D6 | Crate `hidapi` para HID y crate `windows` (oficial de Microsoft) para CoreAudio, registro y notificaciones | Estándar del ecosistema | `windows-sys` puro (más incómodo) |
| D7 | Config y perfiles en `%APPDATA%\NovaDeck\novadeck.ini`, **formato de texto propio tipo INI sin dependencias** (Jose, 2026-11-30), guardado atómico (`.tmp` + renombrar). Volúmenes originales de apps en `volumenes_originales.ini` (existe = cierre inesperado) | Ubicación estándar de Windows, sobrevive a mover el exe; cero dependencias y editable a mano | Junto al exe; JSON con `serde` |
| D8 | Al salir, apagar modo Sonar y restaurar volúmenes de apps | Lo que el usuario espera al cerrar; heredado del comportamiento verificado | Dejar el DAC en modo Sonar |
| D9 | Licencia del código: **The Unlicense** (como el proyecto anterior). Slint bajo su licencia *Royalty-free*, que pide mostrar el distintivo de Slint en una página pública → en el README del repo | Mantener el espíritu del proyecto | GPLv3 |
| D10 | **Repo nuevo** en GitHub (decidido por Jose, 2026-11-30) | Es una rehechura: historial limpio. El README enlaza al proyecto Python como origen del protocolo. | Rama en `Nova_pro_reloaded` |
| D11 | **Perfiles nuevos desde cero**, sin importar los de Python (Jose) | Formato libre para la app nueva | Importador |
| D12 | **Esta es la versión definitiva**; la app Python se retira (Jose) | — | Mantener las dos |
| D13 | **Sin CI** (Jose, 2026-11-30): `fmt`, `clippy` y tests se pasan en local antes de cada commit | Proyecto de una persona y una máquina; menos infraestructura que mantener | GitHub Actions en `windows-latest` |
| D14 | **La app no procesa audio; volúmenes lineales y sin rampas** (Jose, 2026-11-30). El audio llega al DAC tal cual y la ecualización la hace el DAC. La app solo fija el volumen de cada sesión de Windows: `canal/100 × lado del ChatMix/100`, lineal como el mezclador de volumen de Windows, aplicado de golpe | Que Windows y el DAC decidan; la app no añade capas propias | Curva de sonoridad `(v/100)^1.661` y rampas anti-chasquidos de la versión Python (doc 03 §2–3). Riesgo aceptado: posibles clics en cambios grandes y slider que se nota poco en la mitad alta |
| D15 | **Avisos con el globo de la bandeja** (`Shell_NotifyIcon` + `NIF_INFO`) (Jose, 2026-11-30; cierra A6) | Nativo, sin WinRT ni registrar un AppUserModelID; Windows 10/11 lo muestra como notificación | Toast WinRT con botones |
| D16 | **Interfaz adaptable; en grande, crece en proporción** (Jose, 2026-11-30): la ventana abre en el monitor del cursor con su escala, ajustada al área de trabajo y con tamaño mínimo; al redimensionar, los controles se recolocan y alargan y el texto mantiene la escala de Windows. En ventanas estrechas la barra lateral queda solo con iconos y, si aún falta, las tiras se estrechan. En ventanas más grandes que el diseño (1040×646 DIPs) toda la interfaz crece en proporción, como un DPI extra (texto nítido), a escalones de 12,5 %, hasta ocupar ~80 % de la ventana y como mucho ×1,75, para verse igual en 1080p, 1440p o 4K; lo que sobra por la forma de la pantalla se centra (tiras con ancho máximo y alto proporcional). Cambia el "sin zoom" inicial a petición de Jose (2026-11-30) | Funciona igual en 1440p al 150 %, 1080p al 100 % o un portátil al 125 %, y todo queda visible siempre | Zoom de toda la interfaz; scroll horizontal; ancho mínimo grande |
| D17 | **ChatMix en pantalla: Game a la izquierda, Chat a la derecha** (Jose, 2026-11-30) | Coincide con cómo Jose gira la rueda del DAC | Chat a la izquierda (prototipo de la etapa 0) |
| D18 | **Las apps se asignan desde Mezcla y solo existen los 4 canales** (Jose, 2026-12-01): arrastrar la miniatura entre tiras, o marcarla y moverla con ←/→; botón "+" por tira para meter un `.exe` que no suena. Sin regla → Game. Desaparecen "sin asignar", "ignorados" y la sección Apps | Es lo que Jose hace en el día a día: ver la app que suena y llevarla a su canal | Sección Apps con tablero de todas las apps conocidas; lista de reglas en Ajustes; menú contextual |
| D19 | **Silencio del general** (Jose, 2026-12-01): el DAC no tiene comando; NovaDeck manda el mínimo (raw 56, 0 %) y guarda el volumen. Quitar el silencio lo devuelve; la rueda en silencio vuelve a lo guardado + lo subido (el DAC sigue mandando su cuenta desde el mínimo durante el giro y se traduce); al salir se devuelve. En Mezcla y en el panel | Es lo que Jose espera de un botón de silencio | Solo bajar a mano; usar el mute del micro |
| D20 | **Avisos solo críticos** (Jose, 2026-12-01): base desconectada/reconectada, auriculares conectados/desconectados, batería baja y, una sola vez en total, "sigue en la bandeja". Nada de confirmaciones (p. ej. asignar una app). Tampoco textos de ayuda en la interfaz | Jose ya conoce la app; los avisos de más molestan | Confirmar cada acción con un globo |
| D21 | **Nombre: NovaDeck** para la app, el exe (`novadeck.exe`) y el repo de GitHub (`Dakumodo/NovaDeck`) (Jose, 2026-12-01; cierra A5) | Es el nombre con el que ya se construyó todo | Un nombre más parecido a Nova Pro Reloaded |

### Retirada de la app Python

1. Desactivar su arranque con Windows (valor `Nova Control` en
   `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, o desde su propio menú) y
   cerrarla con **Salir** para que restaure los volúmenes de las apps.
2. Archivar el repo `Nova_pro_reloaded` en GitHub (queda de solo lectura como referencia).

La app nueva **no** comprueba si `nova_control.exe` está corriendo: las dos nunca
conviven (Jose, 2026-11-30). La regla de un solo controlador (doc 02 §5.5) sigue siendo un
hecho del aparato: no abrir otra herramienta contra el DAC con NovaDeck abierto.

## 5. Decisiones abiertas

| # | Pregunta | Mi recomendación |
|---|---|---|
| A4 | Distribución de la interfaz | Ver §6: propuesta para discutir antes de programar la UI. |

## 6. Propuesta inicial de interfaz (no es la de Python)

**Ventana principal**: barra lateral con secciones y cabecera con el perfil activo y el
estado del aparato.

```
┌──────────────┬──────────────────────────────────────────────────┐
│  Nova         │  Perfil ‹ Juego ▾ ›             🎧 75 %  ⌂ 100 %   │
│               │──────────────────────────────────────────────────│
│ ▸ Mezcla      │  Master   ━━━━━━━━━━━━━━●──────  71 %             │
│   Ecualizador │  Game     ━━━━━━━━━━━━━━━━━━●─  90 %  🔈          │
│   Aparato     │  Chat     ━━━━━━━━━●──────────  55 %  🔈          │
│   Apps        │  Media    ━━━━━━━━━━━━━━━━━━━●  100 % 🔈          │
│   Perfiles    │  Aux      ━━━━━━━━━━━━━━━━━━━●  100 % 🔈          │
│   Ajustes     │  ChatMix  Game ·|·|·●·|·|·┼·|·|·|·|· Chat          │
└──────────────┴──────────────────────────────────────────────────┘
```

- **Mezcla**: master (57 escalones), canales con mute, micro, ChatMix (25 posiciones con
  marca de centro).
- **Ecualizador** (hecha, 2026-12-01, distribución A): lista de los 19 presets y curva
  CUSTOM de 10 bandas arrastrable en dB; tocar la curva pasa el DAC a CUSTOM.
- **Auriculares** (hecha, 2026-12-01, distribución C): ANC/transparencia, sidetone,
  ganancia, Line Out y Stream Mix (main/aux/micro en la tarjeta Salida, 2026-12-04;
  la ventana pasa a 660×650 de mínimo para que quepa), Bluetooth, wireless, pantalla
  del DAC (recordada y aplicada al conectar), LED, auto-apagado, baterías, firmware.
- ~~**Apps**~~: descartada por D18; las apps se asignan desde Mezcla.
- **Perfiles** (hecha, 2026-12-04, Jose): lista con el activo marcado; clic en un nombre
  lo carga (DAC + mezcla). "Guardar perfil" crea uno nuevo con lo actual y lo deja
  activo; cada fila tiene Renombrar y Borrar (con confirmación, nunca el último). El
  activo se guarda solo con cada cambio. Sin Duplicar ("Guardar perfil" ya lo es).
  Nombre en un campo de texto propio (Direct2D): Enter acepta, Esc cancela, Ctrl+V pega.
  Cambio rápido (Jose, 2026-12-04): las píldoras de perfil y EQ de la cabecera de Mezcla
  y del panel de la bandeja abren su lista (el EQ solo con la base), y el menú del clic
  derecho del icono lista los perfiles con el activo marcado.
- **Ajustes** (hecha, 2026-12-04, Jose): iniciar con Windows (sincronizado con el menú de
  la bandeja), qué hace la X (ir a la bandeja o cerrar NovaDeck, como "Salir"), aplicar
  el perfil al conectar, avisar de batería baja, avisar de conexión, abrir la carpeta de
  configuración y la versión al pie. Sin logs ni diagnóstico en pantalla (Jose: eso es
  para probar nosotros; el log sigue en `%APPDATA%\NovaDeck\novadeck.log`).

**Panel rápido** (clic en el icono de bandeja, anclado sobre el icono, se cierra al perder
el foco): perfil, master, canales, ChatMix y acceso a asignación de apps. Doble clic →
ventana principal. Clic derecho → menú.

**Comportamiento**: cerrar la ventana la oculta (la app sigue en la bandeja); ventanas
ocultas sin redibujar ni gastar CPU.

## 7. Arquitectura propuesta (punto de partida, ajustable)

```
NovaDeck/                      (workspace de Cargo)
  crates/
    protocol/   sin dependencias: opcodes, parsers de dumps, comandos, escaleras
    mixer/      sin dependencias: volúmenes por canal (lineal, D14), clasificación de procesos
    store/      serde: config, perfiles, guardado atómico
    device/     hidapi: dueño de los handles, cola de escrituras, escucha COL02
    winaudio/   windows: sesiones CoreAudio, volumen, snapshot/restore
    app/        slint: UI, bandeja, avisos, orquestación → nova.exe
```

Hilos: **UI** (Slint, nunca hace I/O) · **dispositivo** (único dueño del HID, coalesce
escrituras por opcode, reconecta cada 2 s) · **escucha COL02** · **audio** (único hilo
COM) · **guardado** (debounce ~0,5 s, vacía al salir). Se comunican por canales; la UI se
actualiza con `slint::invoke_from_event_loop`.

## 8. Checklist de paridad (para dar la v1 por buena)

- [ ] Todas las lecturas y escrituras del doc 02, con su control en la UI.
- [ ] Escaleras del DAC respetadas en teclado, ratón, eco del DAC y perfiles.
- [ ] Cambios hechos en el aparato se reflejan al instante y se guardan.
- [ ] Mezcla por app con volúmenes lineales y ChatMix aplicado (D14).
- [ ] Volúmenes de apps restaurados al salir y tras un cierre inesperado.
- [ ] Perfiles con guardado automático; master nunca guardado.
- [ ] Bandeja: panel rápido, ventana, menú; avisos de batería y conexión.
- [ ] Arranque con Windows; instancia única.
- [ ] Reconexión automática si se desconecta la base.
