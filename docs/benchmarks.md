# Mediciones

Formato del doc 05. Windows 11 LTSC 2024, compilación `--release`. Las cifras de memoria
son de una sola toma tras 2–6 s de arranque, salvo que se diga otra cosa. Aún **no**
cumplen la regla de 3 tomas y la mediana: son orientativas hasta la medición formal
contra la versión Python.

## 2026-11-30 — Interfaz Win32 + Direct2D

| Qué | Exe | Memoria privada | Working set | Hilos | Notas |
|---|---|---|---|---|---|
| Prototipo etapa 0, dibujo por GPU | 159 KB | 54,5 MB | 43,8 MB | 13 | Carga 6 DLL del driver NVIDIA |
| Prototipo etapa 0, dibujo por software (WARP) | 159 KB | 9,3 MB | 22,8 MB | 12 | Se elige software por defecto (`NOVADECK_GPU=1` para GPU) |
| Demo de Mezcla (sin DAC ni audio) | — | 18,5–22 MB | ~32 MB | 13–15 | Rango de 6 tomas; ruido de ±2 MB |
| **App completa, etapa 1a** (ventana + DAC + audio) | 879 KB | 24,5 MB | 37,1 MB | 22 | DAC conectado, 2 apps sonando |
| **App de bandeja, etapa 1b** (ventana + panel + bandeja) | 977 KB | 30,7 MB | 41,4 MB | 20 | Tras abrir el panel una vez (segundo render target y su caché de texto); 5 apps sonando |
| **Etapa 1c, asignar apps** (arrastrar, flechas, "…", "+") | 916 KB | 23,8 MB | 37,9 MB | 20 | Ventana abierta 5 s, sin abrir el panel; 3 apps sonando; headset apagado. Nueva dependencia: ninguna (feature `Win32_UI_Controls_Dialogs`) |
| **Etapa 2a, armazón + Auriculares** | 998 KB | 24,4 MB | 39,5 MB | 23 | Sección Auriculares abierta tras unos segundos; headset apagado. Hilos +3 sobre 1c: lista de apps, `--salir` y relecturas. Sin dependencias nuevas (features `Win32_Security`, `Win32_System_Threading`, `Win32_Graphics_Dwm`) |
| **Etapa 2b, Ecualizador** | 1029 KB | 20,9–24,7 MB | 35–36 MB | 22–23 | Arranque con la sección Auriculares guardada; 2 tomas alternadas con `main` (20,7–23,5 MB): sin diferencia fuera del ruido. Sin dependencias ni features nuevas |
| Demo de Mezcla **maximizada** en 1440p al 100 % (zoom ×2) | — | 52,7 MB | — | — | Casi todo es la superficie de dibujo por software: 2576×1408 px × 4 B ≈ 14,5 MB por búfer |

### De dónde sale la memoria de la pantalla Mezcla

Experimento (6 tomas, desactivando partes del dibujo):

- Sin texto: ~10,7 MB. **El texto explica ~10 MB**: es la caché de glifos de
  DirectWrite/WARP, que crece con cada combinación de tamaño y grosor (la pantalla usa
  11 estilos; el prototipo, 5).
- Sin iconos: ~1–2 MB menos (geometrías y su rasterizado).
- Cambiar Segoe UI Variable por Segoe UI clásica, o ClearType por escala de grises: sin
  diferencia apreciable (dentro del ruido).

Si hiciera falta bajar: reducir estilos de texto (p. ej. unificar 11/12/13 px).
