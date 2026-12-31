//! Small things that move on top of painted content. The compositor runs all of them; once
//! started they cost the program nothing. Sizes are physical pixels.
use crate::gfx::{Gfx, Layer};
use crate::glass::{fade, go, put, span, ui_color};
use crate::painter::{Painter, TextStyle};
use smooth_motion::Spring;
use smooth_shapes::color::Color;
use smooth_shapes::{rect, Rect};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}
fn v3(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x, Y: y, Z: 0.0 }
}

/// Move a visual to a place, on a spring or at once.
pub fn glide(v: &impl Interface, x: f32, y: f32, on: Option<Spring>) -> Result<()> {
    let v: Visual = v.cast()?;
    match on {
        Some(s) => {
            go(&v, h!("Offset.X"), None, x, Some(s), Duration::ZERO)?;
            go(&v, h!("Offset.Y"), None, y, Some(s), Duration::ZERO)
        }
        None => {
            v.SetOffset(v3(x, y))?;
            put(&v, h!("Offset.X"), x)?;
            put(&v, h!("Offset.Y"), y)
        }
    }
}

/// A rounded outline or highlight that glides from place to place.
pub struct Frame {
    pub visual: ShapeVisual,
    geo: CompositionRoundedRectangleGeometry,
    shape: CompositionSpriteShape,
    line: f32,
    row: Cell<Row>,
    radius: Cell<f32>,
    pressed: Cell<f32>,
    fitted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Row {
    Hidden,
    Fading(Instant),
    At(Rect),
    Gap(Rect, Instant),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum RowStep {
    Stay,
    Glide { from: Rect, cancel_fade: bool },
    Appear { fade_from_zero: bool },
}

impl Row {
    fn at(self) -> Option<Rect> {
        if let Self::At(r) = self { Some(r) } else { None }
    }
    fn previous(self, now: Instant) -> Option<Rect> {
        match self {
            Self::At(r) => Some(r),
            Self::Gap(r, until) if now < until => Some(r),
            _ => None,
        }
    }
    fn leave(self, now: Instant, time: Duration) -> (Self, Option<(Duration, Duration)>) {
        if time.is_zero() {
            let (next, cut) = self.hide(now, Duration::ZERO);
            return (next, cut.map(|d| (d, Duration::ZERO)));
        }
        match self {
            Self::At(r) => {
                // Long enough to cross the headings between two parts of a list.
                let delay = time * 3 / 2;
                (Self::Gap(r, now + delay + time), Some((time, delay)))
            }
            _ => (self, None),
        }
    }
    fn hide(self, now: Instant, time: Duration) -> (Self, Option<Duration>) {
        if time.is_zero() {
            return match self {
                Self::Hidden => (Self::Hidden, None),
                _ => (Self::Hidden, Some(Duration::ZERO)),
            };
        }
        match self {
            Self::At(_) => (Self::Fading(now + time), Some(time)),
            Self::Gap(_, until) if now < until => (Self::Fading(now + time), Some(time)),
            Self::Gap(_, _) => (Self::Hidden, None),
            Self::Fading(until) if now >= until => (Self::Hidden, None),
            Self::Hidden | Self::Fading(_) => (self, None),
        }
    }
    fn step(self, now: Instant, target: Rect, check_nearby: bool, spring: bool) -> (Self, RowStep) {
        if matches!(self, Self::At(r) if r == target) {
            return (Self::At(target), RowStep::Stay);
        }
        if let Some(old) = self.previous(now) {
            if spring && (!check_nearby || nearby(old, target)) {
                return (Self::At(target), RowStep::Glide { from: old, cancel_fade: matches!(self, Self::Gap(..)) });
            }
        }
        let fade_from_zero = check_nearby || !matches!(self, Self::At(_));
        (Self::At(target), RowStep::Appear { fade_from_zero })
    }
}

/// Compare empty space, not centres. A button can be anywhere inside a long row.
/// Equal tiles reach to the third one on either axis, and rows across the headings of the next part.
pub fn nearby(a: Rect, b: Rect) -> bool {
    let gap = |x: f32, w: f32, y: f32, h: f32| (x - y - h).max(y - x - w) <= 2.0 * w.min(h).max(0.0);
    gap(a.x, a.w, b.x, b.w) && gap(a.y, a.h, b.y, b.h)
}

#[test]
fn rows_bridge_a_gap_only_until_the_fade_ends() {
    let now = Instant::now();
    let t = Duration::from_millis(150);
    let r = rect(0.0, 0.0, 240.0, 26.0);
    let near = r.offset(0.0, 33.0);
    let far = r.offset(0.0, 420.0);

    // Leaving once arms a delayed fade; repeating leave during the gap does not restart it.
    let (gap, cmd) = Row::At(r).leave(now, t);
    assert_eq!(cmd, Some((t, t * 3 / 2)));
    assert_eq!(gap.leave(now + Duration::from_millis(30), t), (gap, None));
    assert_eq!(gap.previous(now + Duration::from_millis(50)), Some(r));
    assert_eq!(gap.previous(now + Duration::from_millis(140)), Some(r));
    assert_eq!(gap.previous(now + Duration::from_millis(375)), None);
    assert_eq!(Row::Hidden.previous(now), None);

    // Returning to a nearby row or the same row during the gap glides and cancels the pending fade.
    assert_eq!(gap.step(now + Duration::from_millis(60), near, true, true), (Row::At(near), RowStep::Glide { from: r, cancel_fade: true }));
    assert_eq!(gap.step(now + Duration::from_millis(60), r, true, true), (Row::At(r), RowStep::Glide { from: r, cancel_fade: true }));

    // A far jump or expired gap cancels any pending fade and appears in place from zero.
    assert_eq!(gap.step(now + Duration::from_millis(60), far, true, true), (Row::At(far), RowStep::Appear { fade_from_zero: true }));
    assert_eq!(gap.step(now + Duration::from_millis(380), near, true, true), (Row::At(near), RowStep::Appear { fade_from_zero: true }));

    // Hiding (scroll, surface exit, swap) immediately invalidates the stale destination.
    let (fading, cut) = Row::At(r).hide(now, t);
    assert_eq!(cut, Some(t));
    assert_eq!(fading.previous(now + Duration::from_millis(10)), None);
    assert_eq!(fading.step(now + Duration::from_millis(10), near, true, true), (Row::At(near), RowStep::Appear { fade_from_zero: true }));
    assert_eq!(fading.hide(now + Duration::from_millis(10), Duration::ZERO), (Row::Hidden, Some(Duration::ZERO)));
    assert_eq!(Row::Hidden.hide(now, Duration::ZERO), (Row::Hidden, None));

    // Reduced motion leaves immediately without a gap.
    assert_eq!(Row::At(r).leave(now, Duration::ZERO), (Row::Hidden, Some((Duration::ZERO, Duration::ZERO))));

    // Unconditional `go` (rings, keyboard focus, dots) glides even across far jumps.
    assert_eq!(Row::At(r).step(now, far, false, true), (Row::At(far), RowStep::Glide { from: r, cancel_fade: false }));
    assert_eq!(Row::At(r).step(now, far, false, false), (Row::At(far), RowStep::Appear { fade_from_zero: false }));
}

#[test]
fn neighbours_can_have_different_shapes() {
    let r = rect(8.0, 6.0, 320.0, 26.0);
    // Neighbouring row, across a separator, across a heading, short row, button inside, button beside.
    for next in [
        r.offset(0.0, 26.0),
        r.offset(0.0, 33.0),
        r.offset(0.0, 56.0),
        r.offset(0.0, 76.0),
        rect(8.0, 36.0, 80.0, 30.0),
        rect(300.0, 7.0, 24.0, 24.0),
        rect(334.0, 7.0, 24.0, 24.0),
    ] {
        assert!(nearby(r, next) && nearby(next, r), "{next:?}");
    }
    // Opposite ends of a long list do not glide across the page.
    assert!(!nearby(r, r.offset(0.0, 400.0)));
    assert!(!nearby(r.offset(0.0, 400.0), r));

    // Tile grid including diagonal neighbours, and far tiles.
    let tile = rect(0.0, 0.0, 90.0, 86.0);
    assert!(nearby(tile, tile.offset(100.0, 0.0)));
    assert!(nearby(tile, tile.offset(0.0, 92.0)));
    assert!(nearby(tile, tile.offset(100.0, 92.0)));
    assert!(nearby(tile.offset(100.0, 92.0), tile));
    assert!(!nearby(tile, tile.offset(500.0, 92.0)));
}

/// Retarget an existing brush from its current composited colour.
pub fn recolor(brush: &CompositionBrush, col: Color, time: Duration) -> Result<()> {
    let brush: CompositionColorBrush = brush.cast()?;
    if time.is_zero() {
        return brush.SetColor(ui_color(col));
    }
    let c = brush.Compositor()?;
    let a = c.CreateColorKeyFrameAnimation()?;
    a.InsertKeyFrameWithEasingFunction(1.0, ui_color(col), &crate::glass::ease(&c)?)?;
    a.SetDuration(span(time))?;
    brush.StartAnimation(h!("Color"), &a)
}

impl Frame {
    /// `line`: thickness of the outline; 0 for a filled highlight.
    pub fn new(gfx: &Gfx, area: (f32, f32), line: f32, col: Color) -> Result<Frame> {
        let c = &gfx.compositor;
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(v2(area.0, area.1))?;
        visual.SetOpacity(0.0)?;
        // Without this its round corners have steps.
        visual.SetBorderMode(CompositionBorderMode::Soft)?;
        let geo = c.CreateRoundedRectangleGeometry()?;
        let shape = c.CreateSpriteShapeWithGeometry(&geo)?;
        if line > 0.0 {
            shape.SetStrokeThickness(line)?;
        }
        visual.Shapes()?.Append(&shape)?;
        let f = Frame { visual, geo, shape, line, row: Cell::new(Row::Hidden), radius: Cell::new(0.0), pressed: Cell::new(0.0), fitted: false };
        f.color(gfx, col)?;
        Ok(f)
    }
    pub fn color(&self, gfx: &Gfx, col: Color) -> Result<()> {
        let b = gfx.compositor.CreateColorBrushWithColor(ui_color(col))?;
        if self.line > 0.0 {
            self.shape.SetStrokeBrush(&b)
        } else {
            self.shape.SetFillBrush(&b)
        }
    }
    pub fn tint(&self, col: Color, time: Duration) -> Result<()> {
        let brush = if self.line > 0.0 { self.shape.StrokeBrush()? } else { self.shape.FillBrush()? };
        recolor(&brush, col, time)
    }
    pub fn at(&self) -> Option<Rect> {
        self.row.get().at()
    }
    /// Current visible rect and corner radius while showing or waiting inside a short row gap.
    pub fn active_rect(&self) -> Option<(Rect, f32)> {
        let r = self.row.get().previous(Instant::now())?;
        let by = self.pressed.get();
        Some((if by > 0.0 { r.inset(by, by) } else { r }, self.radius.get()))
    }
    /// Start at `(from, from_radius)` with full opacity and glide to `(to, to_radius)` on `on`.
    pub fn glide_from(&self, from: Rect, from_radius: f32, to: Rect, to_radius: f32, on: Spring) -> Result<()> {
        self.row.set(Row::At(to));
        self.pressed.set(0.0);
        let i = self.line / 2.0;
        let a = to.inset(i, i);
        let q = (to_radius - i).max(0.0).min(a.w / 2.0).min(a.h / 2.0);
        self.radius.set(q);
        let old = from.inset(i, i);
        let old_q = (from_radius - i).max(0.0).min(old.w / 2.0).min(old.h / 2.0);
        self.geo.SetCornerRadius(v2(old_q, old_q))?;
        self.geo.SetOffset(v2(old.x, old.y))?;
        if !self.fitted { self.geo.SetSize(v2(old.w, old.h))?; }
        self.visual.SetOpacity(1.0)?;
        put(&self.visual, h!("Opacity"), 1.0)?;
        let rk = Spring::new(on.omega, on.zeta.max(1.0));
        for n in [h!("CornerRadius.X"), h!("CornerRadius.Y")] {
            go(&self.geo, n, Some(old_q), q, Some(rk), Duration::ZERO)?;
        }
        for ((name, value), (_, prev)) in self.parts(a).zip(self.parts(old)) {
            go(&self.geo, name, Some(prev), value, Some(on), Duration::ZERO)?;
        }
        Ok(())
    }
    /// Place the frame at `(r, radius)` immediately with full opacity and no animation.
    pub fn snap(&self, r: Rect, radius: f32) -> Result<()> {
        self.row.set(Row::At(r));
        self.pressed.set(0.0);
        let i = self.line / 2.0;
        let a = r.inset(i, i);
        let q = (radius - i).max(0.0).min(a.w / 2.0).min(a.h / 2.0);
        self.radius.set(q);
        self.geo.SetCornerRadius(v2(q, q))?;
        for n in [h!("CornerRadius.X"), h!("CornerRadius.Y")] {
            put(&self.geo, n, q)?;
        }
        self.geo.SetOffset(v2(a.x, a.y))?;
        if !self.fitted { self.geo.SetSize(v2(a.w, a.h))?; }
        self.parts(a).into_iter().try_for_each(|(n, v)| put(&self.geo, n, v))?;
        self.visual.SetOpacity(1.0)?;
        put(&self.visual, h!("Opacity"), 1.0)
    }
    /// Keep equal margins as the surrounding glass opens and closes.
    pub fn fit_width(&mut self, clip: &CompositionRoundedRectangleGeometry) -> Result<()> {
        let fit = self.geo.Compositor()?.CreateExpressionAnimationWithExpression(
            h!("Max(0, pane.Size.X - 2 * this.Target.Offset.X)")
        )?;
        fit.SetReferenceParameter(h!("pane"), clip)?;
        self.geo.StartAnimation(h!("Size.X"), &fit)?;
        let origin = self.geo.Compositor()?.CreateExpressionAnimationWithExpression(h!("pane.Offset.X"))?;
        origin.SetReferenceParameter(h!("pane"), clip)?;
        self.visual.StartAnimation(h!("Offset.X"), &origin)?;
        self.fitted = true;
        Ok(())
    }

    /// Keep the last destination through a short gap between rows. The compositor
    /// owns the delayed fade. No polling, timer or extra repaint is needed.
    pub fn leave_row(&self, time: Duration) -> Result<()> {
        let (next, cmd) = self.row.get().leave(Instant::now(), time);
        self.row.set(next);
        if matches!(next, Row::Hidden) {
            self.pressed.set(0.0);
        }
        if let Some((dur, delay)) = cmd {
            fade(&self.visual, None, 0.0, dur, delay)?;
        }
        Ok(())
    }
    /// Glides to nearby rows/targets (bridging short gaps), or appears softly in place on far jumps.
    pub fn follow_row(&self, r: Rect, radius: f32, on: Option<Spring>, time: Duration) -> Result<()> {
        self.move_to(r, radius, on, time, true)
    }
    /// Glides when it is already showing, otherwise appears in place.
    pub fn go(&self, r: Rect, radius: f32, on: Option<Spring>, time: Duration) -> Result<()> {
        self.move_to(r, radius, on, time, false)
    }
    fn move_to(&self, r: Rect, radius: f32, on: Option<Spring>, time: Duration, check_nearby: bool) -> Result<()> {
        let (next, step) = self.row.get().step(Instant::now(), r, check_nearby, on.is_some());
        self.row.set(next);
        let i = self.line / 2.0;
        let a = r.inset(i, i);
        let q = (radius - i).max(0.0).min(a.w / 2.0).min(a.h / 2.0);
        let before = self.radius.replace(q);
        match step {
            RowStep::Stay => {
                if before != q {
                    match on {
                        Some(k) => {
                            let rk = Spring::new(k.omega, k.zeta.max(1.0));
                            for n in [h!("CornerRadius.X"), h!("CornerRadius.Y")] {
                                go(&self.geo, n, None, q, Some(rk), Duration::ZERO)?;
                            }
                        }
                        None => {
                            self.geo.SetCornerRadius(v2(q, q))?;
                            for n in [h!("CornerRadius.X"), h!("CornerRadius.Y")] {
                                put(&self.geo, n, q)?;
                            }
                        }
                    }
                }
            }
            RowStep::Glide { from, cancel_fade } => {
                let k = on.unwrap();
                if cancel_fade {
                    fade(&self.visual, None, 1.0, time, Duration::ZERO)?;
                }
                // A vertical pass across equal rows only changes Y. Leave
                // any in-flight motion on the other axes entirely alone.
                let inset = i + self.pressed.replace(0.0);
                let old = from.inset(inset, inset);
                if before != q {
                    let rk = Spring::new(k.omega, k.zeta.max(1.0));
                    for n in [h!("CornerRadius.X"), h!("CornerRadius.Y")] {
                        go(&self.geo, n, None, q, Some(rk), Duration::ZERO)?;
                    }
                }
                for ((name, value), (_, prev)) in self.parts(a).zip(self.parts(old)) {
                    if value != prev {
                        go(&self.geo, name, None, value, Some(k), Duration::ZERO)?;
                    }
                }
            }
            RowStep::Appear { fade_from_zero } => {
                self.pressed.set(0.0);
                self.geo.SetCornerRadius(v2(q, q))?;
                for n in [h!("CornerRadius.X"), h!("CornerRadius.Y")] {
                    put(&self.geo, n, q)?;
                }
                self.geo.SetOffset(v2(a.x, a.y))?;
                if !self.fitted { self.geo.SetSize(v2(a.w, a.h))?; }
                self.parts(a).into_iter().try_for_each(|(n, v)| put(&self.geo, n, v))?;
                if fade_from_zero {
                    fade(&self.visual, Some(0.0), 1.0, time, Duration::ZERO)?;
                }
            }
        }
        Ok(())
    }
    fn shape_to(&self, a: Rect, on: Spring) -> Result<()> {
        self.parts(a).into_iter().try_for_each(|(n, v)| go(&self.geo, n, None, v, Some(on), Duration::ZERO))
    }
    fn parts(&self, a: Rect) -> impl Iterator<Item = (&'static HSTRING, f32)> {
        [(h!("Offset.X"), a.x), (h!("Offset.Y"), a.y), (h!("Size.Y"), a.h), (h!("Size.X"), a.w)]
            .into_iter().take(if self.fitted { 3 } else { 4 })
    }
    /// Draw in by `by` under a finger, and out again with 0.
    pub fn squeeze(&self, by: f32, on: Option<Spring>) -> Result<()> {
        let i = self.line / 2.0 + by;
        match (self.at(), on) {
            (Some(r), Some(s)) => {
                self.pressed.set(by);
                self.shape_to(r.inset(i, i), s)
            }
            _ => Ok(()),
        }
    }
    pub fn hide(&self, time: Duration) -> Result<()> {
        self.pressed.set(0.0);
        let (next, cut) = self.row.get().hide(Instant::now(), time);
        self.row.set(next);
        if let Some(dur) = cut {
            fade(&self.visual, None, 0.0, dur, Duration::ZERO)?;
        }
        Ok(())
    }
}

/// A bar with round ends that is painted once, and can be as long as `long` is wide without being painted again.
pub struct Pill {
    pub visual: ContainerVisual,
    long: CompositionRoundedRectangleGeometry,
    /// What it looks like now is the last one.
    faces: Vec<(Layer, SpriteVisual, CompositionNineGridBrush)>,
}
impl Pill {
    pub fn new(gfx: &Gfx, long: &CompositionRoundedRectangleGeometry) -> Result<Pill> {
        Ok(Pill { visual: gfx.compositor.CreateContainerVisual()?, long: long.clone(), faces: vec![] })
    }
    /// Paint it `high` pixels high, with everything on it `scale` times as large. What was there before stays under it until it has come, in `time`.
    pub fn paint(&mut self, gfx: &Rc<Gfx>, high: f32, scale: f32, time: Duration, draw: impl FnOnce(&mut Painter)) -> Result<()> {
        let c = &gfx.compositor;
        let kids = self.visual.Children()?;
        let keep = !time.is_zero() && !self.stale() && !self.faces.is_empty();
        for (_, v, _) in self.faces.drain(..self.faces.len() - keep as usize) {
            kids.Remove(&v)?;
        }
        let l = gfx.layer()?;
        // Never a pixel more by a rounding error.
        let units = |px: f32| (px - 0.001) / scale;
        l.paint(units((high / 2.0).ceil() * 2.0 + 2.0), units(high), scale, draw)?;
        l.stretch()?;
        let nine = c.CreateNineGridBrush()?;
        nine.SetSource(l.brush())?;
        nine.SetInsetsWithValues((high / 2.0).ceil(), 0.0, (high / 2.0).ceil(), 0.0)?;
        let v = c.CreateSpriteVisual()?;
        let size = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector2(long.Size.X, {high})")))?;
        size.SetReferenceParameter(h!("long"), &self.long)?;
        v.StartAnimation(h!("Size"), &size)?;
        v.SetBorderMode(CompositionBorderMode::Soft)?;
        v.SetBrush(&nine)?;
        kids.InsertAtTop(&v)?;
        if let Some((_, old, _)) = self.faces.last() {
            fade(&v, Some(0.0), 1.0, time, Duration::ZERO)?;
            // Two edges over one another would be a hard one.
            fade(old, Some(1.0), 0.0, Duration::from_millis(1), time)?;
        }
        self.faces.push((l, v, nine));
        Ok(())
    }
    pub fn stale(&self) -> bool {
        self.faces.last().is_some_and(|f| f.0.stale())
    }
    /// See `soft_edges`; without `list` it is as it was painted.
    pub fn soften(&self, gfx: &Gfx, list: Option<(&Visual, f32, f32, f32, f32)>) -> Result<()> {
        for (_, v, nine) in &self.faces {
            match list {
                Some((scroller, y, view, total, soft)) => {
                    let b = gfx.compositor.CreateMaskBrush()?;
                    b.SetSource(nine)?;
                    b.SetMask(&edges_of(gfx, scroller, y, view, total, soft, EdgeMode::Scrolled)?)?;
                    v.SetBrush(&b)?;
                }
                None => v.SetBrush(nine)?,
            }
        }
        Ok(())
    }
}

/// A narrow mark with round ends in one colour.
pub struct Mark {
    pub visual: SpriteVisual,
    color: CompositionColorBrush,
    shape: CompositionNineGridBrush,
    picture: Layer,
    wide: Cell<f32>,
}
impl Mark {
    pub fn new(gfx: &Rc<Gfx>, col: Color) -> Result<Mark> {
        let c = &gfx.compositor;
        let m = Mark { visual: c.CreateSpriteVisual()?, color: c.CreateColorBrushWithColor(ui_color(col))?, shape: c.CreateNineGridBrush()?, picture: gfx.layer()?, wide: Cell::new(0.0) };
        m.visual.SetBorderMode(CompositionBorderMode::Soft)?;
        Ok(m)
    }
    pub fn size(&self, w: f32, h: f32) -> Result<()> {
        self.visual.SetSize(v2(w, h))?;
        self.ensure_mask(w)
    }
    /// Initialize or refresh width mask without overwriting an animated `Size.Y`.
    pub fn prepare(&self, w: f32, init_h: f32) -> Result<()> {
        if self.wide.get() == 0.0 || self.picture.stale() {
            self.visual.SetSize(v2(w, init_h))?;
        } else {
            put(&self.visual, h!("Size.X"), w)?;
        }
        self.ensure_mask(w)
    }
    fn ensure_mask(&self, w: f32) -> Result<()> {
        if self.wide.get() == w && !self.picture.stale() {
            return Ok(());
        }
        self.wide.set(w);
        self.picture.paint(w, w + 2.0, 1.0, |p| p.exactly(|p| p.fill(p.area(), w / 2.0, Color::WHITE)))?;
        self.picture.stretch()?;
        self.shape.SetSource(self.picture.brush())?;
        self.shape.SetInsetsWithValues(0.0, w / 2.0, 0.0, w / 2.0)?;
        let b = self.visual.Compositor()?.CreateMaskBrush()?;
        b.SetSource(&self.color)?;
        b.SetMask(&self.shape)?;
        self.visual.SetBrush(&b)
    }
    pub fn tint(&self, col: Color, time: Duration) -> Result<()> {
        recolor(&self.color.cast()?, col, time)
    }
}

/// Bars that dance to the music.
pub struct Wave {
    pub visual: ShapeVisual,
    props: CompositionPropertySet,
    shapes: Vec<CompositionSpriteShape>,
}
const BAR: [&HSTRING; 5] = [h!("a"), h!("b"), h!("c"), h!("d"), h!("e")];

impl Wave {
    pub fn new(gfx: &Gfx, r: Rect, col: Color) -> Result<Wave> {
        let c = &gfx.compositor;
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(v2(r.w, r.h))?;
        visual.SetOffset(v3(r.x, r.y))?;
        visual.SetBorderMode(CompositionBorderMode::Soft)?;
        let props = c.CreatePropertySet()?;
        let step = r.w / BAR.len() as f32;
        let w = (step * 0.62).round().max(2.0);
        let mut shapes = vec![];
        for (i, n) in BAR.iter().enumerate() {
            props.InsertScalar(n, 0.0)?;
            let geo = c.CreateRoundedRectangleGeometry()?;
            geo.SetCornerRadius(v2(w / 2.0, w / 2.0))?;
            let x = (i as f32 * step + (step - w) / 2.0).round();
            let tall = format!("({w} + ({} - {w}) * p.{n})", r.h);
            for (name, e) in [(h!("Size"), format!("Vector2({w}, {tall})")), (h!("Offset"), format!("Vector2({x}, ({} - {tall}) / 2)", r.h))] {
                let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?;
                e.SetReferenceParameter(h!("p"), &props)?;
                geo.StartAnimation(name, &e)?;
            }
            let s = c.CreateSpriteShapeWithGeometry(&geo)?;
            visual.Shapes()?.Append(&s)?;
            shapes.push(s);
        }
        let w = Wave { visual, props, shapes };
        w.color(gfx, col)?;
        Ok(w)
    }
    pub fn color(&self, gfx: &Gfx, col: Color) -> Result<()> {
        let b = gfx.compositor.CreateColorBrushWithColor(ui_color(col))?;
        self.shapes.iter().try_for_each(|s| s.SetFillBrush(&b))
    }
    pub fn tint(&self, col: Color, time: Duration) -> Result<()> {
        // All five bars use the same brush.
        recolor(&self.shapes[0].FillBrush()?, col, time)
    }
    /// Loudness of each bar, 0–1; it is reached in `time`.
    pub fn set(&self, levels: &[f32; 5], time: Duration) -> Result<()> {
        let c = self.props.Compositor()?;
        for (n, v) in BAR.iter().zip(levels) {
            let a = c.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrameWithEasingFunction(1.0, v.clamp(0.0, 1.0), &c.CreateLinearEasingFunction()?)?;
            a.SetDuration(span(time))?;
            self.props.StartAnimation(n, &a)?;
        }
        Ok(())
    }
}

/// A line of text too long for its place, passing by with soft edges.
pub struct Marquee {
    pub visual: SpriteVisual,
    _text: Layer,
    _mask: Layer,
}
impl Marquee {
    pub fn new(gfx: &Rc<Gfx>, r: Rect, scale: f32, text: &str, style: TextStyle) -> Result<Marquee> {
        let c = &gfx.compositor;
        // The edge on the left lies before the text, so its first letter is whole at rest.
        const SOFT: f32 = 8.0;
        let r = rect(r.x - SOFT * scale, r.y, r.w + SOFT * scale, r.h);
        let one = gfx.shared.measure(text, style.size, style.weight, None).0.ceil() + 36.0;
        let (w, h) = (r.w / scale, r.h / scale);
        let line = gfx.layer()?;
        line.paint(one + w, h, scale, |p| {
            p.text(text, rect(SOFT, 0.0, one, h), style);
            p.text(text, rect(SOFT + one, 0.0, one, h), style);
        })?;
        let mask = gfx.layer()?;
        mask.paint(w, h, scale, |p| {
            let white = Color::WHITE;
            p.fill_gradient(p.area(), 0.0, &[(0.0, white.alpha(0.0)), (SOFT / w, white), (0.9, white), (1.0, white.alpha(0.0))], true)
        })?;
        let b = c.CreateMaskBrush()?;
        b.SetSource(line.brush())?;
        b.SetMask(mask.brush())?;
        let visual = c.CreateSpriteVisual()?;
        visual.SetSize(v2(r.w, r.h))?;
        visual.SetOffset(v3(r.x, r.y))?;
        visual.SetBrush(&b)?;
        // Rest, pass by, rest again.
        let a = c.CreateScalarKeyFrameAnimation()?;
        let linear = c.CreateLinearEasingFunction()?;
        let (rest, go) = (3.0, one / 32.0);
        a.InsertKeyFrame(0.0, 0.0)?;
        a.InsertKeyFrame(rest / (rest + go), 0.0)?;
        a.InsertKeyFrameWithEasingFunction(1.0, -(one * scale).round(), &linear)?;
        a.SetDuration(span(Duration::from_secs_f32(rest + go)))?;
        a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        line.brush().StartAnimation(h!("Offset.X"), &a)?;
        Ok(Marquee { visual, _text: line, _mask: mask })
    }
}

enum EdgeMode<'a> {
    Scrolled,
    Moving(&'a Visual),
    Viewport(&'a Visual),
}

/// Let a strip of scrolled content fade out at the edges of its view instead of being cut off.
/// `scroller` moves the strips, `y` is the strip's place on it, `view` and `total` are heights.
pub fn soft_edges(gfx: &Gfx, strip: &Layer, scroller: &Visual, y: f32, view: f32, total: f32, soft: f32) -> Result<()> {
    strip_edges(gfx, strip, scroller, y, view, total, soft, EdgeMode::Scrolled)
}
/// An icon or label can start in view even when its destination is below the fold.
pub fn moving_edges(gfx: &Gfx, strip: &Layer, scroller: &Visual, tile_y: f32, view: f32, total: f32, soft: f32) -> Result<()> {
    let visual: Visual = strip.visual.cast()?;
    strip_edges(gfx, strip, scroller, tile_y, view, total, soft, EdgeMode::Moving(&visual))
}
/// Soft scroll edges for a layer sitting at origin inside a moving `holder` inside `scroller`.
pub fn holder_edges(gfx: &Gfx, strip: &Layer, scroller: &Visual, holder: &Visual, view: f32, total: f32, soft: f32) -> Result<()> {
    strip_edges(gfx, strip, scroller, 0.0, view, total, soft, EdgeMode::Moving(holder))
}
/// Soft scroll edges for a layer moving in viewport coordinates inside `carrier` (outside `scroller`).
pub fn viewport_edges(gfx: &Gfx, strip: &Layer, scroller: &Visual, carrier: &Visual, child_y: f32, view: f32, total: f32, soft: f32) -> Result<()> {
    strip_edges(gfx, strip, scroller, child_y, view, total, soft, EdgeMode::Viewport(carrier))
}
/// Soft scroll edges for a sprite whose moving `carrier` shifts it inside `scroller`.
pub fn carried_edges(gfx: &Gfx, target: &SpriteVisual, source: &CompositionSurfaceBrush, scroller: &Visual, carrier: &Visual, y: f32, view: f32, total: f32, soft: f32) -> Result<()> {
    let b = gfx.compositor.CreateMaskBrush()?;
    b.SetSource(source)?;
    b.SetMask(&edges_of(gfx, scroller, y, view, total, soft, EdgeMode::Moving(carrier))?)?;
    target.SetBrush(&b)
}
/// Soft scroll edges for any brush (such as a nine-grid brush) on a visual at `y` inside `scroller`.
pub fn mask_edges(gfx: &Gfx, target: &SpriteVisual, source: &CompositionBrush, scroller: &Visual, y: f32, view: f32, total: f32, soft: f32) -> Result<()> {
    let b = gfx.compositor.CreateMaskBrush()?;
    b.SetSource(source)?;
    b.SetMask(&edges_of(gfx, scroller, y, view, total, soft, EdgeMode::Scrolled)?)?;
    target.SetBrush(&b)
}
fn strip_edges(gfx: &Gfx, strip: &Layer, scroller: &Visual, y: f32, view: f32, total: f32, soft: f32, mode: EdgeMode<'_>) -> Result<()> {
    let b = gfx.compositor.CreateMaskBrush()?;
    b.SetSource(strip.brush())?;
    b.SetMask(&edges_of(gfx, scroller, y, view, total, soft, mode)?)?;
    strip.visual.SetBrush(&b)
}
fn edges_of(gfx: &Gfx, scroller: &Visual, y: f32, view: f32, total: f32, soft: f32, mode: EdgeMode<'_>) -> Result<CompositionLinearGradientBrush> {
    let c = &gfx.compositor;
    let g = c.CreateLinearGradientBrush()?;
    g.SetMappingMode(CompositionMappingMode::Absolute)?;
    g.SetStartPoint(v2(0.0, 0.0))?;
    g.SetEndPoint(v2(0.0, view))?;
    let expr = |e: String| -> Result<ExpressionAnimation> {
        let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?;
        e.SetReferenceParameter(h!("s"), scroller)?;
        Ok(e)
    };
    // Nothing fades at an end that has been reached.
    let top = format!("Clamp(-s.Offset.Y, 0, {soft}) / {view}");
    let bottom = format!("1 - Clamp({total} - {view} + s.Offset.Y, 0, {soft}) / {view}");
    for (a, at) in [(0.0, None), (1.0, Some(top)), (1.0, Some(bottom)), (0.0, None)] {
        let last = g.ColorStops()?.Size()? == 3;
        let s = c.CreateColorGradientStopWithOffsetAndColor(last as u8 as f32, ui_color(Color::WHITE.alpha(a)))?;
        if let Some(e) = at {
            s.StartAnimation(h!("Offset"), &expr(e)?)?;
        }
        g.ColorStops()?.Append(&s)?;
    }
    let offset = match mode {
        EdgeMode::Moving(icon) => {
            let e = expr(format!("Vector2(0, -s.Offset.Y - {y} - icon.Offset.Y)"))?;
            e.SetReferenceParameter(h!("icon"), icon)?;
            e
        }
        EdgeMode::Viewport(carrier) => {
            let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector2(0, -{y} - carrier.Offset.Y)")))?;
            e.SetReferenceParameter(h!("carrier"), carrier)?;
            e
        }
        EdgeMode::Scrolled => expr(format!("Vector2(0, -s.Offset.Y - {y})"))?,
    };
    g.StartAnimation(h!("Offset"), &offset)?;
    Ok(g)
}

/// The blinking line in a text field.
pub struct Caret {
    pub visual: SpriteVisual,
}
impl Caret {
    pub fn new(gfx: &Gfx, col: Color) -> Result<Caret> {
        let visual = gfx.compositor.CreateSpriteVisual()?;
        visual.SetBrush(&gfx.compositor.CreateColorBrushWithColor(ui_color(col))?)?;
        Ok(Caret { visual })
    }
    /// Every move starts the blink over, so it is always visible while typing.
    pub fn place(&self, r: Rect) -> Result<()> {
        self.visual.SetOffset(v3(r.x.round(), r.y.round()))?;
        self.visual.SetSize(v2(r.w.max(1.0).round(), r.h.round()))?;
        let c = self.visual.Compositor()?;
        let a = c.CreateScalarKeyFrameAnimation()?;
        let step = c.CreateStepEasingFunctionWithStepCount(1)?;
        a.InsertKeyFrame(0.0, 1.0)?;
        a.InsertKeyFrameWithEasingFunction(0.5, 0.0, &step)?;
        a.InsertKeyFrameWithEasingFunction(1.0, 1.0, &step)?;
        a.SetDuration(span(Duration::from_millis(1060)))?;
        a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        self.visual.StartAnimation(h!("Opacity"), &a)
    }
}

/// How far the pointer reaches: icons near it grow. One per bar.
pub struct Lens {
    pub props: CompositionPropertySet,
}
impl Lens {
    pub fn new(gfx: &Gfx) -> Result<Lens> {
        let props = gfx.compositor.CreatePropertySet()?;
        props.InsertScalar(h!("x"), 0.0)?;
        props.InsertScalar(h!("k"), 0.0)?;
        Ok(Lens { props })
    }
    /// Let a visual centred at `x` (in the lens' coordinates) grow up to `max` times.
    pub fn attach(&self, v: &Visual, reach: f32, max: f32) -> Result<()> {
        self.attach_axis(v, reach, max, false)
    }
    /// The pointer and the icon centre are measured along the bar.
    pub fn attach_axis(&self, v: &Visual, reach: f32, max: f32, vertical: bool) -> Result<()> {
        let c = v.Compositor()?;
        let axis = if vertical { "Y" } else { "X" };
        let near = format!("Max(0, 1 - Abs(this.Target.Offset.{axis} + this.Target.Size.{axis} / 2 - l.x) / r)");
        let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3(1 + l.k * m * {near} * {near} * (3 - 2 * {near}), 1 + l.k * m * {near} * {near} * (3 - 2 * {near}), 1)")))?;
        e.SetReferenceParameter(h!("l"), &self.props)?;
        e.SetScalarParameter(h!("r"), reach)?;
        e.SetScalarParameter(h!("m"), max - 1.0)?;
        v.StartAnimation(h!("Scale"), &e)
    }
    pub fn follow(&self, x: f32) -> Result<()> {
        self.props.InsertScalar(h!("x"), x)
    }
    /// 1 while the pointer is over the bar, 0 otherwise.
    pub fn strength(&self, k: f32, time: Duration) -> Result<()> {
        let c = self.props.Compositor()?;
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(1.0, k)?;
        a.SetDuration(span(time.max(Duration::from_millis(1))))?;
        self.props.StartAnimation(h!("k"), &a)
    }
}

/// Desired motion state of the vinyl record on the music island.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpinWant {
    /// Turn evenly (~1 turn in 8 s), easing in smoothly if starting from rest or coasting.
    Spin,
    /// Ease to a stop and keep the final angle, leaving no running animation.
    EaseStop,
    /// Stop immediately at the current angle with no running animation.
    Freeze,
}

/// All conditions deciding whether the music island's disc should turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpinContext {
    pub enabled: bool,
    /// `music = full`, `music = cover` or `music = small`.
    pub record_view: bool,
    pub media_pill: bool,
    pub has_art: bool,
    pub playing: bool,
    /// False when the screen is off or the session is locked.
    pub visible: bool,
    pub game: bool,
    /// True when a full-screen window covers this screen.
    pub covered: bool,
    /// True when the bar on this screen currently shows the music island.
    pub pill_shown: bool,
    /// False when animations are turned off in Windows or in the settings.
    pub animations: bool,
}

/// Decide whether the record spins, eases to a stop, or freezes with zero running animation.
pub fn record_spin_want(c: SpinContext) -> SpinWant {
    if !c.enabled || !c.record_view || !c.media_pill || !c.has_art {
        return SpinWant::Freeze;
    }
    if !c.animations || !c.visible || c.game || c.covered || !c.pill_shown {
        return SpinWant::Freeze;
    }
    if c.playing {
        SpinWant::Spin
    } else {
        SpinWant::EaseStop
    }
}

/// Compositor command emitted by [`RecordSpin::set`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpinAction {
    Noop,
    /// Start one linear forever rotation on the outer visual and a short finite ease-in offset on the inner visual.
    Spin { start: f32, period: Duration, offset_end: f32, ramp: Duration },
    /// Start a short finite quadratic ease-out on the outer visual and zero the inner offset.
    EaseStop { start: f32, end: f32, dur: Duration },
    /// Immediately fix both visuals at the current angle with no running animation.
    Freeze { angle: f32 },
}

