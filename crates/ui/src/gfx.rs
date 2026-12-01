//! Dibujo con Direct2D (formas, iconos) y DirectWrite (texto). Todo en DIPs: el render
//! target recibe el DPI de la ventana y escala solo.
//!
//! Único sitio, junto con `win`, con `unsafe`: llamadas COM documentadas sobre objetos
//! que crea la propia API.

#![allow(unsafe_code)]

use std::cell::RefCell;
use std::sync::Arc;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_F, D2D_SIZE_U, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F,
    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_CAP_STYLE_ROUND,
    D2D1_DASH_STYLE_SOLID, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_LINE_JOIN_ROUND, D2D1_PRESENT_OPTIONS_NONE,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
    D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE, D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget,
    ID2D1PathGeometry, ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, ID2D1Bitmap,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_MEDIUM,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::core::{HSTRING, Result};
use windows_numerics::{Matrix3x2, Vector2};

use crate::geom::{Pixels, Rect};
use crate::icon::{self, Icon, Seg};
use crate::theme::Color;

/// Estilos de texto del diseño.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Font {
    /// 22 px seminegrita: título de sección.
    Title,
    /// 16 px negrita: nombre de la app en la barra lateral.
    Brand,
    /// 14 px normal: entradas de la barra lateral.
    Nav,
    /// 14 px seminegrita: entrada activa, títulos de tarjeta.
    NavActive,
    /// 13 px normal.
    Body,
    /// 13 px seminegrita: nombres de canal, botones.
    Label,
    /// 12 px normal: notas.
    Small,
    /// 12 px seminegrita: botones pequeños, etiquetas.
    SmallBold,
    /// 11 px seminegrita: iniciales de apps, insignias.
    Tiny,
    /// 30 px seminegrita: cifras grandes.
    Number,
    /// 15 px media: unidad junto a una cifra grande.
    Unit,
}

