# 03 — Audio por aplicación y lecciones aprendidas

> Lo que la versión Python descubrió a base de errores. Son **hechos y requisitos**, no un
> diseño a copiar: cómo se implementen en la app nueva es libre.

## 1. Qué hace la mezcla por aplicación

El ChatMix del DAC no atenúa nada (ver doc 02 §4.8), así que la app hace la mezcla en
Windows: cada proceso con sesión de audio cae en un **canal** y la app fija el volumen de
esa sesión.

- Canales: **Game, Chat, Media, Aux** (+ el volumen de micro del DAC, que es aparte).
- Clasificación de un proceso:
  1. regla explícita `exe → canal`, si existe;
  2. si está en la lista de **ignorados**, no se toca nunca;
  3. si no, va a la **política por defecto**: **Game**, el audio principal del DAC
     (confirmado por Jose para NovaDeck, 2026-11-30; igual que en Python).
  "Sin asignar" = la app deja de tocar ese proceso y le devuelve su volumen original.
- Ganancia de una sesión = ganancia del canal × (para Game y Chat) ganancia de su lado del
  ChatMix. Media y Aux no los afecta el ChatMix. Canal en mute → 0.
- **La app no procesa audio** (D14, 2026-11-30): el sonido llega al DAC tal cual y la
  ecualización la hace el DAC. El ChatMix del DAC es solo un valor; la app le da sentido
  fijando volúmenes de sesión, **lineales** (`canal/100 × lado/100`, como el mezclador de
  Windows) y **de golpe, sin rampas**.

> **§2 y §3 quedan como histórico de la versión Python.** NovaDeck no los aplica por
> decisión D14. Si algún día aparecen clics o el slider se nota poco, aquí está lo que
> funcionó.

## 2. La curva del fader (histórico, descartado por D14)

`ISimpleAudioVolume::SetMasterVolume` (volumen por sesión) es **amplitud lineal**, y
Windows **no** le aplica ninguna curva (la doc de Microsoft *Audio-Tapered Volume Controls*
lo lista entre las interfaces lineales; la curva "audio-tapered" es la del endpoint, que no
se usa aquí). Sin curva propia el slider "no se nota" hasta el final.

Curva que funcionó, de **sonoridad percibida**:

```
gain(v) = (v / 100) ^ E      con  E = 0.5 * log2(10) ≈ 1.661
v = 0 → 0,  v = 100 → 1
```

Con ella 50 suena a la mitad (−10 dB), 25 a un cuarto (−20 dB), 10 → −33 dB, y llega a
silencio de forma continua. Dos faders en serie (canal × ChatMix) se multiplican = sus dB
se suman. Una versión anterior con atenuador fijo de 40 dB fue peor (bajaba demasiado
rápido arriba y no callaba abajo).

## 3. Anti-chasquidos (histórico, descartado por D14)

Un cambio de volumen aplicado de golpe es un escalón en la onda y se oye como un clic.
Reglas que lo eliminaron:

- Medir distancias **en dB**, no en amplitud: `dist = |20·log10(max(a,1e-4) / max(b,1e-4))|`.
- Si un cambio supera ~1 dB, **rampa**: pasos de ≤ 0,75 dB, máximo 24 pasos,
  ~120 ms en total (50 ms si hay que responder rápido a la UI).
- Interpolación **geométrica** (pasos de dB iguales) entre dos niveles audibles; **lineal
  en amplitud** si un extremo es silencio (fundido de mute).
- Rampar **todas las sesiones a la vez**, no una detrás de otra.
- Una sola rampa en vuelo: no rampar encima de otra rampa (en Python, el servicio y la TUI
  rampando a la vez producían chasquidos).

## 4. No dejar el sistema tocado

- Al arrancar, guardar el volumen original de cada app que vaya a tocar, en un archivo
  marcado "sucio".
- Al salir limpiamente, restaurarlos y borrar la marca.
- Si la app murió sin restaurar, restaurar en el siguiente arranque.
- Al pasar una app a "Sin asignar" o a ignorados, devolverle su volumen original.

## 5. COM / CoreAudio

- COM se inicializa **por hilo**. Todo hilo que toque CoreAudio necesita su propio
  `CoInitializeEx`. En la app nueva: un hilo dedicado de audio que sea el único que toca
  CoreAudio simplifica todo.
- El medidor por sesión (`IAudioMeterInformation`) es **pre-volumen**: no sirve para
  comprobar qué hizo el escalar.
- Hay que refrescar las sesiones periódicamente (aparecen y desaparecen apps); en Python
  cada ~15 s, más un refresco al cambiar la configuración. Mejor aún:
  `IAudioSessionNotification` para enterarse al instante de sesiones nuevas.

## 6. Perfiles y guardado (requisitos, no diseño)

- **Qué guarda un perfil en NovaDeck** (Jose, 2026-11-30): los sliders de apps
  (Game/Chat/Media/Aux, nivel y mute), el volumen del micro, el Stream Mix, el preset de
  EQ en uso y la curva personalizada (CUSTOM EQ). **No** guarda el ChatMix ni el master
  (manda el DAC), ni el resto de ajustes del aparato (los recuerda el propio DAC).
- **Globales** (no por perfil): asignaciones de apps a canales (sin regla → Game; el
  usuario decide el resto) y lista de ignorados.
- Los volúmenes originales se guardan **por ejecutable**, no por sesión: Windows recuerda
  el volumen de cada app entre reinicios, así que hay que devolvérselo aunque la app se
  haya reabierto.
- El usuario espera que **todo** lo que cambia quede guardado sin pulsar "guardar".
- Siempre hay un perfil activo; cambiar de perfil cambia DAC + mezcla + asignaciones.
- **El volumen master de auriculares no se guarda nunca**: su fuente de verdad es el DAC.
- Un cambio hecho **en el propio DAC** (rueda, botones) también debe quedar guardado,
  aunque no haya ninguna ventana abierta.
- Lo pendiente de guardar debe escribirse **antes** de cerrar.
- Los eventos de la rueda llegan a ~31/s: coalescer antes de escribir a disco.
- Perfiles viejos o editados a mano pueden traer valores fuera de las escaleras del DAC:
  ajustarlos al cargar.

## 7. Trampas de la versión Python que la app nueva ya no debería tener

Casi todos los dolores de cabeza venían de **vivir en una consola** y de **tener dos
procesos** (bandeja + TUI) que se pasaban el DAC por turnos coordinándose por un JSON:

- conhost: ventana sin marco, QuickEdit que se reactiva, foco, `SetWindowPos` fallando,
  "siempre encima" imposible, selección de texto azul al arrastrar.
- Traspaso del DAC entre procesos, escritura concurrente del config, matar la TUI sin
  guardar.
- El flyout se anclaba donde estaba el ratón 350 ms después del clic (hay que capturar
  la posición **en el momento del clic**).

Pendiente sin resolver en Python: **el icono de la bandeja a veces desaparece** y deja un
hueco. No se identificó la causa. Vigilar en la app nueva (re-registrar el icono al
recibir `TaskbarCreated` y probar tras suspender/reanudar).

## 8. Avisos que el usuario valoraba

Batería del headset baja (~12 %, un aviso por descarga), DAC desconectado/reconectado,
headset encendido/apagado.

## 9. Descartado por el usuario (no hacer)

API HTTP / Stream Deck, auto-perfil por app en primer plano, hotkeys globales.
