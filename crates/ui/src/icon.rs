//! Iconos de trazo, en una caja de 24×24 como los de la maqueta (SVG `viewBox="0 0 24 24"`).
//!
//! Cada icono es un trazado con un subconjunto de la sintaxis `d` de SVG: `M L H V C S A Z`
//! (mayúscula = absoluto, minúscula = relativo). Dos extensiones propias, para no
//! traducir a mano `<rect>` y `<circle>`:
//! - `R x y ancho alto radio`: rectángulo redondeado.
//! - `O cx cy radio`: círculo.
//!
//! Lógica pura: aquí se interpreta el texto; `gfx` lo convierte en geometría Direct2D.

#![forbid(unsafe_code)]

/// Un icono: trazado y grosor del trazo (en unidades de la caja de 24).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Icon {
    pub d: &'static str,
    pub stroke: f32,
}

/// Tramo de un trazado, en coordenadas absolutas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    Move(f32, f32),
    Line(f32, f32),
    /// Control 1, control 2, destino.
    Cubic([f32; 6]),
    Arc {
        rx: f32,
        ry: f32,
        rotation: f32,
        large: bool,
        /// `true` = sentido horario en pantalla (flag `sweep` de SVG = 1).
        sweep: bool,
        x: f32,
        y: f32,
    },
    Close,
}

/// Error de sintaxis en la posición (byte) indicada.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PathError(pub usize);

struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
}

impl Lexer<'_> {
    fn skip_separators(&mut self) {
        while self
            .s
            .get(self.i)
            .is_some_and(|c| c.is_ascii_whitespace() || *c == b',')
        {
            self.i += 1;
        }
    }

    /// Siguiente letra de comando, si lo que sigue es una letra.
    fn command(&mut self) -> Option<u8> {
        self.skip_separators();
        let c = *self.s.get(self.i)?;
        if c.is_ascii_alphabetic() {
            self.i += 1;
            Some(c)
        } else {
            None
        }
    }

    /// ¿Lo que sigue es un número (repetición implícita del comando)?
    fn at_number(&mut self) -> bool {
        self.skip_separators();
        self.s
            .get(self.i)
            .is_some_and(|c| c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.'))
    }

    /// Número decimal: `-1`, `.5`, `2.3`. Un segundo punto empieza otro número
    /// (`.5.5` = 0,5 y 0,5), igual que en SVG.
    fn number(&mut self) -> Result<f32, PathError> {
        self.skip_separators();
        let start = self.i;
        if matches!(self.s.get(self.i), Some(b'-' | b'+')) {
            self.i += 1;
        }
        let mut digits = 0;
        let mut dot = false;
        while let Some(&c) = self.s.get(self.i) {
            if c.is_ascii_digit() {
                digits += 1;
            } else if c == b'.' && !dot {
                dot = true;
            } else {
                break;
            }
            self.i += 1;
        }
        if digits == 0 {
            return Err(PathError(start));
        }
        std::str::from_utf8(&self.s[start..self.i])
            .ok()
            .and_then(|t| t.parse().ok())
            .ok_or(PathError(start))
    }

    /// Flag de arco: `0` o `1`.
    fn flag(&mut self) -> Result<bool, PathError> {
        self.skip_separators();
        let v = match self.s.get(self.i) {
            Some(b'0') => false,
            Some(b'1') => true,
            _ => return Err(PathError(self.i)),
        };
        self.i += 1;
        Ok(v)
    }
}

