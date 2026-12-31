//! A small vocabulary for drawing interface: rounded boxes, text, icons, rings, charts.
//! All coordinates are device-independent pixels.
use crate::gfx::Gfx;
use smooth_shapes::color::Color;
use smooth_shapes::design::Slope;
use smooth_shapes::{rect, Rect};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGISurface;
use windows_numerics::{Matrix3x2, Vector2};

mod laid;
pub use laid::{Laid, Line};

const ICONS: &str = "Segoe Fluent Icons";
const ICONS_FALLBACK: &str = "Segoe MDL2 Assets";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub size: f32,
    pub weight: u16,
    pub align: Align,
    pub color: Color,
    /// Break into lines instead of ending with an ellipsis.
    pub wrap: bool,
}

type Key = (u32, u16, Align, bool, bool, bool);

/// Fonts; the same for every device.
pub struct Shared {
    dwrite: IDWriteFactory,
    formats: RefCell<HashMap<Key, IDWriteTextFormat>>,
    family: RefCell<(HSTRING, HSTRING)>,
    monospace: OnceCell<Option<HSTRING>>,
    use_monospace: Cell<bool>,
    round: ID2D1StrokeStyle,
    /// How round all corners are, from 0 to 1.
    corners: Cell<f32>,
    /// Figures of equal width, so clocks and percentages do not wobble.
    tabular: IDWriteTypography,
    widths: RefCell<Widths>,
}

/// The size of a line of text, by its text, size and weight.
type Widths = HashMap<(String, u32, u16, bool), (f32, f32)>;

