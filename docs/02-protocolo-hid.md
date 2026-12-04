# 02 — Protocolo HID del Arctis Nova Pro Wireless (base / DAC)

> Obtenido por **ingeniería inversa** en Nova Pro Reloaded (Python, 2026-09). Está
> verificado contra el aparato (sondeos reversibles + barridos completos de los mandos),
> pero **no es documentación oficial**. Si algo se comporta raro, verifica con un sondeo
> reversible antes de creerte este documento.
>
> Esto es lo que se hereda de la versión Python. El resto (arquitectura, interfaz,
> nombres) se rediseña desde cero.

## 1. Identidad y transporte

| | Valor |
|---|---|
| VID / PID | `0x1038` / `0x12E0` |
| Interfaz de control | `4` |
| **COL01** — usage page `0xFFC0` (65472) | petición / respuesta síncrona. Se escribe y se lee por este handle. |
| **COL02** — usage page `0xFF00` (65280) | eventos asíncronos que emite el DAC. Solo lectura. |
| Report ID de envío / de evento | `0x06` (TX) / `0x07` (RX async) |
| Tamaño de paquete | 64 bytes; el comando se rellena con ceros |

Hay que abrir **dos handles HID**: buscar en la enumeración `VID/PID` las entradas con
`interface_number == 4` y `usage_page` `0xFFC0` (COL01) y `0xFF00` (COL02).

**Comando**: `[0x06, opcode, arg0, arg1, ...]` + ceros hasta 64 bytes.

**Petición/respuesta** (lecturas): enviar `[0x06, opcode, 0x00]` por COL01 y leer de COL01
hasta ~0,8 s (lecturas con timeout de 100 ms) descartando todo lo que no empiece por
`[0x06, opcode]`. La respuesta empieza por `[0x06, opcode, payload...]`.

**Eventos** (COL02): empiezan por `[0x07, opcode, payload...]`, con el **mismo opcode**
que el comando de escritura correspondiente y el valor nuevo en `byte[2..]`.
Verificado en hardware el 2026-11-30 para `0x25` (volumen), `0x45` (ChatMix, los 25
estados) y `0xBB` (mute del micro); captura en `fixtures/capturas/`. También `0xB5`
(estado BT) y `0xB7` (headset), que llegaron juntos al encenderse el headset.

En las tablas: **byte 0 = report ID, byte 1 = opcode**.

## 2. Lecturas (COL01)

### `STATE_DUMP` — opcode `0x20` (longitud útil ≥ 26)

| Byte | Campo | Rango / notas |
|---|---|---|
| 3 | volumen auriculares | raw 0–56, **invertido**: 0 = 100 %, 56 = 0 % |
| 4 | ganancia | 1 = Low, 2 = High |
| 6 | preset EQ | 0–18 (tabla §5) |
| 7–16 | bandas EQ 1–10 | 0–40; dB = `(v − 20) / 2` |
| 17 | volumen micro | 1–10 |
| 18 | sidetone | 0–3 (Off/Low/Medium/High) |
| 19 | Line Out | 1 = Speakers, 2 = Stream |
| 20 | ChatMix game | 0–100 |
| 21 | ChatMix chat | 0–100 |
| 22 | Stream Mix main | 0–100, múltiplo de 5 |
| 24 | Stream Mix aux | 0–100, múltiplo de 5 |
| 25 | Stream Mix mic | 0–100, múltiplo de 5 |
| 23, 26 | — | siempre 0 observado |

### `SYSTEM_DUMP` — opcode `0xB0`

| Byte | Campo | Rango / notas |
|---|---|---|
| 2 | BT al encender | 0 Off, 1 On |
| 3 | BT auto-mute | 0 Off, 1 −12 dB, 2 Mute |
| 4, 5 | estado BT | `(1,0)` apagado, `(2,0)` emparejando, `(4,2)`/`(4,4)` buscando, `(4,1)` conectado |
| 6 | batería headset raw | 0–8 → `round(raw*100/8)` % |
| 7 | batería base raw | 0–8; `0` = sin batería en la base |
| 8 | nivel transparencia | 0–10 |
| 9 | micro muteado | 0 abierto, 1 muteado (botón físico) |
| 10 | modo ambiente | 0 Off, 1 Transparencia, 2 ANC |
| 11 | brillo LED micro | 1–10 |
| 12 | auto-apagado | 0–6 → Off/1/5/10/15/30/60 min |
| 13 | modo wireless | 0 Speed, 1 Range |
| 14, 15 | enlace headset | `(8,8)` conectado, `(0,1)` reconectando, `(4,1)` apagado |

### `VERSION_INFO` — opcode `0x10`
`bytes[2:]` hasta el primer `0x00`, ASCII, 4 campos de 12 caracteres: DSP, MCU, headset,
Bluetooth. Formato `NNNN.NNN.NNN` sin espacios (verificado 2026-11-30). Con el headset
apagado, los campos de headset y Bluetooth llegan como `0000.000.000`.

