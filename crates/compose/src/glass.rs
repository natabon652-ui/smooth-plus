//! A piece of glass: backdrop, tint, rim, shadow and content that all follow one shape.
//!
//! The shape is five numbers in one property set. Springs run on those numbers inside the
//! compositor, and everything else is an expression of them, so no part can lag behind another.
use crate::effect::Effect;
use crate::gfx::{Gfx, Layer};
use crate::pane;
use smooth_motion::{Animated, Spring};
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::design::Slope;
use smooth_shapes::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::{IReference, PropertyValue, TimeSpan};
use windows::Graphics::Effects::IGraphicsEffectSource;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

pub fn ui_color(c: Color) -> windows::UI::Color {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    windows::UI::Color { A: q(c.a), R: q(c.r), G: q(c.g), B: q(c.b) }
}
pub fn single(v: f32) -> Result<IReference<f32>> {
    PropertyValue::CreateSingle(v)?.cast()
}
pub fn span(d: Duration) -> TimeSpan {
    TimeSpan { Duration: (d.as_nanos() / 100) as i64 }
}

/// How the glass is made; shared by all pieces on one screen.
#[derive(Clone)]
pub enum Backdrop {
    /// What is behind the window, blurred live by the compositor.
    Live,
    /// The wallpaper, blurred once. Placed at the origin of the overlay.
    Wallpaper(CompositionBrush),
    Solid,
}

/// The shadow under a piece of glass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shade {
    /// Whether it is to be seen.
    pub on: bool,
    pub strength: f32,
    /// From 0, hard and dark, to 1, wide and faint.
    pub soft: f32,
}

pub struct GlassStyle {
    pub backdrop: Backdrop,
    pub shadow: CompositionNineGridBrush,
    pub shadow_reach: f32,
    /// Whether the shadow is to be seen.
    pub shaded: bool,
    scale: f32,
}

impl GlassStyle {
    pub fn new(gfx: &Rc<Gfx>, backdrop: Backdrop, scale: f32, shade: Shade) -> Result<GlassStyle> {
        let reach = (34.0 * scale).round();
        Ok(GlassStyle { backdrop, shadow: shadow_brush(gfx, scale, reach, shade)?, shadow_reach: reach, shaded: shade.on, scale })
    }
    /// The same glass over another shadow.
    pub fn soften(&mut self, gfx: &Rc<Gfx>, scale: f32, shade: Shade) -> Result<()> {
        self.shadow = shadow_brush(gfx, scale, self.shadow_reach, shade)?;
        Ok(())
    }
}

fn shadow_brush(gfx: &Rc<Gfx>, scale: f32, reach: f32, shade: Shade) -> Result<CompositionNineGridBrush> {
    let corner = (22.0 * scale).round();
    let inset = reach + corner;
    let n = (inset * 2.0) as u32 + 2;
    let px = shadow_pixels(n, reach, corner, shade.strength, shade.soft);
    let layer = gfx.layer()?;
    layer.paint(n as f32, n as f32, 1.0, |p| p.raw(n, n, &px))?;
    layer.stretch()?;
    let nine = gfx.compositor.CreateNineGridBrush()?;
    nine.SetInsets(inset)?;
    nine.SetSource(layer.brush())?;
    Ok(nine)
}

/// How far the shadow goes, how fast it falls off, how dark it is, and how dark right at the edge.
fn fall(soft: f32) -> [f32; 4] {
    const HARD: [f32; 4] = [0.34, 1.3, 0.85, 0.30];
    const USUAL: [f32; 4] = [1.0, 3.0, 0.62, 0.30];
    const SOFT: [f32; 4] = [1.0, 2.0, 0.26, 0.0];
    let t = soft.clamp(0.0, 1.0) * 2.0;
    let (a, b, t) = if t < 1.0 { (HARD, USUAL, t) } else { (USUAL, SOFT, t - 1.0) };
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

fn shadow_pixels(n: u32, reach: f32, corner: f32, strength: f32, soft: f32) -> Vec<u8> {
    let [far, power, wide, near] = fall(soft);
    let half = n as f32 / 2.0;
    let edge = half - reach;
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let (px, py) = ((x as f32 + 0.5 - half).abs(), (y as f32 + 0.5 - half).abs());
            let (qx, qy) = (px - edge + corner, py - edge + corner);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - corner;
            // A wide soft fall-off plus a tight contact shadow.
            let soft = (1.0 - (d / (reach * far) + 0.12).clamp(0.0, 1.0)).powf(power) * wide;
            let tight = (1.0 - (d / (reach * 0.22)).clamp(0.0, 1.0)).powi(2) * near;
            let a = ((soft + tight) * strength).clamp(0.0, 1.0);
            out.extend_from_slice(&[0, 0, 0, (a * 255.0).round() as u8]);
        }
    }
    out
}

/// Where a piece of glass is, in physical pixels of its overlay. `ax`/`ay` say which point of it
/// stays put while it grows: `(0.5, 1.0)` is the middle of the bottom edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub rect: Rect,
    pub radius: f32,
}

pub struct Glass {
    gfx: Rc<Gfx>,
    pub root: ContainerVisual,
    /// All of the glass, without what lies above it.
    base: ContainerVisual,
    props: CompositionPropertySet,
    /// The shape of this and of the glass it is one piece with.
    whole: RefCell<Option<CompositionPropertySet>>,
    backdrop: SpriteVisual,
    tint: SpriteVisual,
    /// Light on the tint, and what the design has besides: lights that drift in the glass, and its thick edge.
    sheen: SpriteVisual,
    drift: RefCell<Option<ContainerVisual>>,
    bevel: RefCell<Option<SpriteVisual>>,
    shadow: SpriteVisual,
    rim: SpriteVisual,
    outline: Outline,
    /// The same shape for what lies in the glass and does not reach its edge with a colour of its own.
    cut: CompositionRoundedRectangleGeometry,
    /// Clipped to the shape; its origin is the overlay's origin.
    pub content: ContainerVisual,
    /// Not clipped; its origin is the overlay's origin too.
    pub above: ContainerVisual,
    anchor: Cell<(f32, f32)>,
    values: RefCell<[Animated; 5]>,
    /// Where the lower part of what is on it begins while it moves on its own, in pixels from the top, and where that goes.
    seam: RefCell<Animated>,
    seam_to: Cell<f32>,
    seam_within: Cell<Option<(f32, f32)>>,
    visible: Cell<bool>,
    pressed: Cell<bool>,
    lifted: Cell<(f32, f32)>,
    fade_until: Cell<Option<Instant>>,
    /// How far from the resting edge the content starts, in pixels.
    inset: Cell<(f32, f32)>,
    framed: Cell<bool>,
    /// How large everything is drawn, for the drifting lights.
    scale: Cell<f32>,
    /// What was behind before the style changed, and until when it is seen.
    before: RefCell<Option<(SpriteVisual, Instant)>>,
    /// The shadow from before, while it goes.
    faded: RefCell<Option<(SpriteVisual, Instant)>>,
    /// Blurs what other glass of the same window shows underneath.
    frost: RefCell<Option<SpriteVisual>>,
}