#[derive(Clone, Copy, Debug)]
enum SpinPhase {
    Still { angle: f32 },
    Spinning { since: Instant, start_angle: f32, speed: f32, deficit: f32, ramp: f32 },
    Stopping { since: Instant, start_angle: f32, end_angle: f32, dur: f32 },
}

/// Pure analytical model of a spinning record's angle and angular velocity (degrees, deg/s).
/// Uses the exact quadratic curve `2u - u^2` (cubic Bezier `(1/3, 2/3), (2/3, 1)`) so the
/// compositor's motion and interrupted angle/velocity match without polling or timers.
#[derive(Clone, Copy, Debug)]
pub struct RecordSpin {
    state: SpinPhase,
}

impl Default for RecordSpin {
    fn default() -> Self {
        Self::new()
    }
}

impl RecordSpin {
    pub fn new() -> Self {
        Self { state: SpinPhase::Still { angle: 0.0 } }
    }
    /// Current `(angle_deg, velocity_deg_per_sec)` at `now`.
    pub fn sample(&self, now: Instant) -> (f32, f32) {
        match self.state {
            SpinPhase::Still { angle } => (angle.rem_euclid(360.0), 0.0),
            SpinPhase::Spinning { since, start_angle, speed, deficit, ramp } => {
                let t = now.saturating_duration_since(since).as_secs_f32();
                if ramp > 1e-4 && t < ramp {
                    let u = t / ramp;
                    let offset = -0.5 * deficit * ramp * (2.0 * u - u * u);
                    ((start_angle + speed * t + offset).rem_euclid(360.0), speed - deficit * (1.0 - u))
                } else {
                    let offset = -0.5 * deficit * ramp;
                    ((start_angle + speed * t + offset).rem_euclid(360.0), speed)
                }
            }
            SpinPhase::Stopping { since, start_angle, end_angle, dur } => {
                let t = now.saturating_duration_since(since).as_secs_f32();
                if dur > 1e-4 && t < dur {
                    let u = t / dur;
                    let delta = end_angle - start_angle;
                    ((start_angle + delta * (2.0 * u - u * u)).rem_euclid(360.0), (2.0 * delta / dur) * (1.0 - u))
                } else {
                    (end_angle.rem_euclid(360.0), 0.0)
                }
            }
        }
    }
    /// Whether any compositor animation is currently active at `now`.
    pub fn running(&self, now: Instant) -> bool {
        match self.state {
            SpinPhase::Still { .. } => false,
            SpinPhase::Spinning { .. } => true,
            SpinPhase::Stopping { since, dur, .. } => now.saturating_duration_since(since).as_secs_f32() < dur,
        }
    }
    /// Transition toward `want`, returning the compositor animation to apply.
    pub fn set(&mut self, want: SpinWant, now: Instant, period: Option<Duration>, ramp: Duration) -> SpinAction {
        let want = match want {
            SpinWant::Spin if period.is_none_or(|p| p.is_zero()) => SpinWant::Freeze,
            SpinWant::EaseStop if ramp.is_zero() => SpinWant::Freeze,
            other => other,
        };
        match want {
            SpinWant::Spin => {
                if matches!(self.state, SpinPhase::Spinning { .. }) {
                    return SpinAction::Noop;
                }
                let period = period.unwrap();
                let speed = 360.0 / period.as_secs_f32();
                let (angle, v0) = self.sample(now);
                let deficit = (speed - v0).max(0.0);
                let ramp_secs = ramp.as_secs_f32() * (deficit / speed.max(1e-4));
                let offset_end = -0.5 * deficit * ramp_secs;
                let ramp_dur = if ramp_secs > 0.005 { Duration::from_secs_f32(ramp_secs) } else { Duration::ZERO };
                self.state = SpinPhase::Spinning {
                    since: now,
                    start_angle: angle,
                    speed,
                    deficit,
                    ramp: if ramp_dur.is_zero() { 0.0 } else { ramp_secs },
                };
                SpinAction::Spin { start: angle, period, offset_end: if ramp_dur.is_zero() { 0.0 } else { offset_end }, ramp: ramp_dur }
            }
            SpinWant::EaseStop => match self.state {
                SpinPhase::Still { .. } | SpinPhase::Stopping { .. } => SpinAction::Noop,
                SpinPhase::Spinning { speed, .. } => {
                    let (angle, v0) = self.sample(now);
                    let dur_secs = ramp.as_secs_f32() * (v0 / speed.max(1e-4));
                    if dur_secs <= 0.005 || v0 <= 0.1 {
                        self.state = SpinPhase::Still { angle };
                        return SpinAction::Freeze { angle };
                    }
                    let end = angle + 0.5 * v0 * dur_secs;
                    self.state = SpinPhase::Stopping { since: now, start_angle: angle, end_angle: end, dur: dur_secs };
                    SpinAction::EaseStop { start: angle, end, dur: Duration::from_secs_f32(dur_secs) }
                }
            },
            SpinWant::Freeze => match self.state {
                SpinPhase::Still { .. } => SpinAction::Noop,
                SpinPhase::Stopping { since, end_angle, dur, .. } if now.saturating_duration_since(since).as_secs_f32() >= dur => {
                    self.state = SpinPhase::Still { angle: end_angle.rem_euclid(360.0) };
                    SpinAction::Noop
                }
                _ => {
                    let (angle, _) = self.sample(now);
                    self.state = SpinPhase::Still { angle };
                    SpinAction::Freeze { angle }
                }
            },
        }
    }
}