impl Shared {
    pub(crate) fn new(factory: &ID2D1Factory1) -> Result<Self> {
        unsafe {
            let cap = D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 1.0, ..Default::default() };
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let tabular = dwrite.CreateTypography()?;
            tabular.AddFontFeature(DWRITE_FONT_FEATURE { nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, parameter: 1 })?;
            Ok(Self {
                dwrite,
                tabular,
                widths: Default::default(),
                formats: Default::default(),
                family: RefCell::new(("Segoe UI Variable Text".into(), "Segoe UI Variable Display".into())),
                monospace: OnceCell::new(),
                use_monospace: Cell::new(false),
                round: factory.cast::<ID2D1Factory>()?.CreateStrokeStyle(&cap, None)?,
                corners: Cell::new(1.0),
            })
        }
    }
    /// How round corners are to be: 1 as they were drawn up, 0 not at all.
    pub fn set_corners(&self, k: f32) {
        self.corners.set(k.clamp(0.0, 1.0));
    }
    /// Run `f` with a temporary corner roundness, restoring the previous value on exit.
    pub fn with_corners<R>(&self, k: f32, f: impl FnOnce() -> R) -> R {
        struct Guard<'a>(&'a Cell<f32>, f32);
        impl Drop for Guard<'_> {
            fn drop(&mut self) {
                self.0.set(self.1);
            }
        }
        let prev = self.corners.replace(k.clamp(0.0, 1.0));
        let _guard = Guard(&self.corners, prev);
        f()
    }
    /// The radius `q` of a box that size as it is wanted now. What is round altogether stays round: a dot, a switch, a
    /// button like a capsule.
    pub fn corner(&self, w: f32, h: f32, q: f32) -> f32 {
        let full = w.min(h) / 2.0;
        if q < full - 0.01 { q * self.corners.get() } else { full }
    }
    /// The same for a piece of glass, and what is as large as that: all of it goes.
    pub fn glass_corner(&self, q: f32) -> f32 {
        q * self.corners.get()
    }
    /// Empty name: the system's own typeface.
    pub fn set_family(&self, name: &str) {
        let sys = name.is_empty() || !self.has_family(name);
        *self.family.borrow_mut() = if sys { ("Segoe UI Variable Text".into(), "Segoe UI Variable Display".into()) } else { (name.into(), name.into()) };
        self.formats.borrow_mut().clear();
        self.widths.borrow_mut().clear();
    }
    pub fn has_family(&self, name: &str) -> bool {
        unsafe {
            let mut c = None;
            let (mut i, mut ok) = (0, BOOL(0));
            self.dwrite.GetSystemFontCollection(&mut c, false).is_ok() && c.is_some_and(|c: IDWriteFontCollection| c.FindFamilyName(&HSTRING::from(name), &mut i, &mut ok).is_ok()) && ok.as_bool()
        }
    }
    /// Use the system monospace face for this label, if one is available.
    pub fn with_monospace<R>(&self, draw: impl FnOnce() -> R) -> R {
        struct Guard<'a>(&'a Cell<bool>, bool);
        impl Drop for Guard<'_> {
            fn drop(&mut self) { self.0.set(self.1); }
        }
        let family = self.monospace.get_or_init(|| {
            ["Consolas", "Cascadia Mono", "Courier New"].into_iter()
                .find(|name| self.has_family(name)).map(HSTRING::from)
        });
        let previous = self.use_monospace.replace(family.is_some());
        let _guard = Guard(&self.use_monospace, previous);
        draw()
    }

    fn format(&self, size: f32, weight: u16, align: Align, wrap: bool, icon: bool) -> Result<IDWriteTextFormat> {
        let mono = !icon && self.use_monospace.get();
        let key = ((size * 100.0) as u32, weight, align, wrap, icon, mono);
        if let Some(f) = self.formats.borrow().get(&key) {
            return Ok(f.clone());
        }
        unsafe {
            let fam = self.family.borrow();
            let name = if icon {
                HSTRING::from(if self.has_family(ICONS) { ICONS } else { ICONS_FALLBACK })
            } else if mono {
                self.monospace.get().and_then(Option::as_ref).unwrap().clone()
            } else if size >= 18.0 {
                fam.1.clone()
            } else {
                fam.0.clone()
            };
            let f = self.dwrite.CreateTextFormat(&name, None, DWRITE_FONT_WEIGHT(weight as i32), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!(""))?;
            f.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            f.SetParagraphAlignment(if wrap { DWRITE_PARAGRAPH_ALIGNMENT_NEAR } else { DWRITE_PARAGRAPH_ALIGNMENT_CENTER })?;
            f.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP })?;
            if !icon {
                let dots = self.dwrite.CreateEllipsisTrimmingSign(&f)?;
                f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &dots)?;
            }
            self.formats.borrow_mut().insert(key, f.clone());
            Ok(f)
        }
    }
    fn layout(&self, text: &str, size: f32, weight: u16, wrap: Option<f32>) -> Result<IDWriteTextLayout> {
        unsafe {
            let f = self.format(size, weight, Align::Left, wrap.is_some(), false)?;
            let l = self.dwrite.CreateTextLayout(&text.encode_utf16().collect::<Vec<_>>(), &f, wrap.unwrap_or(1e5), 1e5)?;
            l.SetTypography(&self.tabular, DWRITE_TEXT_RANGE { startPosition: 0, length: u32::MAX })?;
            Ok(l)
        }
    }
    /// Width and height of one line, or of a wrapped paragraph.
    pub fn measure(&self, text: &str, size: f32, weight: u16, wrap: Option<f32>) -> (f32, f32) {
        let key = (text.to_string(), (size * 100.0) as u32, weight, self.use_monospace.get());
        if let Some(m) = self.widths.borrow().get(&key).filter(|_| wrap.is_none()) {
            return *m;
        }
        let mut m = DWRITE_TEXT_METRICS::default();
        let Ok(()) = self.layout(text, size, weight, wrap).and_then(|l| unsafe { l.GetMetrics(&mut m) }) else { return (0.0, 0.0) };
        let out = (m.widthIncludingTrailingWhitespace, m.height);
        if wrap.is_none() {
            let mut w = self.widths.borrow_mut();
            if w.len() > 2000 {
                w.clear();
            }
            w.insert(key, out);
        }
        out
    }
    /// Which character is at `x`.
    pub fn char_at(&self, text: &str, size: f32, weight: u16, x: f32) -> usize {
        unsafe {
            let (mut trail, mut inside, mut m) = (BOOL(0), BOOL(0), DWRITE_HIT_TEST_METRICS::default());
            let Ok(l) = self.layout(text, size, weight, None) else { return 0 };
            if l.HitTestPoint(x, 1.0, &mut trail, &mut inside, &mut m).is_err() {
                return 0;
            }
            let u16s = m.textPosition as usize + if trail.as_bool() { m.length as usize } else { 0 };
            let mut n = 0;
            text.chars()
                .take_while(|c| {
                    n += c.len_utf16();
                    n <= u16s
                })
                .count()
        }
    }
}

/// Whether a taskbar badge picture is a solid/ringed dot (drawn at half size) or a general image/number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BadgeKind {
    Picture,
    PlainDot,
    RingedDot(Color),
}

/// An image in main memory; uploaded once per device.
pub struct Bitmap {
    pub w: u32,
    pub h: u32,
    /// Premultiplied BGRA.
    pub bgra: Vec<u8>,
    gpu: RefCell<Option<(u64, ID2D1Bitmap1)>>,
    badge: OnceCell<BadgeKind>,
}