### `HEADSET_QUERY` — opcode `0xB7`
byte 2 = batería headset raw, byte 3 = batería base raw, byte 4 `== 8` → headset conectado.
Con el headset apagado llega batería `0` y byte 4 = `1` (verificado 2026-11-30): el aviso
de batería baja tiene que exigir que el headset esté conectado.
El mismo opcode llega como **evento** en COL02 cuando el headset se conecta/desconecta.

## 3. Escrituras (COL01)

| Opcode | Qué | Argumentos | ¿Aparece en un dump? |
|---|---|---|---|
| `0x25` | volumen auriculares | raw 0–56 | ✅ STATE[3] |
| `0x27` | ganancia | 1–2 | ✅ STATE[4] |
| `0x2E` | preset EQ | 0–18 | ✅ STATE[6] |
| `0x31` | banda EQ | `banda (1–10), valor (0–40)` | ✅ STATE[6+banda] |
| `0x37` | volumen micro | 1–10 | ✅ STATE[17] |
| `0x39` | sidetone | 0–3 | ✅ STATE[18] |
| `0x43` | Line Out | 1–2 | ✅ STATE[19] |
| `0x45` | ChatMix | `game, chat` | ✅ STATE[20..21] |
| `0x47` | **Stream Mix** | `main, 0x00, aux, mic` | ✅ STATE[22/24/25] |
| `0x49` | ChatMix on/off (modo Sonar) | 0–1 | — |
| `0x83` | atenuar pantalla | 0–6 (mismos tiempos que auto-apagado) | ❌ solo escritura |
| `0x85` | brillo pantalla | 1–10 | ❌ solo escritura |
| `0x89` | pantalla de inicio | 0 Detallada, 1 Simple | ❌ solo escritura |
| `0x8D` | icono Sonar | 0–1 | — |
| `0xB2` | BT al encender | 0–1 | ✅ SYSTEM[2] |
| `0xB3` | BT auto-mute | 0–2 | ✅ SYSTEM[3] |
| `0xB9` | nivel transparencia | 0–10 | ✅ SYSTEM[8] |
| `0xBD` | modo ambiente | 0–2 | ✅ SYSTEM[10] |
| `0xBF` | brillo LED micro | 1–10 | ✅ SYSTEM[11] |
| `0xC1` | auto-apagado | 0–6 | ✅ SYSTEM[12] |
| `0xC3` | modo wireless | 0–1 | ✅ SYSTEM[13] |

Eventos adicionales que solo se reciben (COL02): `0xB5` estado BT (`byte[2], byte[3]`),
`0xB7` conexión/batería del headset (mismo formato que `HEADSET_QUERY`), `0xBB` micro
muteado (`byte[2]`). El botón de mute es físico y **rebota**: pueden llegar eventos
repetidos o de más (visto el 2026-11-30: `0, 0, 1, 0, 1`). Tratar `byte[2]` como el
estado actual, nunca como un "conmutar". Al recibir `0xC3` (modo wireless) el headset se reconecta: tratar el
enlace como "reconectando". **Verificado el 2026-12-01 (Jose):** al cambiar el modo
wireless desde NovaDeck, solo el headset se desconecta y vuelve en ~1 s (evento `0xB7`
apagado → conectado); la base sigue conectada por USB. Justo tras reconectarse, un
`VERSION_INFO` aún devuelve `0000.000.000` para headset y Bluetooth.

## 4. Reglas que el aparato impone (verificadas en hardware)

1. **Stream Mix es un único comando de 3 faders.** Mandar un solo valor resetea los otros
   dos. Siempre `[0x06, 0x47, main, 0x00, aux, mic]`. Solo guarda **múltiplos de 5**:
   redondear antes de enviar.
2. **Volumen de auriculares: 57 escalones** (raw 0–56). Girando despacio el DAC los
   reporta uno a uno; girando deprisa **se salta escalones** (visto el 2026-11-30:
   32→31→30→28→27…). No suponer pasos de 1 en los eventos.
   La UI debe moverse **en raw**, no en porcentaje (101 % para 57 escalones deja pulsaciones
   muertas). `% = round((56 − raw) * 100 / 56)`.
3. **ChatMix: 12 topes**, valor `int(n * 100 / 12)` →
   `0 8 16 25 33 41 50 58 66 75 83 91 100`. El DAC **descarta** valores intermedios. Es un
   balance: un lado siempre está en 100. Recorrido completo = **25 estados**
   (`(100, chat)` subiendo el chat de 0 a 100, centro `(100,100)`, luego `(game, 100)`
   bajando el game). Una barra arrastrable debe mapear posición → **índice** de esos 25
   estados, nunca a 0–100 y luego ajustar (cuantizar dos veces deja topes inalcanzables).
4. **Ritmo de eventos**: girando deprisa llegan hasta ~10 eventos/s del volumen y ~31/s
   del ChatMix. Cualquier reacción (guardar, aplicar volúmenes) necesita coalescer.