/// An album cover rendered as a round record and rotated in the compositor via `RotationAngleInDegrees`.
pub struct Record {
    pub visual: ContainerVisual,
    layer: Layer,
    spin: Cell<RecordSpin>,
}

impl Record {
    pub fn angle(&self) -> f32 {
        self.spin.get().sample(Instant::now()).0
    }
    pub fn new(gfx: &Rc<Gfx>, r: Rect, angle: f32) -> Result<Record> {
        let c = &gfx.compositor;
        let visual = c.CreateContainerVisual()?;
        visual.SetBorderMode(CompositionBorderMode::Soft)?;
        let layer = gfx.layer()?;
        layer.visual.SetBorderMode(CompositionBorderMode::Soft)?;
        visual.Children()?.InsertAtTop(&layer.visual)?;
        visual.SetRotationAngleInDegrees(angle)?;
        let rec = Record { visual, layer, spin: Cell::new(RecordSpin { state: SpinPhase::Still { angle } }) };
        rec.place(r)?;
        Ok(rec)
    }
    pub fn place(&self, r: Rect) -> Result<()> {
        let sz = v2(r.w, r.h);
        let center = v3(r.w / 2.0, r.h / 2.0);
        self.visual.SetOffset(v3(r.x, r.y))?;
        self.visual.SetSize(sz)?;
        self.visual.SetCenterPoint(center)?;
        self.layer.visual.SetSize(sz)?;
        self.layer.visual.SetCenterPoint(center)
    }
    pub fn paint(&self, w: f32, h: f32, scale: f32, px_size: Rect, time: Duration, draw: impl FnOnce(&mut Painter)) -> Result<()> {
        self.layer.turn(w, h, scale, time, draw)?;
        self.layer.stretch()?;
        self.layer.visual.SetSize(v2(px_size.w, px_size.h))
    }
    pub fn stale(&self) -> bool {
        self.layer.stale()
    }
    pub fn settle(&self, now: Instant) -> Option<Instant> {
        self.layer.settle(now)
    }
    pub fn set_spin(&self, want: SpinWant, period: Option<Duration>, ramp: Duration) -> Result<()> {
        let now = Instant::now();
        let c = self.visual.Compositor()?;
        let mut spin = self.spin.get();
        let action = spin.set(want, now, period, ramp);
        self.spin.set(spin);
        match action {
            SpinAction::Noop => Ok(()),
            SpinAction::Spin { start, period, offset_end, ramp } => {
                let a = c.CreateScalarKeyFrameAnimation()?;
                let linear = c.CreateLinearEasingFunction()?;
                a.InsertKeyFrame(0.0, start)?;
                a.InsertKeyFrameWithEasingFunction(1.0, start + 360.0, &linear)?;
                a.SetDuration(span(period))?;
                a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                self.visual.StartAnimation(h!("RotationAngleInDegrees"), &a)?;
                if !ramp.is_zero() && offset_end.abs() > 0.01 {
                    let b = c.CreateScalarKeyFrameAnimation()?;
                    let quad = c.CreateCubicBezierEasingFunction(v2(1.0 / 3.0, 2.0 / 3.0), v2(2.0 / 3.0, 1.0))?;
                    b.InsertKeyFrame(0.0, 0.0)?;
                    b.InsertKeyFrameWithEasingFunction(1.0, offset_end, &quad)?;
                    b.SetDuration(span(ramp))?;
                    self.layer.visual.StartAnimation(h!("RotationAngleInDegrees"), &b)
                } else {
                    self.layer.visual.SetRotationAngleInDegrees(0.0)?;
                    put(&self.layer.visual, h!("RotationAngleInDegrees"), 0.0)
                }
            }
            SpinAction::EaseStop { start, end, dur } => {
                let a = c.CreateScalarKeyFrameAnimation()?;
                let quad = c.CreateCubicBezierEasingFunction(v2(1.0 / 3.0, 2.0 / 3.0), v2(2.0 / 3.0, 1.0))?;
                a.InsertKeyFrame(0.0, start)?;
                a.InsertKeyFrameWithEasingFunction(1.0, end, &quad)?;
                a.SetDuration(span(dur))?;
                self.visual.StartAnimation(h!("RotationAngleInDegrees"), &a)?;
                self.layer.visual.SetRotationAngleInDegrees(0.0)?;
                put(&self.layer.visual, h!("RotationAngleInDegrees"), 0.0)
            }
            SpinAction::Freeze { angle } => {
                self.visual.SetRotationAngleInDegrees(angle)?;
                put(&self.visual, h!("RotationAngleInDegrees"), angle)?;
                self.layer.visual.SetRotationAngleInDegrees(0.0)?;
                put(&self.layer.visual, h!("RotationAngleInDegrees"), 0.0)
            }
        }
    }
    pub fn freeze(&self) {
        let _ = self.set_spin(SpinWant::Freeze, None, Duration::ZERO);
    }
}

