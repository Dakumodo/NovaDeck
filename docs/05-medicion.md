# 05 — Medición: ¿cuánto mejoró con Rust?

El proyecto es un experimento; esto es cómo se responde la pregunta con números.

## Qué medir

Misma máquina, mismo perfil, misma lista de apps abiertas. Medir la **v0.1.0-alpha Python**
(`nova_control.exe`) y la versión Rust.

| Métrica | Cómo | Python |
|---|---|---|
| Tamaño del ejecutable | Propiedades del `.exe` | ~23 MB (onefile PyInstaller) |
| RAM en reposo, solo bandeja | *Private Bytes* en Process Explorer tras 5 min | medir |
| RAM con la ventana abierta | ídem con la ventana visible (Python: TUI) | medir |
| CPU en reposo | media de 5 min (`typeperf` o Process Explorer) | medir |
| CPU girando la rueda ChatMix | media de 10 s de giro continuo | medir |
| Tiempo de arranque | lanzar → icono en bandeja → DAC sincronizado (log con marcas de tiempo) | medir |
| Latencia slider → paquete HID | marca de tiempo en el evento de UI y al escribir el paquete | medir |

Nota: el proceso Python puede ser más de uno (bandeja + TUI). Sumar todos los procesos
`nova_control.exe`.

## Cómo registrar

Guardar resultados en `docs/benchmarks.md` con fecha, versión y condiciones. Medir al
menos tres veces y anotar la mediana.

Comando útil para CPU/RAM de un proceso cada segundo durante 5 min:

```powershell
typeperf "\Process(nova*)\% Processor Time" "\Process(nova*)\Private Bytes" -si 1 -sc 300 -o medicion.csv
```

## Criterio de éxito

- Paridad de funciones (checklist en doc 01).
- Mejor en **todas** las métricas de recursos que la versión Python.
- Cero valores fuera de las escaleras del DAC. (Los chasquidos ya no son criterio: sin
  rampas por decisión D14.)