/// The shape of the glass and the line around it, painted once and stretched. When the compositor cuts something to a
/// round shape itself, the edge has steps: it covers its pixels up to 0.4 wrong, where paint is within 0.1.
struct Outline {
    inside: CompositionNineGridBrush,
    line: CompositionNineGridBrush,
    pictures: [Layer; 2],
    /// Light that fades inwards from the edge, for a thick piece, and how far it reaches in, in pixels.
    thick: RefCell<Option<(CompositionNineGridBrush, Layer)>>,
    depth: Cell<f32>,
    /// How round it is painted, in pixels.
    round: Cell<f32>,
}
impl Outline {
    fn new(gfx: &Rc<Gfx>, props: &CompositionPropertySet) -> Result<Outline> {
        let c = &gfx.compositor;
        let o = Outline { inside: c.CreateNineGridBrush()?, line: c.CreateNineGridBrush()?, pictures: [gfx.layer()?, gfx.layer()?], thick: RefCell::new(None), depth: Cell::new(0.0), round: Cell::new(-1.0) };
        o.set(props, 0.0)?;
        for (b, l) in [&o.inside, &o.line].into_iter().zip(&o.pictures) {
            l.stretch()?;
            b.SetSource(l.brush())?;
        }
        Ok(o)
    }
    /// Paint it for a radius that it rests at. On the way there the corners are stretched.
    fn set(&self, props: &CompositionPropertySet, q: f32) -> Result<()> {
        let same = (self.round.get() - q).abs() < 0.01;
        self.thicken(props, q, !same)?;
        if same && !self.pictures.iter().any(|l| l.stale()) {
            return Ok(());
        }
        let n = (q.max(1.0) * 2.0).ceil() + 2.0;
        let white = Color::WHITE;
        self.pictures[0].paint(n, n, 1.0, |p| p.exactly(|p| p.fill(rect(0.0, 0.0, n, n), q, white)))?;
        self.pictures[1].paint(n, n, 1.0, |p| p.exactly(|p| p.stroke(rect(0.0, 0.0, n, n), q, 1.0, white)))?;
        if same {
            return Ok(());
        }
        self.round.set(q);
        let own = q.max(1.0);
        for b in [&self.inside, &self.line] {
            b.SetInsets(own)?;
            for side in [h!("LeftInsetScale"), h!("TopInsetScale"), h!("RightInsetScale"), h!("BottomInsetScale")] {
                let e = b.Compositor()?.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Max(Min(g.r, Min(g.w, g.h) / 2), 1) / {own}")))?;
                e.SetReferenceParameter(h!("g"), props)?;
                b.StartAnimation(side, &e)?;
            }
        }
        Ok(())
    }
    fn thicken(&self, props: &CompositionPropertySet, q: f32, moved: bool) -> Result<()> {
        let (thick, depth) = (self.thick.borrow(), self.depth.get());
        let Some((b, l)) = &*thick else { return Ok(()) };
        if !moved && !l.stale() {
            return Ok(());
        }
        // The corners of the picture hold both the curve and the light.
        let own = q.max(depth).max(1.0).ceil();
        let n = own * 2.0 + 2.0;
        l.paint(n, n, 1.0, |p| {
            p.exactly(|p| {
                for (width, a) in pane::edge(depth, 0.98, 24) {
                    p.stroke(rect(0.0, 0.0, n, n), q, width, Color::WHITE.alpha(a));
                }
            })
        })?;
        b.SetInsets(own)?;
        for side in [h!("LeftInsetScale"), h!("TopInsetScale"), h!("RightInsetScale"), h!("BottomInsetScale")] {
            let e = b.Compositor()?.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Max(Min(Max(g.r, {depth}), Min(g.w, g.h) / 2), 1) / {own}")))?;
            e.SetReferenceParameter(h!("g"), props)?;
            b.StartAnimation(side, &e)?;
        }
        Ok(())
    }
    /// The shape of the light in a thick edge.
    fn thick(&self, gfx: &Rc<Gfx>, props: &CompositionPropertySet, depth: f32) -> Result<CompositionNineGridBrush> {
        let new = self.thick.borrow().is_none();
        if new {
            let (b, l) = (gfx.compositor.CreateNineGridBrush()?, gfx.layer()?);
            b.SetSource(l.brush())?;
            self.thick.replace(Some((b, l)));
        }
        let other = (self.depth.replace(depth) - depth).abs() > 0.01;
        self.thicken(props, self.round.get().max(0.0), new || other)?;
        let thick = self.thick.borrow();
        let (b, l) = thick.as_ref().unwrap();
        if new {
            // The first time it is painted it is laid point for point.
            l.stretch()?;
        }
        Ok(b.clone())
    }
    /// The same brush, but only inside of `shape`.
    fn within(b: &impl Interface, shape: &CompositionNineGridBrush) -> Result<CompositionMaskBrush> {
        let b: CompositionBrush = b.cast()?;
        let m = b.Compositor()?.CreateMaskBrush()?;
        m.SetSource(&b)?;
        m.SetMask(shape)?;
        Ok(m)
    }
}
/// What a masked visual is painted with.
fn paint_of(v: &SpriteVisual) -> Result<CompositionBrush> {
    v.Brush()?.cast::<CompositionMaskBrush>()?.Source()
}

const NAMES: [&HSTRING; 5] = [h!("px"), h!("py"), h!("w"), h!("h"), h!("r")];