/// Desired state of a toast countdown ring in the compositor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RingWant {
    /// Animate `TrimEnd` linearly from `fraction` to `0.0` over `left` until `deadline`.
    Run { id: u64, fraction: f32, left: Duration, deadline: Instant },
    /// Hold `TrimEnd` still at `fraction` with no running animation.
    Hold { id: u64, fraction: f32 },
}

/// Compositor command emitted by [`RingState::set`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RingAction {
    Noop,
    Run { from: f32, dur: Duration },
    Hold { at: f32 },
}

/// Tracks what the compositor is currently doing for a [`CountdownRing`] so repeated
/// calls to `sync` never restart an already-running linear animation.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RingState {
    current: Option<RingWant>,
}

impl RingState {
    pub fn set(&mut self, want: RingWant) -> RingAction {
        let want = match want {
            RingWant::Run { id, fraction, left, .. } if left.is_zero() || fraction <= 0.002 => {
                RingWant::Hold { id, fraction: 0.0 }
            }
            RingWant::Run { id, fraction, left, deadline } => {
                RingWant::Run { id, fraction: fraction.clamp(0.0, 1.0), left, deadline }
            }
            RingWant::Hold { id, fraction } => {
                RingWant::Hold { id, fraction: fraction.clamp(0.0, 1.0) }
            }
        };
        let same = match (self.current, want) {
            (Some(RingWant::Run { id: a, deadline: da, .. }), RingWant::Run { id: b, deadline: db, .. }) => {
                a == b && da.max(db).saturating_duration_since(da.min(db)) < Duration::from_millis(5)
            }
            (Some(RingWant::Hold { id: a, fraction: fa }), RingWant::Hold { id: b, fraction: fb }) => {
                a == b && (fa - fb).abs() < 0.001
            }
            _ => false,
        };
        if same {
            return RingAction::Noop;
        }
        self.current = Some(want);
        match want {
            RingWant::Run { fraction, left, .. } => RingAction::Run { from: fraction, dur: left },
            RingWant::Hold { fraction, .. } => RingAction::Hold { at: fraction },
        }
    }
    pub fn reset(&mut self) {
        self.current = None;
    }
}