5. **El DAC NO tolera dos controladores a la vez** (lecturas rancias, escrituras que se
   pisan). Un único dueño de los handles en todo el sistema: no abrir otra herramienta
   contra el DAC (p. ej. la app Python, ya retirada) con NovaDeck abierto.
6. **Los eventos COL02 solo llegan en modo Sonar**: activar `0x8D = 1` (icono Sonar) y
   `0x49 = 1` (ChatMix on). Hacerlo **después** de una sincronización completa. Conviene
   reafirmarlo cada ~60 s.
7. **En modo Sonar el DAC anuncia por COL02 todo lo que se cambia en el propio aparato**
   (rueda, botones, menú), incluidos brillo/dim/homescreen.
8. **La rueda de ChatMix no atenúa nada en el DAC**: es solo una señal. La mezcla Game/Chat
   la tiene que hacer la app en Windows. Consecuencia: con la app cerrada la rueda no hace
   nada.
9. **"Solo escritura"** (brillo, dim, homescreen) significa que no aparecen en los dumps:
   al arrancar su valor es desconocido hasta que la app lo escribe o el DAC anuncia uno.
   No pisar valores guardados con "desconocido".
10. **Aplicar una curva de EQ**: mandar las 10 bandas **antes** que el preset. Así un
    perfil CUSTOM conserva su curva y uno con preset con nombre acaba en ese preset.
11. **El STATE dump trae en STATE[7..16] siempre la curva CUSTOM**, sea cual sea el
    preset en uso (STATE[6]). Los presets con nombre no exponen su forma: son solo un
    número. (Afirmado por Jose el 2026-12-01; los fixtures aún no tienen una captura con
    un preset con nombre.)
12. **Escribir la banda 10 (16 kHz) pasa el DAC a FLAT.** Verificado el 2026-12-04
    (Jose, con traza): cada `[0x06, 0x31, 0x0A, v]` cambia la banda y además el DAC
    anuncia `[0x07, 0x2E, 0x00]` y la pantalla pasa a FLAT. Con las bandas 1–9 no pasa,
    ni al cambiar la de 16 kHz desde el menú del DAC. Si el preset sale justo detrás de
    la banda 10, el DAC queda en ese preset (al conectar se ve `[0x07, 0x2E, 0x04]`).
    Por eso, tras escribir la banda 10 se reafirma el preset en uso. Con eso el DAC se
    queda en CUSTOM (verificado por Jose el mismo día); aun así puede llegar algún
    `[0x07, 0x2E, 0x00]` suelto, seguido siempre de `[0x07, 0x2E, 0x04]`.

## 5. Tablas de valores

**Presets EQ** (0–18): 0 FLAT, 1 BASS BOOST, 2 FOCUS, 3 SMILEY, 4 CUSTOM EQ, 5 APEX LEGENDS,
6 BALDUR'S GATE 3, 7 COD MODER WARFARE II, 8 COD WARZONE 2, 9 DESTINY 2, 10 DIABLO IV,
11 FORTNITE, 12 FPS FOOTSTEPS, 13 GTA V, 14 MINECRAFT, 15 OVERWATCH 2,
16 PLAYER UNKNOWN BATTLEGROUND, 17 RAINBOW SIX SIEGE, 18 ROCKET LEAGUE. (Verificado en
la pantalla del DAC el 2026-11-30: los nombres son esos, incluido "MODER".)

**Volúmenes en la pantalla del DAC**: se muestran como barras, sin número. El porcentaje
que enseñe la app es solo nuestro (redondeo entero, .5 hacia arriba); no hay valor del
aparato con el que contrastarlo.

**Bandas EQ**: 31, 62, 125, 250, 500 Hz, 1, 2, 4, 8, 16 kHz.

## 6. Secuencias de conexión y salida (las que usaba la versión Python)

**Conectar**
1. Abrir COL01 y COL02.
2. Sincronizar: `VERSION_INFO` → `STATE_DUMP` → `SYSTEM_DUMP` → `HEADSET_QUERY`.
3. Aplicar el perfil activo (si corresponde).
4. Arrancar la escucha de COL02.
5. Activar modo Sonar: `0x8D = 1`, luego `0x49 = 1`.
6. A partir de aquí el valor de ChatMix del DAC es la fuente de verdad.

Si se cae: cerrar handles y reintentar cada ~2 s. La escucha nunca debe morir por un
reporte mal formado o demasiado corto (validar longitud antes de indexar).

**Salir**
1. Guardar lo pendiente.
2. Restaurar los volúmenes de apps de Windows (ver doc 03).
3. Desactivar modo Sonar: `0x49 = 0`, `0x8D = 0`. **No** centrar el ChatMix.
4. Cerrar handles.

## 7. Cómo verificar un byte nuevo

1. Leer el dump relevante.
2. Cambiar **un** valor a un número distintivo.
3. Releer y ver qué byte se movió.
4. **Restaurar** el valor original.

La pantalla del DAC es la verdad de referencia. Los dumps reales capturados están en
`fixtures/dumps_reales.json` para tests.