const FONTS: [(Font, f32, DWRITE_FONT_WEIGHT); 11] = [
    (Font::Title, 22.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
    (Font::Brand, 16.0, DWRITE_FONT_WEIGHT_BOLD),
    (Font::Nav, 14.0, DWRITE_FONT_WEIGHT_NORMAL),
    (Font::NavActive, 14.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
    (Font::Body, 13.0, DWRITE_FONT_WEIGHT_NORMAL),
    (Font::Label, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
    (Font::Small, 12.0, DWRITE_FONT_WEIGHT_NORMAL),
    (Font::SmallBold, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
    (Font::Tiny, 11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
    (Font::Number, 30.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
    (Font::Unit, 15.0, DWRITE_FONT_WEIGHT_MEDIUM),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

fn d2d_color(c: Color) -> D2D1_COLOR_F {
    let ch = |shift: u32| ((c.rgb >> shift) & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F {
        r: ch(16),
        g: ch(8),
        b: ch(0),
        a: c.alpha,
    }
}

fn d2d_rect(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.x,
        top: r.y,
        right: r.right(),
        bottom: r.bottom(),
    }
}

fn pt(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

/// Recursos que no dependen del dispositivo gráfico: duran toda la vida de la ventana.
struct Shared {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    formats: Vec<(Font, IDWriteTextFormat)>,
    /// Trazo de iconos: extremos y uniones redondeados, como en la maqueta.
    round: ID2D1StrokeStyle,
    /// Geometría de cada icono ya construido (clave: dirección de su texto estático).
    icons: RefCell<Vec<(usize, ID2D1PathGeometry)>>,
}

/// Fábricas y recursos de dibujo de una ventana.
pub(crate) struct Gfx {
    shared: Shared,
    target: Option<Target>,
}

struct Target {
    rt: ID2D1HwndRenderTarget,
    brush: ID2D1SolidColorBrush,
    /// Imágenes ya subidas a este target (dependen del dispositivo: se pierden con él).
    /// Se guarda el `Arc` para que la dirección usada como clave siga siendo suya.
    bitmaps: RefCell<Vec<(Arc<Pixels>, ID2D1Bitmap)>>,
}

/// Más imágenes que esto en caché = se vacía (apps que ya no suenan).
const MAX_BITMAPS: usize = 64;

impl Gfx {
    pub fn new() -> Result<Self> {
        // SAFETY: creación estándar de fábricas y recursos; sin punteros propios.
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let family = HSTRING::from("Segoe UI Variable Text");
            let locale = HSTRING::from("es-es");
            let mut formats = Vec::new();
            for (font, size, weight) in FONTS {
                let f = dwrite.CreateTextFormat(
                    &family,
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    &locale,
                )?;
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                // Siempre una línea: lo que no cabe termina en "…" en vez de partirse en
                // una segunda línea que el recorte esconde.
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                let ellipsis = dwrite.CreateEllipsisTrimmingSign(&f)?;
                f.SetTrimming(
                    &DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        delimiter: 0,
                        delimiterCount: 0,
                    },
                    &ellipsis,
                )?;
                formats.push((font, f));
            }
            let round = d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 10.0,
                    dashStyle: D2D1_DASH_STYLE_SOLID,
                    dashOffset: 0.0,
                },
                None,
            )?;
            Ok(Self {
                shared: Shared {
                    d2d,
                    dwrite,
                    formats,
                    round,
                    icons: RefCell::new(Vec::new()),
                },
                target: None,
            })
        }
    }

    /// Tamaño del área de cliente en píxeles físicos.
    pub fn resize(&mut self, width: u32, height: u32) {
        if let Some(t) = &self.target {
            // SAFETY: render target válido.
            let _ = unsafe { t.rt.Resize(&D2D_SIZE_U { width, height }) };
        }
    }

    /// DPI de dibujo: el del monitor por el zoom de la vista.
    pub fn set_dpi(&mut self, dpi: f32) {
        if let Some(t) = &self.target {
            // SAFETY: render target válido.
            unsafe { t.rt.SetDpi(dpi, dpi) };
        }
    }

    /// Dibuja un fotograma. Si el dispositivo gráfico se perdió, el target se recrea en
    /// el siguiente.
    pub fn draw(
        &mut self,
        hwnd: HWND,
        size: (u32, u32),
        dpi: f32,
        paint: impl FnOnce(&Canvas<'_>),
    ) -> Result<()> {
        if self.target.is_none() {
            self.target = Some(self.create_target(hwnd, size, dpi)?);
        }
        let Some(t) = &self.target else {
            return Ok(());
        };
        let canvas = Canvas {
            rt: &t.rt,
            brush: &t.brush,
            bitmaps: &t.bitmaps,
            shared: &self.shared,
        };
        // SAFETY: render target válido; BeginDraw/EndDraw emparejados.
        let result = unsafe {
            t.rt.BeginDraw();
            paint(&canvas);
            t.rt.EndDraw(None, None)
        };
        if result.is_err() {
            // D2DERR_RECREATE_TARGET u otro: se recrea en el próximo fotograma.
            self.target = None;
        }
        Ok(())
    }

    fn create_target(&self, hwnd: HWND, (width, height): (u32, u32), dpi: f32) -> Result<Target> {
        // SAFETY: `hwnd` es la ventana viva que llama; estructuras locales.
        unsafe {
            // Por defecto, dibujo por software: la GPU carga su driver (decenas de MB de RAM)
            // y esta interfaz casi siempre está quieta. `NOVADECK_GPU=1` usa la GPU.
            let gpu = std::env::var_os("NOVADECK_GPU").is_some_and(|v| v == "1");
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: if gpu {
                    D2D1_RENDER_TARGET_TYPE_DEFAULT
                } else {
                    D2D1_RENDER_TARGET_TYPE_SOFTWARE
                },
                ..Default::default()
            };
            let rt = self.shared.d2d.CreateHwndRenderTarget(
                &props,
                &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                    hwnd,
                    pixelSize: D2D_SIZE_U { width, height },
                    presentOptions: D2D1_PRESENT_OPTIONS_NONE,
                },
            )?;
            rt.SetDpi(dpi, dpi);
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE);
            let brush = rt.CreateSolidColorBrush(&d2d_color(crate::theme::TEXT), None)?;
            Ok(Target {
                rt,
                brush,
                bitmaps: RefCell::new(Vec::new()),
            })
        }
    }
}

impl Shared {
    fn format(&self, font: Font) -> Option<&IDWriteTextFormat> {
        self.formats
            .iter()
            .find(|(f, _)| *f == font)
            .map(|(_, f)| f)
    }

    /// Geometría del icono, construida la primera vez y reutilizada después.
    fn icon(&self, icon: &Icon) -> Option<ID2D1PathGeometry> {
        let key = icon.d.as_ptr() as usize;
        if let Some((_, g)) = self.icons.borrow().iter().find(|(k, _)| *k == key) {
            return Some(g.clone());
        }
        let g = self.build(icon).ok()?;
        self.icons.borrow_mut().push((key, g.clone()));
        Some(g)
    }

    fn build(&self, icon: &Icon) -> Result<ID2D1PathGeometry> {
        let segs = icon::parse(icon.d).unwrap_or_default();
        // SAFETY: geometría y sumidero recién creados; estructuras locales.
        unsafe {
            let g = self.d2d.CreatePathGeometry()?;
            let sink = g.Open()?;
            let mut open = false;
            let (mut start, mut cur) = ((0.0, 0.0), (0.0, 0.0));
            for s in segs {
                // Un tramo tras Z sin M empieza figura en el punto actual (como SVG).
                if !open && !matches!(s, Seg::Move(..) | Seg::Close) {
                    sink.BeginFigure(pt(cur.0, cur.1), D2D1_FIGURE_BEGIN_HOLLOW);
                    open = true;
                    start = cur;
                }
                match s {
                    Seg::Move(x, y) => {
                        if open {
                            sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        }
                        sink.BeginFigure(pt(x, y), D2D1_FIGURE_BEGIN_HOLLOW);
                        open = true;
                        start = (x, y);
                        cur = start;
                    }
                    Seg::Line(x, y) => {
                        sink.AddLine(pt(x, y));
                        cur = (x, y);
                    }
                    Seg::Cubic(p) => {
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: pt(p[0], p[1]),
                            point2: pt(p[2], p[3]),
                            point3: pt(p[4], p[5]),
                        });
                        cur = (p[4], p[5]);
                    }
                    Seg::Arc {
                        rx,
                        ry,
                        rotation,
                        large,
                        sweep,
                        x,
                        y,
                    } => {
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: pt(x, y),
                            size: D2D_SIZE_F {
                                width: rx,
                                height: ry,
                            },
                            rotationAngle: rotation,
                            sweepDirection: if sweep {
                                D2D1_SWEEP_DIRECTION_CLOCKWISE
                            } else {
                                D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
                            },
                            arcSize: if large {
                                D2D1_ARC_SIZE_LARGE
                            } else {
                                D2D1_ARC_SIZE_SMALL
                            },
                        });
                        cur = (x, y);
                    }
                    Seg::Close => {
                        if open {
                            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                            open = false;
                        }
                        cur = start;
                    }
                }
            }
            if open {
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
            }
            sink.Close()?;
            Ok(g)
        }
    }
}