/// A circular countdown ring around a toast's close button, animated linearly in the compositor
/// via `CompositionEllipseGeometry::TrimEnd` with soft antialiased edges and no per-frame repaint.
pub struct CountdownRing {
    pub visual: ShapeVisual,
    track_geo: CompositionEllipseGeometry,
    track_shape: CompositionSpriteShape,
    arc_geo: CompositionEllipseGeometry,
    arc_shape: CompositionSpriteShape,
    width: Cell<f32>,
    state: Cell<RingState>,
}

impl CountdownRing {
    pub fn new(gfx: &Gfx, r: Rect, radius: f32, width: f32, col: Color, track: Color, initial: f32) -> Result<CountdownRing> {
        let c = &gfx.compositor;
        let visual = c.CreateShapeVisual()?;
        visual.SetBorderMode(CompositionBorderMode::Soft)?;
        let track_geo = c.CreateEllipseGeometry()?;
        let track_shape = c.CreateSpriteShapeWithGeometry(&track_geo)?;
        let arc_geo = c.CreateEllipseGeometry()?;
        arc_geo.SetTrimStart(0.0)?;
        arc_geo.SetTrimEnd(initial.clamp(0.0, 1.0))?;
        let arc_shape = c.CreateSpriteShapeWithGeometry(&arc_geo)?;
        arc_shape.SetRotationAngleInDegrees(-90.0)?;
        arc_shape.SetStrokeStartCap(CompositionStrokeCap::Round)?;
        arc_shape.SetStrokeEndCap(CompositionStrokeCap::Round)?;
        visual.Shapes()?.Append(&track_shape)?;
        visual.Shapes()?.Append(&arc_shape)?;
        let ring = CountdownRing {
            visual,
            track_geo,
            track_shape,
            arc_geo,
            arc_shape,
            width: Cell::new(width),
            state: Cell::new(RingState::default()),
        };
        ring.place(r, radius, width)?;
        ring.color(gfx, col, track)?;
        if initial <= 0.002 {
            ring.arc_shape.SetStrokeThickness(0.0)?;
        }
        Ok(ring)
    }
    pub fn place(&self, r: Rect, radius: f32, width: f32) -> Result<()> {
        let center = v2(r.w / 2.0, r.h / 2.0);
        let rad = v2(radius, radius);
        self.width.set(width);
        self.visual.SetOffset(v3(r.x, r.y))?;
        self.visual.SetSize(v2(r.w, r.h))?;
        self.track_geo.SetCenter(center)?;
        self.track_geo.SetRadius(rad)?;
        self.track_shape.SetStrokeThickness(width)?;
        self.arc_geo.SetCenter(center)?;
        self.arc_geo.SetRadius(rad)?;
        self.arc_shape.SetCenterPoint(center)?;
        let hidden = matches!(self.state.get().current, Some(RingWant::Hold { fraction, .. }) if fraction <= 0.002);
        self.arc_shape.SetStrokeThickness(if hidden { 0.0 } else { width })
    }
    pub fn color(&self, gfx: &Gfx, col: Color, track: Color) -> Result<()> {
        let c = &gfx.compositor;
        self.track_shape.SetStrokeBrush(&c.CreateColorBrushWithColor(ui_color(track))?)?;
        self.arc_shape.SetStrokeBrush(&c.CreateColorBrushWithColor(ui_color(col))?)
    }
    pub fn tint(&self, col: Color, track: Color, time: Duration) -> Result<()> {
        recolor(&self.track_shape.StrokeBrush()?, track, time)?;
        recolor(&self.arc_shape.StrokeBrush()?, col, time)
    }
    pub fn set(&self, want: RingWant) -> Result<()> {
        let mut s = self.state.get();
        let action = s.set(want);
        self.state.set(s);
        match action {
            RingAction::Noop => Ok(()),
            RingAction::Run { from, dur } => {
                self.arc_shape.SetStrokeThickness(self.width.get())?;
                let c = self.arc_geo.Compositor()?;
                let a = c.CreateScalarKeyFrameAnimation()?;
                let linear = c.CreateLinearEasingFunction()?;
                a.InsertKeyFrame(0.0, from)?;
                a.InsertKeyFrameWithEasingFunction(1.0, 0.0, &linear)?;
                a.SetDuration(span(dur.max(Duration::from_millis(1))))?;
                self.arc_geo.StartAnimation(h!("TrimEnd"), &a)
            }
            RingAction::Hold { at } => {
                self.arc_geo.SetTrimEnd(at)?;
                put(&self.arc_geo, h!("TrimEnd"), at)?;
                self.arc_shape.SetStrokeThickness(if at <= 0.002 { 0.0 } else { self.width.get() })
            }
        }
    }
    pub fn freeze(&self, at: f32) {
        let mut s = self.state.get();
        s.reset();
        self.state.set(s);
        let _ = self.arc_geo.SetTrimEnd(at.clamp(0.0, 1.0));
        let _ = put(&self.arc_geo, h!("TrimEnd"), at.clamp(0.0, 1.0));
    }
}

