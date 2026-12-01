//! Icono de NovaDeck generado en código (bandeja, barra de tareas, ventana): cuadrado
//! redondeado del color de acento con los tres sliders del icono "Mezcla" en oscuro.
//! Sin archivo `.ico` ni compilador de recursos. Lógica pura.

#![forbid(unsafe_code)]

use crate::theme::{ACCENT, ON_ACCENT};

/// Sliders del icono "Mezcla" en la caja de 24: líneas verticales y sus mandos.
const SEGMENTS: [((f32, f32), (f32, f32)); 6] = [
    ((6.0, 4.0), (6.0, 20.0)),
    ((12.0, 4.0), (12.0, 20.0)),
    ((18.0, 4.0), (18.0, 20.0)),
    ((4.0, 15.0), (8.0, 15.0)),
    ((10.0, 8.0), (14.0, 8.0)),
    ((16.0, 12.0), (20.0, 12.0)),
];
/// Grosor del trazo (caja de 24) y escala de los sliders dentro del cuadrado.
const STROKE: f32 = 2.4;
const INNER: f32 = 0.72;

fn dist_to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    };
    let (cx, cy) = (a.0 + t * dx, a.1 + t * dy);
    ((p.0 - cx).powi(2) + (p.1 - cy).powi(2)).sqrt()
}

/// ¿Dentro del cuadrado redondeado de lado 24 y radio 6?
fn in_square(x: f32, y: f32) -> bool {
    let r = 6.0;
    let qx = (x - 12.0).abs() - (12.0 - r);
    let qy = (y - 12.0).abs() - (12.0 - r);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) <= r
}

fn on_stroke(x: f32, y: f32) -> bool {
    // Los sliders ocupan el centro del cuadrado (escala INNER).
    let p = ((x - 12.0) / INNER + 12.0, (y - 12.0) / INNER + 12.0);
    SEGMENTS
        .iter()
        .any(|&(a, b)| dist_to_segment(p, a, b) <= STROKE / 2.0)
}

/// Píxeles de `size`×`size`: BGRA con alfa **sin** premultiplicar (lo que espera un
/// HICON), filas de arriba abajo.
pub fn pixels(size: u32) -> Vec<u8> {
    const SS: u32 = 4; // muestras por lado y píxel
    let scale = 24.0 / size as f32;
    let ch = |c: u32, shift: u32| ((c >> shift) & 0xFF) as f32;
    let (bg, fg) = (ACCENT.rgb, ON_ACCENT.rgb);
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let (mut inside, mut dark) = (0u32, 0u32);
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = (px as f32 + (sx as f32 + 0.5) / SS as f32) * scale;
                    let y = (py as f32 + (sy as f32 + 0.5) / SS as f32) * scale;
                    if in_square(x, y) {
                        inside += 1;
                        dark += u32::from(on_stroke(x, y));
                    }
                }
            }
            if inside == 0 {
                out.extend([0, 0, 0, 0]);
                continue;
            }
            let t = dark as f32 / inside as f32; // mezcla acento → oscuro
            let mix = |shift| (ch(bg, shift) * (1.0 - t) + ch(fg, shift) * t).round() as u8;
            let alpha = (inside * 255 / (SS * SS)) as u8;
            out.extend([mix(0), mix(8), mix(16), alpha]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(px: &[u8], size: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * size + x) * 4) as usize;
        [px[i], px[i + 1], px[i + 2], px[i + 3]]
    }

    #[test]
    fn esquinas_transparentes_y_cuerpo_opaco() {
        for size in [16, 20, 24, 32, 48, 64] {
            let px = pixels(size);
            assert_eq!(px.len(), (size * size * 4) as usize);
            assert_eq!(at(&px, size, 0, 0)[3], 0, "{size}");
            assert_eq!(at(&px, size, size - 1, size - 1)[3], 0, "{size}");
            // Entre el primer y el segundo slider: color de acento, opaco.
            let p = at(&px, size, size * 41 / 100, size * 46 / 100);
            assert_eq!(p[3], 255, "{size}");
            assert_eq!([p[2], p[1], p[0]], [0x46, 0xD9, 0xB5], "{size}");
        }
    }

    #[test]
    fn los_sliders_se_ven_oscuros() {
        let size = 64;
        let px = pixels(size);
        // Centro: el slider del medio.
        let p = at(&px, size, size / 2, size / 2);
        assert_eq!([p[2], p[1], p[0], p[3]], [0x0B, 0x0D, 0x10, 255]);
    }
}