impl Bitmap {
    pub fn new(w: u32, h: u32, bgra: Vec<u8>) -> Rc<Bitmap> {
        assert_eq!(bgra.len(), (w * h * 4) as usize);
        Rc::new(Bitmap { w, h, bgra, gpu: RefCell::new(None), badge: OnceCell::new() })
    }
    /// Compute and cache once per bitmap whether it is a dot badge.
    pub fn badge_kind(&self, detect: impl FnOnce(&Self) -> BadgeKind) -> BadgeKind {
        *self.badge.get_or_init(|| detect(self))
    }
}

pub struct Painter<'a> {
    dc: &'a ID2D1DeviceContext,
    gfx: &'a Gfx,
    base: Matrix3x2,
    pub scale: f32,
    pub size: (f32, f32),
    /// What can be seen of the area; anything outside is not worth drawing.
    seen: Rect,
    clips: Vec<Rect>,
    /// Corners exactly as given, whatever is chosen in the settings.
    exact: Cell<bool>,
}

fn c(v: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: v.r, g: v.g, b: v.b, a: v.a }
}
fn r(v: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: v.x, top: v.y, right: v.right(), bottom: v.bottom() }
}
fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

impl<'a> Painter<'a> {
    pub(crate) fn new(dc: &'a ID2D1DeviceContext, gfx: &'a Gfx, base: Matrix3x2, scale: f32, size: (f32, f32)) -> Self {
        unsafe {
            dc.SetTransform(&base);
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        }
        Self { dc, gfx, base, scale, size, seen: rect(0.0, 0.0, size.0, size.1), clips: vec![], exact: Cell::new(false) }
    }
    pub fn shared(&self) -> &'a Shared {
        &self.gfx.shared
    }
    /// A separate drawing context, also usable while painting a layer.
    pub fn gfx(&self) -> &'a Gfx {
        self.gfx
    }

    pub fn text_family(&self) -> String {
        self.shared().family.borrow().0.to_string_lossy()
    }
    pub fn area(&self) -> Rect {
        rect(0.0, 0.0, self.size.0, self.size.1)
    }
    /// Nearest physical pixel centre, including the origin of a nested painter.
    pub fn snap_pixel_center(&self, x: f32, y: f32) -> (f32, f32) {
        let snap = |value: f32, origin: f32| ((value * self.scale + origin).floor() + 0.5 - origin) / self.scale;
        (snap(x, self.base.M31), snap(y, self.base.M32))
    }
    /// Draw with corners just as they are given: a shape of its own, like that of the icons, or glass, whose corners
    /// have been worked out already.
    pub fn exactly<R>(&self, draw: impl FnOnce(&Self) -> R) -> R {
        let was = self.exact.replace(true);
        let out = draw(self);
        self.exact.set(was);
        out
    }
    fn corner(&self, a: Rect, radius: f32) -> f32 {
        if self.exact.get() { radius.min(a.w / 2.0).min(a.h / 2.0) } else { self.shared().corner(a.w, a.h, radius) }
    }
    /// Whether any of `a` shows.
    pub fn sees(&self, a: Rect) -> bool {
        a.x < self.seen.right() && a.right() > self.seen.x && a.y < self.seen.bottom() && a.bottom() > self.seen.y
    }
    fn brush(&self, col: Color) -> Option<ID2D1SolidColorBrush> {
        unsafe { self.dc.CreateSolidColorBrush(&c(col), None).ok() }
    }
    fn gradient(&self, stops: &[(f32, Color)], a: (f32, f32), b: (f32, f32)) -> Option<ID2D1LinearGradientBrush> {
        unsafe {
            let s: Vec<_> = stops.iter().map(|s| D2D1_GRADIENT_STOP { position: s.0, color: c(s.1) }).collect();
            let col = self.dc.cast::<ID2D1RenderTarget>().ok()?.CreateGradientStopCollection(&s, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
            self.dc.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v2(a.0, a.1), endPoint: v2(b.0, b.1) }, None, &col).ok()
        }
    }
    pub fn fill(&self, a: Rect, radius: f32, col: Color) {
        if col.a <= 0.0 || a.w <= 0.0 || a.h <= 0.0 || !self.sees(a) {
            return;
        }
        let q = self.corner(a, radius);
        if let Some(b) = self.brush(col) {
            unsafe { self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q }, &b) }
        }
    }
    /// Adjust a DIP point so it lands on an exact physical pixel under the current transform.
    pub fn snap_point(&self, x: f32, y: f32) -> (f32, f32) {
        (
            ((self.base.M31 + x * self.scale).round() - self.base.M31) / self.scale,
            ((self.base.M32 + y * self.scale).round() - self.base.M32) / self.scale,
        )
    }
    /// Fill axis-aligned rectangles in exact physical screen pixels without anti-aliased seams.
    /// Coordinates are pixel offsets from `origin` (in DIPs), snapped to the nearest physical pixel.
    pub fn fill_pixels(&self, origin: (f32, f32), rects: &[(u32, u32, u32, u32)], col: Color) {
        if col.a <= 0.0 || rects.is_empty() {
            return;
        }
        let Some(b) = self.brush(col) else { return };
        let ox = (self.base.M31 + origin.0 * self.scale).round();
        let oy = (self.base.M32 + origin.1 * self.scale).round();
        unsafe {
            let prev_aa = self.dc.GetAntialiasMode();
            self.dc.SetTransform(&Matrix3x2::identity());
            self.dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            for &(x, y, w, h) in rects {
                if w == 0 || h == 0 {
                    continue;
                }
                let rect = D2D_RECT_F {
                    left: ox + x as f32,
                    top: oy + y as f32,
                    right: ox + (x + w) as f32,
                    bottom: oy + (y + h) as f32,
                };
                self.dc.FillRectangle(&rect, &b);
            }
            self.dc.SetAntialiasMode(prev_aa);
            self.dc.SetTransform(&self.base);
        }
    }
    pub fn fill_gradient(&self, a: Rect, radius: f32, stops: &[(f32, Color)], horizontal: bool) {
        let end = if horizontal { (a.right(), a.y) } else { (a.x, a.bottom()) };
        self.fill_gradient_along(a, radius, stops, (a.x, a.y), end);
    }

    pub fn fill_gradient_along(&self, a: Rect, radius: f32, stops: &[(f32, Color)], start: (f32, f32), end: (f32, f32)) {
        let q = self.corner(a, radius);
        if let Some(b) = self.gradient(stops, start, end) {
            unsafe { self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q }, &b) }
        }
    }
    /// Apply the rounded edge once, after compositing the two HSV gradients.
    pub fn colour_field(&self, a: Rect, radius: f32, hue: Color) {
        if !self.sees(a) { return; }
        let q = self.corner(a, radius);
        let shape = D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q };
        let white = [(0.0, Color::WHITE), (1.0, hue)];
        let black = [(0.0, Color::BLACK.alpha(0.0)), (1.0, Color::BLACK)];
        unsafe {
            let mask = self.gfx.factory.CreateRoundedRectangleGeometry(&shape).and_then(|g| g.cast::<ID2D1Geometry>());
            if let Ok(mask) = mask {
                let mut layer = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: r(a.inset(-1.0, -1.0)),
                    geometricMask: std::mem::ManuallyDrop::new(Some(mask)),
                    maskTransform: Matrix3x2::identity(),
                    opacity: 1.0,
                    ..Default::default()
                };
                self.dc.PushLayer(&layer, None);
                let area = a.inset(-1.0, -1.0);
                self.fill_gradient_along(area, 0.0, &white, (a.x, a.y), (a.right(), a.y));
                self.fill_gradient_along(area, 0.0, &black, (a.x, a.y), (a.x, a.bottom()));
                self.dc.PopLayer();
                std::mem::ManuallyDrop::drop(&mut layer.geometricMask);
            } else {
                self.fill_gradient(a, radius, &white, true);
                self.fill_gradient(a, radius, &black, false);
            }
        }
    }
    /// A gradient between two points, in parts of the size of `a`.
    pub fn fill_slope<const N: usize>(&self, a: Rect, radius: f32, s: &Slope<N>) {
        let q = radius.min(a.w / 2.0).min(a.h / 2.0);
        if let Some(b) = self.slope(a, s) {
            unsafe { self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q }, &b) }
        }
    }
    pub fn stroke_slope<const N: usize>(&self, a: Rect, radius: f32, width: f32, s: &Slope<N>) {
        let i = a.inset(width / 2.0, width / 2.0);
        let q = (radius - width / 2.0).max(0.0).min(i.w / 2.0).min(i.h / 2.0);
        if let Some(b) = self.slope(a, s) {
            unsafe { self.dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(i), radiusX: q, radiusY: q }, &b, width, None) }
        }
    }
    fn slope<const N: usize>(&self, a: Rect, s: &Slope<N>) -> Option<ID2D1LinearGradientBrush> {
        let at = |p: (f32, f32)| (a.x + a.w * p.0, a.y + a.h * p.1);
        if s.clear() { None } else { self.gradient(&s.stops, at(s.from), at(s.to)) }
    }
    /// A round light that fills the oval `light`, as far as that lies in `a`.
    pub fn fill_light(&self, a: Rect, radius: f32, light: Rect, stops: &[(f32, Color)]) {
        let q = radius.min(a.w / 2.0).min(a.h / 2.0);
        unsafe {
            let s: Vec<_> = stops.iter().map(|s| D2D1_GRADIENT_STOP { position: s.0, color: c(s.1) }).collect();
            let made = self.dc.cast::<ID2D1RenderTarget>().and_then(|t| t.CreateGradientStopCollection(&s, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP));
            let form = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: v2(light.cx(), light.cy()), gradientOriginOffset: v2(0.0, 0.0), radiusX: light.w / 2.0, radiusY: light.h / 2.0 };
            if let Ok(b) = made.and_then(|m| self.dc.CreateRadialGradientBrush(&form, None, &m)) {
                self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q }, &b)
            }
        }
    }
    pub fn stroke(&self, a: Rect, radius: f32, width: f32, col: Color) {
        let radius = self.corner(a, radius);
        let a = a.inset(width / 2.0, width / 2.0);
        let q = (radius - width / 2.0).max(0.0).min(a.w / 2.0).min(a.h / 2.0);
        if let Some(b) = self.brush(col) {
            unsafe { self.dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q }, &b, width, None) }
        }
    }
    pub fn circle(&self, x: f32, y: f32, radius: f32, col: Color) {
        self.circles([(x, y)], radius, col);
    }
    /// Reuse a single brush for all points of a dot matrix.
    pub fn circles(&self, points: impl IntoIterator<Item = (f32, f32)>, radius: f32, col: Color) {
        if let Some(b) = self.brush(col) {
            for (x, y) in points {
                unsafe { self.dc.FillEllipse(&D2D1_ELLIPSE { point: v2(x, y), radiusX: radius, radiusY: radius }, &b) }
            }
        }
    }
    fn path(&self, build: impl FnOnce(&ID2D1GeometrySink)) -> Option<ID2D1PathGeometry1> {
        unsafe {
            let g = self.gfx.factory.CreatePathGeometry().ok()?;
            let s = g.Open().ok()?;
            build(&s);
            s.Close().ok()?;
            Some(g)
        }
    }
    /// One closed silhouette with a vertical gradient. Each cubic is two
    /// control points and an endpoint, in fractions of the bounding box.
    pub fn fill_curves(&self, a: Rect, start: (f32, f32), curves: &[[f32; 6]], top: Color, bottom: Color) {
        let point = |x, y| v2(a.x + x * a.w, a.y + y * a.h);
        let path = self.path(|s| unsafe {
            s.BeginFigure(point(start.0, start.1), D2D1_FIGURE_BEGIN_FILLED);
            for &[x, y, u, v, end_x, end_y] in curves {
                s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: point(x, y), point2: point(u, v), point3: point(end_x, end_y) });
            }
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
        });
        if let (Some(g), Some(b)) = (path, self.gradient(&[(0.0, top), (1.0, bottom)], (a.x, a.y), (a.x, a.bottom()))) {
            unsafe { self.dc.FillGeometry(&g, &b, None) }
        }
    }
    /// A closed silhouette, or a round-ended open stroke.
    pub fn polyline(&self, points: &[(f32, f32)], col: Color, stroke: Option<f32>) {
        let Some(&(x, y)) = points.first() else { return };
        let path = self.path(|s| unsafe {
            s.BeginFigure(v2(x, y), if stroke.is_some() { D2D1_FIGURE_BEGIN_HOLLOW } else { D2D1_FIGURE_BEGIN_FILLED });
            for &(x, y) in &points[1..] {
                s.AddLine(v2(x, y));
            }
            s.EndFigure(if stroke.is_some() { D2D1_FIGURE_END_OPEN } else { D2D1_FIGURE_END_CLOSED });
        });
        if let (Some(g), Some(b)) = (path, self.brush(col)) {
            unsafe {
                match stroke {
                    Some(w) => self.dc.DrawGeometry(&g, &b, w, &self.shared().round),
                    None => self.dc.FillGeometry(&g, &b, None),
                }
            }
        }
    }
    /// An arc from twelve o'clock, clockwise; `from` and `to` in 0..=1.
    #[allow(clippy::too_many_arguments)]
    pub fn arc(&self, x: f32, y: f32, radius: f32, width: f32, from: f32, to: f32, col: Color) {
        let len = (to - from).clamp(0.0, 1.0);
        if len <= 0.002 {
            return;
        }
        if len >= 0.999 {
            if let Some(b) = self.brush(col) {
                unsafe { self.dc.DrawEllipse(&D2D1_ELLIPSE { point: v2(x, y), radiusX: radius, radiusY: radius }, &b, width, None) }
            }
            return;
        }
        let at = |t: f32| {
            let (s, c) = (t * std::f32::consts::TAU).sin_cos();
            v2(x + radius * s, y - radius * c)
        };
        let g = self.path(|s| unsafe {
            s.BeginFigure(at(from), D2D1_FIGURE_BEGIN_HOLLOW);
            s.AddArc(&D2D1_ARC_SEGMENT {
                point: at(from + len),
                size: D2D_SIZE_F { width: radius, height: radius },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if len > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
            });
            s.EndFigure(D2D1_FIGURE_END_OPEN);
        });
        if let (Some(g), Some(b)) = (g, self.brush(col)) {
            unsafe { self.dc.DrawGeometry(&g, &b, width, &self.gfx.shared.round) }
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn ring(&self, x: f32, y: f32, radius: f32, width: f32, value: f32, col: Color, track: Color) {
        self.arc(x, y, radius, width, 0.0, 1.0, track);
        self.arc(x, y, radius, width, 0.0, value.clamp(0.0, 1.0), col);
    }
    /// A smooth line through `values` (0..=1, left to right), optionally with a soft fill below.
    /// A closed silhouette with smooth ridges, in fractions of the bounding rectangle.
    pub fn hills(&self, a: Rect, points: &[(f32, f32)], top: Color, bottom: Color) {
        if points.len() < 2 { return; }
        let point = |(x, y): (f32, f32)| v2(a.x + x * a.w, a.y + y * a.h);
        let path = self.path(|s| unsafe {
            s.BeginFigure(point((0.0, 1.0)), D2D1_FIGURE_BEGIN_FILLED);
            s.AddLine(point(points[0]));
            for pair in points.windows(2) {
                let ((x, y), (u, v)) = (pair[0], pair[1]);
                let d = (u - x) * 0.39;
                s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: point((x + d, y)), point2: point((u - d, v)), point3: point((u, v)) });
            }
            s.AddLine(point((1.0, 1.0)));
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
        });
        if let (Some(g), Some(b)) = (path, self.gradient(&[(0.0, top), (1.0, bottom)], (a.x, a.y + a.h * 0.25), (a.x, a.bottom()))) {
            unsafe { self.dc.FillGeometry(&g, &b, None) }
        }
    }
    pub fn chart(&self, a: Rect, values: &[f32], width: f32, col: Color, fill: bool) {
        if values.len() < 2 {
            return;
        }
        let step = a.w / (values.len() - 1) as f32;
        let p = |i: usize| (a.x + i as f32 * step, a.bottom() - values[i].clamp(0.0, 1.0) * a.h);
        let curve = |s: &ID2D1GeometrySink| unsafe {
            for i in 1..values.len() {
                let (p0, p1) = (p(i - 1), p(i));
                let mx = (p0.0 + p1.0) / 2.0;
                s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: v2(mx, p0.1), point2: v2(mx, p1.1), point3: v2(p1.0, p1.1) });
            }
        };
        if fill {
            let g = self.path(|s| unsafe {
                s.BeginFigure(v2(a.x, a.bottom()), D2D1_FIGURE_BEGIN_FILLED);
                s.AddLine(v2(p(0).0, p(0).1));
                curve(s);
                s.AddLine(v2(a.right(), a.bottom()));
                s.EndFigure(D2D1_FIGURE_END_CLOSED);
            });
            if let (Some(g), Some(b)) = (g, self.gradient(&[(0.0, col.alpha(col.a * 0.35)), (1.0, col.alpha(0.0))], (a.x, a.y), (a.x, a.bottom()))) {
                unsafe { self.dc.FillGeometry(&g, &b, None) }
            }
        }
        let g = self.path(|s| unsafe {
            s.BeginFigure(v2(p(0).0, p(0).1), D2D1_FIGURE_BEGIN_HOLLOW);
            curve(s);
            s.EndFigure(D2D1_FIGURE_END_OPEN);
        });
        if let (Some(g), Some(b)) = (g, self.brush(col)) {
            unsafe { self.dc.DrawGeometry(&g, &b, width, &self.gfx.shared.round) }
        }
    }
    /// One line, vertically centred in `a`, ending with an ellipsis when it does not fit.
    pub fn text(&self, s: &str, a: Rect, t: TextStyle) {
        self.draw_text(s, a, t, None::<fn(Rect)>);
    }

    /// Paint behind the measured text block before drawing the same layout.
    pub fn text_with_background(&self, s: &str, a: Rect, t: TextStyle, background: impl FnOnce(Rect)) {
        self.draw_text(s, a, t, Some(background));
    }

    fn draw_text(&self, s: &str, a: Rect, t: TextStyle, background: Option<impl FnOnce(Rect)>) {
        if s.is_empty() || a.w <= 0.0 || !self.sees(a) {
            return;
        }
        let Some(b) = self.brush(t.color) else { return };
        unsafe {
            let sh = &self.gfx.shared;
            let Ok(f) = sh.format(t.size, t.weight, t.align, t.wrap, false) else { return };
            let utf: Vec<u16> = s.encode_utf16().collect();
            let Ok(l) = sh.dwrite.CreateTextLayout(&utf, &f, a.w, a.h) else { return };
            let _ = l.SetTypography(&sh.tabular, DWRITE_TEXT_RANGE { startPosition: 0, length: utf.len() as u32 });
            if let Some(background) = background {
                let mut m = DWRITE_TEXT_METRICS::default();
                if l.GetMetrics(&mut m).is_ok() {
                    background(rect(a.x + m.left, a.y + m.top, m.width.min(a.w), m.height.min(a.h)));
                }
            }
            self.dc.DrawTextLayout(v2(a.x, a.y), &l, &b, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP);
        }
    }
    pub fn measure(&self, s: &str, size: f32, weight: u16) -> f32 {
        self.gfx.shared.measure(s, size, weight, None).0
    }
    /// How high the text gets when it is broken into lines of this width.
    pub fn height(&self, s: &str, size: f32, weight: u16, w: f32) -> f32 {
        self.gfx.shared.measure(s, size, weight, Some(w)).1
    }
    /// A glyph from the system icon font, centred in `a`.
    pub fn icon(&self, glyph: char, a: Rect, size: f32, col: Color) {
        if !self.sees(a) {
            return;
        }
        let Some(b) = self.brush(col) else { return };
        unsafe {
            let Ok(f) = self.gfx.shared.format(size, 400, Align::Center, false, true) else { return };
            let mut buf = [0u16; 2];
            let grow = a.inset(-size, -size);
            self.dc.DrawText(glyph.encode_utf16(&mut buf), &f, &r(grow), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
    }
    fn upload(&self, b: &Bitmap) -> Option<ID2D1Bitmap1> {
        let gen = self.gfx.generation();
        if let Some((g, x)) = b.gpu.borrow().as_ref() {
            if *g == gen {
                return Some(x.clone());
            }
        }
        let made = unsafe {
            self.dc.CreateBitmap(
                D2D_SIZE_U { width: b.w, height: b.h },
                Some(b.bgra.as_ptr() as _),
                b.w * 4,
                &D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                },
            )
        }
        .ok()?;
        *b.gpu.borrow_mut() = Some((gen, made.clone()));
        Some(made)
    }
    /// The image covering `a` (cropped, never stretched), with rounded corners.
    pub fn image(&self, b: &Bitmap, a: Rect, radius: f32, opacity: f32) {
        if !self.sees(a) {
            return;
        }
        let Some(img) = self.upload(b) else { return };
        let k = (a.w / b.w as f32).max(a.h / b.h as f32);
        let (w, h) = (b.w as f32 * k, b.h as f32 * k);
        let m = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: a.cx() - w / 2.0, M32: a.cy() - h / 2.0 };
        unsafe {
            let props = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC };
            let bp = D2D1_BRUSH_PROPERTIES { opacity, transform: m };
            let radius = self.corner(a, radius);
            if let Ok(br) = self.dc.CreateBitmapBrush(&img, Some(&props), Some(&bp)) {
                self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: radius, radiusY: radius }, &br);
            }
        }
    }
    /// Paint only the rounded pane's portion of a picture spanning several panes.
    pub fn image_pane(&self, b: &Bitmap, canvas: Rect, pane: Rect, radius: f32) {
        if !self.sees(pane) { return; }
        let m = Matrix3x2 {
            M11: canvas.w / b.w as f32, M22: canvas.h / b.h as f32,
            M31: canvas.x, M32: canvas.y, ..Default::default()
        };
        self.bitmap_brush(b, m, pane, radius);
    }
    /// Draw `b` (spanning `canvas_px` target pixels) aligned behind `a` and clipped to its rounded corners.
    pub fn backdrop(&self, b: &Bitmap, canvas_px: (u32, u32), a: Rect, radius: f32) {
        if b.w == 0 || b.h == 0 || !self.sees(a) {
            return;
        }
        let (sx, sy) = (canvas_px.0 as f32 / b.w as f32, canvas_px.1 as f32 / b.h as f32);
        let m = Matrix3x2 {
            M11: sx / self.base.M11,
            M12: 0.0,
            M21: 0.0,
            M22: sy / self.base.M22,
            M31: -self.base.M31 / self.base.M11,
            M32: -self.base.M32 / self.base.M22,
        };
        self.bitmap_brush(b, m, a, radius);
    }
    fn bitmap_brush(&self, b: &Bitmap, m: Matrix3x2, a: Rect, radius: f32) {
        let Some(img) = self.upload(b) else { return };
        unsafe {
            let props = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC };
            let bp = D2D1_BRUSH_PROPERTIES { opacity: 1.0, transform: m };
            let radius = self.corner(a, radius);
            if let Ok(br) = self.dc.CreateBitmapBrush(&img, Some(&props), Some(&bp)) {
                self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: radius, radiusY: radius }, &br);
            }
        }
    }
    /// The whole image inside `a`, keeping its shape.
    pub fn image_fit(&self, b: &Bitmap, a: Rect, opacity: f32) {
        if !self.sees(a) {
            return;
        }
        let Some(img) = self.upload(b) else { return };
        let k = (a.w / b.w as f32).min(a.h / b.h as f32);
        let to = r(a.center(b.w as f32 * k, b.h as f32 * k));
        unsafe { self.dc.DrawBitmap(&img, Some(&to), opacity, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None) }
    }
    /// Draw inside `r` as if it were a painter of its own.
    pub fn inner(&mut self, r: Rect, draw: impl FnOnce(&mut Painter)) {
        self.zoomed(r, 1.0, draw)
    }
    /// The same with everything `k` times as large.
    pub fn zoomed(&mut self, r: Rect, k: f32, draw: impl FnOnce(&mut Painter)) {
        let b = &self.base;
        let base = Matrix3x2 { M11: b.M11 * k, M12: b.M12 * k, M21: b.M21 * k, M22: b.M22 * k, M31: b.M31 + r.x * self.scale, M32: b.M32 + r.y * self.scale };
        let mut p = Painter::new(self.dc, self.gfx, base, self.scale * k, (r.w / k, r.h / k));
        // Things may stick out of `r`, so only the outer limits count.
        let s = self.seen.offset(-r.x, -r.y);
        p.seen = rect(s.x / k, s.y / k, s.w / k, s.h / k);
        draw(&mut p);
        drop(p);
        unsafe { self.dc.SetTransform(&self.base) }
    }
    pub fn clip(&mut self, a: Rect) {
        unsafe { self.dc.PushAxisAlignedClip(&r(a), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) }
        self.clips.push(self.seen);
        let s = self.seen;
        let (x, y) = (s.x.max(a.x), s.y.max(a.y));
        self.seen = rect(x, y, (s.right().min(a.right()) - x).max(0.0), (s.bottom().min(a.bottom()) - y).max(0.0));
    }
    pub fn unclip(&mut self) {
        if let Some(s) = self.clips.pop() {
            self.seen = s;
            unsafe { self.dc.PopAxisAlignedClip() }
        }
    }
    /// The pixels of a surface just as they are, `y` pixels from the top.
    pub(crate) fn pixels(&self, s: &IDXGISurface, y: f32) {
        unsafe {
            let Ok(b) = self.dc.CreateBitmapFromDxgiSurface(s, None) else { return };
            let (size, k) = (b.GetPixelSize(), self.scale);
            let to = r(rect(0.0, y / k, size.width as f32 / k, size.height as f32 / k));
            self.dc.DrawBitmap(&b, Some(&to), 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None);
        }
    }
    /// Black pixels of a rounded, blurred box: the shadow texture.
    pub(crate) fn raw(&self, w: u32, h: u32, bgra: &[u8]) {
        let b = Bitmap { w, h, bgra: bgra.to_vec(), gpu: RefCell::new(None), badge: OnceCell::new() };
        if let Some(img) = self.upload(&b) {
            unsafe { self.dc.DrawBitmap(&img, Some(&r(rect(0.0, 0.0, w as f32 / self.scale, h as f32 / self.scale))), 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None) }
        }
    }
}

impl Drop for Painter<'_> {
    fn drop(&mut self) {
        while !self.clips.is_empty() {
            self.unclip();
        }
    }
}