/// Interpreta un trazado.
pub fn parse(d: &str) -> Result<Vec<Seg>, PathError> {
    let mut lx = Lexer {
        s: d.as_bytes(),
        i: 0,
    };
    let mut out = Vec::new();
    let (mut cx, mut cy) = (0.0f32, 0.0f32); // punto actual
    let (mut sx, mut sy) = (0.0f32, 0.0f32); // inicio del subtrazado
    let mut last_ctrl: Option<(f32, f32)> = None; // segundo control de la última curva

    while let Some(cmd) = lx.command() {
        let rel = cmd.is_ascii_lowercase();
        let mut first = true;
        loop {
            if !first && !lx.at_number() {
                break;
            }
            // Coordenadas relativas al punto actual de cada repetición.
            let (ox, oy) = if rel { (cx, cy) } else { (0.0, 0.0) };
            let mut ctrl = None;
            match cmd.to_ascii_uppercase() {
                b'M' => {
                    let (x, y) = (lx.number()? + ox, lx.number()? + oy);
                    // Pares extra tras M son líneas.
                    out.push(if first {
                        Seg::Move(x, y)
                    } else {
                        Seg::Line(x, y)
                    });
                    if first {
                        (sx, sy) = (x, y);
                    }
                    (cx, cy) = (x, y);
                }
                b'L' => {
                    let (x, y) = (lx.number()? + ox, lx.number()? + oy);
                    out.push(Seg::Line(x, y));
                    (cx, cy) = (x, y);
                }
                b'H' => {
                    cx = lx.number()? + ox;
                    out.push(Seg::Line(cx, cy));
                }
                b'V' => {
                    cy = lx.number()? + oy;
                    out.push(Seg::Line(cx, cy));
                }
                b'C' => {
                    let mut p = [0.0; 6];
                    for (k, v) in p.iter_mut().enumerate() {
                        *v = lx.number()? + if k % 2 == 0 { ox } else { oy };
                    }
                    out.push(Seg::Cubic(p));
                    ctrl = Some((p[2], p[3]));
                    (cx, cy) = (p[4], p[5]);
                }
                b'S' => {
                    // Primer control = reflejo del último control de la curva anterior.
                    let (x1, y1) =
                        last_ctrl.map_or((cx, cy), |(px, py)| (2.0 * cx - px, 2.0 * cy - py));
                    let (x2, y2) = (lx.number()? + ox, lx.number()? + oy);
                    let (x, y) = (lx.number()? + ox, lx.number()? + oy);
                    out.push(Seg::Cubic([x1, y1, x2, y2, x, y]));
                    ctrl = Some((x2, y2));
                    (cx, cy) = (x, y);
                }
                b'A' => {
                    let rx = lx.number()?;
                    let ry = lx.number()?;
                    let rotation = lx.number()?;
                    let large = lx.flag()?;
                    let sweep = lx.flag()?;
                    let (x, y) = (lx.number()? + ox, lx.number()? + oy);
                    out.push(Seg::Arc {
                        rx,
                        ry,
                        rotation,
                        large,
                        sweep,
                        x,
                        y,
                    });
                    (cx, cy) = (x, y);
                }
                b'Z' => {
                    out.push(Seg::Close);
                    (cx, cy) = (sx, sy);
                    last_ctrl = None;
                    break; // Z no lleva números
                }
                b'R' => {
                    let (x, y) = (lx.number()? + ox, lx.number()? + oy);
                    let (w, h, r) = (lx.number()?, lx.number()?, lx.number()?);
                    rounded_rect(&mut out, x, y, w, h, r);
                    (cx, cy) = (x, y);
                    (sx, sy) = (cx, cy);
                }
                b'O' => {
                    let (x, y) = (lx.number()? + ox, lx.number()? + oy);
                    let r = lx.number()?;
                    circle(&mut out, x, y, r);
                    (cx, cy) = (x + r, y);
                    (sx, sy) = (cx, cy);
                }
                _ => return Err(PathError(lx.i - 1)),
            }
            last_ctrl = ctrl;
            first = false;
        }
    }
    lx.skip_separators();
    if lx.i < lx.s.len() {
        return Err(PathError(lx.i));
    }
    Ok(out)
}