/// Desired display state of a small rounded progress bar on an app icon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BarMode {
    /// Indeterminate progress: a calm capsule gliding back and forth when `animated`,
    /// or a stationary centred bar when animations are off or the screen is hidden.
    Busy { animated: bool },
    /// Determinate progress in `0.0..=1.0`.
    Fill(f32),
}

/// Compositor command emitted by [`BarState::set`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BarAction {
    Noop,
    /// Run a looping ease-in-out compositor animation sliding the capsule across the track.
    BusyLoop { seg_w: f32, travel: f32, animate: bool },
    /// Hold a stationary centred capsule with no running compositor animation.
    BusyStill { seg_x: f32, seg_w: f32 },
    /// Set determinate fill width, optionally springing from the current width on `motion.follow()`.
    Fill { fill_w: f32, animate: bool, reset_x: bool },
}

/// Pure state tracker for [`ProgressBar`] so repeated refreshes never restart a running
/// compositor animation or spring unnecessarily.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BarState {
    size: (f32, f32),
    mode: Option<BarMode>,
    period: Duration,
}

impl BarState {
    pub fn set(&mut self, w: f32, h: f32, mode: BarMode, period: Duration) -> BarAction {
        let w = w.max(0.0);
        let h = h.max(0.0);
        let mode = match mode {
            BarMode::Fill(v) => BarMode::Fill(if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }),
            other => other,
        };
        let same_size = (self.size.0 - w).abs() < 0.01 && (self.size.1 - h).abs() < 0.01;
        let same_mode = match (self.mode, mode) {
            (Some(BarMode::Busy { animated: a }), BarMode::Busy { animated: b }) => {
                a == b && (!a || self.period == period)
            }
            (Some(BarMode::Fill(a)), BarMode::Fill(b)) => (a - b).abs() < 0.0005,
            _ => false,
        };
        if same_size && same_mode {
            return BarAction::Noop;
        }
        let first = self.mode.is_none();
        let was_busy = matches!(self.mode, Some(BarMode::Busy { .. }));
        self.size = (w, h);
        self.mode = Some(mode);
        self.period = period;
        let seg_w = (w * 0.40).max(h).min(w);
        let travel = (w - seg_w).max(0.0);
        match mode {
            BarMode::Busy { animated: true } if travel > 0.5 && !period.is_zero() => {
                BarAction::BusyLoop { seg_w, travel, animate: !first }
            }
            BarMode::Busy { .. } => BarAction::BusyStill { seg_x: travel * 0.5, seg_w },
            BarMode::Fill(v) => {
                let fill_w = if v <= 0.001 { 0.0 } else { (w * v).max(h).min(w) };
                BarAction::Fill { fill_w, animate: !first, reset_x: first || was_busy }
            }
        }
    }
    pub fn is_busy(&self) -> bool {
        matches!(self.mode, Some(BarMode::Busy { .. }))
    }
    pub fn size(&self) -> (f32, f32) {
        self.size
    }
}