/// Superficie de dibujo de un fotograma, en DIPs.
pub struct Canvas<'a> {
    rt: &'a ID2D1HwndRenderTarget,
    brush: &'a ID2D1SolidColorBrush,
    bitmaps: &'a RefCell<Vec<(Arc<Pixels>, ID2D1Bitmap)>>,
    shared: &'a Shared,
}

impl Canvas<'_> {
    fn use_color(&self, c: Color) {
        // SAFETY: pincel válido durante el fotograma.
        unsafe { self.brush.SetColor(&d2d_color(c)) };
    }

    pub fn clear(&self, c: Color) {
        // SAFETY: dentro de BeginDraw/EndDraw.
        unsafe { self.rt.Clear(Some(&d2d_color(c))) };
    }

    /// Rectángulo relleno con esquinas redondeadas (`radius` = mitad del lado: cápsula
    /// o círculo).
    pub fn fill(&self, r: Rect, radius: f32, c: Color) {
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        self.use_color(c);
        let rr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(r),
            radiusX: radius,
            radiusY: radius,
        };
        // SAFETY: dentro de BeginDraw/EndDraw.
        unsafe { self.rt.FillRoundedRectangle(&rr, self.brush) };
    }

    /// Contorno con esquinas redondeadas, de `width` DIPs, centrado en el borde de `r`.
    pub fn stroke(&self, r: Rect, radius: f32, width: f32, c: Color) {
        self.use_color(c);
        let rr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(r),
            radiusX: radius,
            radiusY: radius,
        };
        // SAFETY: dentro de BeginDraw/EndDraw.
        unsafe { self.rt.DrawRoundedRectangle(&rr, self.brush, width, None) };
    }

    /// Geometría de tramos rectos por `pts` (cerrada y rellenable si `closed`).
    fn path(&self, pts: &[(f32, f32)], closed: bool) -> Option<ID2D1PathGeometry> {
        let (&(x0, y0), rest) = pts.split_first()?;
        // SAFETY: geometría y sumidero recién creados; los puntos son locales.
        unsafe {
            let g = self.shared.d2d.CreatePathGeometry().ok()?;
            let sink = g.Open().ok()?;
            let begin = if closed {
                D2D1_FIGURE_BEGIN_FILLED
            } else {
                D2D1_FIGURE_BEGIN_HOLLOW
            };
            sink.BeginFigure(pt(x0, y0), begin);
            for &(x, y) in rest {
                sink.AddLine(pt(x, y));
            }
            sink.EndFigure(if closed {
                D2D1_FIGURE_END_CLOSED
            } else {
                D2D1_FIGURE_END_OPEN
            });
            sink.Close().ok()?;
            Some(g)
        }
    }

    /// Línea quebrada por `pts`, de `width` DIPs, con uniones redondeadas.
    pub fn polyline(&self, pts: &[(f32, f32)], width: f32, c: Color) {
        if pts.len() < 2 {
            return;
        }
        let Some(g) = self.path(pts, false) else {
            return;
        };
        self.use_color(c);
        // SAFETY: dentro de BeginDraw/EndDraw.
        unsafe {
            self.rt
                .DrawGeometry(&g, self.brush, width, &self.shared.round)
        };
    }

    /// Polígono relleno con vértices `pts`.
    pub fn fill_polygon(&self, pts: &[(f32, f32)], c: Color) {
        if pts.len() < 3 {
            return;
        }
        let Some(g) = self.path(pts, true) else {
            return;
        };
        self.use_color(c);
        // SAFETY: dentro de BeginDraw/EndDraw.
        unsafe { self.rt.FillGeometry(&g, self.brush, None) };
    }

    /// Icono de trazo escalado a `r` (cuadrado: la caja de 24 ocupa el lado menor).
    pub fn icon(&self, icon: &Icon, r: Rect, c: Color) {
        let Some(g) = self.shared.icon(icon) else {
            return;
        };
        let side = r.w.min(r.h);
        let scale = side / 24.0;
        let (x, y) = (r.center_x() - side / 2.0, r.center_y() - side / 2.0);
        self.use_color(c);
        // SAFETY: dentro de BeginDraw/EndDraw; la transformación se restaura al acabar.
        unsafe {
            self.rt.SetTransform(&Matrix3x2 {
                M11: scale,
                M12: 0.0,
                M21: 0.0,
                M22: scale,
                M31: x,
                M32: y,
            });
            self.rt
                .DrawGeometry(&g, self.brush, icon.stroke, &self.shared.round);
            self.rt.SetTransform(&Matrix3x2::identity());
        }
    }

    /// Imagen escalada a `r`. Se sube al dispositivo la primera vez que se dibuja.
    pub fn image(&self, img: &Arc<Pixels>, r: Rect) {
        let Some(bitmap) = self.bitmap(img) else {
            return;
        };
        // SAFETY: dentro de BeginDraw/EndDraw; bitmap de este mismo target.
        unsafe {
            self.rt.DrawBitmap(
                &bitmap,
                Some(&d2d_rect(r)),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
    }

    fn bitmap(&self, img: &Arc<Pixels>) -> Option<ID2D1Bitmap> {
        if let Some((_, b)) = self
            .bitmaps
            .borrow()
            .iter()
            .find(|(p, _)| Arc::ptr_eq(p, img))
        {
            return Some(b.clone());
        }
        let (w, h) = (img.width, img.height);
        if w == 0 || h == 0 || img.bgra.len() != (w * h * 4) as usize {
            return None;
        }
        // SAFETY: `bgra` tiene exactamente `h` filas de `w * 4` bytes y vive durante la
        // llamada; Direct2D copia los datos.
        let bitmap = unsafe {
            self.rt.CreateBitmap(
                D2D_SIZE_U {
                    width: w,
                    height: h,
                },
                Some(img.bgra.as_ptr().cast()),
                w * 4,
                &D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                },
            )
        }
        .ok()?;
        let mut cache = self.bitmaps.borrow_mut();
        if cache.len() >= MAX_BITMAPS {
            cache.clear();
        }
        cache.push((img.clone(), bitmap.clone()));
        Some(bitmap)
    }

    /// Texto en una línea, centrado en vertical dentro de `r` y recortado a él.
    pub fn text(&self, s: &str, r: Rect, font: Font, c: Color, align: Align) {
        let Some(format) = self.shared.format(font) else {
            return;
        };
        let wide: Vec<u16> = s.encode_utf16().collect();
        let alignment: DWRITE_TEXT_ALIGNMENT = match align {
            Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
            Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        };
        self.use_color(c);
        // SAFETY: formato y pincel válidos; `wide` y el rect viven durante la llamada.
        unsafe {
            let _ = format.SetTextAlignment(alignment);
            self.rt.DrawText(
                &wide,
                format,
                &d2d_rect(r),
                self.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    /// Ancho del texto en una línea, en DIPs.
    pub fn text_width(&self, s: &str, font: Font) -> f32 {
        let Some(format) = self.shared.format(font) else {
            return 0.0;
        };
        let wide: Vec<u16> = s.encode_utf16().collect();
        // SAFETY: formato válido; `wide` vive durante la llamada; métricas a un local.
        unsafe {
            let _ = format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
            let Ok(layout) = self
                .shared
                .dwrite
                .CreateTextLayout(&wide, format, f32::MAX, f32::MAX)
            else {
                return 0.0;
            };
            let mut m = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut m).is_err() {
                return 0.0;
            }
            m.widthIncludingTrailingWhitespace
        }
    }
}