fn rounded_rect(out: &mut Vec<Seg>, x: f32, y: f32, w: f32, h: f32, r: f32) {
    let r = r.min(w / 2.0).min(h / 2.0);
    let corner = |x, y| Seg::Arc {
        rx: r,
        ry: r,
        rotation: 0.0,
        large: false,
        sweep: true,
        x,
        y,
    };
    out.extend([
        Seg::Move(x + r, y),
        Seg::Line(x + w - r, y),
        corner(x + w, y + r),
        Seg::Line(x + w, y + h - r),
        corner(x + w - r, y + h),
        Seg::Line(x + r, y + h),
        corner(x, y + h - r),
        Seg::Line(x, y + r),
        corner(x + r, y),
        Seg::Close,
    ]);
}

fn circle(out: &mut Vec<Seg>, cx: f32, cy: f32, r: f32) {
    let half = |x| Seg::Arc {
        rx: r,
        ry: r,
        rotation: 0.0,
        large: false,
        sweep: true,
        x,
        y: cy,
    };
    out.extend([
        Seg::Move(cx + r, cy),
        half(cx - r),
        half(cx + r),
        Seg::Close,
    ]);
}

// Iconos de la maqueta B (trazos de 24×24).

pub const MIX: Icon = Icon {
    d: "M6 4v16M12 4v16M18 4v16M4 15h4M10 8h4M16 12h4",
    stroke: 1.9,
};
pub const EQUALIZER: Icon = Icon {
    d: "M3 14c2-6 4-6 6 0s4 6 6 0 4-6 6 0",
    stroke: 1.8,
};
pub const HEADPHONES: Icon = Icon {
    d: "M4 15v-3a8 8 0 0 1 16 0v3R3 14 4 6 1.5R17 14 4 6 1.5",
    stroke: 1.8,
};
/// Auriculares tachados: sin conexión.
pub const HEADPHONES_OFF: Icon = Icon {
    d: "M4 15v-3a8 8 0 0 1 16 0v3R3 14 4 6 1.5R17 14 4 6 1.5M3 3L21 21",
    stroke: 1.8,
};
/// Almohadillas del icono de auriculares (x, y, ancho, alto, radio en la caja de 24),
/// para rellenarlas cuando están conectados.
pub const HEADPHONE_CUPS: [(f32, f32, f32, f32, f32); 2] =
    [(3.0, 14.0, 4.0, 6.0, 1.5), (17.0, 14.0, 4.0, 6.0, 1.5)];
pub const APPS: Icon = Icon {
    d: "R4 4 6 6 2R14 4 6 6 2R4 14 6 6 2R14 14 6 6 2",
    stroke: 1.8,
};
pub const PROFILES: Icon = Icon {
    d: "M12 3l9 5-9 5-9-5 9-5zM3 13l9 5 9-5",
    stroke: 1.8,
};
pub const SETTINGS: Icon = Icon {
    d: "O12 12 3M12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M4.9 19.1L7 17M17 7l2.1-2.1",
    stroke: 1.8,
};
pub const SPEAKER: Icon = Icon {
    d: "M4 9h4l5-4v14l-5-4H4zM16.5 8.5a5 5 0 0 1 0 7M19 6a8.5 8.5 0 0 1 0 12",
    stroke: 1.8,
};
/// Altavoz pequeño del botón de silencio.
pub const SPEAKER_BODY: Icon = Icon {
    d: "M4 9h4l5-4v14l-5-4H4z",
    stroke: 2.0,
};
pub const SPEAKER_OFF: Icon = Icon {
    d: "M4 9h4l5-4v14l-5-4H4zM16 9l5 6M21 9l-5 6",
    stroke: 2.0,
};
pub const GAMEPAD: Icon = Icon {
    d: "M7 8h10a4 4 0 0 1 3.9 4.8l-.8 3.6a2.3 2.3 0 0 1-3.9 1.1L14 15h-4l-2.2 2.5a2.3 2.3 0 0 1-3.9-1.1l-.8-3.6A4 4 0 0 1 7 8zM8 11v3M6.5 12.5h3",
    stroke: 1.8,
};
pub const CHAT: Icon = Icon {
    d: "M5 5h14a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1H10l-5 4v-4H5a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1z",
    stroke: 1.8,
};
pub const MUSIC: Icon = Icon {
    d: "M9 17V6l10-2v11O7 17 2.2O17 15 2.2",
    stroke: 1.8,
};
pub const PLUG: Icon = Icon {
    d: "M9 3v5M15 3v5M7 8h10v3a5 5 0 0 1-10 0V8zM12 16v5",
    stroke: 1.8,
};
pub const MIC: Icon = Icon {
    d: "R9 3 6 11 3M5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21",
    stroke: 1.9,
};