/// Thin rounded progress bar drawn inside an app icon with `ShapeVisual` and soft edges (no clip).
/// Fill changes glide on a spring; indeterminate `Busy` runs completely in the compositor.
pub struct ProgressBar {
    pub visual: ShapeVisual,
    track_geo: CompositionRoundedRectangleGeometry,
    track_shape: CompositionSpriteShape,
    fill_geo: CompositionRoundedRectangleGeometry,
    fill_shape: CompositionSpriteShape,
    state: Cell<BarState>,
    color: Cell<Color>,
    track: Cell<Color>,
}

impl ProgressBar {
    pub fn new(gfx: &Gfx, r: Rect, col: Color, track: Color) -> Result<ProgressBar> {
        let c = &gfx.compositor;
        let visual = c.CreateShapeVisual()?;
        visual.SetBorderMode(CompositionBorderMode::Soft)?;
        let track_geo = c.CreateRoundedRectangleGeometry()?;
        let track_shape = c.CreateSpriteShapeWithGeometry(&track_geo)?;
        let fill_geo = c.CreateRoundedRectangleGeometry()?;
        let fill_shape = c.CreateSpriteShapeWithGeometry(&fill_geo)?;
        visual.Shapes()?.Append(&track_shape)?;
        visual.Shapes()?.Append(&fill_shape)?;
        track_shape.SetFillBrush(&c.CreateColorBrushWithColor(ui_color(track))?)?;
        fill_shape.SetFillBrush(&c.CreateColorBrushWithColor(ui_color(col))?)?;
        let bar = ProgressBar {
            visual,
            track_geo,
            track_shape,
            fill_geo,
            fill_shape,
            state: Cell::new(BarState::default()),
            color: Cell::new(col),
            track: Cell::new(track),
        };
        bar.place(r)?;
        Ok(bar)
    }