impl Glass {
    pub fn new(gfx: &Rc<Gfx>, overlay: (f32, f32)) -> Result<Glass> {
        let c = &gfx.compositor;
        let props = c.CreatePropertySet()?;
        for n in NAMES.iter().chain(&[h!("ax"), h!("ay"), h!("s")]) {
            props.InsertScalar(n, 0.0)?;
        }
        let expr = |e: &HSTRING| -> Result<ExpressionAnimation> {
            let x = c.CreateExpressionAnimationWithExpression(e)?;
            x.SetReferenceParameter(h!("g"), &props)?;
            Ok(x)
        };
        const POS: &str = "Vector2(g.px - g.w * g.ax, g.py - g.h * g.ay)";
        let pos2 = expr(&HSTRING::from(POS))?;
        let pos3 = expr(&HSTRING::from("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?;
        let size = expr(h!("Vector2(g.w, g.h)"))?;
        let radius = expr(h!("Vector2(Min(g.r, Min(g.w, g.h) / 2), Min(g.r, Min(g.w, g.h) / 2))"))?;

        let geo = c.CreateRoundedRectangleGeometry()?;
        geo.StartAnimation(h!("Offset"), &pos2)?;
        geo.StartAnimation(h!("Size"), &size)?;
        geo.StartAnimation(h!("CornerRadius"), &radius)?;

        let root = c.CreateContainerVisual()?;
        let shadow = c.CreateSpriteVisual()?;
        let body = c.CreateContainerVisual()?;
        body.SetSize(Vector2 { X: overlay.0, Y: overlay.1 })?;
        // Without this the rounded clip has stair-stepped edges.
        body.SetBorderMode(CompositionBorderMode::Soft)?;
        body.SetClip(&c.CreateGeometricClipWithGeometry(&geo)?)?;
        let (backdrop, tint, sheen) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
        let rim = c.CreateSpriteVisual()?;
        let base = c.CreateContainerVisual()?;
        let kids = base.Children()?;
        kids.InsertAtTop(&shadow)?;
        for v in [&backdrop, &tint, &sheen, &rim] {
            v.StartAnimation(h!("Offset"), &pos3)?;
            v.StartAnimation(h!("Size"), &size)?;
            // Between two pixels it is as smooth as on them.
            v.SetBorderMode(CompositionBorderMode::Soft)?;
            kids.InsertAtTop(v)?;
        }
        kids.InsertBelow(&body, &rim)?;
        let content = c.CreateContainerVisual()?;
        body.Children()?.InsertAtTop(&content)?;
        let above = c.CreateContainerVisual()?;

        root.Children()?.InsertAtTop(&base)?;
        root.Children()?.InsertAtTop(&above)?;
        root.SetIsVisible(false)?;
        Ok(Glass {
            gfx: gfx.clone(),
            root,
            base,
            props: props.clone(),
            whole: RefCell::new(None),
            backdrop,
            tint,
            sheen,
            drift: RefCell::new(None),
            bevel: RefCell::new(None),
            shadow,
            rim,
            outline: Outline::new(gfx, &props)?,
            cut: geo,
            content,
            above,
            anchor: Cell::new((0.0, 0.0)),
            values: RefCell::new([Animated::new(0.0); 5]),
            seam: RefCell::new(Animated::new(0.0)),
            seam_to: Cell::new(0.0),
            seam_within: Cell::new(None),
            visible: Cell::new(false),
            pressed: Cell::new(false),
            lifted: Cell::new((0.0, 0.0)),
            fade_until: Cell::new(None),
            inset: Cell::new((0.0, 0.0)),
            framed: Cell::new(true),
            scale: Cell::new(1.0),
            before: RefCell::new(None),
            faded: RefCell::new(None),
            frost: RefCell::new(None),
        })
    }

    /// For glass that lies on other glass. The live backdrop only knows what is behind the window, so
    /// without this the text underneath would shine through. Call it before `style`.
    pub fn over(&self) -> Result<()> {
        let v = self.gfx.compositor.CreateSpriteVisual()?;
        v.StartAnimation(h!("Offset"), &self.expr(h!("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?)?;
        v.StartAnimation(h!("Size"), &self.expr(h!("Vector2(g.w, g.h)"))?)?;
        v.SetBorderMode(CompositionBorderMode::Soft)?;
        self.backdrop.Parent()?.Children()?.InsertAbove(&v, &self.backdrop)?;
        self.frost.replace(Some(v));
        Ok(())
    }
    /// A formula in which `g` is the shape.
    fn expr(&self, e: &HSTRING) -> Result<ExpressionAnimation> {
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(e)?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        Ok(x)
    }

    /// The same with the shape that the light on it goes by.
    fn expr_whole(&self, e: &HSTRING) -> Result<ExpressionAnimation> {
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(e)?;
        x.SetReferenceParameter(h!("g"), self.whole.borrow().as_ref().unwrap_or(&self.props))?;
        Ok(x)
    }
    /// Become one piece with `panel`, which comes out of this glass from below and stops beside it, away from the edge
    /// of the screen that `side` names: 0 left, 1 top, 2 right, 3 bottom. This one has to reach a little further than to
    /// the panel. It ends `over` behind the line of that, so that nothing is to be seen of where they meet, and never
    /// before `rest`, its own usual size. One light falls on both.
    pub fn join(&self, panel: &Glass, side: u8, rest: f32, over: f32) -> Result<()> {
        const FAR: f32 = 30000.0;
        let c = &self.gfx.compositor;
        let both = |e: &str| -> Result<ExpressionAnimation> {
            // First and last point of each on both axes.
            let mut e = e.to_string();
            for n in ["a", "b"] {
                for (name, at, size, anchor) in [("x0", "px", "w", "ax"), ("y0", "py", "h", "ay")] {
                    e = e.replace(&format!("{n}{name}"), &format!("({n}.{at} - {n}.{size} * {n}.{anchor})"));
                    e = e.replace(&format!("{n}{}1", &name[..1]), &format!("({n}.{at} + {n}.{size} * (1 - {n}.{anchor}))"));
                }
            }
            let x = c.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?;
            x.SetReferenceParameter(h!("a"), &self.props)?;
            x.SetReferenceParameter(h!("b"), &panel.props)?;
            Ok(x)
        };
        let cut = c.CreateRectangleGeometry()?;
        let (offset, size) = match side {
            0 => (format!("Vector2(-{FAR}, -{FAR})"), format!("Vector2({FAR} + Max(ax0 + {rest}, bx0 + {over}), {FAR} * 2)")),
            1 => (format!("Vector2(-{FAR}, -{FAR})"), format!("Vector2({FAR} * 2, {FAR} + Max(ay0 + {rest}, by0 + {over}))")),
            2 => (format!("Vector2(Min(ax1 - {rest}, bx1 - {over}), -{FAR})"), format!("Vector2({FAR}, {FAR} * 2)")),
            _ => (format!("Vector2(-{FAR}, Min(ay1 - {rest}, by1 - {over}))"), format!("Vector2({FAR} * 2, {FAR})")),
        };
        cut.StartAnimation(h!("Offset"), &both(&offset)?)?;
        cut.StartAnimation(h!("Size"), &both(&size)?)?;
        self.base.SetClip(&c.CreateGeometricClipWithGeometry(&cut)?)?;
        let whole = c.CreatePropertySet()?;
        for n in NAMES.iter().chain(&[h!("ax"), h!("ay")]) {
            whole.InsertScalar(n, 0.0)?;
        }
        for (n, e) in [(h!("px"), "Min(ax0, bx0)"), (h!("py"), "Min(ay0, by0)"), (h!("w"), "Max(ax1, bx1) - Min(ax0, bx0)"), (h!("h"), "Max(ay1, by1) - Min(ay0, by0)")] {
            whole.StartAnimation(n, &both(e)?)?;
        }
        for g in [self, panel] {
            g.whole.replace(Some(whole.clone()));
            g.light()?;
        }
        Ok(())
    }
    /// A piece of its own again.
    pub fn unjoin(&self) -> Result<()> {
        if self.whole.take().is_none() {
            return Ok(());
        }
        self.base.SetClip(None)?;
        self.light()
    }
    pub fn joined(&self) -> bool {
        self.whole.borrow().is_some()
    }
    /// Put the light where the shape is.
    fn light(&self) -> Result<()> {
        for v in [&self.tint, &self.sheen] {
            v.StartAnimation(h!("Offset"), &self.expr_whole(h!("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?)?;
            v.StartAnimation(h!("Size"), &self.expr_whole(h!("Vector2(g.w, g.h)"))?)?;
        }
        match &*self.drift.borrow() {
            Some(v) => self.lights(v),
            None => Ok(()),
        }
    }
    fn lights(&self, v: &ContainerVisual) -> Result<()> {
        let (clock, scale) = (self.gfx.clock()?, self.scale.get());
        for (one, l) in v.Children()?.into_iter().zip(&pane::LIGHTS) {
            for (name, e) in [(h!("Offset"), l.offset(scale)), (h!("Size"), pane::Light::SIZE.to_string())] {
                let e = self.expr_whole(&HSTRING::from(e))?;
                e.SetReferenceParameter(h!("c"), clock)?;
                one.StartAnimation(name, &e)?;
            }
        }
        Ok(())
    }

    /// Change how it looks, in `time`.
    pub fn style(&self, s: &GlassStyle, p: &Palette, time: Duration) -> Result<()> {
        self.style_with_backdrop(s, &s.backdrop, p, time)
    }

    /// Keep the moving outline and shadow with a solid surface.
    pub fn solid_style(&self, s: &GlassStyle, p: &Palette) -> Result<()> {
        self.style_with_backdrop(s, &Backdrop::Solid, p, Duration::ZERO)
    }

    fn style_with_backdrop(&self, s: &GlassStyle, backdrop: &Backdrop, p: &Palette, time: Duration) -> Result<()> {
        let c = &self.gfx.compositor;
        self.keep(time)?;
        self.outline.set(&self.props, self.outline.round.get())?;
        let fill = |v: &SpriteVisual, b: &dyn Fn() -> Result<CompositionBrush>| v.SetBrush(&Outline::within(&b()?, &self.outline.inside)?);
        let solid = || c.CreateColorBrushWithColor(ui_color(p.solid))?.cast();
        match backdrop {
            Backdrop::Live => {
                if let Ok(behind) = c.CreateHostBackdropBrush() {
                    let src = CompositionEffectSourceParameter::Create(h!("behind"))?;
                    let fx = Effect::saturation(src.cast::<IGraphicsEffectSource>()?, p.finish.vivid);
                    let brush = c.CreateEffectFactory(&fx)?.CreateBrush()?;
                    brush.SetSourceParameter(h!("behind"), &behind)?;
                    fill(&self.backdrop, &|| brush.cast())?;
                } else {
                    fill(&self.backdrop, &solid)?;
                }
            }
            Backdrop::Wallpaper(b) => fill(&self.backdrop, &|| self.wallpaper(b))?,
            Backdrop::Solid => fill(&self.backdrop, &solid)?,
        }
        if let Some(f) = &*self.frost.borrow() {
            let live = matches!(backdrop, Backdrop::Live);
            if live {
                let src = CompositionEffectSourceParameter::Create(h!("below"))?;
                let brush = c.CreateEffectFactory(&Effect::blur(src.cast::<IGraphicsEffectSource>()?, s.shadow_reach * 0.6))?.CreateBrush()?;
                brush.SetSourceParameter(h!("below"), &c.CreateBackdropBrush()?)?;
                fill(f, &|| brush.cast())?;
            }
            f.SetIsVisible(live)?;
        }
        if let Some(b) = blend(c, paint_of(&self.tint), &Slope::new([(0.0, p.tint.0), (1.0, p.tint.1)], (0.0, 1.0)), time)? {
            fill(&self.tint, &|| b.cast())?;
        }
        if let Some(b) = blend(c, paint_of(&self.rim), &p.finish.rim, time)? {
            self.rim.SetBrush(&Outline::within(&b, &self.outline.line)?)?;
        }
        let time = if self.visible() { time } else { Duration::ZERO };
        self.shine(&p.finish.sheen, time)?;
        self.float(p.finish.drift, s.scale, time)?;
        self.edge(p.finish.bevel.as_ref(), s.scale, time)?;

        self.shadow.SetBrush(&s.shadow)?;
        self.shade(s.shaded, time)?;
        self.lay(&self.shadow, s.shadow_reach)
    }
    /// The picture of the wallpaper, as large as the overlay, from where the glass is.
    fn wallpaper(&self, b: &CompositionBrush) -> Result<CompositionBrush> {
        let picture = b.cast::<CompositionSurfaceBrush>()?.Surface()?;
        let own = picture.cast::<CompositionDrawingSurface>()?.Size()?;
        let all = self.overlay()?.Size()?;
        let b = self.gfx.compositor.CreateSurfaceBrushWithSurface(&picture)?;
        b.SetStretch(CompositionStretch::None)?;
        b.SetHorizontalAlignmentRatio(0.0)?;
        b.SetVerticalAlignmentRatio(0.0)?;
        b.SetScale(Vector2 { X: all.X / own.Width.max(1.0), Y: all.Y / own.Height.max(1.0) })?;
        b.StartAnimation(h!("Offset"), &self.expr(h!("Vector2(g.w * g.ax - g.px, g.h * g.ay - g.py)"))?)?;
        b.cast()
    }
    /// As large as all that the glass can move in.
    fn overlay(&self) -> Result<Visual> {
        self.content.Parent()?.cast()
    }
    /// Light over all of it. Without any, there is nothing to draw.
    fn shine(&self, s: &Slope<6>, time: Duration) -> Result<()> {
        let c = &self.gfx.compositor;
        if s.clear() && (time.is_zero() || self.sheen.Brush().is_err()) {
            return self.sheen.SetBrush(None);
        }
        if !time.is_zero() && self.sheen.Brush().is_err() {
            if let Some(b) = blend(c, paint_of(&self.sheen), &s.gone(), Duration::ZERO)? {
                self.sheen.SetBrush(&Outline::within(&b, &self.outline.inside)?)?;
            }
        }
        match blend(c, paint_of(&self.sheen), s, time)? {
            Some(b) => self.sheen.SetBrush(&Outline::within(&b, &self.outline.inside)?),
            None => Ok(()),
        }
    }
    /// Lights that drift in the glass. All pieces go by one clock, and each has them a little further along than the
    /// one before, so that they pass through the whole bar.
    fn float(&self, lights: Option<[Color; 3]>, scale: f32, time: Duration) -> Result<()> {
        let c = &self.gfx.compositor;
        let Some(lights) = lights else {
            return self.drift.borrow().as_ref().map_or(Ok(()), |v| fade(v, None, 0.0, time, Duration::ZERO));
        };
        let fresh = self.drift.borrow().is_none();
        if fresh {
            let v = c.CreateContainerVisual()?;
            v.SetOpacity(0.0)?;
            v.SetIsVisible(self.framed.get())?;
            v.SetSize(self.overlay()?.Size()?)?;
            v.SetBorderMode(CompositionBorderMode::Soft)?;
            v.SetClip(&c.CreateGeometricClipWithGeometry(&self.cut)?)?;
            self.scale.set(scale);
            for _ in &pane::LIGHTS {
                v.Children()?.InsertAtTop(&c.CreateSpriteVisual()?)?;
            }
            self.lights(&v)?;
            self.tint.Parent()?.Children()?.InsertAbove(&v, &self.tint)?;
            self.drift.replace(Some(v));
        }
        let v = self.drift.borrow().clone().unwrap();
        for (one, col) in v.Children()?.into_iter().zip(lights) {
            let one: SpriteVisual = one.cast()?;
            match one.Brush().and_then(|b| b.cast::<CompositionRadialGradientBrush>()) {
                Ok(b) if !time.is_zero() => tune(c, &b.ColorStops()?, &pane::fall(col), time)?,
                _ => {
                    let b = c.CreateRadialGradientBrush()?;
                    for (at, col) in pane::fall(col) {
                        b.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, ui_color(col))?)?;
                    }
                    one.SetBrush(&b)?;
                }
            }
        }
        fade(&v, None, 1.0, time, Duration::ZERO)
    }
    /// The light in a thick edge. It is painted once and stretched, as the outline is.
    fn edge(&self, s: Option<&Slope<3>>, scale: f32, time: Duration) -> Result<()> {
        let c = &self.gfx.compositor;
        let Some(s) = s else {
            return self.bevel.borrow().as_ref().map_or(Ok(()), |v| fade(v, None, 0.0, time, Duration::ZERO));
        };
        let shape = self.outline.thick(&self.gfx, &self.props, pane::DEPTH * scale)?;
        if self.bevel.borrow().is_none() {
            let v = c.CreateSpriteVisual()?;
            v.StartAnimation(h!("Offset"), &self.expr(h!("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?)?;
            v.StartAnimation(h!("Size"), &self.expr(h!("Vector2(g.w, g.h)"))?)?;
            v.SetBorderMode(CompositionBorderMode::Soft)?;
            v.SetOpacity(0.0)?;
            v.SetIsVisible(self.framed.get())?;
            self.base.Children()?.InsertAbove(&v, &self.sheen)?;
            self.bevel.replace(Some(v));
        }
        let v = self.bevel.borrow().clone().unwrap();
        if let Some(b) = blend(c, paint_of(&v), &pane::fainter(s, pane::THICK), time)? {
            v.SetBrush(&Outline::within(&b, &shape)?)?;
        }
        fade(&v, None, 1.0, time, Duration::ZERO)
    }
    /// Bind painted scenery to the same moving mask as the tint. Layer::turn
    /// preserves the mask but resets visual size, so rebind size after painting.
    pub fn scenery(&self, layer: &Layer) -> Result<()> {
        let v = &layer.visual;
        if v.Parent().is_err() {
            v.SetBrush(&Outline::within(&v.Brush()?, &self.outline.inside)?)?;
            v.SetBorderMode(CompositionBorderMode::Soft)?;
            self.base.Children()?.InsertAbove(v, &self.tint)?;
        }
        layer.stretch()?;
        self.lay(v, 0.0)
    }
    /// Keep a shadow under the glass.
    fn lay(&self, v: &SpriteVisual, r: f32) -> Result<()> {
        v.StartAnimation(h!("Offset"), &self.expr(&HSTRING::from(format!("Vector3(g.px - g.w * g.ax - {r}, g.py - g.h * g.ay - {r} + {}, 0)", (r * 0.18).round())))?)?;
        v.StartAnimation(h!("Size"), &self.expr(&HSTRING::from(format!("Vector2(g.w + {}, g.h + {})", r * 2.0, r * 2.0)))?)
    }
    /// Another shadow: it takes the place of the old one softly, or at once if there is no `time` for that.
    pub fn soften(&self, s: &GlassStyle, time: Duration) -> Result<()> {
        if self.faded.borrow().as_ref().is_some_and(|(_, end)| Instant::now() < *end) {
            // The old one is still going, only what comes is different.
            return self.shadow.SetBrush(&s.shadow);
        }
        if let Some((v, _)) = self.faded.take() {
            v.Parent()?.Children()?.Remove(&v)?;
        }
        let old = self.shadow.Brush();
        self.shadow.SetBrush(&s.shadow)?;
        let Ok(old) = old else { return Ok(()) };
        if time.is_zero() || !s.shaded || !self.visible() {
            return Ok(());
        }
        let v = self.gfx.compositor.CreateSpriteVisual()?;
        v.SetBrush(&old)?;
        self.lay(&v, s.shadow_reach)?;
        self.shadow.Parent()?.Children()?.InsertBelow(&v, &self.shadow)?;
        fade(&v, Some(1.0), 0.0, time, Duration::ZERO)?;
        fade(&self.shadow, Some(0.0), 1.0, time, Duration::ZERO)?;
        self.faded.replace(Some((v, Instant::now() + time)));
        Ok(())
    }

    /// What is behind now stays over what comes, and fades. It covers everything, so this is a clean change.
    fn keep(&self, time: Duration) -> Result<()> {
        if let Some((v, _)) = self.before.take() {
            v.Parent()?.Children()?.Remove(&v)?;
        }
        let Ok(old) = self.backdrop.Brush() else { return Ok(()) };
        if time.is_zero() || !self.visible() {
            return Ok(());
        }
        let v = self.gfx.compositor.CreateSpriteVisual()?;
        v.SetBrush(&old)?;
        v.SetBorderMode(CompositionBorderMode::Soft)?;
        v.StartAnimation(h!("Offset"), &self.expr(h!("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?)?;
        v.StartAnimation(h!("Size"), &self.expr(h!("Vector2(g.w, g.h)"))?)?;
        self.backdrop.Parent()?.Children()?.InsertAbove(&v, &self.backdrop)?;
        fade(&v, Some(1.0), 0.0, time, Duration::ZERO)?;
        self.before.replace(Some((v, Instant::now() + time)));
        Ok(())
    }
    /// Let the shadow come or go.
    pub fn shade(&self, on: bool, time: Duration) -> Result<()> {
        fade(&self.shadow, None, on as u8 as f32, time, Duration::ZERO)
    }

    pub fn resize_overlay(&self, w: f32, h: f32) -> Result<()> {
        let s = Vector2 { X: w, Y: h };
        if let Some(v) = &*self.drift.borrow() {
            v.SetSize(s)?;
        }
        self.overlay()?.SetSize(s)
    }

    /// Tie content of size `w`×`h` to the resting point: while the glass grows from its bottom
    /// edge the content stays on that edge and is only uncovered.
    pub fn pin(&self, v: &ContainerVisual, w: f32, h: f32) -> Result<()> {
        v.SetSize(Vector2 { X: w, Y: h })?;
        let (dx, dy) = self.inset.get();
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3(g.px - {w} * g.ax + {dx}, g.py - {h} * g.ay + {dy}, 0)")))?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        v.StartAnimation(h!("Offset"), &x)
    }

    /// The same, but the content stays on the upper edge while the glass goes to `full` pixels of height.
    pub fn pin_top(&self, v: &ContainerVisual, w: f32, h: f32, full: f32) -> Result<()> {
        v.SetSize(Vector2 { X: w, Y: h })?;
        let (dx, dy) = self.inset.get();
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3(g.px - {w} * g.ax + {dx}, g.py + ({full} - {h} - g.h) * g.ay + {dy}, 0)")))?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        v.StartAnimation(h!("Offset"), &x)
    }
    /// The lower part of the content, which began at `old` pixels, begins at `new` from now on. It goes there on the
    /// spring of the next `move_to`, and if it is still on its way, from where it is.
    pub fn part(&self, old: f32, new: f32) {
        let now = Instant::now();
        let mut s = self.seam.borrow_mut();
        if s.settled(now) || s.target() != old {
            let left = s.value(now) - s.target();
            s.set(old + left);
        }
        self.seam_to.set(new);
        self.seam_within.set(None);
    }
    /// The edge does not swing past these two: beyond them there is nothing to uncover, only a gap.
    pub fn within(&self, a: f32, b: f32) {
        self.seam_within.set(Some((a.min(b), a.max(b))));
    }
    /// Where the edge is. It goes by whole pixels: on a fraction both sides are half there and a dark hairline shows.
    fn seam_at(&self) -> String {
        match self.seam_within.get() {
            Some((a, b)) => format!("Round(Clamp(g.s, {a}, {b}))"),
            None => "Round(g.s)".into(),
        }
    }
    /// Hold something with the lower part: it is at `y` when that is at `seam`.
    pub fn hang(&self, v: &impl Interface, y: f32, seam: f32) -> Result<()> {
        self.follow(v, h!("Offset.Y"), &format!("{y} + {} - {seam}", self.seam_at()))
    }
    /// The lower part itself, whose picture is `over` pixels longer than the page, ends with the page.
    pub fn end(&self, c: &InsetClip, over: f32, seam: f32, full: f32) -> Result<()> {
        self.follow(c, h!("BottomInset"), &format!("Max(0, {over} + ({} - {seam}) - (g.h - {full}))", self.seam_at()))
    }
    /// Content that would end at `y` ends where the lower part begins.
    pub fn cut(&self, c: &InsetClip, y: f32) -> Result<()> {
        self.follow(c, h!("BottomInset"), &format!("Max(0, {y} - {})", self.seam_at()))
    }
    /// Map the moving edge to a second property, without starting another animation.
    pub fn along(&self, v: &impl Interface, name: &HSTRING, edge: (f32, f32), range: (f32, f32)) -> Result<()> {
        let (a, b) = edge;
        let (from, to) = range;
        self.follow(v, name, &format!("{from} + ({}) * Clamp((g.s - {a}) / ({}), 0, 1)", to - from, b - a))
    }
    /// Bind a composition property to an expression over the moving seam parameter `g.s`.
    pub fn follow_seam(&self, o: &impl Interface, name: &HSTRING, what: &str) -> Result<()> {
        self.follow(o, name, what)
    }
    fn follow(&self, o: &impl Interface, name: &HSTRING, what: &str) -> Result<()> {
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(&HSTRING::from(what))?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        o.cast::<CompositionObject>()?.StartAnimation(name, &x)
    }
    /// When it comes to rest, if it moves.
    pub fn ends(&self) -> Option<Instant> {
        self.values.borrow().iter().chain([&*self.seam.borrow()]).filter_map(|v| v.ends()).max()
    }

    /// Leave room between the resting edge and the content, in pixels; negative above it.
    pub fn set_inset(&self, dy: f32) {
        self.set_insets(0.0, dy);
    }
    /// Reserve a strip for the app icons at any of the four edges.
    pub fn set_insets(&self, dx: f32, dy: f32) {
        self.inset.set((dx, dy));
    }
    /// Show the glass itself, or only what lies on it: then something else is the glass.
    pub fn frame(&self, on: bool) -> Result<()> {
        if self.framed.replace(on) == on {
            return Ok(());
        }
        self.backdrop.SetIsVisible(on)?;
        self.tint.SetIsVisible(on)?;
        self.sheen.SetIsVisible(on)?;
        if let Some(v) = &*self.drift.borrow() {
            v.SetIsVisible(on)?;
        }
        if let Some(v) = &*self.bevel.borrow() {
            v.SetIsVisible(on)?;
        }
        self.shadow.SetIsVisible(on)?;
        self.rim.SetIsVisible(on)
    }

    fn numbers(&self, s: Shape) -> [f32; 5] {
        let (ax, ay) = self.anchor.get();
        [s.rect.x + s.rect.w * ax, s.rect.y + s.rect.h * ay, s.rect.w, s.rect.h, s.radius]
    }

    /// Change the resting point without moving anything.
    pub fn set_anchor(&self, ax: f32, ay: f32) -> Result<()> {
        if self.anchor.get() == (ax, ay) {
            return Ok(());
        }
        let now = Instant::now();
        let shape = self.shape(now);
        self.anchor.set((ax, ay));
        self.props.InsertScalar(h!("ax"), ax)?;
        self.props.InsertScalar(h!("ay"), ay)?;
        self.move_to(shape, None)
    }

    /// Head for a shape. `None` jumps there.
    pub fn move_to(&self, s: Shape, spring: Option<Spring>) -> Result<()> {
        let now = Instant::now();
        let target = self.numbers(s);
        let mut vals = self.values.borrow_mut();
        for (i, a) in vals.iter_mut().enumerate() {
            if a.target() == target[i] && (spring.is_some() || a.settled(now)) {
                continue;
            }
            drive(&self.gfx.compositor, &self.props, NAMES[i], a, target[i], spring, now)?;
        }
        let (mut seam, to) = (self.seam.borrow_mut(), self.seam_to.get());
        if seam.target() != to || (spring.is_none() && !seam.settled(now)) {
            drive(&self.gfx.compositor, &self.props, h!("s"), &mut seam, to, spring, now)?;
        }
        let [_, _, w, h, r] = target;
        self.outline.set(&self.props, r.min(w / 2.0).min(h / 2.0).max(0.0))
    }
    /// Where it is on screen right now.
    pub fn shape(&self, now: Instant) -> Shape {
        let v = self.values.borrow();
        let [px, py, w, h, r] = [0, 1, 2, 3, 4].map(|i| v[i].value(now));
        let (ax, ay) = self.anchor.get();
        Shape { rect: rect(px - w * ax, py - h * ay, w, h), radius: r }
    }
    pub fn target(&self) -> Shape {
        let v = self.values.borrow();
        let [px, py, w, h, r] = [0, 1, 2, 3, 4].map(|i| v[i].target());
        let (ax, ay) = self.anchor.get();
        Shape { rect: rect(px - w * ax, py - h * ay, w, h), radius: r }
    }
    pub fn settled(&self, now: Instant) -> bool {
        self.values.borrow().iter().all(|v| v.settled(now))
    }
    pub fn visible(&self) -> bool {
        self.visible.get()
    }
    /// A quieter outline, for the little names under the pointer.
    pub fn quiet_rim(&self, rim: f32) -> Result<()> {
        self.rim.SetOpacity(rim)
    }
    pub fn show(&self) -> Result<()> {
        self.visible.set(true);
        self.fade_until.set(None);
        self.root.SetIsVisible(true)?;
        fade(&self.root, None, 1.0, Duration::ZERO, Duration::ZERO)?;
        scale(&self.root, None, 1.0, None, Duration::ZERO)
    }
    pub fn hide(&self) -> Result<()> {
        self.visible.set(false);
        self.fade_until.set(None);
        self.root.SetIsVisible(false)
    }
    /// Give way a little under the finger.
    pub fn press(&self, down: bool, on: Option<Spring>) -> Result<()> {
        if self.pressed.replace(down) == down {
            return Ok(());
        }
        let r = self.target().rect;
        self.root.SetCenterPoint(Vector3 { X: r.cx(), Y: r.cy(), Z: 0.0 })?;
        scale(&self.root, None, if down { 0.955 } else { 1.0 }, on, Duration::ZERO)
    }
    /// Rise towards the pointer by `dy` pixels; 0 to lie down again.
    pub fn lift(&self, dy: f32, on: Option<Spring>) -> Result<()> {
        self.lift_axis(dy, on, false)
    }
    /// Move perpendicular to the bar, clearing any lift on the former axis.
    pub fn lift_axis(&self, by: f32, on: Option<Spring>, vertical: bool) -> Result<()> {
        let (x, y) = if vertical { (by, 0.0) } else { (0.0, by) };
        let (old_x, old_y) = self.lifted.replace((x, y));
        if x != old_x {
            go(&self.root, h!("Offset.X"), None, x, on, Duration::ZERO)?;
        }
        if y != old_y {
            go(&self.root, h!("Offset.Y"), None, y, on, Duration::ZERO)?;
        }
        Ok(())
    }
    /// The point that stays while the glass grows, for expressions about it.
    pub(crate) fn rest(&self, v: &Visual) -> Result<()> {
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(h!("Vector3(g.px, g.py, 0)"))?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        v.StartAnimation(h!("CenterPoint"), &x)
    }
    pub fn anchor(&self) -> (f32, f32) {
        self.anchor.get()
    }
    /// Fade and scale in from the point nearest its owner.
    pub fn pop_in(&self, from: (f32, f32), time: Duration) -> Result<()> {
        self.show()?;
        if time.is_zero() {
            return Ok(());
        }
        self.root.SetCenterPoint(Vector3 { X: from.0, Y: from.1, Z: 0.0 })?;
        fade(&self.root, Some(0.0), 1.0, time, Duration::ZERO)?;
        zoom(&self.root, Some(0.93), 1.0, time)
    }
    /// Grow out of a point on the spring that others make room with, so that they never meet.
    pub fn grow_in(&self, from: (f32, f32), on: Option<Spring>, time: Duration) -> Result<()> {
        if on.is_none() {
            return self.pop_in(from, time);
        }
        self.show()?;
        self.root.SetCenterPoint(Vector3 { X: from.0, Y: from.1, Z: 0.0 })?;
        fade(&self.root, Some(0.0), 1.0, time, Duration::ZERO)?;
        scale(&self.root, Some(0.0), 1.0, on, Duration::ZERO)
    }
    /// Return a button popup to its source. Retarget the current spring so
    /// dismissal halfway through opening never flashes the full-sized panel.
    pub fn shrink_to(&self, point: (f32, f32), on: Option<Spring>, time: Duration) -> Result<()> {
        if on.is_none() || time.is_zero() || !self.visible() {
            return self.hide();
        }
        self.root.SetCenterPoint(Vector3 { X: point.0, Y: point.1, Z: 0.0 })?;
        self.visible.set(false);
        self.fade_until.set(Some(Instant::now() + time));
        scale(&self.root, None, 0.0, on, Duration::ZERO)?;
        fade(&self.root, None, 0.0, time - time / 3, time / 3)
    }
    pub fn pop_out(&self, time: Duration) -> Result<()> {
        if time.is_zero() || !self.visible() {
            return self.hide();
        }
        self.visible.set(false);
        self.fade_until.set(Some(Instant::now() + time));
        fade(&self.root, None, 0.0, time, Duration::ZERO)?;
        zoom(&self.root, None, 0.96, time)
    }
    /// Go on moving for a while, then be gone at once: something else takes its place.
    pub fn hide_after(&self, time: Duration) {
        self.visible.set(false);
        self.fade_until.set(Some(Instant::now() + time));
    }
    /// On its way out, but still to be seen.
    pub fn leaving(&self) -> bool {
        self.fade_until.get().is_some()
    }
    /// Finish a `pop_out`. Returns when to call again.
    pub fn tick(&self, now: Instant) -> Result<Option<Instant>> {
        let mut next = self.before.borrow().as_ref().map(|b| b.1);
        if next.is_some_and(|t| now >= t) {
            let _ = self.keep(Duration::ZERO);
            next = None;
        }
        match self.fade_until.get() {
            Some(t) if now >= t => self.hide()?,
            other => next = next.into_iter().chain(other).min(),
        }
        Ok(next)
    }
}

/// Run one number on a spring in the compositor, starting from where it is and how fast it moves.
pub fn drive(c: &Compositor, props: &CompositionPropertySet, name: &HSTRING, a: &mut Animated, target: f32, spring: Option<Spring>, now: Instant) -> Result<()> {
    let from = a.value(now);
    let v = a.go(now, target, spring);
    match spring {
        Some(s) if !a.settled(now) => {
            let x = c.CreateSpringScalarAnimation()?;
            x.SetDampingRatio(s.zeta)?;
            x.SetPeriod(span(s.period()))?;
            x.SetInitialValue(&single(from)?)?;
            x.SetInitialVelocity(v)?;
            x.SetFinalValue(&single(target)?)?;
            props.StartAnimation(name, &x)
        }
        _ => {
            props.InsertScalar(name, target)?;
            put(props, name, target)
        }
    }
}

/// A gradient. The one that is there takes the new colours in `time`; without one, or without time, a new one is
/// returned.
fn blend<const N: usize>(c: &Compositor, now: Result<CompositionBrush>, to: &Slope<N>, time: Duration) -> Result<Option<CompositionLinearGradientBrush>> {
    let v2 = |p: (f32, f32)| Vector2 { X: p.0, Y: p.1 };
    if let Ok(b) = now.and_then(|b| b.cast::<CompositionLinearGradientBrush>()) {
        if !time.is_zero() && b.ColorStops()?.Size()? as usize == N {
            tune(c, &b.ColorStops()?, &to.stops, time)?;
            for (name, p) in [(h!("StartPoint"), to.from), (h!("EndPoint"), to.to)] {
                let a = c.CreateVector2KeyFrameAnimation()?;
                a.InsertKeyFrame(1.0, v2(p))?;
                a.SetDuration(span(time))?;
                b.StartAnimation(name, &a)?;
            }
            return Ok(None);
        }
    }
    let b = c.CreateLinearGradientBrush()?;
    b.SetStartPoint(v2(to.from))?;
    b.SetEndPoint(v2(to.to))?;
    for (at, col) in to.stops {
        b.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, ui_color(col))?)?;
    }
    Ok(Some(b))
}
/// The colours of a gradient, and where they are, change in `time`.
fn tune(c: &Compositor, stops: &CompositionColorGradientStopCollection, to: &[(f32, Color)], time: Duration) -> Result<()> {
    for (i, (at, col)) in to.iter().enumerate() {
        let stop = stops.GetAt(i as u32)?;
        let a = c.CreateColorKeyFrameAnimation()?;
        a.InsertKeyFrame(1.0, ui_color(*col))?;
        a.SetDuration(span(time))?;
        stop.StartAnimation(h!("Color"), &a)?;
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(1.0, *at)?;
        a.SetDuration(span(time))?;
        stop.StartAnimation(h!("Offset"), &a)?;
    }
    Ok(())
}

pub fn fade(v: &impl Interface, from: Option<f32>, to: f32, time: Duration, delay: Duration) -> Result<()> {
    let v: Visual = v.cast()?;
    if time.is_zero() {
        v.SetOpacity(to)?;
        return put(&v, h!("Opacity"), to);
    }
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    if let Some(f) = from {
        a.InsertKeyFrame(0.0, f)?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, to, &ease(&c)?)?;
    a.SetDuration(span(time))?;
    if !delay.is_zero() {
        a.SetDelayTime(span(delay))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    v.StartAnimation(h!("Opacity"), &a)
}

/// Both sides of a visual's size, each animated on its own: other movements touch only one of them.
const SIDES: [&HSTRING; 2] = [h!("Scale.X"), h!("Scale.Y")];

pub fn zoom(v: &impl Interface, from: Option<f32>, to: f32, time: Duration) -> Result<()> {
    let v: Visual = v.cast()?;
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    if let Some(f) = from {
        a.InsertKeyFrame(0.0, f)?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, to, &ease(&c)?)?;
    a.SetDuration(span(time.max(Duration::from_millis(1))))?;
    SIDES.iter().try_for_each(|n| v.StartAnimation(n, &a))
}

/// Set one number of something that may be moving, at once. An animation surely takes the place of
/// the one before. A value set after stopping that one can get lost, because the compositor skips
/// what it believes to be there already and does not know where the animation has got to.
pub fn put(o: &impl Interface, name: &HSTRING, v: f32) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    let a = o.Compositor()?.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrame(0.0, v)?;
    a.InsertKeyFrame(1.0, v)?;
    a.SetDuration(span(Duration::from_millis(1)))?;
    o.StartAnimation(name, &a)
}

/// Send one number of something to a value: on a spring that starts from where it is, as fast as it
/// moves, or from `from`; without a spring at once. It sets out `after` a while.
pub fn go(o: &impl Interface, name: &HSTRING, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    let c = o.Compositor()?;
    // A spring without a way to go would not even start, and leave everything as it is.
    let Some(s) = on.filter(|_| from != Some(to)) else {
        return put(&o, name, to);
    };
    let a = c.CreateSpringScalarAnimation()?;
    a.SetDampingRatio(s.zeta)?;
    a.SetPeriod(span(s.period()))?;
    a.SetFinalValue(&single(to)?)?;
    if let Some(f) = from {
        a.SetInitialValue(&single(f)?)?;
    }
    if !after.is_zero() {
        a.SetDelayTime(span(after))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    o.StartAnimation(name, &a)
}
pub fn scale(v: &impl Interface, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
    SIDES.iter().try_for_each(|n| go(v, n, from, to, on, after))
}

/// Quick start, long soft landing.
pub fn ease(c: &Compositor) -> Result<CubicBezierEasingFunction> {
    c.CreateCubicBezierEasingFunction(Vector2 { X: 0.16, Y: 1.0 }, Vector2 { X: 0.3, Y: 1.0 })
}