/// Todos, para los tests.
pub const ALL: [Icon; 15] = [
    MIX,
    EQUALIZER,
    HEADPHONES,
    HEADPHONES_OFF,
    APPS,
    PROFILES,
    SETTINGS,
    SPEAKER,
    SPEAKER_BODY,
    SPEAKER_OFF,
    GAMEPAD,
    CHAT,
    MUSIC,
    PLUG,
    MIC,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn todos_los_iconos_se_interpretan_y_caben_en_la_caja() {
        for icon in ALL {
            let segs = parse(icon.d).unwrap_or_else(|e| panic!("{}: {e:?}", icon.d));
            assert!(matches!(segs[0], Seg::Move(..)), "{}", icon.d);
            for s in segs {
                let (x, y) = match s {
                    Seg::Move(x, y) | Seg::Line(x, y) => (x, y),
                    Seg::Cubic(p) => (p[4], p[5]),
                    Seg::Arc { x, y, .. } => (x, y),
                    Seg::Close => continue,
                };
                assert!(
                    (0.0..=24.0).contains(&x) && (0.0..=24.0).contains(&y),
                    "{}: {x},{y}",
                    icon.d
                );
            }
        }
    }

    #[test]
    fn relativos_y_repeticiones_implicitas() {
        assert_eq!(
            parse("M6 4v16h2l1-1-1-1z").unwrap(),
            [
                Seg::Move(6.0, 4.0),
                Seg::Line(6.0, 20.0),
                Seg::Line(8.0, 20.0),
                Seg::Line(9.0, 19.0),
                Seg::Line(8.0, 18.0),
                Seg::Close,
            ]
        );
        // Tras Z, lo relativo parte del inicio del subtrazado.
        assert_eq!(parse("M1 1l2 0zl0 2").unwrap()[3], Seg::Line(1.0, 3.0));
    }

    #[test]
    fn numeros_pegados_como_en_svg() {
        // "-.5" y ".5.5": signos y puntos separan números.
        assert_eq!(
            parse("M1 1l-.5 3.5L.5.5").unwrap(),
            [
                Seg::Move(1.0, 1.0),
                Seg::Line(0.5, 4.5),
                Seg::Line(0.5, 0.5)
            ]
        );
    }

    #[test]
    fn curva_suave_refleja_el_control() {
        let s = parse("M3 14c2-6 4-6 6 0s4 6 6 0").unwrap();
        assert_eq!(s[1], Seg::Cubic([5.0, 8.0, 7.0, 8.0, 9.0, 14.0]));
        assert_eq!(s[2], Seg::Cubic([11.0, 20.0, 13.0, 20.0, 15.0, 14.0]));
    }

    #[test]
    fn arco_y_extensiones() {
        let s = parse("M4 12a8 8 0 0 1 16 0").unwrap();
        assert_eq!(
            s[1],
            Seg::Arc {
                rx: 8.0,
                ry: 8.0,
                rotation: 0.0,
                large: false,
                sweep: true,
                x: 20.0,
                y: 12.0
            }
        );
        assert_eq!(parse("R4 4 6 6 2").unwrap().len(), 10);
        assert_eq!(parse("O12 12 3").unwrap().len(), 4);
    }

    #[test]
    fn errores_sin_panico() {
        assert!(parse("M1").is_err());
        assert!(parse("Q1 2 3 4").is_err());
        assert!(parse("M1 1 x").is_err());
        assert!(parse("M1 1a1 1 0 2 1 3 3").is_err()); // flag inválido
        assert_eq!(parse("").unwrap(), []);
    }
}