    fn place(&self, r: Rect) -> Result<()> {
        let rad = v2(r.h / 2.0, r.h / 2.0);
        self.visual.SetOffset(v3(r.x, r.y))?;
        self.visual.SetSize(v2(r.w, r.h))?;
        self.track_geo.SetOffset(v2(0.0, 0.0))?;
        self.track_geo.SetSize(v2(r.w, r.h))?;
        self.track_geo.SetCornerRadius(rad)?;
        self.fill_geo.SetCornerRadius(rad)?;
        put(&self.fill_geo, h!("Size.Y"), r.h)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync(
        &self,
        r: Rect,
        mode: BarMode,
        col: Color,
        track: Color,
        spring: Option<Spring>,
        color_time: Duration,
        busy_period: Duration,
    ) -> Result<()> {
        if self.color.get() != col {
            recolor(&self.fill_shape.FillBrush()?, col, color_time)?;
            self.color.set(col);
        }
        if self.track.get() != track {
            recolor(&self.track_shape.FillBrush()?, track, color_time)?;
            self.track.set(track);
        }
        let mut s = self.state.get();
        let old_size = s.size();
        if (old_size.0 - r.w).abs() >= 0.01 || (old_size.1 - r.h).abs() >= 0.01 {
            self.place(r)?;
        } else {
            self.visual.SetOffset(v3(r.x, r.y))?;
        }
        let action = s.set(r.w, r.h, mode, busy_period);
        self.state.set(s);
        self.apply(action, spring, busy_period)
    }

    fn apply(&self, action: BarAction, spring: Option<Spring>, busy_period: Duration) -> Result<()> {
        match action {
            BarAction::Noop => Ok(()),
            BarAction::BusyLoop { seg_w, travel, animate } => {
                go(&self.fill_geo, h!("Size.X"), None, seg_w, spring.filter(|_| animate), Duration::ZERO)?;
                let c = self.fill_geo.Compositor()?;
                let a = c.CreateScalarKeyFrameAnimation()?;
                let ease = c.CreateCubicBezierEasingFunction(v2(0.42, 0.0), v2(0.58, 1.0))?;
                a.InsertKeyFrame(0.0, 0.0)?;
                a.InsertKeyFrameWithEasingFunction(0.5, travel, &ease)?;
                a.InsertKeyFrameWithEasingFunction(1.0, 0.0, &ease)?;
                a.SetDuration(span(busy_period.max(Duration::from_millis(600))))?;
                a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                self.fill_geo.StartAnimation(h!("Offset.X"), &a)
            }
            BarAction::BusyStill { seg_x, seg_w } => {
                put(&self.fill_geo, h!("Offset.X"), seg_x)?;
                put(&self.fill_geo, h!("Size.X"), seg_w)
            }
            BarAction::Fill { fill_w, animate, reset_x } => {
                let on = spring.filter(|_| animate);
                if reset_x {
                    go(&self.fill_geo, h!("Offset.X"), None, 0.0, on, Duration::ZERO)?;
                }
                go(&self.fill_geo, h!("Size.X"), None, fill_w, on, Duration::ZERO)
            }
        }
    }

    /// Pause or resume an indeterminate `Busy` loop without touching determinate fills.
    pub fn set_busy(&self, animated: bool, busy_period: Duration) -> Result<()> {
        let mut s = self.state.get();
        if !s.is_busy() {
            return Ok(());
        }
        let (w, h) = s.size();
        let action = s.set(w, h, BarMode::Busy { animated }, busy_period);
        self.state.set(s);
        self.apply(action, None, busy_period)
    }

    pub fn freeze(&self) {
        let _ = self.set_busy(false, Duration::ZERO);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing_ctx() -> SpinContext {
        SpinContext {
            enabled: true,
            record_view: true,
            media_pill: true,
            has_art: true,
            playing: true,
            visible: true,
            game: false,
            covered: false,
            pill_shown: true,
            animations: true,
        }
    }

    #[test]
    fn record_spin_want_respects_every_stop_condition() {
        let base = playing_ctx();
        assert_eq!(record_spin_want(base), SpinWant::Spin);
        // Pause eases smoothly to a stop.
        assert_eq!(record_spin_want(SpinContext { playing: false, ..base }), SpinWant::EaseStop);
        // Every non-visible / reduced / full-screen / disabled condition freezes immediately.
        assert_eq!(record_spin_want(SpinContext { enabled: false, ..base }), SpinWant::Freeze);
        assert_eq!(record_spin_want(SpinContext { record_view: false, ..base }), SpinWant::Freeze);
        assert_eq!(record_spin_want(SpinContext { media_pill: false, ..base }), SpinWant::Freeze);
        assert_eq!(record_spin_want(SpinContext { has_art: false, ..base }), SpinWant::Freeze);
        assert_eq!(record_spin_want(SpinContext { visible: false, ..base }), SpinWant::Freeze);
        assert_eq!(record_spin_want(SpinContext { game: true, ..base }), SpinWant::Freeze);
        assert_eq!(record_spin_want(SpinContext { covered: true, ..base }), SpinWant::Freeze);
        assert_eq!(record_spin_want(SpinContext { pill_shown: false, ..base }), SpinWant::Freeze);
        assert_eq!(record_spin_want(SpinContext { animations: false, ..base }), SpinWant::Freeze);
        // Even if paused, when screen is off or in a game, freeze immediately instead of animating.
        assert_eq!(record_spin_want(SpinContext { playing: false, visible: false, ..base }), SpinWant::Freeze);
        assert_eq!(record_spin_want(SpinContext { playing: false, game: true, ..base }), SpinWant::Freeze);
        assert_eq!(record_spin_want(SpinContext { playing: false, covered: true, ..base }), SpinWant::Freeze);
        assert_eq!(record_spin_want(SpinContext { playing: false, animations: false, ..base }), SpinWant::Freeze);
    }

    #[test]
    fn record_spin_turns_evenly_eases_on_and_off_and_keeps_angle() {
        let period = Duration::from_secs(8);
        let ramp = Duration::from_millis(550);
        let t0 = Instant::now();
        let mut s = RecordSpin::new();
        assert!(!s.running(t0));
        assert_eq!(s.sample(t0), (0.0, 0.0));

        // Start spinning: starts from 0 with velocity 0, accelerates to 45 deg/s by t = 0.55s.
        let act = s.set(SpinWant::Spin, t0, Some(period), ramp);
        assert!(matches!(act, SpinAction::Spin { start, .. } if start == 0.0));
        assert!(s.running(t0));
        assert_eq!(s.set(SpinWant::Spin, t0 + Duration::from_millis(200), Some(period), ramp), SpinAction::Noop);
        let (a_mid, v_mid) = s.sample(t0 + Duration::from_millis(275));
        assert!((v_mid - 22.5).abs() < 0.1 && a_mid > 0.0);
        let (a_steady, v_steady) = s.sample(t0 + ramp);
        assert!((v_steady - 45.0).abs() < 0.05);
        // One full 8 s turn later: returns to the exact same angle.
        let (a_turn, v_turn) = s.sample(t0 + ramp + period);
        assert!((a_turn - a_steady).abs() < 0.05 && (v_turn - 45.0).abs() < 0.05);

        // Pause at t = 2.55 s: eases to a stop without jumping, keeps final angle, stops running.
        let t_pause = t0 + Duration::from_millis(2550);
        let (a_before, v_before) = s.sample(t_pause);
        let stop = s.set(SpinWant::EaseStop, t_pause, Some(period), ramp);
        let SpinAction::EaseStop { start, end, dur } = stop else { panic!("expected EaseStop") };
        assert!((start - a_before).abs() < 1e-3 && end > start && (dur.as_secs_f32() - 0.55).abs() < 1e-3);
        let (a_after, v_after) = s.sample(t_pause);
        assert!((a_after - a_before).abs() < 1e-3 && (v_after - v_before).abs() < 0.1);
        assert!(s.running(t_pause + Duration::from_millis(200)));
        let t_rest = t_pause + Duration::from_secs(2);
        assert!(!s.running(t_rest));
        let (a_rest, v_rest) = s.sample(t_rest);
        assert!((a_rest - end.rem_euclid(360.0)).abs() < 1e-3 && v_rest == 0.0);

        // Resume from rest: starts from the exact kept angle with zero velocity jump.
        let resume = s.set(SpinWant::Spin, t_rest, Some(period), ramp);
        let SpinAction::Spin { start: r_start, .. } = resume else { panic!("expected Spin") };
        assert!((r_start - a_rest).abs() < 1e-3);
        let (a_res, v_res) = s.sample(t_rest);
        assert!((a_res - a_rest).abs() < 1e-3 && v_res.abs() < 0.05);

        // Interrupt mid-coast with immediate resume: C1 continuous.
        let t_p2 = t_rest + Duration::from_secs(3);
        let _ = s.set(SpinWant::EaseStop, t_p2, Some(period), ramp);
        let t_mid_coast = t_p2 + Duration::from_millis(200);
        let (ac, vc) = s.sample(t_mid_coast);
        assert!(vc > 5.0 && vc < 40.0);
        let _ = s.set(SpinWant::Spin, t_mid_coast, Some(period), ramp);
        let (ac2, vc2) = s.sample(t_mid_coast);
        assert!((ac2 - ac).abs() < 1e-2 && (vc2 - vc).abs() < 0.1);

        // Immediate freeze stops running at once and keeps current angle.
        let t_freeze = t_mid_coast + Duration::from_secs(1);
        let (af, _) = s.sample(t_freeze);
        let frz = s.set(SpinWant::Freeze, t_freeze, Some(period), ramp);
        assert!(matches!(frz, SpinAction::Freeze { angle } if (angle - af).abs() < 1e-2));
        assert!(!s.running(t_freeze));
        assert_eq!(s.set(SpinWant::Freeze, t_freeze + Duration::from_secs(5), Some(period), ramp), SpinAction::Noop);
    }

    #[test]
    fn countdown_ring_state_avoids_restarts_and_resumes_from_held_fraction() {
        let t0 = Instant::now();
        let d1 = t0 + Duration::from_secs(10);
        let mut s = RingState::default();
        assert_eq!(
            s.set(RingWant::Run { id: 1, fraction: 1.0, left: Duration::from_secs(10), deadline: d1 }),
            RingAction::Run { from: 1.0, dur: Duration::from_secs(10) }
        );
        // Same toast and deadline: compositor keeps running undisturbed.
        assert_eq!(
            s.set(RingWant::Run { id: 1, fraction: 0.7, left: Duration::from_secs(7), deadline: d1 }),
            RingAction::Noop
        );
        // Pointer enters toast at 60% left: hold cleanly without jumping back to full.
        assert_eq!(
            s.set(RingWant::Hold { id: 1, fraction: 0.6 }),
            RingAction::Hold { at: 0.6 }
        );
        assert_eq!(s.set(RingWant::Hold { id: 1, fraction: 0.6 }), RingAction::Noop);
        // Pointer leaves: resumes linearly from 0.6 over 6s.
        let d2 = t0 + Duration::from_secs(12);
        assert_eq!(
            s.set(RingWant::Run { id: 1, fraction: 0.6, left: Duration::from_secs(6), deadline: d2 }),
            RingAction::Run { from: 0.6, dur: Duration::from_secs(6) }
        );
        // A new toast replaces it and starts fresh from 1.0.
        assert_eq!(
            s.set(RingWant::Run { id: 2, fraction: 1.0, left: Duration::from_secs(5), deadline: t0 + Duration::from_secs(17) }),
            RingAction::Run { from: 1.0, dur: Duration::from_secs(5) }
        );
        // Zero remaining time collapses to Hold(0.0).
        assert_eq!(
            s.set(RingWant::Run { id: 2, fraction: 0.0, left: Duration::ZERO, deadline: t0 }),
            RingAction::Hold { at: 0.0 }
        );
    }

    #[test]
    fn progress_bar_state_avoids_busy_restarts_and_handles_reduced_motion() {
        let period = Duration::from_millis(1800);
        let mut s = BarState::default();
        // First Busy with animations starts the loop cleanly without springing width.
        let act = s.set(20.0, 3.0, BarMode::Busy { animated: true }, period);
        assert!(matches!(act, BarAction::BusyLoop { seg_w, travel, animate: false } if (seg_w - 8.0).abs() < 0.01 && (travel - 12.0).abs() < 0.01));
        // Repeated refresh with same size/mode is a no-op so the compositor loop keeps running.
        assert_eq!(s.set(20.0, 3.0, BarMode::Busy { animated: true }, period), BarAction::Noop);
        // Switching animations off holds a stationary centred bar.
        assert!(matches!(
            s.set(20.0, 3.0, BarMode::Busy { animated: false }, Duration::ZERO),
            BarAction::BusyStill { seg_x, seg_w } if (seg_x - 6.0).abs() < 0.01 && (seg_w - 8.0).abs() < 0.01
        ));
        assert_eq!(s.set(20.0, 3.0, BarMode::Busy { animated: false }, Duration::ZERO), BarAction::Noop);
        // Transition from Busy to determinate Fill springs both width and Offset.X back to 0.
        assert!(matches!(
            s.set(20.0, 3.0, BarMode::Fill(0.45), period),
            BarAction::Fill { fill_w, animate: true, reset_x: true } if (fill_w - 9.0).abs() < 0.01
        ));
        // Subsequent determinate updates spring width only and skip identical values.
        assert_eq!(s.set(20.0, 3.0, BarMode::Fill(0.45), period), BarAction::Noop);
        assert!(matches!(
            s.set(20.0, 3.0, BarMode::Fill(0.70), period),
            BarAction::Fill { fill_w, animate: true, reset_x: false } if (fill_w - 14.0).abs() < 0.01
        ));
        // Tiny non-zero values clamp up to the bar's height so rounded ends stay intact; zero collapses to 0.
        assert!(matches!(
            s.set(20.0, 3.0, BarMode::Fill(0.02), period),
            BarAction::Fill { fill_w, .. } if (fill_w - 3.0).abs() < 0.01
        ));
        assert!(matches!(
            s.set(20.0, 3.0, BarMode::Fill(0.0), period),
            BarAction::Fill { fill_w, .. } if fill_w == 0.0
        ));
    }
}
