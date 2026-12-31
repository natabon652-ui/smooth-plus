//! A piece of glass together with what is in it. Painting happens only here; everything that
//! moves is handed to the compositor.
use crate::moving::{Apart, Edges, Moving, Next};
use crate::state::{Act, Field, Page as SettingsPage, Pill, State, What};
use crate::ui::{badge_end, badge_is_dot, draw_search_cross, draw_sprite_in, mark_badge_rect, mark_bar_rect, mark_progress_color, mark_track_color, Ctx, Drawn, IconMark, Out, Spot, Sprite, Ui};
use crate::views::{self, settings};
use smooth_compose::glass::{fade, go, put, scale, span, zoom};
use smooth_compose::parts::{carried_edges, glide, holder_edges, mask_edges, moving_edges, nearby, soft_edges, viewport_edges, BarMode, Caret, CountdownRing, Frame, Lens, Mark, Marquee, ProgressBar, Record, RingWant, SpinWant, Wave};
use smooth_compose::play;
use smooth_compose::{Gfx, Glass, GlassStyle, Layer, Shape};
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Edge, Island, Press};
use smooth_core::{rect, Rect};
use smooth_motion::{Animated, Motion, Spring};
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// What painting needs to know.
pub struct Cx<'a> {
    pub gfx: &'a Rc<Gfx>,
    pub st: &'a State,
    pub motion: Motion,
    pub ctx: Ctx,
    /// Pixels to a unit of what is painted, and to one of the interface. On the bar these are not the same.
    pub scale: f32,
    pub base: f32,
    pub lens: &'a Lens,
    /// Whether this screen's palette is transitioning during a theme change.
    pub changing_theme: bool,
    /// Optional per-surface palette override (e.g. album-tinted music island).
    pub pal: Option<Palette>,
}
impl<'a> Cx<'a> {
    pub fn pal(&self) -> Palette {
        self.pal.unwrap_or_else(|| self.st.pal_on(self.ctx.monitor))
    }
    pub fn with_pal(&self, pal: Palette) -> Cx<'a> {
        Cx { pal: Some(pal), ..*self }
    }
    pub fn edge(&self) -> Edge {
        self.st.edge_on(self.ctx.monitor)
    }
    pub fn color_time(&self) -> Duration {
        if self.changing_theme { self.motion.theme() } else { self.motion.content_in() }
    }

    /// For what lies on a surface that is drawn `zoom` times as large.
    pub fn inside(&self, zoom: f32) -> Cx<'a> {
        Cx { gfx: self.gfx, st: self.st, motion: self.motion, ctx: self.ctx.inside(zoom), scale: self.base * zoom, base: self.base, lens: self.lens, changing_theme: self.changing_theme, pal: self.pal }
    }
}

const TILE: f32 = 480.0;
#[cfg(test)]
thread_local! {
    static TILE_PAINTS: Cell<usize> = const { Cell::new(0) };
}
/// How much an icon grows right under the pointer.
pub(crate) const GROWTH: f32 = 1.4;

pub fn px(r: Rect, k: f32) -> Rect {
    let (x, y) = ((r.x * k).round(), (r.y * k).round());
    rect(x, y, (r.right() * k).round() - x, (r.bottom() * k).round() - y)
}
fn surface_pixels(cx: &Cx, what: &What, r: Rect) -> Rect {
    if matches!(what, What::Island(_)) {
        smooth_compose::pane::island_pixels(r, cx.base, cx.st.cfg.bar.gap * cx.st.scale_on(cx.ctx.monitor) * cx.base < 1.0)
    } else {
        px(r, cx.base)
    }
}

/// Subtle translucent fill used for selected items in Clipboard (Win+V) and Start search instead of an accent border.
fn soft_ring(pal: &Palette) -> Color {
    pal.glow.alpha(if pal.dark { 0.13 } else { 0.10 })
}

/// One of the clickable places of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Chrome(usize),
    Body(usize),
}

impl Place {
    // point_clip moves the selection here. Keep Spot::glow for the click bloom
    // and for the separate Paste button in the preview.
    pub(crate) fn hover_radius(self, act: &Act, glow: Option<f32>) -> Option<f32> {
        match (self, act) {
            (Place::Body(_), Act::Paste(_) | Act::PasteEmoji(_) | Act::Memo(crate::notes::Action::Row(_)) | Act::ForgetSearch(_)) => None,
            _ => glow,
        }
    }
}

fn result_labels(out: &Out) -> impl Iterator<Item = &str> {
    out.spots.iter().filter(|s| views::start::result_row(&s.act, s.role).is_some()).map(|s| s.label.as_str())
}

#[test]
fn pointed_clip_has_only_selection_but_its_icons_keep_hover() {
    let entry = Place::Body(0);
    for act in [Act::Paste(1), Act::PasteEmoji(0), Act::ForgetSearch("web:x".into())] {
        assert_eq!(entry.hover_radius(&act, Some(12.0)), None);
    }
    for act in [Act::StashPin(1), Act::StashDelete(1)] {
        assert_eq!(Place::Body(1).hover_radius(&act, Some(8.0)), Some(8.0));
    }
    assert_eq!(Place::Chrome(0).hover_radius(&Act::Paste(1), Some(8.0)), Some(8.0));
}

#[test]
fn clip_selection_glides_a_wheel_step_but_skips_long_jumps() {
    use smooth_compose::parts::nearby;
    let row = rect(0.0, 0.0, 420.0, 53.0);
    assert!(nearby(row, row.offset(0.0, 112.0)));
    assert!(!nearby(row, row.offset(0.0, 336.0)));
    let emoji = rect(0.0, 0.0, 54.0, 48.0);
    assert!(nearby(emoji, emoji.offset(60.0, 52.0)));
    assert!(!nearby(emoji, emoji.offset(540.0, 0.0)));
}

/// Switch a visual's opacity atomically at `at` on a single compositor frame (zero overlap, zero blink).
fn switch_opacity(v: &impl Interface, from: f32, to: f32, at: Duration) -> Result<()> {
    let v: Visual = v.cast()?;
    if at.is_zero() {
        v.SetOpacity(to)?;
        return put(&v, h!("Opacity"), to);
    }
    v.SetOpacity(from)?;
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    let step = c.CreateStepEasingFunctionWithStepCount(1)?;
    a.InsertKeyFrame(0.0, from)?;
    a.InsertKeyFrameWithEasingFunction(1.0, to, &step)?;
    a.SetDuration(span(Duration::from_millis(1)))?;
    a.SetDelayTime(span(at))?;
    a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    v.StartAnimation(h!("Opacity"), &a)
}

fn pin_handoff(motion: Motion) -> Duration {
    motion.follow().map_or(Duration::ZERO, |sp| Duration::from_secs_f32(sp.settle(0.01).min(0.8)))
}

/// Icon and label rectangles inside a Start `PinTile` of logical size `(w, h)`.
fn pin_icon_rect(w: f32, h: f32) -> Rect {
    let q = rect(0.0, 0.0, w, h).inset(4.0, 3.0);
    rect(q.cx() - 20.0, q.y + 12.0, 40.0, 40.0)
}
fn pin_label_rect(w: f32, h: f32) -> Rect {
    let q = rect(0.0, 0.0, w, h).inset(4.0, 3.0);
    rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0)
}

/// Transform parameters that carry a tile's name layer (`c.plain`) beneath its icon on the same spring.
/// Scaling about the icon's resting centre keeps the name hanging below the icon as it grows.
#[derive(Clone, Copy, Debug, PartialEq)]
struct NameFlight {
    center: (f32, f32),
    start_offset: (f32, f32),
    start_scale: f32,
}

fn name_flight(from: Rect, to: Rect, k: f32) -> NameFlight {
    NameFlight {
        center: (to.cx() * k, to.cy() * k),
        start_offset: ((from.cx() - to.cx()) * k, (from.cy() - to.cy()) * k),
        start_scale: if to.w > 0.0 { from.w / to.w } else { 1.0 },
    }
}

/// Opacity keyframe schedule for a flying or emerging Start tile name.
/// Keeps opacity strictly 0 through `delay` and the initial launch (`30%` of flight),
/// then rises smoothly to 1 right as the spring lands.
#[derive(Clone, Copy, Debug, PartialEq)]
struct NameReveal {
    total: Duration,
    hold_fraction: f32,
}

fn name_reveal_timing(spring: Option<Spring>, delay: Duration) -> Option<NameReveal> {
    let sp = spring?;
    let flight = Duration::from_secs_f32(sp.settle(0.01).min(0.8));
    let total = delay + flight;
    if total.is_zero() {
        return None;
    }
    let show_at = delay + flight.mul_f32(0.30);
    let hold_fraction = (show_at.as_secs_f32() / total.as_secs_f32()).clamp(0.0, 0.99);
    Some(NameReveal { total, hold_fraction })
}

/// Reveal a flying tile's name without ever flashing at opacity 1 before the flight begins,
/// using a gentle S-curve instead of the steep `ease()` curve.
fn reveal_name(v: &impl Interface, timing: Option<NameReveal>) -> Result<()> {
    let v: Visual = v.cast()?;
    let Some(t) = timing else {
        v.SetOpacity(1.0)?;
        return put(&v, h!("Opacity"), 1.0);
    };
    v.SetOpacity(0.0)?;
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    let linear = c.CreateLinearEasingFunction()?;
    let smooth = c.CreateCubicBezierEasingFunction(Vector2 { X: 0.35, Y: 0.0 }, Vector2 { X: 0.25, Y: 1.0 })?;
    a.InsertKeyFrame(0.0, 0.0)?;
    if t.hold_fraction > 0.0 {
        a.InsertKeyFrameWithEasingFunction(t.hold_fraction, 0.0, &linear)?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, 1.0, &smooth)?;
    a.SetDuration(span(t.total))?;
    v.StartAnimation(h!("Opacity"), &a)
}

/// Fade a hidden icon from 0 to 1 after `delay`, keeping opacity strictly 0 before `delay`.
fn reveal_delayed(v: &impl Interface, time: Duration, delay: Duration) -> Result<()> {
    let v: Visual = v.cast()?;
    if time.is_zero() {
        v.SetOpacity(1.0)?;
        return put(&v, h!("Opacity"), 1.0);
    }
    v.SetOpacity(0.0)?;
    let total = delay + time;
    let hold = (delay.as_secs_f32() / total.as_secs_f32()).clamp(0.0, 0.99);
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    let linear = c.CreateLinearEasingFunction()?;
    let ease = smooth_compose::glass::ease(&c)?;
    a.InsertKeyFrame(0.0, 0.0)?;
    if hold > 0.0 {
        a.InsertKeyFrameWithEasingFunction(hold, 0.0, &linear)?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, 1.0, &ease)?;
    a.SetDuration(span(total))?;
    v.StartAnimation(h!("Opacity"), &a)
}

/// Start and end offsets (in viewport pixels) for a `PinFlight` carrier container
/// holding both icon and name so they align pixel-for-pixel with the destination tile at handoff.
fn pin_flight_carrier(plan: views::start::PinFlightPlan, tile_r: Rect, scroll: f32, k: f32) -> ((f32, f32), (f32, f32)) {
    let pic_r = pin_icon_rect(tile_r.w, tile_r.h);
    let start = ((plan.start.0 - pic_r.cx()) * k, (plan.start.1 - pic_r.cy()) * k);
    let end = if plan.visible {
        let tr = px(tile_r, k);
        (tr.x, tr.y - (scroll * k).round())
    } else {
        ((plan.end.0 - pic_r.cx()) * k, (plan.end.1 - pic_r.cy()) * k)
    };
    (start, end)
}

#[test]
fn name_flight_keeps_label_centred_under_growing_icon() {
    let tile = rect(200.0, 92.0, 100.0, 92.0);
    let pic = pin_icon_rect(tile.w, tile.h);
    let label = pin_label_rect(tile.w, tile.h);
    let slot = rect(10.0, 20.0, 17.0, 17.0);
    let from = slot.offset(-tile.x, -tile.y);
    let k = 1.5;
    let nf = name_flight(from, pic, k);
    assert!((nf.start_scale - 17.0 / 40.0).abs() < 1e-5);

    // At t=0: Screen(P) = start_offset + center + start_scale * (P - center).
    let lx = nf.start_offset.0 + nf.center.0 + nf.start_scale * (label.cx() * k - nf.center.0);
    let ly = nf.start_offset.1 + nf.center.1 + nf.start_scale * (label.y * k - nf.center.1);
    let icon_cx = from.cx() * k;
    let icon_bottom = (from.cy() + from.h * 0.5) * k;
    assert!((lx - icon_cx).abs() < 1e-3);
    // Label starts scaled directly below the miniature icon with proportional gap (6 * scale * k).
    assert!((ly - icon_bottom - 6.0 * nf.start_scale * k).abs() < 1e-3);

    // Same start and end yields zero offset and unit scale.
    let rest = name_flight(pic, pic, k);
    assert_eq!(rest.start_offset, (0.0, 0.0));
    assert_eq!(rest.start_scale, 1.0);
}

#[test]
fn name_reveal_timing_stays_hidden_over_folder_and_finishes_at_landing() {
    let normal = Motion::default();
    let fast = Motion { pace: 2.0, ..normal };
    let reduced = Motion { reduced: true, ..normal };

    assert_eq!(name_reveal_timing(reduced.swell(), Duration::ZERO), None);
    assert_eq!(name_reveal_timing(reduced.follow(), Duration::ZERO), None);

    let t0 = name_reveal_timing(normal.swell(), Duration::ZERO).unwrap();
    assert!((t0.hold_fraction - 0.30).abs() < 1e-4);
    assert!(t0.total > normal.content_in() * 2);

    // Staggered slot stays hidden through both its delay and the initial launch.
    let delay = Duration::from_millis(50);
    let t_slot = name_reveal_timing(normal.swell(), delay).unwrap();
    assert_eq!(t_slot.total, t0.total + delay);
    assert!(t_slot.hold_fraction * t_slot.total.as_secs_f32() > delay.as_secs_f32() + 0.08);

    // PinFlight reveal finishes exactly at handoff and scales with pace.
    let pf = name_reveal_timing(normal.follow(), Duration::ZERO).unwrap();
    assert_eq!(pf.total, pin_handoff(normal));
    let pf_fast = name_reveal_timing(fast.follow(), Duration::ZERO).unwrap();
    assert!(pf_fast.total < pf.total);
}

#[test]
fn pin_flight_carrier_aligns_start_and_visible_handoff_pixels() {
    let tile = rect(100.0, 122.0, 100.0, 92.0);
    let pic = pin_icon_rect(tile.w, tile.h);
    let plan = views::start::plan_pin_flight((40.0, 50.0), tile, 30.0, 400.0);
    assert!(plan.visible);
    let k = 1.25;
    let (start, end) = pin_flight_carrier(plan, tile, 30.0, k);
    // Start places the icon's centre right at plan.start.
    assert!((start.0 + pic.cx() * k - plan.start.0 * k).abs() < 1e-3);
    assert!((start.1 + pic.cy() * k - plan.start.1 * k).abs() < 1e-3);
    // Visible end matches the destination tile's exact pixel origin minus rounded scroll.
    let tr = px(tile, k);
    assert_eq!(end, (tr.x, tr.y - (30.0 * k).round()));
}

/// A full-size Start icon, scaled about its centre, going into or out of a folder.
fn fly_icon(icon: &Layer, from: Rect, to: Rect, k: f32, spring: Option<Spring>, delay: Duration) -> Result<()> {
    let v = &icon.visual;
    go(v, h!("Offset.X"), Some((from.cx() - 20.0) * k), (to.cx() - 20.0) * k, spring, delay)?;
    go(v, h!("Offset.Y"), Some((from.cy() - 20.0) * k), (to.cy() - 20.0) * k, spring, delay)?;
    scale(v, Some(from.w / 40.0), to.w / 40.0, spring, delay)
}

/// Menu and drag unpins shrink about the icon's centre, then fade on the same beat.
fn melt_pin(inner: &ContainerVisual, holder: &ContainerVisual, centre: (f32, f32), motion: Motion) -> Result<Duration> {
    let time = motion.content_in();
    inner.SetCenterPoint(Vector3 { X: centre.0, Y: centre.1, Z: 0.0 })?;
    scale(inner, None, 0.1, motion.swell(), Duration::ZERO)?;
    fade(holder, None, 0.0, time, time)?;
    Ok(time * 2)
}

/// Active fly-out icon animation above Start's scrolled body.
struct PinFlight {
    app: String,
    dest: Rect,
    clip: ContainerVisual,
    until: Instant,
}

/// A split inside the scroller uses the same glass edge as a split in the
/// chrome. Only the changing band needs its old pixels until the spring rests.
struct ListSplit {
    start: f32,
    was: f32,
    seam: f32,
    scale: f32,
    fold: bool,
    old_thumb: (f32, f32),
    card: Option<SplitCard>,
    outgoing: ContainerVisual,
    incoming: ContainerVisual,
    lower: ContainerVisual,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct CardSplit {
    x: f32,
    y: f32,
    w: f32,
    old_end: f32,
    new_end: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum CardBottom {
    /// Further rows follow in the same card below the split: bottom rides `Round(g.s) + tail`.
    Follow { tail_old: f32, tail_new: f32 },
    /// Card ends at or before the split edge, clamped between `[lo, hi]` in physical pixels.
    Clamp { lo: f32, hi: f32 },
    /// Both sides of the split have content (`Bar` Never <-> Covered, `Clocks` results):
    /// card bottom interpolates between `old_end` and `new_end` along `(was, seam)`.
    Cross { old_end: f32, new_end: f32 },
}

impl CardBottom {
    fn expr(self, was_px: f32, seam_px: f32) -> String {
        let seam = format!("Round(Clamp(g.s, {}, {}))", was_px.min(seam_px), was_px.max(seam_px));
        match self {
            CardBottom::Follow { tail_old, tail_new } if (tail_old - tail_new).abs() < 0.5 => {
                format!("{seam} + {tail_new}")
            }
            CardBottom::Follow { tail_old, tail_new } => {
                let t = format!("Clamp((g.s - {was_px}) / ({}), 0, 1)", seam_px - was_px);
                format!("{seam} + Round({tail_old} + ({}) * {t})", tail_new - tail_old)
            }
            CardBottom::Clamp { lo, hi } => format!("Clamp({seam}, {lo}, {hi})"),
            CardBottom::Cross { old_end, new_end } => {
                let t = format!("Clamp((g.s - {was_px}) / ({}), 0, 1)", seam_px - was_px);
                format!("Round({old_end} + ({}) * {t})", new_end - old_end)
            }
        }
    }

    #[cfg(test)]
    fn eval(self, s: f32, was_px: f32, seam_px: f32) -> f32 {
        let seam = s.clamp(was_px.min(seam_px), was_px.max(seam_px)).round();
        let t = ((s - was_px) / (seam_px - was_px)).clamp(0.0, 1.0);
        match self {
            CardBottom::Follow { tail_old, tail_new } if (tail_old - tail_new).abs() < 0.5 => seam + tail_new,
            CardBottom::Follow { tail_old, tail_new } => seam + (tail_old + (tail_new - tail_old) * t).round(),
            CardBottom::Clamp { lo, hi } => seam.clamp(lo, hi),
            CardBottom::Cross { old_end, new_end } => (old_end + (new_end - old_end) * t).round(),
        }
    }
}

fn card_change(old_cards: &[Rect], new_cards: &[Rect], change: (f32, f32, f32, bool)) -> Option<CardSplit> {
    let (start, _, _, fold) = change;
    if fold {
        return None;
    }
    for o in old_cards {
        if o.y > start + 0.25 || o.bottom() < start - 0.25 {
            continue;
        }
        if let Some(n) = new_cards.iter().find(|n| {
            (n.x - o.x).abs() < 0.25
                && (n.y - o.y).abs() < 0.25
                && (n.w - o.w).abs() < 0.25
                && n.bottom() >= start - 0.25
                && (n.h - o.h).abs() >= 0.5
        }) {
            return Some(CardSplit { x: n.x, y: n.y, w: n.w, old_end: o.bottom(), new_end: n.bottom() });
        }
    }
    None
}

fn card_bottom_mode(card: CardSplit, start_px: f32, was_px: f32, seam_px: f32, k: f32) -> CardBottom {
    let old_end = (card.old_end * k).round();
    let new_end = (card.new_end * k).round();
    if old_end > was_px + k && new_end > seam_px + k {
        CardBottom::Follow { tail_old: old_end - was_px, tail_new: new_end - seam_px }
    } else if was_px.min(seam_px) > start_px + k {
        CardBottom::Cross { old_end, new_end }
    } else {
        CardBottom::Clamp { lo: old_end.min(new_end), hi: old_end.max(new_end) }
    }
}

/// One rounded card spanning `boundary(1)..boundary(2)`, stretched via nine-grid on `g.s`
/// so its rounded lower corners travel seamlessly with the moving edge without double fills.
struct SplitCard {
    card: CardSplit,
    top_px: f32,
    dy_dip: f32,
    dy_ceil: f32,
    visual: SpriteVisual,
    layer: Layer,
    nine: CompositionNineGridBrush,
    soft: bool,
}

impl SplitCard {
    fn new(cx: &Cx, glass: &Glass, card: CardSplit, start_px: f32, was_px: f32, seam_px: f32) -> Result<Self> {
        let k = cx.scale;
        let c = &cx.gfx.compositor;
        let top_px = (card.y * k).floor();
        let dy_dip = card.y - top_px / k;
        let dy_ceil = (card.y * k - top_px).ceil();
        let mode = card_bottom_mode(card, start_px, was_px, seam_px, k);
        let visual = c.CreateSpriteVisual()?;
        let layer = cx.gfx.layer()?;
        let nine = c.CreateNineGridBrush()?;
        let mut sc = Self { card, top_px, dy_dip, dy_ceil, visual, layer, nine, soft: false };
        sc.paint(cx)?;
        sc.nine.SetSource(sc.layer.brush())?;
        let x_px = (card.x * k).round();
        let w_px = sc.layer.visual.Size()?.X;
        sc.visual.SetOffset(Vector3 { X: x_px, Y: top_px, Z: 0.0 })?;
        sc.visual.SetBorderMode(CompositionBorderMode::Soft)?;
        sc.visual.SetBrush(&sc.nine)?;
        let bottom_expr = mode.expr(was_px, seam_px);
        glass.follow_seam(&sc.visual, h!("Size"), &format!("Vector2({w_px}, Max(2, ({bottom_expr}) - {top_px}))"))?;
        Ok(sc)
    }

    fn paint(&mut self, cx: &Cx) -> Result<()> {
        let k = cx.scale;
        let skin = cx.st.skin_for(cx.ctx.monitor);
        let card_rad = skin.rad(skin.card_radius);
        let min_end_dip = self.card.old_end.min(self.card.new_end);
        let min_h_dip = (min_end_dip - self.card.y).max(2.0 / k);
        let min_h_px = ((min_end_dip * k).round() - self.top_px).max(2.0);
        let q = cx.gfx.shared.corner(self.card.w, min_h_dip, card_rad);
        let cap_px = ((q + 1.5) * k).ceil().min(((min_h_px - self.dy_ceil) * 0.5).floor()).max(1.0);
        let top_inset = cap_px + self.dy_ceil;
        let bottom_inset = cap_px;
        let src_h_dip = (top_inset + 4.0 + bottom_inset - 0.001) / k;
        let dy = self.dy_dip;
        let w = self.card.w;
        let r = card_rad.min(min_h_dip * 0.5);
        self.layer.paint(w, src_h_dip, k, |p| {
            p.fill(rect(0.0, dy, w, src_h_dip - dy), r, skin.card_fill);
            if let Some(stroke) = skin.card_stroke {
                p.stroke(rect(0.0, dy, w, src_h_dip - dy), r, 1.0, stroke);
            }
        })?;
        self.layer.stretch()?;
        self.nine.SetInsetsWithValues(0.0, top_inset, 0.0, bottom_inset)
    }

    fn soften(&mut self, cx: &Cx, scroller: &Visual, view: f32, total: f32, soft: f32) -> Result<()> {
        mask_edges(cx.gfx, &self.visual, &self.nine.cast()?, scroller, self.top_px, view, total, soft)?;
        self.soft = true;
        Ok(())
    }

    fn unsoften(&mut self) -> Result<()> {
        if self.soft {
            self.visual.SetBrush(&self.nine)?;
            self.soft = false;
        }
        Ok(())
    }
}

/// Off-tree rendering of `[y1 .. y2)` without its enclosing card, ready if the child row closes.
struct BareBand {
    y1: f32,
    y2: f32,
    card_y: f32,
    w: f32,
    scale: f32,
    y0_px: f32,
    layer: Layer,
}

impl BareBand {
    fn matches(&self, y1: f32, y2: f32, w: f32, scale: f32, card_y: f32) -> bool {
        (self.y1 - y1).abs() < 0.25
            && (self.y2 - y2).abs() < 0.25
            && (self.w - w).abs() < 0.25
            && (self.scale - scale).abs() < 1e-4
            && (self.card_y - card_y).abs() < 0.25
            && !self.layer.stale()
    }
}

fn open_card_band(out: &Out, start: u8) -> Option<(f32, f32, f32)> {
    let y1 = out.sections.iter().find(|&&(id, _)| id == start).map(|&(_, y)| y)?;
    let y2 = out.sections.iter().find(|&&(id, _)| id == start + 1).map(|&(_, y)| y)?;
    if y2 - y1 < 0.5 {
        return None;
    }
    let card = out.cards.iter().find(|c| c.y <= y1 + 0.25 && c.bottom() > y1 + 0.25)?;
    Some((y1, y2, card.y))
}

fn list_change(old: &[(u8, f32)], new: &[(u8, f32)]) -> Option<(f32, f32, f32, bool)> {
    let (was, seam) = views::seam(old, new)?;
    let at = new.iter().position(|&(id, y)| id % 2 == 0 && y == seam)?;
    let (id, start) = *new.get(at.checked_sub(1)?)?;
    if old.get(at - 1) != Some(&(id, start)) { return None; }
    // Carry the bottom rim with the fold so the sides stay straight almost to the cut (radius 15, note ends at 52 of 62).
    let rim = if id == 3 { 10.0 } else { 0.0 };
    Some((start - rim, was - rim, seam - rim, id == 3))
}

/// Scroll target when a settings fold opens so what opened is visible without losing the header.
fn fold_target_scroll(header_y: f32, end_y: f32, view_h: f32, scroll: f32, limit: f32) -> f32 {
    const TOP_PAD: f32 = 8.0;
    let fold_bottom = end_y + settings::LIST_BOTTOM;
    if fold_bottom - header_y <= view_h {
        if header_y >= scroll && fold_bottom <= scroll + view_h {
            scroll
        } else if fold_bottom > scroll + view_h {
            (fold_bottom - view_h).clamp(0.0, limit)
        } else {
            let pad = TOP_PAD.min(view_h - (fold_bottom - header_y));
            (header_y - pad).clamp(0.0, limit)
        }
    } else {
        (header_y - TOP_PAD).clamp(0.0, limit)
    }
}

/// Opacities `(outgoing, incoming)` for the middle bands of a list split.
/// When one band is empty (at most a pixel past `start`), use the taller band
/// as a curtain revealed or covered by the moving edge so a translucent plate
/// never overlaps or fades against itself. Keep cross-fade when both bands have content.
fn band_opacities(start: f32, was: f32, seam: f32) -> ((f32, f32), (f32, f32)) {
    if was.min(seam) > start + 1.0 {
        ((1.0, 0.0), (0.0, 1.0))
    } else if seam > was {
        ((0.0, 0.0), (1.0, 1.0))
    } else {
        ((1.0, 1.0), (0.0, 0.0))
    }
}

#[test]
fn fold_target_scroll_geometry() {
    let bottom = settings::LIST_BOTTOM;
    // Short fold partially below the view: scroll just enough to show end + bottom margin.
    assert_eq!(fold_target_scroll(350.0, 490.0, 400.0, 0.0, 490.0 + bottom - 400.0), 490.0 + bottom - 400.0);
    // Short fold barely fits: header sits at the top edge (0) and bottom stays visible.
    let end = 300.0 + 400.0 - bottom;
    assert_eq!(fold_target_scroll(300.0, end, 400.0, 100.0, 300.0), 300.0);
    // Fold taller than the view: header sits 8 px below the top edge.
    assert_eq!(fold_target_scroll(300.0, 800.0, 400.0, 100.0, 412.0), 292.0);
    // Tall fold already near the top never scrolls negative.
    assert_eq!(fold_target_scroll(5.0, 600.0, 400.0, 0.0, 212.0), 0.0);
    // Already completely visible: do not move at all (both from 0 and scrolled).
    assert_eq!(fold_target_scroll(200.0, 340.0, 400.0, 0.0, 0.0), 0.0);
    assert_eq!(fold_target_scroll(400.0, 540.0, 400.0, 250.0, 300.0), 250.0);
    // Header scrolled above top while bottom fits: bring header back in without losing bottom.
    assert_eq!(fold_target_scroll(200.0, 340.0, 400.0, 220.0, 300.0), 192.0);
    // Never scroll header out of view.
    for (hy, ey, vh, sc) in [
        (350.0, 490.0, 400.0, 0.0),
        (300.0, 800.0, 400.0, 100.0),
        (300.0, 688.0, 400.0, 50.0),
        (10.0, 500.0, 300.0, 0.0),
    ] {
        let limit = (ey + bottom - vh).max(0.0);
        let to = fold_target_scroll(hy, ey, vh, sc, limit);
        assert!(to <= hy + 1e-4, "header scrolled out: to={to} > hy={hy}");
        assert!(to >= 0.0 && to <= limit + 1e-4);
    }
}

#[test]
fn opening_a_fold_scrolls_smoothly_and_closing_only_clamps() -> Result<()> {
    use windows::Win32::System::WinRT::*;
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)?; }
    let _queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })?
    };
    let gfx = &Gfx::new()?;
    let look = smooth_platform::util::SystemLook {
        dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None,
    };
    let lens = Lens::new(gfx)?;
    let style = GlassStyle::new(gfx, smooth_compose::Backdrop::Solid, 1.0,
        smooth_compose::glass::Shade { on: false, strength: 1.0, soft: 0.5 })?;

    let make_state = || {
        let mut st = State::new(Default::default(), look);
        st.gentle = true;
        st.cfg.look.shadow = true;
        st
    };

    // 1. Short fold on narrow 800x600 at scale 1.0 and 1.5.
    for scale in [1.0_f32, 1.5] {
        let st = make_state();
        let ctx = Ctx { w: 800.0, h: 600.0, monitor: st.monitor, apps: 0, zoom: 1.0 };
        let r = rect(0.0, 0.0, 776.0, 510.0);
        let colors = What::Settings(SettingsPage::Colors);
        let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale, base: scale, lens: &lens, changing_theme: false, pal: None };
        let mut desk = Surface::new(&cx, &style, (ctx.w, ctx.h), &colors, r, (0.5, 0.5), 0.0)?;
        desk.glass.show()?;
        let closed_scroll = desk.page.scrolled();
        assert_eq!(closed_scroll, 0.0);

        st.settings_view.toggle(SettingsPage::Colors, "more");
        st.settings_view.reveal_fold.set(Some((SettingsPage::Colors, "more")));
        let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale, base: scale, lens: &lens, changing_theme: false, pal: None };
        desk.update(&cx, &style, &colors, r, views::topic::VIEW, cx.motion.follow())?;
        assert!(st.settings_view.reveal_fold.get().is_none());
        assert!(st.settings_view.fold_revealed.take());
        let body = desk.page.body.as_ref().unwrap();
        let &(_, hy, ey) = desk.page.out.folds.iter().find(|&&(k, _, _)| k == "more").unwrap();
        assert!(body.split.is_some(), "fold open must split and scroll as one movement");
        assert!(body.hover.visual.Size()?.Y >= ey * scale, "hover must reach the last row at scale {scale}");
        assert!(body.scroll > 0.0, "narrow 800x600 scale={scale}: expected scroll");
        assert!(hy >= body.scroll, "header must stay visible");
        assert!(ey + settings::LIST_BOTTOM <= body.scroll + body.area.h + 0.5);

        // Second click to close while still moving reverses cleanly and only clamps.
        st.settings_view.toggle(SettingsPage::Colors, "more");
        st.settings_view.reveal_fold.set(None);
        let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale, base: scale, lens: &lens, changing_theme: false, pal: None };
        desk.update(&cx, &style, &colors, r, views::topic::VIEW, cx.motion.follow())?;
        let body = desk.page.body.as_ref().unwrap();
        assert!(body.split.is_some());
        assert!(body.scroll <= body.limit() + 1e-4);
        desk.tick(Instant::now() + Duration::from_secs(5));
        assert!(desk.page.body.as_ref().unwrap().split.is_none());
    }

    // 2. Fold taller than the view at 800x600 (both animated and reduced motion).
    for reduced in [false, true] {
        let st = make_state();
        let mut motion = Motion::default();
        motion.reduced = reduced;
        let ctx = Ctx { w: 800.0, h: 600.0, monitor: st.monitor, apps: 0, zoom: 1.0 };
        let r = rect(0.0, 0.0, 776.0, 510.0);
        let keys = What::Settings(SettingsPage::Keys);
        let cx = Cx { gfx, st: &st, motion, ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
        let mut desk = Surface::new(&cx, &style, (ctx.w, ctx.h), &keys, r, (0.5, 0.5), 0.0)?;
        desk.glass.show()?;
        st.settings_view.toggle(SettingsPage::Keys, "keys");
        st.settings_view.reveal_fold.set(Some((SettingsPage::Keys, "keys")));
        let cx = Cx { gfx, st: &st, motion, ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
        desk.update(&cx, &style, &keys, r, views::topic::VIEW, cx.motion.follow())?;
        let body = desk.page.body.as_ref().unwrap();
        let &(_, hy, ey) = desk.page.out.folds.iter().find(|&&(k, _, _)| k == "keys").unwrap();
        assert!(ey + settings::LIST_BOTTOM - hy > body.area.h, "Keys fold must be taller than 800x600 view");
        assert_eq!(body.split.is_some(), !reduced);
        assert!((body.scroll - (hy - 8.0)).abs() < 0.5, "scroll={} vs hy-8={}", body.scroll, hy - 8.0);
    }

    // 3. Already visible: large window, fold fits completely without scrolling.
    {
        let st = make_state();
        let ctx = Ctx { w: 1280.0, h: 900.0, monitor: st.monitor, apps: 0, zoom: 1.0 };
        let r = rect(0.0, 0.0, settings::W, settings::H);
        let motion_page = What::Settings(SettingsPage::Motion);
        let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
        let mut desk = Surface::new(&cx, &style, (ctx.w, ctx.h), &motion_page, r, (0.5, 0.5), 0.0)?;
        desk.glass.show()?;
        st.settings_view.toggle(SettingsPage::Motion, "more");
        st.settings_view.reveal_fold.set(Some((SettingsPage::Motion, "more")));
        let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
        desk.update(&cx, &style, &motion_page, r, views::topic::VIEW, cx.motion.follow())?;
        let body = desk.page.body.as_ref().unwrap();
        assert!(body.total <= body.area.h, "Motion open total={} should fit in area.h={}", body.total, body.area.h);
        assert_eq!(body.scroll, 0.0);
    }

    // 4. Closing when scrolled down inside the fold keeps clamping only (no own scroll when it still fits).
    {
        let st = make_state();
        let ctx = Ctx { w: 800.0, h: 600.0, monitor: st.monitor, apps: 0, zoom: 1.0 };
        let r = rect(0.0, 0.0, 776.0, 510.0);
        let search = What::Settings(SettingsPage::Search);
        st.settings_view.toggle(SettingsPage::Search, "start");
        let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
        let mut desk = Surface::new(&cx, &style, (ctx.w, ctx.h), &search, r, (0.5, 0.5), 0.0)?;
        desk.glass.show()?;
        desk.page.scroll_to(&cx, &search, desk.page.body.as_ref().unwrap().limit())?;
        assert!(desk.page.scrolled() > 0.0);
        st.settings_view.toggle(SettingsPage::Search, "start");
        st.settings_view.reveal_fold.set(None);
        let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
        desk.update(&cx, &style, &search, r, views::topic::VIEW, cx.motion.follow())?;
        let body = desk.page.body.as_ref().unwrap();
        assert_eq!(body.scroll, body.limit());
    }

    // 5. Search target takes precedence over reveal_fold.
    {
        let st = make_state();
        let mut motion = Motion::default();
        motion.reduced = true;
        let query = smooth_core::i18n::tr("Middle-click to close an app");
        let hits = views::settings::matches(&st, query);
        let hit = hits.iter().find(|e| e.page == SettingsPage::Icons && e.title == query).unwrap();
        st.find.target.set(Some((SettingsPage::Icons, hit.row)));
        st.settings_view.reveal_fold.set(Some((SettingsPage::Icons, "more")));
        let ctx = Ctx { w: 800.0, h: 600.0, monitor: st.monitor, apps: 0, zoom: 1.0 };
        let r = rect(0.0, 0.0, 776.0, 510.0);
        let cx = Cx { gfx, st: &st, motion, ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
        let desk = Surface::new(&cx, &style, (ctx.w, ctx.h), &What::Settings(SettingsPage::Icons), r, (0.5, 0.5), 0.0)?;
        assert!(st.find.target.get().is_none());
        let area = desk.page.out.body.unwrap().0;
        let place = desk.page.order().into_iter().find(|&p| desk.page.spot(p).unwrap().label == query).unwrap();
        let row = desk.page.place(place).unwrap();
        assert!(row.y >= area.y && row.bottom() <= area.bottom());
    }

    Ok(())
}

#[test]
fn band_opacities_use_curtain_for_open_close_and_crossfade_for_replacement() {
    // Open: incoming is the opaque curtain, outgoing is hidden.
    assert_eq!(band_opacities(184.0, 184.0, 320.0), ((0.0, 0.0), (1.0, 1.0)));
    assert_eq!(band_opacities(184.0, 185.0, 320.0), ((0.0, 0.0), (1.0, 1.0)));
    // Close: outgoing is the opaque curtain, incoming is hidden.
    assert_eq!(band_opacities(184.0, 320.0, 184.0), ((1.0, 1.0), (0.0, 0.0)));
    assert_eq!(band_opacities(184.0, 320.0, 185.0), ((1.0, 1.0), (0.0, 0.0)));
    // Replaced content (shorter band more than a pixel past start): keep cross-fade.
    assert_eq!(band_opacities(184.0, 240.0, 320.0), ((1.0, 0.0), (0.0, 1.0)));
    assert_eq!(band_opacities(184.0, 320.0, 240.0), ((1.0, 0.0), (0.0, 1.0)));
}

#[test]
fn nested_rows_and_folds_have_independent_reversible_edges() {
    let closed = [(1, 120.0), (2, 120.0), (3, 194.0), (4, 194.0)];
    let open = [(1, 120.0), (2, 120.0), (3, 194.0), (4, 330.0)];
    let both = [(1, 120.0), (2, 175.0), (3, 249.0), (4, 385.0)];
    for (a, b, expected) in [(closed, open, (184.0, 184.0, 320.0, true)), (open, both, (120.0, 120.0, 175.0, false))] {
        assert_eq!(list_change(&a, &b), Some(expected));
        let (start, from, to, fold) = expected;
        assert_eq!(list_change(&b, &a), Some((start, to, from, fold)));
        assert_eq!(list_change(&a, &a), None);
    }
}

#[test]
fn settings_reverse_in_place_and_skip_motion_when_reduced() -> Result<()> {
    use windows::Win32::System::WinRT::*;
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)?; }
    let _queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })?
    };
    let gfx = &Gfx::new()?;
    let look = smooth_platform::util::SystemLook {
        dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None,
    };
    let mut st = State::new(Default::default(), look);
    st.gentle = true;
    let lens = Lens::new(gfx)?;
    let style = GlassStyle::new(gfx, smooth_compose::Backdrop::Solid, 1.0,
        smooth_compose::glass::Shade { on: false, strength: 1.0, soft: 0.5 })?;
    let ctx = Ctx { w: 800.0, h: 600.0, monitor: st.monitor, apps: 0, zoom: 1.0 };
    let r = rect(0.0, 0.0, 776.0, 510.0);
    let cards = What::Settings(SettingsPage::Islands);
    let music = What::Settings(SettingsPage::Island(Island::Pill));
    let colors = What::Settings(SettingsPage::Colors);
    for reduced in [false, true] {
        let mut cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
        cx.motion.reduced = reduced;
        let mut desk = Surface::new(&cx, &style, (ctx.w, ctx.h), &cards, r, (0.5, 0.5), 0.0)?;
        desk.glass.show()?;
        let update = |desk: &mut Surface, w| desk.update(&cx, &style, w, r, views::topic::VIEW, cx.motion.follow());
        update(&mut desk, &music)?;
        let progress = desk.page.passage.as_ref().map(|t| t.props.clone());
        assert_eq!(progress.is_some(), !reduced);
        update(&mut desk, &cards)?;
        assert_eq!(desk.page.passage.as_ref().map(|t| t.props.clone()), progress);
        desk.tick(Instant::now() + Duration::from_secs(5));
        assert!(desk.page.passage.is_none());
        update(&mut desk, &colors)?;
        let height = desk.page.body.as_ref().unwrap().total;
        for open in [true, false] {
            st.settings_view.toggle(SettingsPage::Colors, "more");
            update(&mut desk, &colors)?;
            let body = desk.page.body.as_ref().unwrap();
            assert_eq!(body.total > height, open);
            assert_eq!(body.split.is_some(), !reduced);
            assert_eq!(body.out.fold_arrow.unwrap().1, open);
        }
        desk.tick(Instant::now() + Duration::from_secs(5));
        let body = desk.page.body.as_ref().unwrap();
        assert!(body.split.is_none());
        assert_eq!(body.total, height);

        if !reduced {
            st.cfg.look.shadow = true;
            // Tall enough for the closed page, too low for the open one.
            let big = rect(0.0, 0.0, settings::W, settings::H + 130.0);
            let ctx = Ctx { w: 1280.0, h: 800.0, monitor: st.monitor, apps: 0, zoom: 1.0 };
            let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
            let mut wide = Surface::new(&cx, &style, (ctx.w, ctx.h), &colors, big, (0.5, 0.5), 0.0)?;
            wide.glass.show()?;
            let closed_h = wide.page.body.as_ref().unwrap().total;
            st.settings_view.toggle(SettingsPage::Colors, "more");
            let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
            wide.update(&cx, &style, &colors, big, views::topic::VIEW, cx.motion.follow())?;
            let body = wide.page.body.as_ref().unwrap();
            assert!(closed_h <= body.area.h && body.total > body.area.h, "{closed_h} -> {} vs {}", body.total, body.area.h);
            let split = body.split.as_ref().expect("split active when fold opens");
            let inc_children = split.incoming.Children()?;
            let low_children = split.lower.Children()?;
            assert!(low_children.Count()? >= 1);
            assert_eq!(inc_children.Count()?, low_children.Count()?);
            let inc_mask = inc_children.into_iter().next().unwrap().cast::<SpriteVisual>()?.Brush()?.cast::<CompositionMaskBrush>()?.Mask()?;
            let low_mask = low_children.into_iter().next().unwrap().cast::<SpriteVisual>()?.Brush()?.cast::<CompositionMaskBrush>()?.Mask()?;
            assert_ne!(inc_mask.as_raw(), low_mask.as_raw());
            st.settings_view.toggle(SettingsPage::Colors, "more");
        }
    }
    Ok(())
}

#[test]
fn card_split_geometry_covers_ending_continuing_crossfade_and_reversal() {
    // 1. Card ends at child row (Colors: Shadow off <-> on, Monitors, Clocks).
    let closed_c = [rect(0.0, 0.0, 620.0, 275.0)];
    let open_c = [rect(0.0, 0.0, 620.0, 330.0)];
    let open_change = (275.0, 275.0, 330.0, false);
    let close_change = (275.0, 330.0, 275.0, false);
    let cs = card_change(&closed_c, &open_c, open_change).unwrap();
    assert_eq!(cs, CardSplit { x: 0.0, y: 0.0, w: 620.0, old_end: 275.0, new_end: 330.0 });
    for k in [1.0_f32, 1.25, 1.5, 2.25] {
        let mode = card_bottom_mode(cs, (275.0 * k).round(), (275.0 * k).round(), (330.0 * k).round(), k);
        assert!(matches!(mode, CardBottom::Clamp { .. }));
        let (was_px, seam_px) = ((275.0 * k).round(), (330.0 * k).round());
        assert_eq!(mode.eval(was_px, was_px, seam_px), was_px);
        assert_eq!(mode.eval(seam_px, was_px, seam_px), seam_px);
        let mid = ((was_px + seam_px) * 0.5).round();
        assert_eq!(mode.eval(mid, was_px, seam_px), mid);
        // Overshoot never extends past the card ends.
        assert_eq!(mode.eval(seam_px + 20.0, was_px, seam_px), seam_px);
        assert_eq!(mode.eval(was_px - 20.0, was_px, seam_px), was_px);

        // Reversing halfway evaluates the exact same midpoint from the opposite direction.
        let rev_cs = card_change(&open_c, &closed_c, close_change).unwrap();
        let rev_mode = card_bottom_mode(rev_cs, (275.0 * k).round(), seam_px, was_px, k);
        assert_eq!(rev_mode.eval(mid, seam_px, was_px), mid);
        assert_eq!(rev_mode.eval(was_px, seam_px, was_px), was_px);
    }

    // 2. Further rows follow in the same card (Games: Hold edge adds row inside card).
    let g_closed = [rect(0.0, 0.0, 620.0, 183.0)];
    let g_open = [rect(0.0, 0.0, 620.0, 238.0)];
    let g_cs = card_change(&g_closed, &g_open, (128.0, 128.0, 183.0, false)).unwrap();
    let g_mode = card_bottom_mode(g_cs, 128.0, 128.0, 183.0, 1.0);
    assert!(matches!(g_mode, CardBottom::Follow { .. }));
    assert_eq!(g_mode.eval(128.0, 128.0, 183.0), 183.0);
    assert_eq!(g_mode.eval(155.0, 128.0, 183.0), 210.0);
    assert_eq!(g_mode.eval(183.0, 128.0, 183.0), 238.0);

    // 3. Bar Hide: Covered <-> Always leaves card height unchanged (no CardSplit);
    //    Never -> Covered shrinks card from 126 to 62 while note height ends at 105.
    let bar_card = [rect(0.0, 40.0, 620.0, 62.0)];
    assert_eq!(card_change(&bar_card, &bar_card, (102.0, 138.0, 120.0, false)), None);
    let bar_never = [rect(0.0, 40.0, 620.0, 117.0)];
    let b_cs = card_change(&bar_never, &bar_card, (102.0, 157.0, 138.0, false)).unwrap();
    let b_mode = card_bottom_mode(b_cs, 102.0, 157.0, 138.0, 1.0);
    assert_eq!(b_mode, CardBottom::Cross { old_end: 157.0, new_end: 102.0 });
    assert_eq!(b_mode.eval(157.0, 157.0, 138.0), 157.0);
    assert_eq!(b_mode.eval(138.0, 157.0, 138.0), 102.0);

    // 4. Clocks with "Nothing was found" note below field inside boundary(1..2).
    let cl_closed = [rect(0.0, 0.0, 620.0, 110.0)];
    let cl_note = [rect(0.0, 0.0, 620.0, 165.0)];
    let cl_cs = card_change(&cl_note, &cl_closed, (110.0, 200.0, 110.0, false)).unwrap();
    let cl_mode = card_bottom_mode(cl_cs, 110.0, 200.0, 110.0, 1.0);
    assert_eq!(cl_mode, CardBottom::Clamp { lo: 110.0, hi: 165.0 });
    assert_eq!(cl_mode.eval(200.0, 200.0, 110.0), 165.0);
    assert_eq!(cl_mode.eval(140.0, 200.0, 110.0), 140.0);
    assert_eq!(cl_mode.eval(110.0, 200.0, 110.0), 110.0);

    // 5. Folds (3/4) never trigger a CardSplit.
    assert_eq!(card_change(&closed_c, &open_c, (275.0, 275.0, 330.0, true)), None);
}

/// How long the interface thread is busy for one move over the palette. Run by hand: `--ignored palette_move_time --nocapture`.
#[cfg(test)]
#[test]
#[ignore = "a measurement"]
fn palette_move_time() -> Result<()> {
    palette_drag(true)
}

#[test]
fn palette_moves_only_repaint_the_editor_until_release() -> Result<()> {
    palette_drag(false)
}

/// Use the real input, layers and settings surface, without creating any desktop windows.
#[cfg(test)]
fn palette_drag(measure: bool) -> Result<()> {
    use crate::app::{tests::test_app, Tick, RESTYLES};
    use crate::colour::{Channel, Hsv};
    use crate::moving::FIELD_PAINTS;
    use crate::state::Slide;
    use crate::ui::Is;
    let (mut app, _, _queue) = test_app();
    app.run.trial = true;
    app.st.first_launch = true;
    let gfx = &app.gfx.clone();
    let lens = Lens::new(gfx)?;
    let style = GlassStyle::new(gfx, smooth_compose::Backdrop::Solid, 1.0, smooth_compose::glass::Shade { on: false, strength: 1.0, soft: 0.5 })?;
    let colors = What::Settings(SettingsPage::Colors);
    let full = rect(0.0, 0.0, 1040.0, 700.0);
    let ctx = Ctx { w: 1920.0, h: 1080.0, monitor: app.st.monitor, apps: 0, zoom: 1.0 };
    let start = Hsv { hue: 0.6, saturation: 0.7, value: 0.9 };
    app.st.cfg.look.settings_skin = smooth_core::config::SettingsSkin::Sea;
    app.st.cfg.look.use_colour(start.colour());
    app.look();
    app.open(colors.clone(), Some(ctx.monitor), None);
    app.st.show_colour(start);
    let mut desk = Surface::new(&Cx { gfx, st: &app.st, motion: app.motion, ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None },
        &style, (ctx.w, ctx.h), &colors, full, (0.5, 0.5), 0.0)?;
    desk.glass.show()?;
    app.dirty = 0;
    for channel in [Channel::Field, Channel::Hue] {
        let slide = Slide::Colour(channel);
        let r = desk.page.body.as_ref().unwrap().out.spots.iter()
            .find(|s| matches!(&s.act, Act::Slide(a) if *a == slide)).unwrap().r;
        let before = app.st.cfg.clone();
        let steps = app.st.undo.undo_len();
        let (tiles, fields, styles) = (TILE_PAINTS.get(), FIELD_PAINTS.get(), RESTYLES.get());
        let (mut x, mut y) = app.st.settings_view.own_colour.unwrap().point(channel, r);
        app.grab = app.begin_slide(crate::overlay::Slot::Desk, &slide, r, true, x, y);
        let mut took = vec![];
        for i in 0..100 {
            x = r.x + r.w * (0.1 + i as f32 * 0.008);
            y = if channel == Channel::Hue { r.cy() } else { r.y + r.h * (0.8 - i as f32 * 0.006) };
            let t = Instant::now();
            app.slide(&slide, r, true, x, y, false);
            assert!(std::mem::take(&mut app.st.settings_view.colour_frame));
            let cx = Cx { gfx, st: &app.st, motion: app.motion, ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false,
                pal: Some(app.st.pal_for(ctx.monitor, &colors)) };
            desk.page.preview_colour(&cx, 0)?;
            took.push(t.elapsed().as_secs_f32() * 1000.0);
            assert_eq!(app.st.cfg, before);
            assert_eq!((app.dirty, TILE_PAINTS.get(), RESTYLES.get()), (0, tiles, styles));
            assert_eq!(FIELD_PAINTS.get(), fields + if channel == Channel::Hue { i + 1 } else { 0 });
            let out = &desk.page.body.as_ref().unwrap().out;
            assert!(out.parts.iter().any(|p| matches!(p.is, Is::Colour { x: u, y: v, held: true, .. }
                if (r.x + u - x).abs() < 0.001 && (r.y + v - y).abs() < 0.001)));
            assert!(out.parts.iter().any(|p| matches!(&p.is, Is::ColourCode { text, .. } if text == app.st.draft(Field::ColourCode))));
        }
        assert!(app.waiting(Tick::Colour) && app.st.unsaved());
        assert_eq!(app.st.undo.undo_len(), steps);
        let expected = app.st.settings_view.own_colour.unwrap().at(channel, r, x, y, false).colour().hex();
        let t = Instant::now();
        app.grab = crate::input::Grab::None;
        app.release_slide(&slide, r, true, x, y);
        // The detached desk receives the same restyle and subsequent refresh as on an overlay.
        let cx = Cx { gfx, st: &app.st, motion: app.motion, ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: true, pal: None };
        desk.redo(&cx, &style)?;
        desk.update(&cx, &style, &colors, full, app.dirty, cx.motion.follow())?;
        let apply = t.elapsed().as_secs_f32() * 1000.0;
        assert_eq!(app.st.cfg.look.accent, expected);
        assert_eq!(app.st.cfg.look.own_accent, expected);
        assert_eq!(app.st.undo.undo_len(), steps + 1);
        assert!(!app.waiting(Tick::Colour));
        assert_eq!(RESTYLES.get(), styles + 1);
        assert_eq!(FIELD_PAINTS.get(), fields + if channel == Channel::Hue { 100 } else { 0 });
        app.dirty = 0;
        if measure {
            took.sort_by(f32::total_cmp);
            println!("{channel:?}: median {:.3} ms, p95 {:.3} ms, max {:.3} ms; apply (settings) {apply:.3} ms", took[50], took[94], took[99]);
        }
    }
    Ok(())
}

#[test]
fn card_split_animates_colors_and_games_with_skins_scrolling_and_reversals() -> Result<()> {
    use smooth_core::config::{FullscreenBar, SettingsSkin};
    use windows::Win32::System::WinRT::*;
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)?; }
    let _queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })?
    };
    let gfx = &Gfx::new()?;
    let look = smooth_platform::util::SystemLook {
        dark: false, transparency: true, animations: true, h24: true, russian: false, accent: None,
    };
    let mut st = State::new(Default::default(), look);
    st.gentle = true;
    st.cfg.look.settings_skin = SettingsSkin::Frosted;
    let lens = Lens::new(gfx)?;
    let style = GlassStyle::new(gfx, smooth_compose::Backdrop::Solid, 1.0,
        smooth_compose::glass::Shade { on: false, strength: 1.0, soft: 0.5 })?;

    // Colors: Shadow off -> on -> off (with rapid half-way reversal and scrolled tall viewport).
    let colors = What::Settings(SettingsPage::Colors);
    let small = rect(0.0, 0.0, 776.0, 340.0);
    let ctx = Ctx { w: 800.0, h: 380.0, monitor: st.monitor, apps: 0, zoom: 1.0 };
    let mut desk = Surface::new(&Cx { gfx, st: &st, motion: Default::default(), ctx, scale: 1.5, base: 1.5, lens: &lens, changing_theme: false, pal: None },
        &style, (ctx.w * 1.5, ctx.h * 1.5), &colors, small, (0.5, 0.5), 0.0)?;
    desk.glass.show()?;
    let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale: 1.5, base: 1.5, lens: &lens, changing_theme: false, pal: None };
    desk.page.scroll_to(&cx, &colors, 48.0)?;
    assert!(desk.page.scrolled() > 0.0);

    let update = |desk: &mut Surface, st: &State, w: &What| {
        let cx = Cx { gfx, st, motion: Default::default(), ctx, scale: 1.5, base: 1.5, lens: &lens, changing_theme: false, pal: None };
        desk.update(&cx, &style, w, small, views::topic::VIEW, cx.motion.follow())
    };
    // Open Shadow (child row inside card).
    st.cfg.look.shadow = true;
    update(&mut desk, &st, &colors)?;
    {
        let body = desk.page.body.as_ref().unwrap();
        let split = body.split.as_ref().expect("card split active on open");
        assert!(!split.fold);
        assert!(split.card.is_some());
        assert!(body.bare_band.is_some());
        assert!(!body.rest_strips.is_empty());
        assert!(body.limit() > 0.0 && split.card.as_ref().unwrap().soft);
    }
    // Reverse halfway before settling: closes cleanly using bare_band.
    st.cfg.look.shadow = false;
    update(&mut desk, &st, &colors)?;
    {
        let body = desk.page.body.as_ref().unwrap();
        let split = body.split.as_ref().expect("card split active on half-way close");
        assert!(split.card.is_some());
        assert!(split.outgoing.Children()?.Count()? >= 1);
    }
    // Quick repeated click back to open before settling, with changed corner roundness and skin.
    st.cfg.look.round = 0.25;
    st.cfg.look.settings_skin = SettingsSkin::Round;
    st.cfg.look.shadow = true;
    update(&mut desk, &st, &colors)?;
    assert!(desk.page.body.as_ref().unwrap().split.as_ref().unwrap().card.is_some());

    // Settle completely: SplitCard is removed and resting strips are restored.
    desk.tick(Instant::now() + Duration::from_secs(5));
    let body = desk.page.body.as_ref().unwrap();
    assert!(body.split.is_none());
    assert!(body.rest_strips.is_empty());
    assert!(body.bare_band.is_some());

    // Games: child row inside a card that continues below boundary(2).
    let games = What::Settings(SettingsPage::Games);
    update(&mut desk, &st, &games)?;
    st.cfg.games.fullscreen = FullscreenBar::HoldEdge;
    update(&mut desk, &st, &games)?;
    assert!(desk.page.body.as_ref().unwrap().split.as_ref().unwrap().card.is_some());
    desk.tick(Instant::now() + Duration::from_secs(5));
    st.cfg.games.fullscreen = FullscreenBar::AsNow;
    update(&mut desk, &st, &games)?;
    let body = desk.page.body.as_ref().unwrap();
    let split = body.split.as_ref().unwrap();
    assert!(split.card.is_some());
    assert!(split.outgoing.Children()?.Count()? >= 1);
    desk.tick(Instant::now() + Duration::from_secs(5));
    assert!(desk.page.body.as_ref().unwrap().split.is_none());

    st.cfg.look.settings_skin = SettingsSkin::Windows;
    update(&mut desk, &st, &games)?;
    for mode in [FullscreenBar::HoldEdge, FullscreenBar::AsNow, FullscreenBar::HoldEdge] {
        st.cfg.games.fullscreen = mode;
        update(&mut desk, &st, &games)?;
        let body = desk.page.body.as_ref().unwrap();
        let split = body.split.as_ref().expect("tile strip follows the moving seam");
        assert!(split.card.is_none() && body.bare_band.is_none());
        assert!(split.lower.Children()?.Count()? > 0);
        if mode == FullscreenBar::AsNow {
            assert!(split.outgoing.Children()?.Count()? > 0);
        }
    }
    desk.tick(Instant::now() + Duration::from_secs(5));
    assert!(desk.page.body.as_ref().unwrap().split.is_none());

    update(&mut desk, &st, &colors)?;
    for open in [true, false, true] {
        st.settings_view.toggle(SettingsPage::Colors, "more");
        update(&mut desk, &st, &colors)?;
        let body = desk.page.body.as_ref().unwrap();
        let split = body.split.as_ref().expect("tile fold uses the existing moving seam");
        assert!(split.fold && split.card.is_none() && body.bare_band.is_none());
        let header = body.out.spots.iter().find(|s| matches!(s.act, Act::FoldSetting(..))).unwrap();
        assert_eq!(split.start, ((header.r.bottom() - 10.0) * split.scale).round());
        assert!(body.hover.visual.Size()?.Y >= split.was.max(split.seam));
        assert_eq!(body.out.fold_arrow.unwrap().1, open);
    }
    let scale = desk.page.body.as_ref().unwrap().split.as_ref().unwrap().scale;
    desk.tick(Instant::now() + Duration::from_secs(5));
    let body = desk.page.body.as_ref().unwrap();
    assert!(body.split.is_none());
    assert_eq!(body.hover.visual.Size()?.Y, body.total * scale);
    Ok(())
}

/// Scroll offset needed so `r` clears the soft top/bottom edges of `area_h`.
pub(crate) fn reveal_scroll_target(r: Rect, area_h: f32, limit: f32, scroll: f32) -> f32 {
    const EDGE: f32 = 24.0;
    let to = if r.y < 60.0 && r.bottom() + EDGE <= area_h {
        0.0
    } else if r.y - EDGE < scroll {
        r.y - EDGE
    } else if r.bottom() + EDGE > scroll + area_h {
        r.bottom() + EDGE - area_h
    } else {
        scroll
    };
    to.clamp(0.0, limit)
}

#[derive(Clone, Debug)]
pub(crate) struct AnimatedRow {
    pub key: String,
    pub y: Animated,
    pub h: f32,
}

/// Live spring-driven row positions and scroll limit for a dynamically shortened list.
/// Hit testing uses live positions so clicks and stationary pointers see what is really on screen.
#[derive(Clone, Debug)]
pub(crate) struct AnimatedList {
    pub scroll: Animated,
    pub area_h: f32,
    pub total: f32,
    pub rows: Vec<AnimatedRow>,
}

impl Default for AnimatedList {
    fn default() -> Self {
        Self { scroll: Animated::new(0.0), area_h: 0.0, total: 0.0, rows: vec![] }
    }
}

impl AnimatedList {
    pub(crate) fn new(area_h: f32, total: f32) -> Self {
        Self { scroll: Animated::new(0.0), area_h, total, rows: vec![] }
    }

    pub(crate) fn limit(&self) -> f32 {
        (self.total - self.area_h).max(0.0)
    }

    pub(crate) fn scroll_to(&mut self, to: f32, spring: Option<Spring>, now: Instant) -> f32 {
        let clamped = to.clamp(0.0, self.limit());
        self.scroll.go(now, clamped, spring);
        clamped
    }

    pub(crate) fn resize(&mut self, area_h: f32, total: f32, spring: Option<Spring>, now: Instant) -> f32 {
        self.area_h = area_h;
        self.total = total;
        let to = self.scroll.target();
        self.scroll_to(to, spring, now)
    }

    pub(crate) fn sync(&mut self, targets: &[(String, f32, f32)], spring: Option<Spring>, now: Instant) {
        let mut next = Vec::with_capacity(targets.len());
        for (key, target_y, h) in targets {
            let mut y = self
                .rows
                .iter()
                .find(|r| &r.key == key)
                .map_or_else(|| Animated::new(*target_y), |r| r.y);
            if y.target() != *target_y || (spring.is_none() && !y.settled(now)) {
                y.go(now, *target_y, spring);
            }
            next.push(AnimatedRow { key: key.clone(), y, h: *h });
        }
        self.rows = next;
    }

    pub(crate) fn row_y(&self, key: &str, now: Instant) -> Option<f32> {
        self.rows.iter().find(|r| r.key == key).map(|r| r.y.value(now))
    }

    pub(crate) fn row_index_at(&self, by_view: f32, now: Instant) -> Option<usize> {
        if by_view < 0.0 || by_view >= self.area_h {
            return None;
        }
        let by = by_view + self.scroll.value(now);
        self.rows.iter().position(|r| {
            let y = r.y.value(now);
            by >= y && by < y + r.h
        })
    }

    pub(crate) fn settled(&self, now: Instant) -> bool {
        self.scroll.settled(now) && self.rows.iter().all(|r| r.y.settled(now))
    }

    pub(crate) fn live_spot_rect(&self, s: &Spot, sprites: &[Sprite], now: Instant) -> Rect {
        match &s.act {
            Act::Result(_) if matches!(s.role, crate::ui::Role::Radio(_)) => {
                if let Some(sp) = sprites.iter().find(|sp| matches!(sp.draw, Drawn::SearchRow { .. }) && (sp.r.y - s.r.y).abs() < 0.5) {
                    if let Some(y) = self.row_y(&sp.key, now) {
                        return Rect { y, ..s.r };
                    }
                }
            }
            Act::ForgetSearch(k) => {
                let row_key = format!("search:{k}");
                if let (Some(live_y), Some(target_y)) = (self.row_y(&row_key, now), sprites.iter().find(|sp| sp.key == row_key).map(|sp| sp.r.y)) {
                    return s.r.offset(0.0, live_y - target_y);
                }
            }
            _ => {}
        }
        s.r
    }

    /// Next instant when the row under `by_view` changes (or when all springs finish settling).
    pub(crate) fn next_hit_change(&self, now: Instant, by_view: f32) -> Option<Instant> {
        if self.settled(now) {
            return None;
        }
        let end = self.scroll.ends().into_iter().chain(self.rows.iter().filter_map(|r| r.y.ends())).max()?;
        if end <= now {
            return None;
        }
        let here = self.row_index_at(by_view, now);
        let span = end.saturating_duration_since(now).min(Duration::from_secs(3));
        let steps = ((span.as_millis() / 8) as u64).clamp(1, 375);
        for i in 1..=steps {
            let t = now + Duration::from_millis((i * span.as_millis() as u64) / steps);
            if self.row_index_at(by_view, t) != here {
                return Some(t);
            }
        }
        Some(end)
    }
}

/// The scrolled part. It is painted in strips, and only the ones near the view exist.
struct Body {
    clip: ContainerVisual,
    scroller: ContainerVisual,
    strips: BTreeMap<i32, Layer>,
    rest_strips: BTreeMap<i32, Layer>,
    bare_band: Option<BareBand>,
    colour_band: Option<BareBand>,
    split: Option<ListSplit>,
    arrow: Option<Layer>,
    hover: Frame,
    ring: Option<Frame>,
    ring_key: Option<String>,
    focus: Option<Frame>,
    caret: Option<Caret>,
    thumb: Mark,
    thumb_shown: bool,
    area: Rect,
    total: f32,
    scroll: f32,
    list: AnimatedList,
    clearing_from_scroll: Option<f32>,
    reveal_until: Option<Instant>,
    edges_total: Option<f32>,
    /// Where it was (physical pixels) when the chosen row was last shown.
    ring_scroll: f32,
    out: Out,
    chips: HashMap<String, Chip>,
    /// Folder key and the icon still on its way into the picture.
    landing: Option<(String, Visual)>,
    leaving_pin: Option<(String, Visual)>,
    /// In what colours they are.
    pal: Palette,
    moving: Moving,
    /// The list became longer or shorter: what was there turns into what is there now.
    turned: bool,
    /// The one on the pointer, which is not told where to be, and the one under it.
    held: Option<String>,
    raised: Option<String>,
    /// The scroll mark is wider while the pointer is there.
    wide: bool,
    skin: Option<crate::skin::Skin>,
    /// On their way out.
    gone: Vec<(ContainerVisual, Visual, Instant)>,
}

/// An island in the settings or a Start tile. The holder glides along the grid, what is in it rises,
/// gives way and grows; for a Start app tile `back` and `icon` animate on springs when forming a folder.
struct Chip {
    sprite: Sprite,
    holder: ContainerVisual,
    inner: ContainerVisual,
    plain: Layer,
    lit: Layer,
    back: Option<Layer>,
    icon: Option<Layer>,
    soft: bool,
}

/// The scroll mark has the margin of the panel to itself: this much beside the list, with a small gap.
const GUTTER: f32 = 14.0;
const MARK_GAP: f32 = 5.0;
const MARK: f32 = 5.0;

impl Body {
    fn new(cx: &Cx, host: &ContainerVisual, area: Rect, total: f32) -> Result<Body> {
        let c = &cx.gfx.compositor;
        let k = cx.scale;
        let a = px(area, k);
        let clip = c.CreateContainerVisual()?;
        clip.SetOffset(Vector3 { X: a.x, Y: a.y, Z: 0.0 })?;
        clip.SetSize(Vector2 { X: a.w + (GUTTER * k).round(), Y: a.h })?;
        clip.SetClip(&c.CreateInsetClip()?)?;
        let scroller = c.CreateContainerVisual()?;
        clip.Children()?.InsertAtTop(&scroller)?;
        let hover = Frame::new(cx.gfx, (a.w, total * k), 0.0, cx.pal().glow)?;
        scroller.Children()?.InsertAtTop(&hover.visual)?;
        let thumb = Mark::new(cx.gfx, cx.pal().faint)?;
        thumb.visual.SetOpacity(0.0)?;
        clip.Children()?.InsertAtTop(&thumb.visual)?;
        host.Children()?.InsertAtTop(&clip)?;
        Ok(Body { clip, scroller, strips: BTreeMap::new(), rest_strips: BTreeMap::new(), bare_band: None, colour_band: None, split: None, arrow: None, hover, ring: None, ring_key: None, focus: None, caret: None, thumb, thumb_shown: false, area, total, scroll: 0.0, list: AnimatedList::new(area.h, total), clearing_from_scroll: None, reveal_until: None, edges_total: None, ring_scroll: 0.0, out: Out::default(), chips: HashMap::new(), landing: None, leaving_pin: None, pal: cx.pal(), skin: None, moving: Moving::default(), turned: false, held: None, raised: None, wide: false, gone: vec![] })
    }

    // ShapeVisual clips its own geometry. A split reuses the old list, whose
    // height otherwise leaves just a sliver of hover below the fold header.
    fn size_row_frames(&self, height: f32) -> Result<()> {
        for frame in [Some(&self.hover), self.ring.as_ref(), self.focus.as_ref()].into_iter().flatten() {
            let mut size = frame.visual.Size()?;
            size.Y = height;
            frame.visual.SetSize(size)?;
        }
        Ok(())
    }

    fn part(&mut self, cx: &Cx, glass: &Glass, change: (f32, f32, f32, bool), card: Option<CardSplit>, total: f32) -> Result<()> {
        self.join()?;
        let k = cx.scale;
        let (start_dip, was_dip, seam_dip, fold) = change;
        let [start, was, seam] = [start_dip, was_dip, seam_dip].map(|v| (v * k).round());
        if was == seam { return Ok(()); }
        let c = &cx.gfx.compositor;
        let kids = self.scroller.Children()?;
        glass.part(was, seam);
        glass.within(was, seam);
        let band = |end: f32, alpha: (f32, f32)| -> Result<ContainerVisual> {
            let v = c.CreateContainerVisual()?;
            v.SetSize(Vector2 { X: (self.area.w * k).ceil(), Y: end })?;
            let clip = c.CreateInsetClip()?;
            clip.SetTopInset(start)?;
            glass.cut(&clip, end)?;
            v.SetClip(&clip)?;
            if alpha.0 == alpha.1 {
                v.SetOpacity(alpha.0)?;
            } else {
                glass.along(&v, h!("Opacity"), (was, seam), alpha)?;
            }
            kids.InsertAtBottom(&v)?;
            Ok(v)
        };
        let (out_alpha, in_alpha) = band_opacities(start, was, seam);
        let outgoing = band(was, out_alpha)?;
        let incoming = band(seam, in_alpha)?;
        let lower = c.CreateContainerVisual()?;
        lower.SetSize(Vector2 { X: (self.area.w * k).ceil(), Y: (total * k).ceil() })?;
        let cut = c.CreateInsetClip()?;
        cut.SetTopInset(seam)?;
        lower.SetClip(&cut)?;
        glass.hang(&lower, 0.0, seam)?;
        kids.InsertAtBottom(&lower)?;
        let mut split_card = match card {
            Some(cs) => {
                let sc = SplitCard::new(cx, glass, cs, start, was, seam)?;
                kids.InsertAtBottom(&sc.visual)?;
                Some(sc)
            }
            None => None,
        };
        let bare = if self.colour_band.as_ref().is_some_and(|b| (b.y1 - start_dip).abs() < 0.25) {
            self.colour_band.take()
        } else {
            self.bare_band.take()
        };
        let old_strips = std::mem::take(&mut self.strips);
        for (_, strip) in &old_strips {
            kids.Remove(&strip.visual)?;
        }
        let mut bare_used = None;
        if let Some(cs) = card {
            if out_alpha != (0.0, 0.0) {
                if let Some(band) = bare.filter(|b| b.matches(start_dip, was_dip, self.area.w, k, cs.y)) {
                    band.layer.visual.SetOffset(Vector3 { X: 0.0, Y: band.y0_px, Z: 0.0 })?;
                    outgoing.Children()?.InsertAtBottom(&band.layer.visual)?;
                    bare_used = Some(band);
                } else if cs.old_end <= start_dip + 0.25 {
                    for (_, strip) in old_strips {
                        outgoing.Children()?.InsertAtBottom(&strip.visual)?;
                    }
                }
            }
        } else {
            for (_, strip) in old_strips {
                outgoing.Children()?.InsertAtBottom(&strip.visual)?;
            }
        }
        self.moving.lift(k, &self.scroller, &outgoing, start, was)?;
        let old_limit = self.limit();
        let old_height = self.thumb.visual.Size()?.Y;
        // Leave room for both destinations while the pointer follows a moving row.
        self.size_row_frames(self.total.max(total) * k)?;
        self.total = total;
        if let Some(sc) = split_card.as_mut() {
            if self.limit() > 0.0 {
                sc.soften(cx, &self.scroller.cast()?, self.area.h * k, self.total * k, 26.0 * k)?;
            }
        }
        if let Some(band) = bare_used {
            if self.limit() > 0.0 {
                soft_edges(cx.gfx, &band.layer, &self.scroller.cast()?, band.y0_px, self.area.h * k, self.total * k, 26.0 * k)?;
            } else {
                band.layer.visual.SetBrush(band.layer.brush())?;
            }
        }
        self.split = Some(ListSplit { start, was, seam, scale: k, fold, old_thumb: (old_height, old_limit), card: split_card, outgoing, incoming, lower });
        let at = self.scroll.min(self.limit());
        if at != self.scroll {
            self.scroll = at;
            glide(&self.scroller, 0.0, -(at * k).round(), cx.motion.follow())?;
        }
        self.mark(k, cx.motion.follow())?;
        let height = self.thumb.visual.Size()?.Y;
        glass.along(&self.thumb.visual, h!("Size.Y"), (was, seam), (old_height, height))?;
        glass.along(&self.thumb.visual, h!("Opacity"), (was, seam),
            ((old_limit > 0.0) as u8 as f32, (self.limit() > 0.0) as u8 as f32))
    }

    fn join(&mut self) -> Result<()> {
        let Some(s) = self.split.take() else { return Ok(()) };
        self.size_row_frames(self.total * s.scale)?;
        let kids = self.scroller.Children()?;
        for v in [s.outgoing, s.incoming, s.lower] {
            kids.Remove(&v)?;
        }
        if let Some(c) = s.card {
            kids.Remove(&c.visual)?;
        }
        let rest = std::mem::take(&mut self.rest_strips);
        if rest.is_empty() {
            for strip in self.strips.values() { strip.visual.SetClip(None)?; }
        } else {
            for strip in self.strips.values() {
                kids.Remove(&strip.visual)?;
            }
            for strip in rest.values() {
                kids.InsertAtBottom(&strip.visual)?;
            }
            self.strips = rest;
        }
        if let (Some(a), Some((r, open))) = (&self.arrow, self.out.fold_arrow) {
            put(&a.visual, h!("RotationAngleInDegrees"), if open { 180.0 } else { 0.0 })?;
            put(&a.visual, h!("Offset.Y"), px(r, s.scale).y)?;
        }
        self.thumb.visual.StopAnimation(h!("Size.Y"))?;
        self.thumb.visual.StopAnimation(h!("Opacity"))?;
        self.mark(s.scale, None)?;
        self.moving.land(s.scale)
    }

    fn paint_arrow(&mut self, cx: &Cx, glass: &Glass) -> Result<()> {
        let Some((r, open)) = self.out.fold_arrow else { return Ok(()) };
        if self.arrow.is_none() {
            let arrow = cx.gfx.layer()?;
            self.scroller.Children()?.InsertBelow(&arrow.visual, &self.hover.visual)?;
            self.arrow = Some(arrow);
        }
        let arrow = self.arrow.as_ref().unwrap();
        let k = cx.scale;
        arrow.paint(r.w, r.h, k, |p| p.icon(crate::ui::g::DOWN, p.area(), 14.0, cx.pal().dim))?;
        let q = px(r, k);
        let v = &arrow.visual;
        v.SetBrush(arrow.brush())?;
        if self.limit() > 0.0 {
            soft_edges(cx.gfx, arrow, &self.scroller.cast()?, q.y, self.area.h * k, self.total * k, 26.0 * k)?;
        }
        v.SetCenterPoint(Vector3 { X: q.w / 2.0, Y: q.h / 2.0, Z: 0.0 })?;
        let angle = if open { 180.0 } else { 0.0 };
        put(v, h!("Offset.X"), q.x)?;
        if let Some(s) = self.split.as_ref().filter(|s| q.y >= s.seam) {
            glass.hang(v, q.y, s.seam)?;
        } else {
            put(v, h!("Offset.Y"), q.y)?;
        }
        match self.split.as_ref().filter(|s| s.fold) {
            Some(s) => glass.along(v, h!("RotationAngleInDegrees"), (s.was, s.seam), (180.0 - angle, angle)),
            None => put(v, h!("RotationAngleInDegrees"), angle),
        }
    }
    fn finish_landing(&self) -> Result<()> {
        if let Some((key, fly)) = &self.landing {
            put(fly, h!("Opacity"), 0.0)?;
            if let Some(c) = self.chips.get(key) {
                put(&c.lit.visual, h!("Opacity"), 0.0)?;
                put(&c.plain.visual, h!("Opacity"), 1.0)?;
            }
        }
        Ok(())
    }
    fn paint(&mut self, cx: &Cx, w: &What, again: bool) -> Result<()> {
        self.paint_with(cx, w, again, None, None).map(|_| ())
    }
    fn paint_with(
        &mut self,
        cx: &Cx,
        w: &What,
        again: bool,
        pin_out: Option<&views::start::PinOut>,
        glass: Option<&Glass>,
    ) -> Result<Option<(Rect, views::start::PinFlightPlan, Duration)>> {
        let k = cx.scale;
        let now = Instant::now();
        if *w == What::Notes { cx.st.pad.scroll.set(self.scroll); }
        if *w == What::Start && views::start::showing_pins(cx.st) {
            cx.st.start_pins_scroll.set(self.scroll);
        }
        let anim_scroll = self.seen_scroll(now);
        let min_s = self.scroll.min(anim_scroll);
        let max_s = self.scroll.max(anim_scroll);
        let last = ((self.total / TILE).ceil() as i32 - 1).max(0);
        let from = (((min_s - TILE * 0.5) / TILE).floor() as i32).clamp(0, last);
        let to = (((max_s + self.area.h + TILE * 0.5) / TILE).floor() as i32).clamp(0, last);
        let kids = self.scroller.Children()?;
        let was_editing = *w == What::Start && self.out.edits.iter().any(|e| e.0 == Field::FolderName);
        let clearing_recents = again
            && *w == What::Start
            && cx.st.showing_recents()
            && (cx.st.results.is_empty() || !cx.st.cfg.search.remember)
            && self.chips.values().any(|c| matches!(c.sprite.draw, Drawn::SearchRow { .. }));
        let time = if again && !clearing_recents && (std::mem::take(&mut self.turned) || cx.st.gentle) && pin_out.is_none() && !was_editing {
            cx.color_time()
        } else { Duration::ZERO };
        self.strips.retain(|i, l| {
            let keep = self.split.is_some() || (from - !again as i32..=to + !again as i32).contains(i);
            if !keep {
                let _ = kids.Remove(&l.visual);
            }
            keep
        });
        if self.split.is_none() {
            self.rest_strips.clear();
        }
        let card_y = self.split.as_ref().and_then(|s| s.card.as_ref()).map(|c| c.card.y);
        if again {
            let limited = self.limit() > 0.0;
            let (area_h, total) = (self.area.h * k, self.total * k);
            let scroller: Visual = self.scroller.cast()?;
            if let Some(sc) = self.split.as_mut().and_then(|s| s.card.as_mut()) {
                sc.paint(cx)?;
                if limited {
                    sc.soften(cx, &scroller, area_h, total, 26.0 * k)?;
                } else {
                    sc.unsoften()?;
                }
            }
        }
        if clearing_recents {
            self.reveal_until = (!cx.motion.reduced).then(|| now + cx.motion.content_out() + cx.motion.content_in());
        } else if !again {
            // Keep existing reveal schedule during scroll; cancel only if recents are no longer empty or reduced.
        } else if !cx.st.showing_recents() || !cx.st.results.is_empty() || cx.motion.reduced || self.reveal_until.is_some_and(|t| now >= t) {
            self.reveal_until = None;
        }
        for i in from..=to {
            if self.strips.contains_key(&i) && !again {
                continue;
            }
            let y = i as f32 * TILE;
            let h = TILE.min(self.total - y).max(1.0);
            let fresh = !self.strips.contains_key(&i);
            if fresh {
                self.strips.insert(i, cx.gfx.layer()?);
            }
            let l = &self.strips[&i];
            let out = &mut self.out;
            #[cfg(test)]
            if matches!(w, What::Settings(_)) { TILE_PAINTS.set(TILE_PAINTS.get() + 1); }
            l.turn(self.area.w, h, k, time, |p| {
                p.inner(rect(0.0, -y, self.area.w, self.total), |p| {
                    let mut ui = Ui::with_pal(p, cx.st, cx.ctx, cx.pal());
                    cx.st.settings_view.without_card(card_y, || views::body(&mut ui, w));
                    *out = ui.out;
                })
            })?;
            if clearing_recents {
                reveal_delayed(&l.visual, cx.motion.content_in(), cx.motion.content_out())?;
            } else if self.reveal_until.is_none() {
                put(&l.visual, h!("Opacity"), 1.0)?;
            }
            let top = (y * k).round();
            if card_y.is_some() {
                let rest_fresh = !self.rest_strips.contains_key(&i);
                if rest_fresh {
                    self.rest_strips.insert(i, cx.gfx.layer()?);
                }
                let rl = &self.rest_strips[&i];
                rl.paint(self.area.w, h, k, |p| {
                    p.inner(rect(0.0, -y, self.area.w, self.total), |p| {
                        let mut ui = Ui::with_pal(p, cx.st, cx.ctx, cx.pal());
                        cx.st.settings_view.without_card(None, || views::body(&mut ui, w));
                    })
                })?;
                if rest_fresh {
                    rl.visual.SetOffset(Vector3 { X: 0.0, Y: top, Z: 0.0 })?;
                }
                if self.limit() > 0.0 {
                    soft_edges(cx.gfx, rl, &self.scroller.cast()?, top, self.area.h * k, self.total * k, 26.0 * k)?;
                } else if !rest_fresh {
                    rl.visual.SetBrush(rl.brush())?;
                }
            }
            if fresh {
                l.visual.SetOffset(Vector3 { X: 0.0, Y: top, Z: 0.0 })?;
                if self.limit() > 0.0 {
                    soft_edges(cx.gfx, l, &self.scroller.cast()?, top, self.area.h * k, self.total * k, 26.0 * k)?;
                }
                if let Some(sc) = self.split.as_ref().and_then(|s| s.card.as_ref()) {
                    kids.InsertAbove(&l.visual, &sc.visual)?;
                } else {
                    kids.InsertAtBottom(&l.visual)?;
                }
                if let Some(s) = &self.split {
                    // Three views of one texture. Keep the top where it is, uncover
                    // the middle and carry the rest on the edge, including across tiles.
                    let clip = cx.gfx.compositor.CreateInsetClip()?;
                    clip.SetBottomInset((top + l.visual.Size()?.Y - s.start).max(0.0))?;
                    l.visual.SetClip(&clip)?;
                    for (host, moving) in [(&s.incoming, false), (&s.lower, true)] {
                        let pic = cx.gfx.compositor.CreateSpriteVisual()?;
                        pic.SetSize(l.visual.Size()?)?;
                        pic.SetOffset(l.visual.Offset()?)?;
                        if moving && self.limit() > 0.0 {
                            carried_edges(cx.gfx, &pic, l.brush(), &self.scroller.cast()?, &s.lower.cast()?, top, self.area.h * k, self.total * k, 26.0 * k)?;
                        } else {
                            pic.SetBrush(&l.visual.Brush()?)?;
                        }
                        host.Children()?.InsertAtBottom(&pic)?;
                    }
                }
            }
        }
        if matches!(w, What::Settings(_)) {
            // Shadow and the colour editor can be open at the same time.
            for (id, cache) in [(1, &mut self.bare_band), (5, &mut self.colour_band)] {
                let Some((y1, y2, cy)) = open_card_band(&self.out, id) else {
                    *cache = None;
                    continue;
                };
                let need = again || cache.as_ref().is_none_or(|b| !b.matches(y1, y2, self.area.w, k, cy));
                if need {
                    let y0_px = (y1 * k).floor();
                    let h_px = ((y2 * k).ceil() - y0_px).max(1.0);
                    let y0_dip = y0_px / k;
                    let h_dip = (h_px - 0.001) / k;
                    let layer = match cache.take() {
                        Some(b) => b.layer,
                        None => cx.gfx.layer()?,
                    };
                    layer.paint(self.area.w, h_dip, k, |p| {
                        p.inner(rect(0.0, -y0_dip, self.area.w, self.total), |p| {
                            let mut ui = Ui::with_pal(p, cx.st, cx.ctx, cx.pal());
                            cx.st.settings_view.without_card(Some(cy), || views::body(&mut ui, w));
                        })
                    })?;
                    *cache = Some(BareBand { y1, y2, card_y: cy, w: self.area.w, scale: k, y0_px, layer });
                }
            }
        }
        if *w == What::Start {
            let appearing = if again { cx.st.pin_appear.take() } else { None };
            let folders = if again { cx.st.ungrouping.take() } else { vec![] };
            let land = if again { cx.st.pin_land.take() } else { None };
            let flight = self.chips_with(cx, pin_out, appearing.as_deref(), &folders, land.as_ref(), clearing_recents)?;
            // Wait to update `ring` after `list.rows` is synced so `live_r` matches this frame.
            match self.out.ring {
                Some((r, q)) => {
                    if self.ring.is_none() {
                        let f = Frame::new(cx.gfx, (self.area.w * k, self.total.max(self.area.h) * k), 0.0, soft_ring(&cx.pal()))?;
                        kids.InsertBelow(&f.visual, &self.hover.visual)?;
                        self.ring = Some(f);
                    }
                    let f = self.ring.as_ref().unwrap();
                    let radius = cx.gfx.shared.corner(r.w, r.h, q) * k;
                    let sel_key = cx.st.results.get(cx.st.selected).and_then(|h| h.key.as_ref()).cloned();
                    let same_row = self.ring_key.is_some() && self.ring_key == sel_key;
                    let live_r = sel_key
                        .as_deref()
                        .and_then(|key| self.list.row_y(&format!("search:{key}"), now))
                        .map_or(r, |y| Rect { y, ..r });
                    let r_px = px(r, k);
                    if same_row && f.at().is_some() {
                        let sp = cx.motion.aside().map(|s| Spring::new(s.omega, 1.0));
                        f.go(r_px, radius, sp, Duration::ZERO)?;
                    } else if f.at().is_none() && (live_r.y - r.y).abs() > 0.5 && cx.motion.aside().is_some() {
                        let sp = Spring::new(cx.motion.aside().unwrap().omega, 1.0);
                        f.glide_from(px(live_r, k), radius, r_px, radius, sp)?;
                        fade(&f.visual, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                    } else {
                        f.follow_row(r_px, radius, cx.motion.follow(), cx.motion.content_in())?;
                    }
                    self.ring_key = sel_key;
                }
                None => {
                    self.ring_key = None;
                    if let Some(f) = &self.ring {
                        f.hide(cx.motion.content_out())?;
                    }
                }
            }
            match (self.out.caret, &self.caret) {
                (Some(r), Some(c)) => c.place(px(r, k))?,
                (Some(r), None) => {
                    let c = Caret::new(cx.gfx, cx.pal().accent)?;
                    kids.InsertAtTop(&c.visual)?;
                    c.place(px(r, k))?;
                    self.caret = Some(c);
                }
                (None, _) => {
                    if let Some(c) = self.caret.take() {
                        kids.Remove(&c.visual)?;
                    }
                }
            }
            if let Some(g) = glass { self.paint_arrow(cx, g)?; }
            let edges = Edges { scroller: &self.scroller, view: self.area.h * k, total: self.total * k, soft: 26.0 * k };
            let apart = glass.zip(self.split.as_ref()).map(|(glass, s)| Apart { glass, was: s.was, seam: s.seam });
            self.moving.sync(cx, &self.scroller, Next::Below(&self.hover.visual.cast()?), &self.out.parts, Some(edges), apart, &mut self.gone)?;
            return Ok(flight);
        }
        match self.out.ring {
            Some((r, q)) => {
                if self.ring.is_none() {
                    let f = Frame::new(cx.gfx, (self.area.w * k, self.total * k), 0.0, soft_ring(&cx.pal()))?;
                    kids.InsertBelow(&f.visual, &self.hover.visual)?;
                    self.ring = Some(f);
                }
                let f = self.ring.as_ref().unwrap();
                let radius = cx.gfx.shared.corner(r.w, r.h, q) * k;
                let r = px(r, k);
                if matches!(w, What::Settings(_)) {
                    f.follow_row(r, radius, cx.motion.follow(), cx.motion.content_in())?;
                } else if matches!(w, What::Clips | What::Notes) {
                    // Match the wheel spring so the plate and the scrolling list move together.
                    let spring = cx.motion.follow().map(|s| Spring::new(s.omega, 1.0));
                    // After the wheel it is as far as it looks, not as far as the rows are apart.
                    let rolled = (self.scroll * k).round() - self.ring_scroll;
                    match f.active_rect().filter(|(old, _)| rolled != 0.0 && nearby(old.offset(0.0, rolled), r)) {
                        Some(_) => f.go(r, radius, spring, Duration::ZERO)?,
                        None => f.follow_row(r, radius, spring, Duration::ZERO)?,
                    }
                    self.ring_scroll = (self.scroll * k).round();
                } else {
                    f.go(r, radius, cx.motion.follow(), Duration::ZERO)?;
                }
            }
            None => {
                self.ring_key = None;
                if let Some(f) = self.ring.take() {
                    kids.Remove(&f.visual)?;
                }
            }
        }
        match (self.out.caret, &self.caret) {
            (Some(r), Some(c)) => c.place(px(r, k))?,
            (Some(r), None) => {
                let c = Caret::new(cx.gfx, cx.pal().accent)?;
                kids.InsertAtTop(&c.visual)?;
                c.place(px(r, k))?;
                self.caret = Some(c);
            }
            (None, _) => {
                if let Some(c) = self.caret.take() {
                    kids.Remove(&c.visual)?;
                }
            }
        }
        if let Some(g) = glass { self.paint_arrow(cx, g)?; }
        let edges = Edges { scroller: &self.scroller, view: self.area.h * k, total: self.total * k, soft: 26.0 * k };
        let apart = glass.zip(self.split.as_ref()).map(|(glass, s)| Apart { glass, was: s.was, seam: s.seam });
        self.moving.sync(cx, &self.scroller, Next::Below(&self.hover.visual.cast()?), &self.out.parts, Some(edges), apart, &mut self.gone)?;
        self.chips_with(cx, pin_out, None, &[], None, false)
    }
    /// Match the moving sprites in the scrolled body (settings islands, Start tiles) with the ones the view declared.
    fn chips_with(&mut self, cx: &Cx, pin_out: Option<&views::start::PinOut>, appearing: Option<&str>, folders: &[String], land: Option<&views::start::PinLand>, clearing_recents: bool) -> Result<Option<(Rect, views::start::PinFlightPlan, Duration)>> {
        let now = Instant::now();
        if self.out.sprites.is_empty() && self.chips.is_empty() {
            if !self.list.rows.is_empty() {
                self.list.sync(&[], None, now);
            }
            return Ok(None);
        }
        let k = cx.scale;
        let kids = self.scroller.Children()?;
        let first = self.chips.is_empty();
        let row_spring = cx.motion.aside().map(|s| Spring::new(s.omega, 1.0));
        let mut row_targets: Vec<(String, f32, f32)> = Vec::new();
        let edges_want = (self.limit() > 0.0 || !self.list.scroll.settled(now)).then_some(self.total);
        let edges_changed = self.edges_total != edges_want;
        self.edges_total = edges_want;
        if land.is_some() || pin_out.is_some() || cx.st.lifted.is_some() || !folders.is_empty() || cx.motion.reduced {
            self.finish_landing()?;
            self.landing = None;
        }
        let flight_target = pin_out.filter(|_| !cx.motion.reduced).and_then(|po| {
            let key = format!("start-pin:{}", po.app);
            let idx = self.out.sprites.iter().position(|s| s.key == key)?;
            let tile_r = self.out.sprites[idx].r;
            let plan = views::start::plan_pin_flight(po.from, tile_r, self.scroll, self.area.h);
            let handoff = pin_handoff(cx.motion);
            Some((idx, tile_r, plan, handoff))
        });
        let mut old = std::mem::take(&mut self.chips);
        // Use the previous grid, including its row and rounded pixel origin. Both
        // ends live in the same scroller, so the scroll offset cancels out.
        let mut origins = HashMap::new();
        for pin in folders {
            let Some((name, apps)) = views::start::folder(pin) else { continue };
            let Some(c) = old.remove(&format!("start-folder:{name}")) else { continue };
            let tile = c.sprite.r;
            let pos = px(tile, k);
            let back = views::start::folder_back(rect(pos.x / k, pos.y / k, tile.w, tile.h));
            for (slot, id) in apps.into_iter().enumerate() {
                origins.entry(id).or_insert((slot, views::start::folder_slot(back, slot)));
            }
            // The miniatures are now the app icons themselves.
            let time = cx.motion.content_out();
            if time.is_zero() {
                kids.Remove(&c.holder)?;
            } else {
                c.plain.paint(tile.w, tile.h, k, |p| {
                    crate::ui::folder_plate(p, &cx.pal(), p.area(), Some(name));
                })?;
                fade(&c.holder, None, 0.0, time, Duration::ZERO)?;
                self.gone.push((self.scroller.clone(), c.holder.cast()?, Instant::now() + time));
            }
        }
        for (idx, s) in self.out.sprites.iter().enumerate() {
            if !matches!(&s.draw, Drawn::Chip(..) | Drawn::PinTile { .. } | Drawn::FolderTile { .. } | Drawn::SearchRow { .. } | Drawn::BluetoothRow { .. }) {
                continue;
            }
            let r = px(s.r, k);
            let was = old.remove(&s.key).or_else(|| {
                // A rename changes the key, but the tile and its label stay put.
                if !matches!(s.draw, Drawn::FolderTile { editing: false, .. }) {
                    return None;
                }
                let key = old.values().find(|c| {
                    c.sprite.r == s.r && matches!(c.sprite.draw, Drawn::FolderTile { editing: true, .. })
                })?.sprite.key.clone();
                old.remove(&key)
            });
            let fresh = was.is_none();
            let origin = s.key.strip_prefix("start-pin:").and_then(|id| origins.get(id).copied())
                .filter(|_| fresh && !cx.motion.reduced && matches!(s.draw, Drawn::PinTile { lifted: false, preview_folder: false, .. }));
            let mut c = match was {
                Some(c) => c,
                None => {
                    let (holder, inner) = (cx.gfx.compositor.CreateContainerVisual()?, cx.gfx.compositor.CreateContainerVisual()?);
                    let (plain, lit) = (cx.gfx.layer()?, cx.gfx.layer()?);
                    lit.visual.SetOpacity(0.0)?;
                    inner.Children()?.InsertAtTop(&plain.visual)?;
                    inner.Children()?.InsertAtTop(&lit.visual)?;
                    holder.Children()?.InsertAtTop(&inner)?;
                    match &self.caret {
                        Some(ct) => kids.InsertBelow(&holder, &ct.visual)?,
                        None => kids.InsertAtTop(&holder)?,
                    }
                    Chip { sprite: s.clone(), holder, inner, plain, lit, back: None, icon: None, soft: false }
                }
            };
            let prev_px = px(c.sprite.r, k);
            let size_changed = (c.sprite.r.w, c.sprite.r.h) != (s.r.w, s.r.h);
            let is_chip = matches!(&s.draw, Drawn::Chip(..));
            let pal = cx.pal();
            match &s.draw {
                Drawn::PinTile { icon, name, lifted, preview_folder } => {
                    let back_r = views::start::folder_back(rect(0.0, 0.0, s.r.w, s.r.h));
                    let pic_r = pin_icon_rect(s.r.w, s.r.h);
                    let label_r = pin_label_rect(s.r.w, s.r.h);
                    if c.back.is_none() {
                        let back = cx.gfx.layer()?;
                        back.visual.SetOpacity(0.0)?;
                        c.inner.Children()?.InsertAtBottom(&back.visual)?;
                        c.back = Some(back);
                    }
                    if c.icon.is_none() {
                        let ico = cx.gfx.layer()?;
                        c.inner.Children()?.InsertAtTop(&ico.visual)?;
                        c.icon = Some(ico);
                    }
                    let same_pin = matches!(
                        (&c.sprite.draw, icon),
                        (Drawn::PinTile { icon: a, name: na, lifted: la, .. }, b)
                            if na == name && la == lifted && match (a, b) {
                                (Some(x), Some(y)) => Rc::ptr_eq(x, y),
                                (None, None) => true,
                                _ => false,
                            }
                    );
                    let stale = c.plain.stale()
                        || c.back.as_ref().is_some_and(Layer::stale)
                        || c.icon.as_ref().is_some_and(Layer::stale);
                    if fresh || self.pal != pal || !same_pin || size_changed || stale {
                        c.plain.paint(s.r.w, s.r.h, k, |p| {
                            if *lifted {
                                p.fill(pic_r, 11.0, pal.track);
                            } else {
                                p.text(
                                    name,
                                    label_r,
                                    Ui::style(12.0, 400, pal.text, smooth_compose::Align::Center),
                                );
                            }
                        })?;
                        c.plain.visual.SetCenterPoint(Vector3 { X: pic_r.cx() * k, Y: pic_r.cy() * k, Z: 0.0 })?;
                        if let Some(back) = &c.back {
                            back.paint(back_r.w, back_r.h, k, |p| p.fill(p.area(), 12.0, pal.track))?;
                            back.visual.SetOffset(Vector3 { X: (back_r.x * k).round(), Y: (back_r.y * k).round(), Z: 0.0 })?;
                            back.visual.SetCenterPoint(Vector3 { X: (back_r.w * k / 2.0).round(), Y: (back_r.h * k / 2.0).round(), Z: 0.0 })?;
                        }
                        if let Some(ico) = &c.icon {
                            ico.paint(pic_r.w, pic_r.h, k, |p| {
                                if !*lifted {
                                    let a = p.area();
                                    match icon {
                                        Some(b) => p.image_fit(b, a, 1.0),
                                        None => crate::ui::letter(p, &pal, name, a),
                                    }
                                }
                            })?;
                            ico.visual.SetCenterPoint(Vector3 { X: (pic_r.w * k / 2.0).round(), Y: (pic_r.h * k / 2.0).round(), Z: 0.0 })?;
                        }
                        c.inner.SetSize(Vector2 { X: r.w, Y: r.h })?;
                        c.inner.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: r.h / 2.0, Z: 0.0 })?;
                    }
                    let was_preview = !fresh && matches!(&c.sprite.draw, Drawn::PinTile { preview_folder: true, lifted: false, .. });
                    let now_preview = *preview_folder && !*lifted;
                    // Picking up a flying or appearing tile hands it to the pointer immediately, with no ghosts.
                    let picked_up = *lifted && !fresh && matches!(c.sprite.draw, Drawn::PinTile { lifted: false, .. });
                    if picked_up {
                        put(&c.holder, h!("Opacity"), 1.0)?;
                        scale(&c.inner, None, 1.0, None, Duration::ZERO)?;
                        put(&c.plain.visual, h!("Opacity"), 1.0)?;
                        glide(&c.plain.visual, 0.0, 0.0, None)?;
                        scale(&c.plain.visual, None, 1.0, None, Duration::ZERO)?;
                        if let Some(ico) = &c.icon {
                            put(&ico.visual, h!("Opacity"), 1.0)?;
                        }
                    }
                    if fresh || picked_up || was_preview != now_preview || size_changed {
                        let spring = if fresh || picked_up {
                            None
                        } else if now_preview {
                            cx.motion.follow()
                        } else {
                            cx.motion.retreat()
                        };
                        let ftime = if fresh {
                            Duration::ZERO
                        } else if now_preview {
                            cx.motion.content_in()
                        } else {
                            cx.motion.content_out()
                        };
                        if let Some(back) = &c.back {
                            let bs = if now_preview { 1.0 } else { 0.45 };
                            let bo = if now_preview { 1.0 } else { 0.0 };
                            scale(&back.visual, fresh.then_some(bs), bs, spring, Duration::ZERO)?;
                            fade(&back.visual, fresh.then_some(bo), bo, ftime, Duration::ZERO)?;
                        }
                        if let Some(ico) = &c.icon {
                            if let Some((slot, from)) = origin {
                                let delay = cx.motion.content_out().mul_f32(slot.min(6) as f32 / 8.0);
                                let from_local = from.offset(-r.x / k, -r.y / k);
                                let sp = cx.motion.swell();
                                fly_icon(ico, from_local, pic_r, k, sp, delay)?;
                                if slot >= 4 {
                                    reveal_delayed(&ico.visual, cx.motion.content_in(), delay)?;
                                }
                                let nf = name_flight(from_local, pic_r, k);
                                c.plain.visual.SetCenterPoint(Vector3 { X: nf.center.0, Y: nf.center.1, Z: 0.0 })?;
                                c.plain.visual.SetOffset(Vector3 { X: nf.start_offset.0, Y: nf.start_offset.1, Z: 0.0 })?;
                                c.plain.visual.SetScale(Vector3 { X: nf.start_scale, Y: nf.start_scale, Z: 1.0 })?;
                                go(&c.plain.visual, h!("Offset.X"), Some(nf.start_offset.0), 0.0, sp, delay)?;
                                go(&c.plain.visual, h!("Offset.Y"), Some(nf.start_offset.1), 0.0, sp, delay)?;
                                scale(&c.plain.visual, Some(nf.start_scale), 1.0, sp, delay)?;
                                reveal_name(&c.plain.visual, name_reveal_timing(sp, delay))?;
                            } else {
                                let target = if now_preview { views::start::folder_slot(back_r, 0) } else { pic_r };
                                glide(&ico.visual, (target.cx() - 20.0) * k, (target.cy() - 20.0) * k, spring)?;
                                let size = target.w / 40.0;
                                scale(&ico.visual, fresh.then_some(size), size, spring, Duration::ZERO)?;
                            }
                        }
                    }
                    if (!c.soft || prev_px.y != r.y) && self.limit() > 0.0 {
                        moving_edges(cx.gfx, &c.plain, &self.scroller.cast()?, r.y, self.area.h * k, self.total * k, 26.0 * k)?;
                        if let Some(back) = &c.back {
                            soft_edges(cx.gfx, back, &self.scroller.cast()?, r.y + back_r.y * k, self.area.h * k, self.total * k, 26.0 * k)?;
                        }
                        if let Some(ico) = &c.icon {
                            moving_edges(cx.gfx, ico, &self.scroller.cast()?, r.y, self.area.h * k, self.total * k, 26.0 * k)?;
                        }
                        c.soft = true;
                    }
                }
                Drawn::SearchRow { icon, glyph, title, kind, remove } => {
                    row_targets.push((s.key.clone(), s.r.y, s.r.h));
                    let same_content = matches!(
                        &c.sprite.draw,
                        Drawn::SearchRow { icon: a, glyph: ga, title: ta, kind: ka, .. }
                            if match (a, icon) {
                                (Some(x), Some(y)) => Rc::ptr_eq(x, y),
                                (None, None) => true,
                                _ => false,
                            } && ga == glyph && ta == title && ka == kind
                    );
                    let was_remove = !fresh && matches!(c.sprite.draw, Drawn::SearchRow { remove: true, .. });
                    let stale = c.plain.stale() || c.lit.stale();
                    if fresh || self.pal != pal || !same_content || size_changed || stale {
                        c.plain.paint(s.r.w, s.r.h, k, |p| {
                            let a = p.area();
                            draw_sprite_in(
                                p,
                                &pal,
                                None,
                                &Drawn::SearchRow { icon: icon.clone(), glyph: *glyph, title: title.clone(), kind: kind, remove: false },
                                a,
                            )
                        })?;
                        c.lit.paint(s.r.w, s.r.h, k, |p| {
                            let a = p.area();
                            draw_search_cross(p, &pal, a)
                        })?;
                        c.inner.SetSize(Vector2 { X: r.w, Y: r.h })?;
                        c.inner.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: r.h / 2.0, Z: 0.0 })?;
                    }
                    let cross_to = if *remove { 1.0 } else { 0.0 };
                    if fresh {
                        c.lit.visual.SetOpacity(cross_to)?;
                        put(&c.lit.visual, h!("Opacity"), cross_to)?;
                    } else if was_remove != *remove {
                        let cross_time = if *remove { cx.motion.content_in() } else { cx.motion.content_out() };
                        fade(&c.lit.visual, None, cross_to, cross_time, Duration::ZERO)?;
                    }
                    if let Some(total_px) = edges_want {
                        if !c.soft || edges_changed {
                            holder_edges(cx.gfx, &c.plain, &self.scroller.cast()?, &c.holder.cast()?, self.area.h * k, total_px * k, 26.0 * k)?;
                            holder_edges(cx.gfx, &c.lit, &self.scroller.cast()?, &c.holder.cast()?, self.area.h * k, total_px * k, 26.0 * k)?;
                            c.soft = true;
                        }
                    } else if c.soft {
                        c.plain.visual.SetBrush(c.plain.brush())?;
                        c.lit.visual.SetBrush(c.lit.brush())?;
                        c.soft = false;
                    }
                }
                _ => {
                    if matches!(s.draw, Drawn::FolderTile { editing: true, .. })
                        && self.hover.at() == Some(px(s.r.inset(4.0, 3.0), k)) {
                        self.hover.hide(Duration::ZERO)?;
                    }
                    let skin = self.out.skin.as_deref().cloned();
                    let stale = c.plain.stale() || (is_chip && c.lit.stale());
                    if fresh || self.pal != pal || (is_chip && self.skin != skin) || c.sprite.draw != s.draw || size_changed || stale {
                        match &s.draw {
                            Drawn::Chip(glyph, name, _) => {
                                for (l, held) in [(&c.plain, false), (&c.lit, true)] {
                                    l.paint(s.r.w, s.r.h, k, |p| {
                                        let a = p.area();
                                        draw_sprite_in(p, &pal, skin.as_ref(), &Drawn::Chip(*glyph, name.clone(), held), a)
                                    })?;
                                }
                            }
                            _ => {
                                c.plain.paint(s.r.w, s.r.h, k, |p| {
                                    let a = p.area();
                                    draw_sprite_in(p, &pal, skin.as_ref(), &s.draw, a)
                                })?;
                            }
                        }
                        c.inner.SetSize(Vector2 { X: r.w, Y: r.h })?;
                        c.inner.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: r.h / 2.0, Z: 0.0 })?;
                        if is_chip && !fresh && prev_px.w != r.w {
                            // Another island has come or gone: each takes its new width without a jump.
                            go(&c.inner, h!("Scale.X"), Some(prev_px.w / r.w), 1.0, cx.motion.follow(), Duration::ZERO)?;
                        }
                    }
                    if (!c.soft || prev_px.y != r.y) && self.limit() > 0.0 {
                        // At the edges of the page they fade like all the rest.
                        soft_edges(cx.gfx, &c.plain, &self.scroller.cast()?, r.y, self.area.h * k, self.total * k, 26.0 * k)?;
                        if is_chip {
                            soft_edges(cx.gfx, &c.lit, &self.scroller.cast()?, r.y, self.area.h * k, self.total * k, 26.0 * k)?;
                        }
                        c.soft = true;
                    }
                }
            }
            let landing = match &s.draw {
                Drawn::FolderTile { name, .. } => land.filter(|l| l.folder == *name),
                _ => None,
            };
            let mut seamless_folder = false;
            if let Some(l) = landing {
                if let Some(from_app) = &l.from_app {
                    if let Some(old_tile) = old.remove(&format!("start-pin:{from_app}")) {
                        seamless_folder = matches!(&old_tile.sprite.draw, Drawn::PinTile { preview_folder: true, .. });
                        let _ = kids.Remove(&old_tile.holder);
                    }
                }
                if !cx.motion.reduced {
                    cx.st.cargo_instant.set(true);
                    let fly = cx.gfx.layer()?;
                    let key = cx.st.cfg.bar.icons.get(&l.app).map_or(l.app.as_str(), |s| s.as_str());
                    let bmp = cx.st.start_icon(key);
                    let app_name = cx.st.app_name(&l.app);
                    fly.paint(40.0, 40.0, k, |p| {
                        let a = p.area();
                        match &bmp {
                            Some(b) => p.image_fit(b, a, 1.0),
                            None => crate::ui::letter(p, &pal, &app_name, a),
                        }
                    })?;
                    fly.visual.SetCenterPoint(Vector3 { X: (20.0 * k).round(), Y: (20.0 * k).round(), Z: 0.0 })?;
                    // The folder may itself move a cell (even across rows). Start relative to
                    // its previous position and ride its holder all the way to the new one.
                    c.holder.Children()?.InsertAtTop(&fly.visual)?;
                    let target = l.target(rect(0.0, 0.0, s.r.w, s.r.h));
                    let from = rect(l.from.0 - prev_px.x / k - 20.0, l.from.1 - prev_px.y / k - 20.0, 40.0, 40.0);
                    fly_icon(&fly, from, target, k, cx.motion.follow(), Duration::ZERO)?;
                    let handoff = pin_handoff(cx.motion);
                    if l.slot >= 4 {
                        let time = handoff.mul_f32(0.25);
                        fade(&fly.visual, Some(1.0), 0.0, time, handoff - time)?;
                    } else {
                        // Keep the new picture ready behind a copy without the arriving app.
                        // Switch all three layers on the same frame, including on a reused chip.
                        let mut before = s.draw.clone();
                        if let Drawn::FolderTile { icons, .. } = &mut before {
                            icons.truncate(l.slot);
                        }
                        c.lit.paint(s.r.w, s.r.h, k, |p| {
                            let a = p.area();
                            if l.slot == 0 {
                                crate::ui::folder_plate(p, &pal, a, Some(&l.folder));
                            } else {
                                draw_sprite_in(p, &pal, None, &before, a);
                            }
                        })?;
                        if self.limit() > 0.0 {
                            soft_edges(cx.gfx, &c.lit, &self.scroller.cast()?, r.y, self.area.h * k, self.total * k, 26.0 * k)?;
                        }
                        switch_opacity(&c.lit.visual, 1.0, 0.0, handoff)?;
                        switch_opacity(&c.plain.visual, 0.0, 1.0, handoff)?;
                        switch_opacity(&fly.visual, 1.0, 0.0, handoff)?;
                    }
                    if !fresh {
                        play::swell(&c.inner.cast()?, 0.055, cx.motion.swell())?;
                    }
                    self.landing = Some((s.key.clone(), fly.visual.cast()?));
                    self.gone.push((c.holder.clone(), fly.visual.cast()?, Instant::now() + handoff + cx.motion.content_out()));
                }
            }
            let is_flight_target = flight_target.is_some_and(|(t, ..)| t == idx);
            if self.held.as_deref() != Some(&s.key) {
                if flight_target.is_some_and(|(t, ..)| first && idx > t) {
                    let prev_r = px(self.out.sprites[idx - 1].r, k);
                    go(&c.holder, h!("Offset.X"), Some(prev_r.x), r.x, cx.motion.aside(), Duration::ZERO)?;
                    go(&c.holder, h!("Offset.Y"), Some(prev_r.y), r.y, cx.motion.aside(), Duration::ZERO)?;
                } else {
                    let on = if is_chip {
                        cx.motion.follow()
                    } else if matches!(&s.draw, Drawn::SearchRow { .. }) {
                        row_spring
                    } else {
                        cx.motion.aside()
                    };
                    glide(&c.holder, r.x, r.y, on.filter(|_| !fresh && !is_flight_target))?;
                }
            }
            if self.leaving_pin.as_ref().is_some_and(|(key, _)| key == &s.key) {
                if let Some((_, holder)) = self.leaving_pin.take() {
                    put(&holder, h!("Opacity"), 0.0)?;
                }
            }
            if appearing.is_some_and(|id| s.key.strip_prefix("start-pin:") == Some(id)) && !cx.motion.reduced {
                let sp = cx.motion.swell();
                c.inner.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: 35.0 * k, Z: 0.0 })?;
                scale(&c.inner, Some(0.1), 1.0, sp, Duration::ZERO)?;
                fade(&c.holder, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                reveal_name(&c.plain.visual, name_reveal_timing(sp, Duration::ZERO))?;
            } else if is_flight_target || (fresh && !first && origin.is_none()) {
                if is_flight_target || seamless_folder {
                    fade(&c.holder, Some(1.0), 1.0, Duration::ZERO, Duration::ZERO)?;
                    scale(&c.inner, Some(1.0), 1.0, None, Duration::ZERO)?;
                } else if landing.is_some_and(|l| l.from_app.is_some()) {
                    fade(&c.holder, Some(1.0), 1.0, Duration::ZERO, Duration::ZERO)?;
                    scale(&c.inner, Some(0.86), 1.0, cx.motion.follow(), Duration::ZERO)?;
                } else if matches!(&s.draw, Drawn::BluetoothRow { .. }) {
                    fade(&c.holder, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                } else {
                    fade(&c.holder, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                    scale(&c.inner, Some(0.35), 1.0, cx.motion.bounce(), Duration::ZERO)?;
                }
            }
            if let Some((_, _, plan, handoff)) = flight_target.filter(|(t, ..)| *t == idx) {
                if plan.visible {
                    if let Some(ico) = &c.icon {
                        switch_opacity(&ico.visual, 0.0, 1.0, handoff)?;
                    }
                    switch_opacity(&c.plain.visual, 0.0, 1.0, handoff)?;
                }
            }
            c.sprite = s.clone();
            self.chips.insert(s.key.clone(), c);
        }
        self.pal = cx.pal();
        self.skin = self.out.skin.as_deref().cloned();
        let out = cx.motion.popover();
        let row_out = cx.motion.content_out();
        let clear_scroll = self.clearing_from_scroll.take().unwrap_or(0.0);
        // One tile taken off Start shrinks into its own place while the others close up.
        let alone = old.len() == 1;
        for c in old.into_values() {
            if matches!(&c.sprite.draw, Drawn::SearchRow { .. }) {
                if clearing_recents && !row_out.is_zero() {
                    let live_y = self.list.row_y(&c.sprite.key, now).unwrap_or(c.sprite.r.y);
                    let vy = (live_y - clear_scroll) * k;
                    if vy + c.sprite.r.h * k > 0.0 && vy < self.area.h * k {
                        kids.Remove(&c.holder)?;
                        self.clip.Children()?.InsertBelow(&c.holder, &self.thumb.visual)?;
                        c.plain.visual.SetBrush(c.plain.brush())?;
                        c.lit.visual.SetBrush(c.lit.brush())?;
                        glide(&c.holder, (c.sprite.r.x * k).round(), vy.round(), None)?;
                        fade(&c.holder, None, 0.0, row_out, Duration::ZERO)?;
                        self.gone.push((self.clip.clone(), c.holder.cast()?, now + row_out));
                    } else {
                        kids.Remove(&c.holder)?;
                    }
                    continue;
                }
                if row_out.is_zero() {
                    kids.Remove(&c.holder)?;
                } else {
                    fade(&c.holder, None, 0.0, row_out, Duration::ZERO)?;
                    self.gone.push((self.scroller.clone(), c.holder.cast()?, now + row_out));
                }
                continue;
            }
            if matches!(&c.sprite.draw, Drawn::BluetoothRow { .. }) {
                if row_out.is_zero() {
                    kids.Remove(&c.holder)?;
                } else {
                    fade(&c.holder, None, 0.0, row_out, Duration::ZERO)?;
                    self.gone.push((self.scroller.clone(), c.holder.cast()?, now + row_out));
                }
                continue;
            }
            if c.sprite.key.strip_prefix("start-pin:").is_some_and(|id| {
                land.is_some_and(|l| l.app == id) || pin_out.is_some_and(|po| po.app == id) || cx.st.lifted.as_deref() == Some(id)
                    || cx.st.pin_melt.as_ref().is_some_and(|m| m.app == id)
            }) {
                kids.Remove(&c.holder)?;
                continue;
            }
            let unpinned = matches!(&c.sprite.draw, Drawn::PinTile { lifted: false, .. } | Drawn::FolderTile { lifted: false, .. });
            if alone && unpinned && !cx.motion.reduced {
                self.leaving_pin = Some((c.sprite.key.clone(), c.holder.cast()?));
                if matches!(&c.sprite.draw, Drawn::PinTile { .. }) {
                    fade(&c.plain.visual, None, 0.0, cx.motion.content_out(), Duration::ZERO)?;
                }
                let time = melt_pin(&c.inner, &c.holder, (c.sprite.r.w * k / 2.0, 35.0 * k), cx.motion)?;
                self.gone.push((self.scroller.clone(), c.holder.cast()?, Instant::now() + time));
                continue;
            }
            zoom(&c.inner, None, 0.4, out)?;
            fade(&c.holder, None, 0.0, out, Duration::ZERO)?;
            self.gone.push((self.scroller.clone(), c.holder.cast()?, Instant::now() + out));
        }
        self.list.sync(&row_targets, row_spring.filter(|_| !first), now);
        Ok(flight_target.map(|(_, tile_r, plan, handoff)| (tile_r, plan, handoff)))
    }
    /// The page became longer or shorter: take what moves over from the list before, so it does not start anew,
    /// and what is painted, to go from the one to the other.
    fn adopt(&mut self, cx: &Cx, old: &mut Body) -> Result<()> {
        old.finish_landing()?;
        let k = cx.scale;
        let last = ((self.total / TILE).ceil() as i32 - 1).max(0);
        for (i, l) in std::mem::take(&mut old.strips) {
            old.scroller.Children()?.Remove(&l.visual)?;
            if i <= last {
                l.visual.SetBrush(l.brush())?;
                if self.limit() > 0.0 {
                    soft_edges(cx.gfx, &l, &self.scroller.cast()?, (i as f32 * TILE * k).round(), self.area.h * k, self.total * k, 26.0 * k)?;
                }
                self.scroller.Children()?.InsertAtBottom(&l.visual)?;
                self.strips.insert(i, l);
            }
        }
        self.moving.adopt(&mut old.moving, &old.scroller, &self.scroller, &self.hover.visual.cast()?)?;
        for c in old.chips.values_mut() {
            old.scroller.Children()?.Remove(&c.holder)?;
            self.scroller.Children()?.InsertAtTop(&c.holder)?;
            for l in [&c.plain, &c.lit].into_iter().chain(c.back.iter()).chain(c.icon.iter()) {
                l.visual.SetBrush(l.brush())?;
            }
            c.soft = false;
        }
        (self.chips, self.held, self.raised) = (std::mem::take(&mut old.chips), old.held.take(), old.raised.take());
        self.list = std::mem::take(&mut old.list);
        self.list.resize(self.area.h, self.total, None, Instant::now());
        if let Some(f) = old.ring.take() {
            old.scroller.Children()?.Remove(&f.visual)?;
            self.scroller.Children()?.InsertBelow(&f.visual, &self.hover.visual)?;
            self.ring = Some(f);
            self.ring_key = old.ring_key.take();
        }
        Ok(())
    }
    /// Smoothly adjust the scroll bounds, thumb, and scroller in place when the list grows or shrinks.
    fn resize_total(&mut self, cx: &Cx, total: f32, clearing_recents: bool) -> Result<()> {
        let k = cx.scale;
        let now = Instant::now();
        let prev_total = self.total;
        self.size_row_frames(prev_total.max(total).max(self.area.h) * k)?;
        self.total = total;
        if clearing_recents {
            self.clearing_from_scroll = Some(self.list.scroll.value(now));
            self.scroll = 0.0;
            self.list.resize(self.area.h, total, None, now);
            self.list.scroll_to(0.0, None, now);
            glide(&self.scroller, 0.0, 0.0, None)?;
            let spring = cx.motion.aside().map(|s| Spring::new(s.omega, 1.0));
            return self.mark_with(k, cx.motion, spring);
        }
        let spring = cx.motion.aside().map(|s| Spring::new(s.omega, 1.0));
        let prev_scroll = self.scroll;
        let target = self.list.resize(self.area.h, total, spring, now);
        self.scroll = target;
        if target != prev_scroll {
            glide(&self.scroller, 0.0, -(target * k).round(), spring)?;
        }
        self.mark_with(k, cx.motion, spring)
    }
    /// The island under the pointer rises to meet it, as those on the bar do.
    fn raise(&mut self, cx: &Cx, key: Option<String>) -> Result<()> {
        if self.raised == key {
            return Ok(());
        }
        let was = std::mem::replace(&mut self.raised, key);
        for (k, dy) in [(was.as_ref(), 0.0), (self.raised.as_ref(), (-3.0 * cx.scale).round())] {
            if let Some(c) = k.and_then(|k| self.chips.get(k)).filter(|_| !cx.motion.reduced) {
                go(&c.inner, h!("Offset.Y"), None, dy, cx.motion.follow(), Duration::ZERO)?;
            }
        }
        Ok(())
    }
    /// Scroll no further than it takes to see all of `r`.
    fn show(&mut self, cx: &Cx, w: &What, r: Rect) -> Result<()> {
        let spring = cx.motion.follow().map(|s| Spring::new(s.omega, 1.0));
        let to = reveal_scroll_target(r, self.area.h, self.limit(), self.scroll);
        if to != self.scroll {
            self.go(cx, w, to, spring)
        } else {
            Ok(())
        }
    }
    fn limit(&self) -> f32 {
        (self.total - self.area.h).max(0.0)
    }
    /// Where the list is seen right now. Only recent searches follow the moving rows;
    /// other lists (also while a fold splits them) go by where they are heading.
    fn seen_scroll(&self, now: Instant) -> f32 {
        if self.list.rows.is_empty() { self.scroll } else { self.list.scroll.value(now) }
    }
    /// Put the mark beside the list where the scrolling has got to.
    fn mark(&self, k: f32, spring: Option<Spring>) -> Result<()> {
        let h = (self.area.h * self.area.h / self.total.max(1.0)).max(24.0);
        let y = (self.area.h - h) * self.scroll / self.limit().max(1.0);
        let w = (MARK * k).round();
        self.thumb.size(w, h * k)?;
        let thumb = &self.thumb.visual;
        // It widens to both sides, without touching the list.
        thumb.SetCenterPoint(Vector3 { X: w / 2.0, Y: h * k / 2.0, Z: 0.0 })?;
        // It stays, so that there is something to take hold of.
        thumb.SetOpacity(if self.limit() > 0.0 { 1.0 } else { 0.0 })?;
        glide(thumb, ((self.area.w + MARK_GAP) * k).round(), y * k, spring)
    }
    fn mark_with(&mut self, k: f32, motion: Motion, spring: Option<Spring>) -> Result<()> {
        let h = (self.area.h * self.area.h / self.total.max(1.0)).max(24.0);
        let y = (self.area.h - h) * self.scroll / self.limit().max(1.0);
        let w = (MARK * k).round();
        let show = self.limit() > 0.0;
        let was_shown = std::mem::replace(&mut self.thumb_shown, show);
        let thumb = &self.thumb.visual;
        match spring {
            Some(sp) => {
                self.thumb.prepare(w, h * k)?;
                go(thumb, h!("Size.Y"), None, h * k, Some(sp), Duration::ZERO)?;
            }
            None => {
                self.thumb.size(w, h * k)?;
                put(thumb, h!("Size.Y"), h * k)?;
            }
        }
        thumb.SetCenterPoint(Vector3 { X: w / 2.0, Y: h * k / 2.0, Z: 0.0 })?;
        if spring.is_none() || (!was_shown && !show) {
            let alpha = if show { 1.0 } else { 0.0 };
            thumb.SetOpacity(alpha)?;
            put(thumb, h!("Opacity"), alpha)?;
        } else if was_shown != show {
            let time = if show { motion.content_in() } else { motion.content_out() };
            fade(thumb, None, if show { 1.0 } else { 0.0 }, time, Duration::ZERO)?;
        }
        glide(thumb, ((self.area.w + MARK_GAP) * k).round(), y * k, spring)
    }
    fn go(&mut self, cx: &Cx, w: &What, to: f32, spring: Option<Spring>) -> Result<()> {
        let to = to.clamp(0.0, self.limit());
        if to == self.scroll {
            return Ok(());
        }
        self.scroll = to;
        self.list.scroll_to(to, spring, Instant::now());
        if *w == What::Start && views::start::showing_pins(cx.st) {
            cx.st.start_pins_scroll.set(to);
        }
        self.paint(cx, w, false)?;
        glide(&self.scroller, 0.0, -(to * cx.scale).round(), spring)?;
        if *w == What::Start { self.mark_with(cx.scale, cx.motion, spring) } else { self.mark(cx.scale, spring) }
    }
    /// Scroll during a split while keeping the scroll mark's size and opacity tied to the moving edge.
    fn go_with_split(&mut self, cx: &Cx, w: &What, to: f32, spring: Option<Spring>, glass: &Glass) -> Result<()> {
        let to = to.clamp(0.0, self.limit());
        if to == self.scroll {
            return Ok(());
        }
        self.go(cx, w, to, spring)?;
        if let Some(s) = &self.split {
            let height = self.thumb.visual.Size()?.Y;
            let (was, seam) = (s.was, s.seam);
            glass.along(&self.thumb.visual, h!("Size.Y"), (was, seam), (s.old_thumb.0, height))?;
            glass.along(&self.thumb.visual, h!("Opacity"), (was, seam),
                ((s.old_thumb.1 > 0.0) as u8 as f32, (self.limit() > 0.0) as u8 as f32))?;
        }
        Ok(())
    }
    /// Begin where the page before this one had got to.
    fn resume(&mut self, cx: &Cx, w: &What, at: f32) -> Result<()> {
        self.hover.hide(Duration::ZERO)?;
        self.scroll = at.clamp(0.0, self.limit());
        let now = Instant::now();
        self.list.resize(self.area.h, self.total, None, now);
        self.list.scroll_to(self.scroll, None, now);
        self.paint(cx, w, false)?;
        glide(&self.scroller, 0.0, -(self.scroll * cx.scale).round(), None)?;
        if *w == What::Start { self.mark_with(cx.scale, cx.motion, None) } else { self.mark(cx.scale, None) }
    }
}

/// One round trip of an indeterminate `Busy` progress bar; zero when animations are off.
fn busy_period(motion: Motion) -> Duration {
    if motion.reduced {
        Duration::ZERO
    } else {
        Duration::from_secs_f32(1.8 / motion.pace.clamp(0.1, 10.0))
    }
}

/// Visual tree of a picture sprite: `holder` glides and magnifies under the lens, `inner`
/// hops/swells/emerges together with the icon `layer` and any taskbar `progress` / `badge`.
struct Pic {
    holder: ContainerVisual,
    inner: ContainerVisual,
    layer: Layer,
    mark: Option<IconMark>,
    progress: Option<ProgressBar>,
    badge: Option<Layer>,
    badge_layout: Option<(Edge, f32, f32, bool, bool)>,
}

/// A sprite on screen. A picture has two parts: the outer one glides to its place and grows under
/// the pointer, the inner container gives way and hops together with any badge or progress bar.
struct Live {
    sprite: Sprite,
    pic: Option<Pic>,
    dot: Option<Frame>,
    /// When it was pressed and grew.
    grew: Cell<Option<Instant>>,
}

/// Interpolate the two safe placements on the compositor, using the lens itself as
/// the clock. Invert the parent transforms so a hop or drag cannot push the rim out.
fn attach_badge(pic: &Pic, edge: Edge, icon: Rect, length: f32, k: f32, dot: bool) -> Result<()> {
    let v = &pic.badge.as_ref().unwrap().visual;
    let c = v.Compositor()?;
    // Measure relative to a slot away from either cap. Clamp to the actual ends live.
    let slot = views::bar::SLOT;
    let r = rect(slot, slot, icon.w, icon.h);
    let at = |z| mark_badge_rect(r, k, z, dot, Some((edge, slot * 3.0)));
    let (a, b) = (at(1.0), at(GROWTH));
    let radius = a.w * k * 0.5;
    v.SetCenterPoint(Vector3 { X: radius, Y: radius, Z: 0.0 })?;
    let t = format!("Clamp((holder.Scale.X - 1) / {}, 0, 1)", GROWTH - 1.0);
    let mix = |x: f32, y: f32| format!("({x} + ({}) * {t})", y - x);
    let end = badge_end(dot) * k;
    let vis_half = if dot { 0.25 } else { 0.5 };
    let axis = |axis: &str, x: f32, y: f32, along: bool| {
        let start = format!("holder.Offset.{axis} + holder.CenterPoint.{axis}");
        let target = if along {
            let d = mix((x - slot) * k, (y - slot) * k);
            format!("Clamp(holder.Offset.{axis} + {d}, {end}, {})", (length - end).max(end))
        } else {
            let q = mix(a.w * k * vis_half, b.w * k * vis_half);
            let pos = mix(x * k, y * k);
            let (lo, hi) = if edge == Edge::Right { (7.0, 38.0) } else { (2.0, 33.0) };
            format!("Clamp({pos} + inner.Offset.{axis} * holder.Scale.X, {q} + {}, {} - {q})", lo * k, hi * k)
        };
        format!("holder.CenterPoint.{axis} + (({target} - ({start})) / holder.Scale.X - inner.Offset.{axis}) / Max(0.01, inner.Scale.X) - {radius}")
    };
    let x = axis("X", a.cx(), b.cx(), !edge.vertical());
    let y = axis("Y", a.cy(), b.cy(), edge.vertical());
    let scale = format!("{} * (0.4 + 0.6 * this.Target.Opacity) / (holder.Scale.X * Max(0.01, inner.Scale.X))", mix(1.0, b.w / a.w));
    for (property, expr) in [(h!("Offset"), format!("Vector3({x}, {y}, 0)")), (h!("Scale"), format!("Vector3({scale}, {scale}, 1)"))] {
        let anim = c.CreateExpressionAnimationWithExpression(&HSTRING::from(expr))?;
        anim.SetReferenceParameter(h!("holder"), &pic.holder)?;
        anim.SetReferenceParameter(h!("inner"), &pic.inner)?;
        v.StartAnimation(property, &anim)?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn sync_pic_mark(
    cx: &Cx,
    pic: &mut Pic,
    icon_dip: Rect,
    island: Rect,
    next_mark: Option<&IconMark>,
    fresh_icon: bool,
    size_changed: bool,
    pal: &Palette,
    busy_animated: bool,
    period: Duration,
    gone: &mut Vec<(ContainerVisual, Visual, Instant)>,
) -> Result<()> {
    let k = cx.scale;
    let local = rect(0.0, 0.0, icon_dip.w, icon_dip.h);
    let next_progress = next_mark.and_then(|m| m.progress);
    let next_badge = next_mark.and_then(|m| m.badge.as_ref());
    let prev_badge = pic.mark.as_ref().and_then(|m| m.badge.as_ref());

    match next_progress {
        Some(prog) => {
            let mut bar_px = px(mark_bar_rect(local), k);
            bar_px.h = bar_px.h.max(2.0);
            bar_px.w = bar_px.w.max(bar_px.h);
            let col = mark_progress_color(pal, prog);
            let track = mark_track_color(pal);
            let mode = match prog {
                smooth_platform::tray::Progress::Busy => BarMode::Busy { animated: busy_animated },
                smooth_platform::tray::Progress::Going(v)
                | smooth_platform::tray::Progress::Paused(v)
                | smooth_platform::tray::Progress::Failed(v) => BarMode::Fill(v),
            };
            if let Some(bar) = &pic.progress {
                bar.sync(bar_px, mode, col, track, cx.motion.follow(), cx.color_time(), period)?;
            } else {
                let bar = ProgressBar::new(cx.gfx, bar_px, col, track)?;
                bar.sync(bar_px, mode, col, track, None, Duration::ZERO, period)?;
                let kids = pic.inner.Children()?;
                match &pic.badge {
                    Some(b) => kids.InsertBelow(&bar.visual, &b.visual)?,
                    None => kids.InsertAtTop(&bar.visual)?,
                }
                if !fresh_icon && !cx.motion.reduced {
                    bar.visual.SetCenterPoint(Vector3 { X: bar_px.w / 2.0, Y: bar_px.h, Z: 0.0 })?;
                    fade(&bar.visual, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                    go(&bar.visual, h!("Scale.Y"), Some(0.35), 1.0, cx.motion.follow(), Duration::ZERO)?;
                }
                pic.progress = Some(bar);
            }
        }
        None => {
            if let Some(bar) = pic.progress.take() {
                bar.freeze();
                let out = cx.motion.content_out();
                if out.is_zero() {
                    let _ = pic.inner.Children().and_then(|c| c.Remove(&bar.visual));
                } else {
                    fade(&bar.visual, None, 0.0, out, Duration::ZERO)?;
                    gone.push((pic.inner.clone(), bar.visual.cast()?, Instant::now() + out));
                }
            }
        }
    }

    match next_badge {
        Some(bmp) => {
            let edge = cx.edge();
            let length = edge.along(island.w, island.h);
            let dot = badge_is_dot(bmp);
            let layout = (edge, length, k, pal.dark, dot);
            let same = prev_badge.is_some_and(|p| Rc::ptr_eq(p, bmp));
            let changed = size_changed || pic.badge_layout != Some(layout);
            let side = mark_badge_rect(local, k, 1.0, dot, None).w;
            // Fill a whole number of texels before stretching to the exact visual size.
            let resolution = (side * k * 2.0).ceil() / side;
            let paint = |p: &mut smooth_compose::Painter| crate::ui::draw_badge(p, bmp, p.area());
            let fresh = pic.badge.is_none();
            if let Some(l) = &pic.badge {
                if !same || changed || l.stale() {
                    let time = if !same && !cx.motion.reduced { cx.motion.content_in() } else { Duration::ZERO };
                    l.turn(side, side, resolution, time, paint)?;
                    l.stretch()?;
                    l.visual.SetSize(Vector2 { X: side * k, Y: side * k })?;
                }
            } else {
                let l = cx.gfx.layer()?;
                l.paint(side, side, resolution, paint)?;
                l.stretch()?;
                l.visual.SetSize(Vector2 { X: side * k, Y: side * k })?;
                pic.inner.Children()?.InsertAtTop(&l.visual)?;
                if !fresh_icon && !cx.motion.reduced {
                    fade(&l.visual, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                }
                pic.badge = Some(l);
            }
            if fresh || changed {
                attach_badge(pic, edge, icon_dip, length, k, dot)?;
                pic.badge_layout = Some(layout);
            }
        }
        None => {
            if let Some(l) = pic.badge.take() {
                let out = cx.motion.content_out();
                if out.is_zero() {
                    let _ = pic.inner.Children().and_then(|c| c.Remove(&l.visual));
                } else {
                    fade(&l.visual, None, 0.0, out, Duration::ZERO)?;
                    gone.push((pic.inner.clone(), l.visual.cast()?, Instant::now() + out));
                }
            }
        }
    }

    pic.mark = next_mark.cloned();
    Ok(())
}

/// What can happen to a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Poke {
    Down,
    Up,
    /// So many units high.
    Hop(f32),
    Dip,
}
/// How far a hop goes when something opens, and when it only comes to the front.
pub const LEAP: f32 = 15.0;
pub const STEP: f32 = 6.0;
/// By how much of its size an icon grows when it is clicked.
const SWELL: f32 = 0.24;

#[test]
fn settings_scroll_and_slider_reuse_the_masked_scene() -> Result<()> {
    use crate::skin::SceneKey;
    use smooth_core::config::SettingsSkin;
    use windows::Win32::System::WinRT::*;
    let _queue = unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA,
        })?
    };
    let gfx = &Gfx::new()?;
    let look = smooth_platform::util::SystemLook {
        dark: false, transparency: true, animations: true, h24: true, russian: false, accent: None,
    };
    let mut st = State::new(Default::default(), look);
    let lens = Lens::new(gfx)?;
    let style = GlassStyle::new(gfx, smooth_compose::Backdrop::Solid, 1.0,
        smooth_compose::glass::Shade { on: false, strength: 1.0, soft: 0.5 })?;
    let what = What::Settings(SettingsPage::Bar);
    let r = rect(0.0, 0.0, 776.0, 510.0);
    let ctx = Ctx { w: 800.0, h: 600.0, monitor: st.monitor, apps: 0, zoom: 1.0 };
    for kind in [SettingsSkin::Sky, SettingsSkin::Sea, SettingsSkin::Green, SettingsSkin::Console] {
        st.cfg.look.settings_skin = kind;
        let before = SceneKey::renders();
        let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
        let mut desk = Surface::new(&cx, &style, (ctx.w, ctx.h), &what, r, (0.5, 0.5), 0.0)?;
        desk.glass.show()?;
        assert_eq!(SceneKey::renders(), before + 1);
        desk.page.scroll_to(&cx, &what, 48.0)?;
        assert!(desk.page.scrolled() > 0.0);
        st.cfg.bar.gap += 1.0;
        let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
        desk.update(&cx, &style, &what, r, views::topic::VIEW, None)?;
        assert_eq!(SceneKey::renders(), before + 1);
    }
    Ok(())
}

/// The logo, labels and icons share a fixed-width pane.
struct Navigation {
    scenery: Option<(Option<crate::skin::SceneKey>, [Layer; 2])>,
    pane: CompositionRoundedRectangleGeometry,
    glass: Glass,
    pal: Palette,
    plate: Layer,
    selected: Option<Rect>,
    ink: Layer,
    hover: Frame,
    focus: Frame,
    count: usize,
    compact: f32,
    scale: f32,
    pointer: bool,
    keyboard: bool,
    retreat_until: Cell<Option<Instant>>,
}
impl Navigation {
    fn new(cx: &Cx, style: &GlassStyle, overlay: (f32, f32), parent: &ContainerVisual) -> Result<Self> {
        let glass = Glass::new(cx.gfx, overlay)?;
        let pal = cx.st.skin_for(cx.ctx.monitor).sidebar;
        glass.style(style, &pal, Duration::ZERO)?;
        glass.show()?;
        parent.Children()?.InsertAtTop(&glass.root)?;
        let plate = cx.gfx.layer()?;
        let ink = cx.gfx.layer()?;
        let mut hover = Frame::new(cx.gfx, overlay, 0.0, pal.glow)?;
        let mut focus = Frame::new(cx.gfx, overlay, (2.0 * cx.scale).round(), pal.text)?;
        let clip = glass.content.Parent()?.Clip()?.cast::<CompositionGeometricClip>()?;
        let pane = clip.Geometry()?.cast::<CompositionRoundedRectangleGeometry>()?;
        hover.fit_width(&pane)?;
        focus.fit_width(&pane)?;
        let kids = glass.content.Children()?;
        kids.InsertAtTop(&plate.visual)?;
        kids.InsertAtTop(&ink.visual)?;
        kids.InsertAtTop(&hover.visual)?;
        kids.InsertAtTop(&focus.visual)?;
        Ok(Self { scenery: None, pane, glass, pal, plate, selected: None, ink, hover, focus, count: 0, compact: 0.0, scale: cx.scale, pointer: false, keyboard: false, retreat_until: Cell::new(None) })
    }
    /// Two stationary, masked slices. Their lifetime is the window's, independent
    /// of the sheet, the scroll position and all the moving controls.
    fn scenery(&mut self, cx: &Cx, main: &Glass, w: f32, h: f32, time: Duration) -> Result<()> {
        let key = cx.st.skin_for(cx.ctx.monitor).scene(w, h, cx.scale);
        if self.scenery.is_none() {
            if key.is_none() { return Ok(()); }
            self.scenery = Some((None, [cx.gfx.layer()?, cx.gfx.layer()?]));
        }
        let (old, layers) = self.scenery.as_mut().unwrap();
        if *old == key && !layers.iter().any(Layer::stale) { return Ok(()); }
        let image = key.map(|k| k.image(cx.gfx)).transpose()?;
        let start = settings::inset(w, h);
        for (layer, (glass, x, width)) in layers.iter().zip([
            (&self.glass, 0.0, settings::nav_width(w, h)), (main, start, w - start),
        ]) {
            let fresh = layer.stale();
            layer.turn(width, h, cx.scale, time, |p| {
                if let Some(b) = image.as_ref().filter(|_| x > 0.0 || key.is_some_and(|k| k.in_sidebar())) {
                    p.image_pane(b, rect(-x, 0.0, w, h), p.area(), 0.0);
                }
            })?;
            glass.scenery(layer)?;
            if fresh && !time.is_zero() {
                fade(&layer.visual, Some(0.0), 1.0, time, Duration::ZERO)?;
            }
        }
        *old = key;
        Ok(())
    }
    fn width(&self) -> f32 {
        self.compact
    }
    #[allow(dead_code)] // no longer used since 1.3.0
    fn reveal(&self, cx: &Cx) -> Result<()> {
        let mut to = self.glass.target();
        to.rect.w = (self.width() * cx.scale).round();
        to.rect.x = 0.0;
        // A non-overshooting spring keeps the outer rim and content aligned.
        let spring = cx.motion.retreat();
        self.glass.move_to(to, spring)?;
        let end = if self.pointer || self.keyboard { None } else {
            spring.map(|s| Instant::now() + Duration::from_secs_f32(s.settle(0.0005)))
        };
        self.retreat_until.set(end);
        Ok(())
    }
    fn paint(&mut self, cx: &Cx, p: crate::state::Page, w: f32, h: f32, time: Duration, out: &mut Out) -> Result<()> {
        let old_scale = self.scale;
        self.scale = cx.scale;
        let old_width = self.compact;
        self.compact = settings::nav_width(w, h);
        let target = Shape {
            rect: px(rect(0.0, 0.0, self.width(), h), cx.scale),
            radius: settings::nav_radius(cx.st, cx.ctx.monitor) * cx.scale,
        };
        let was = self.glass.target();
        if old_width != self.compact || old_scale != cx.scale || was.rect.h != target.rect.h || was.radius != target.radius {
            self.glass.move_to(target, None)?;
            self.retreat_until.set(None);
        }
        let skin = std::rc::Rc::new(cx.st.skin_for(cx.ctx.monitor));
        let mut spots = vec![];
        let mut selected = None;
        self.ink.turn(self.width(), h, cx.scale, time, |brush| {
            let mut ui = Ui::with_pal(brush, cx.st, cx.ctx, skin.sidebar.clone());
            ui.use_skin(skin.clone());
            settings::sidebar(&mut ui, w, p, false);
            spots = ui.out.spots;
            selected = ui.out.ring.map(|v| v.0);
        })?;
        let next = selected.map(|r| px(r, cx.scale));
        let pad = 3.0;
        let pad_px = (pad * cx.scale).round();
        if let (Some(r), Some(to)) = (selected, next) {
            self.plate.turn(r.w + pad * 2.0, r.h + pad * 2.0, cx.scale, time, |brush| {
                let area = brush.area().inset(pad, pad);
                let mut ui = Ui::with_pal(brush, cx.st, cx.ctx, skin.sidebar.clone());
                ui.use_skin(skin.clone());
                settings::nav_plate(&ui, area);
            })?;
            if self.selected != next {
                let spring = self.selected.and(cx.motion.follow());
                glide(&self.plate.visual, to.x - pad_px, to.y - pad_px, spring)?;
            }
        }
        if self.selected.is_some() != next.is_some() {
            fade(&self.plate.visual, None, if next.is_some() { 1.0 } else { 0.0 }, time, Duration::ZERO)?;
        }
        self.selected = next;
        self.count = spots.len();
        spots.append(&mut out.spots);
        out.spots = spots;
        Ok(())
    }
}

/// Something in the middle of a page gets higher or lower: what is above stays on the upper edge of the glass, what is
/// below goes up or down on the spring of the glass, and in between it is uncovered or covered. All of the lower part goes
/// by one number, so nothing can lag. Meanwhile the chrome has only the upper part, and `whole` lies in it with only the
/// lower part to be seen.
struct Split {
    whole: Layer,
    /// Where the lower part began and will begin, and how high the glass will be, in pixels.
    was: f32,
    seam: f32,
    full: f32,
    /// How much of the old picture lies below the end of the page, where it does not fit on the screen.
    over: f32,
    scale: f32,
}

/// Destination of an in-flight Chrome -> Body hover glide that `Page::hover` is carrying.
#[derive(Clone, Copy, Debug, PartialEq)]
struct CarryTarget {
    body_rect: Rect,
    page_rect: Rect,
    radius: f32,
}

#[derive(Clone, Copy, Debug)]
struct HoverCarry {
    target: CarryTarget,
    until: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum HoverTarget {
    None { other_active: bool },
    Chrome { rect: Rect, radius: f32 },
    Body { rect: Rect, radius: f32, area: Rect, scroll: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct HoverState {
    chrome: Option<(Rect, f32)>,
    body: Option<(Rect, f32)>,
    viewport: Option<(Rect, f32)>,
    carrying: Option<CarryTarget>,
    spring: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum FrameCmd {
    Follow { rect: Rect, radius: f32 },
    GlideFrom { from: Rect, from_radius: f32, to: Rect, to_radius: f32 },
    LeaveRow,
    FadeOut,
    HideNow,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum CarryCmd {
    Clear,
    Set(CarryTarget),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct HoverPlan {
    chrome: FrameCmd,
    body: FrameCmd,
    carry: CarryCmd,
}

/// Convert a body-local physical pixel rect into page physical pixels.
fn body_to_page_px(r: Rect, area_px: Rect, scroll_px: f32) -> Rect {
    r.offset(area_px.x, area_px.y - scroll_px)
}

/// Limit a rect to the visible portion of `bounds`; `None` when completely outside.
fn clip_to_viewport(r: Rect, bounds: Rect) -> Option<Rect> {
    let x = r.x.max(bounds.x);
    let y = r.y.max(bounds.y);
    let w = r.right().min(bounds.right()) - x;
    let h = r.bottom().min(bounds.bottom()) - y;
    (w > 0.0 && h > 0.0).then_some(rect(x, y, w, h))
}

fn hover_carry_duration(spring: Option<Spring>, min: Duration) -> Duration {
    spring.map_or(Duration::ZERO, |sp| Duration::from_secs_f32(sp.settle(0.005).min(1.0)).max(min))
}

/// Coordinate the chrome and body hover frames so a single plate glides across the boundary
/// between nearby chrome and body targets without double brightness or clipped pop-in.
fn route_hover(state: HoverState, target: HoverTarget) -> HoverPlan {
    match target {
        HoverTarget::None { other_active } => {
            let cmd = if other_active { FrameCmd::FadeOut } else { FrameCmd::LeaveRow };
            HoverPlan { chrome: cmd, body: cmd, carry: CarryCmd::Clear }
        }
        HoverTarget::Chrome { rect: to, radius: to_q } => {
            if state.chrome.is_none() && state.spring {
                if let (Some((b_rect, b_q)), Some((area, scroll))) = (state.body, state.viewport) {
                    if let Some(from) = clip_to_viewport(body_to_page_px(b_rect, area, scroll), area) {
                        if nearby(from, to) {
                            return HoverPlan {
                                chrome: FrameCmd::GlideFrom { from, from_radius: b_q, to, to_radius: to_q },
                                body: FrameCmd::HideNow,
                                carry: CarryCmd::Clear,
                            };
                        }
                    }
                }
            }
            HoverPlan {
                chrome: FrameCmd::Follow { rect: to, radius: to_q },
                body: FrameCmd::HideNow,
                carry: CarryCmd::Clear,
            }
        }
        HoverTarget::Body { rect: to_body, radius: to_q, area, scroll } => {
            let to_page = clip_to_viewport(body_to_page_px(to_body, area, scroll), area);
            if state.spring && (state.carrying.is_some() || state.body.is_none()) {
                if let (Some((from_chrome, _)), Some(to_page)) = (state.chrome, to_page) {
                    if nearby(from_chrome, to_page) {
                        return HoverPlan {
                            chrome: FrameCmd::Follow { rect: to_page, radius: to_q },
                            body: FrameCmd::HideNow,
                            carry: CarryCmd::Set(CarryTarget { body_rect: to_body, page_rect: to_page, radius: to_q }),
                        };
                    }
                }
            }
            HoverPlan {
                chrome: FrameCmd::HideNow,
                body: FrameCmd::Follow { rect: to_body, radius: to_q },
                carry: CarryCmd::Clear,
            }
        }
    }
}

#[test]
fn hover_body_to_page_coords_and_viewport_clip() {
    let k = 1.5;
    let area = px(rect(18.0, 78.0, 604.0, 420.0), k);
    let scroll = (120.3f32 * k).round(); // 180.0

    // Fully visible row inside the scrolled viewport.
    let visible = px(rect(0.0, 200.0, 604.0, 38.0), k);
    let vis_page = body_to_page_px(visible, area, scroll);
    assert_eq!(vis_page, rect(area.x, area.y + visible.y - scroll, visible.w, visible.h));
    assert_eq!(clip_to_viewport(vis_page, area), Some(vis_page));

    // Partially clipped at the bottom edge of the viewport.
    let bottom_row = px(rect(0.0, 520.0, 604.0, 38.0), k);
    let bottom_page = body_to_page_px(bottom_row, area, scroll);
    assert!(bottom_page.y < area.bottom() && bottom_page.bottom() > area.bottom());
    assert_eq!(
        clip_to_viewport(bottom_page, area),
        Some(rect(area.x, bottom_page.y, bottom_page.w, area.bottom() - bottom_page.y))
    );

    // Partially clipped at the top edge of the viewport.
    let top_row = px(rect(0.0, 100.0, 604.0, 38.0), k);
    let top_page = body_to_page_px(top_row, area, scroll);
    assert!(top_page.y < area.y && top_page.bottom() > area.y);
    assert_eq!(
        clip_to_viewport(top_page, area),
        Some(rect(area.x, area.y, top_page.w, top_page.bottom() - area.y))
    );

    // Completely scrolled above or below the viewport yields None.
    let above = px(rect(0.0, 10.0, 604.0, 38.0), k);
    let below = px(rect(0.0, 700.0, 604.0, 38.0), k);
    assert_eq!(clip_to_viewport(body_to_page_px(above, area, scroll), area), None);
    assert_eq!(clip_to_viewport(body_to_page_px(below, area, scroll), area), None);
}

#[test]
fn hover_glides_between_nearby_body_and_chrome_and_skips_far_jumps() {
    let k = 1.5;
    let area = px(rect(18.0, 78.0, 604.0, 420.0), k);
    let scroll = (240.0f32 * k).round();
    let last_body = px(rect(0.0, 622.0, 604.0, 38.0), k);
    let last_page = body_to_page_px(last_body, area, scroll);
    let top_body = px(rect(0.0, 240.0, 604.0, 38.0), k);
    let footer = px(rect(18.0, 508.0, 260.0, 40.0), k);

    // Body -> Chrome (nearby): chrome starts at the body plate's page rect; body hides at once.
    let body_to_chrome = route_hover(
        HoverState { chrome: None, body: Some((last_body, 12.0)), viewport: Some((area, scroll)), carrying: None, spring: true },
        HoverTarget::Chrome { rect: footer, radius: 15.0 },
    );
    assert_eq!(body_to_chrome, HoverPlan {
        chrome: FrameCmd::GlideFrom { from: last_page, from_radius: 12.0, to: footer, to_radius: 15.0 },
        body: FrameCmd::HideNow,
        carry: CarryCmd::Clear,
    });

    // Body -> Chrome with a partially clipped body row clips the start rect to the viewport.
    let half_body = px(rect(0.0, 646.0, 604.0, 38.0), k);
    let half_clipped = clip_to_viewport(body_to_page_px(half_body, area, scroll), area).unwrap();
    let clipped_glide = route_hover(
        HoverState { chrome: None, body: Some((half_body, 12.0)), viewport: Some((area, scroll)), carrying: None, spring: true },
        HoverTarget::Chrome { rect: footer, radius: 15.0 },
    );
    assert_eq!(clipped_glide.chrome, FrameCmd::GlideFrom { from: half_clipped, from_radius: 12.0, to: footer, to_radius: 15.0 });
    assert_eq!(clipped_glide.body, FrameCmd::HideNow);

    // Body -> Chrome from a far row or scrolled-off row appears in place without gliding.
    for stale in [top_body, px(rect(0.0, 900.0, 604.0, 38.0), k)] {
        let far = route_hover(
            HoverState { chrome: None, body: Some((stale, 12.0)), viewport: Some((area, scroll)), carrying: None, spring: true },
            HoverTarget::Chrome { rect: footer, radius: 15.0 },
        );
        assert_eq!(far, HoverPlan {
            chrome: FrameCmd::Follow { rect: footer, radius: 15.0 },
            body: FrameCmd::HideNow,
            carry: CarryCmd::Clear,
        });
    }

    // Chrome -> Body (nearby): chrome carries the glide in page space and arms handoff to body.
    let chrome_to_body = route_hover(
        HoverState { chrome: Some((footer, 15.0)), body: None, viewport: Some((area, scroll)), carrying: None, spring: true },
        HoverTarget::Body { rect: last_body, radius: 12.0, area, scroll },
    );
    assert_eq!(chrome_to_body, HoverPlan {
        chrome: FrameCmd::Follow { rect: last_page, radius: 12.0 },
        body: FrameCmd::HideNow,
        carry: CarryCmd::Set(CarryTarget { body_rect: last_body, page_rect: last_page, radius: 12.0 }),
    });

    // Chrome -> Body to a partially clipped row keeps the carry target inside the viewport.
    let chrome_to_half = route_hover(
        HoverState { chrome: Some((footer, 15.0)), body: None, viewport: Some((area, scroll)), carrying: None, spring: true },
        HoverTarget::Body { rect: half_body, radius: 12.0, area, scroll },
    );
    assert_eq!(chrome_to_half, HoverPlan {
        chrome: FrameCmd::Follow { rect: half_clipped, radius: 12.0 },
        body: FrameCmd::HideNow,
        carry: CarryCmd::Set(CarryTarget { body_rect: half_body, page_rect: half_clipped, radius: 12.0 }),
    });

    // Chrome -> Body (far jump): appears in place inside body with no carry.
    let far_into_body = route_hover(
        HoverState { chrome: Some((footer, 15.0)), body: None, viewport: Some((area, scroll)), carrying: None, spring: true },
        HoverTarget::Body { rect: top_body, radius: 12.0, area, scroll },
    );
    assert_eq!(far_into_body, HoverPlan {
        chrome: FrameCmd::HideNow,
        body: FrameCmd::Follow { rect: top_body, radius: 12.0 },
        carry: CarryCmd::Clear,
    });

    // Reduced motion never glides across frames or starts a carry.
    let reduced_up = route_hover(
        HoverState { chrome: Some((footer, 15.0)), body: None, viewport: Some((area, scroll)), carrying: None, spring: false },
        HoverTarget::Body { rect: last_body, radius: 12.0, area, scroll },
    );
    assert_eq!(reduced_up, HoverPlan {
        chrome: FrameCmd::HideNow,
        body: FrameCmd::Follow { rect: last_body, radius: 12.0 },
        carry: CarryCmd::Clear,
    });
    let reduced_down = route_hover(
        HoverState { chrome: None, body: Some((last_body, 12.0)), viewport: Some((area, scroll)), carrying: None, spring: false },
        HoverTarget::Chrome { rect: footer, radius: 15.0 },
    );
    assert_eq!(reduced_down, HoverPlan {
        chrome: FrameCmd::Follow { rect: footer, radius: 15.0 },
        body: FrameCmd::HideNow,
        carry: CarryCmd::Clear,
    });
}

#[test]
fn hover_carry_handles_interruptions_cleanly() {
    let area = rect(18.0, 78.0, 604.0, 420.0);
    let scroll = 240.0;
    let row_a = rect(0.0, 622.0, 604.0, 38.0);
    let row_b = rect(0.0, 584.0, 604.0, 38.0);
    let far_row = rect(0.0, 240.0, 604.0, 38.0);
    let footer = rect(18.0, 508.0, 260.0, 40.0);
    let page_a = body_to_page_px(row_a, area, scroll);
    let page_b = body_to_page_px(row_b, area, scroll);
    let carry_a = CarryTarget { body_rect: row_a, page_rect: page_a, radius: 8.0 };
    let carrying_state = HoverState {
        chrome: Some((page_a, 8.0)),
        body: None,
        viewport: Some((area, scroll)),
        carrying: Some(carry_a),
        spring: true,
    };

    // Sweeping to an adjacent row mid-carry continues gliding on chrome with the updated target.
    let to_row_b = route_hover(carrying_state, HoverTarget::Body { rect: row_b, radius: 8.0, area, scroll });
    assert_eq!(to_row_b, HoverPlan {
        chrome: FrameCmd::Follow { rect: page_b, radius: 8.0 },
        body: FrameCmd::HideNow,
        carry: CarryCmd::Set(CarryTarget { body_rect: row_b, page_rect: page_b, radius: 8.0 }),
    });

    // Jumping far mid-carry aborts carry and lands in body without a double plate.
    let to_far = route_hover(carrying_state, HoverTarget::Body { rect: far_row, radius: 8.0, area, scroll });
    assert_eq!(to_far, HoverPlan {
        chrome: FrameCmd::HideNow,
        body: FrameCmd::Follow { rect: far_row, radius: 8.0 },
        carry: CarryCmd::Clear,
    });

    // Returning to chrome mid-carry clears carry and glides chrome straight back.
    let back_to_chrome = route_hover(carrying_state, HoverTarget::Chrome { rect: footer, radius: 10.0 });
    assert_eq!(back_to_chrome, HoverPlan {
        chrome: FrameCmd::Follow { rect: footer, radius: 10.0 },
        body: FrameCmd::HideNow,
        carry: CarryCmd::Clear,
    });

    // Passing into an empty gap mid-carry clears carry and puts chrome in LeaveRow so a nearby
    // target reached within the gap still glides seamlessly without a late handoff.
    let to_gap = route_hover(carrying_state, HoverTarget::None { other_active: false });
    assert_eq!(to_gap, HoverPlan {
        chrome: FrameCmd::LeaveRow,
        body: FrameCmd::LeaveRow,
        carry: CarryCmd::Clear,
    });
    let resume_from_gap = route_hover(
        HoverState { chrome: Some((page_a, 8.0)), body: None, viewport: Some((area, scroll)), carrying: None, spring: true },
        HoverTarget::Body { rect: row_b, radius: 8.0, area, scroll },
    );
    assert_eq!(resume_from_gap, HoverPlan {
        chrome: FrameCmd::Follow { rect: page_b, radius: 8.0 },
        body: FrameCmd::HideNow,
        carry: CarryCmd::Set(CarryTarget { body_rect: row_b, page_rect: page_b, radius: 8.0 }),
    });

    // Moving to another independent hover frame (settings nav) clears carry and fades out.
    let to_nav = route_hover(carrying_state, HoverTarget::None { other_active: true });
    assert_eq!(to_nav, HoverPlan {
        chrome: FrameCmd::FadeOut,
        body: FrameCmd::FadeOut,
        carry: CarryCmd::Clear,
    });

    // Reduced motion turning on mid-carry aborts carry cleanly.
    let reduced = route_hover(
        HoverState { spring: false, ..carrying_state },
        HoverTarget::Body { rect: row_b, radius: 8.0, area, scroll },
    );
    assert_eq!(reduced, HoverPlan {
        chrome: FrameCmd::HideNow,
        body: FrameCmd::Follow { rect: row_b, radius: 8.0 },
        carry: CarryCmd::Clear,
    });

    // Carry handoff timing scales with motion pace and drops to zero under reduced motion.
    let normal = Motion::default();
    let fast = Motion { pace: 2.0, ..normal };
    let off = Motion { reduced: true, ..normal };
    assert_eq!(hover_carry_duration(off.follow(), off.content_in()), Duration::ZERO);
    let d_norm = hover_carry_duration(normal.follow(), normal.content_in());
    let d_fast = hover_carry_duration(fast.follow(), fast.content_in());
    assert!(d_norm >= normal.content_in() && d_norm <= Duration::from_secs(1));
    assert!(d_fast < d_norm && d_fast >= fast.content_in());
}

/// The title, tabs and scrolling list move together, independently of the toolbar.
struct Sheet {
    page: SettingsPage,
    root: ContainerVisual,
    title: Layer,
    tabs: Moving,
}

struct Passage {
    from: SettingsPage,
    old: ContainerVisual,
    props: CompositionPropertySet,
    progress: Animated,
}

impl Passage {
    fn bind(&self, root: &ContainerVisual, island: bool, k: f32) -> Result<()> {
        let alpha = if island { "t.progress" } else { "1 - t.progress" };
        let offset = if island { "1 - t.progress" } else { "-t.progress" };
        for (name, expr) in [
            (h!("Opacity"), format!("Clamp({alpha}, 0, 1)")),
            (h!("Offset.X"), format!("{} * ({offset})", 26.0 * k)),
        ] {
            let a = root.Compositor()?.CreateExpressionAnimationWithExpression(&HSTRING::from(expr))?;
            a.SetReferenceParameter(h!("t"), &self.props)?;
            root.StartAnimation(name, &a)?;
        }
        Ok(())
    }
}

/// One content of the glass. Another panel is a new page fading in; another list under the
/// same chrome keeps this page and cross-fades only the list.
pub struct Page {
    root: ContainerVisual,
    above: ContainerVisual,
    chrome: Layer,
    sheet: Option<Sheet>,
    passage: Option<Passage>,
    nav: Option<Navigation>,
    search_query: String,
    size: Rect,
    body: Option<Body>,
    body_key: Option<String>,
    retired_bodies: Vec<(String, Body, Instant)>,
    hover: Option<Frame>,
    hover_carry: Option<HoverCarry>,
    /// Where the list was (physical pixels) when the pointer was last looked at.
    hover_scroll: f32,
    ring: Option<Frame>,
    focus: Option<Frame>,
    caret: Option<Caret>,
    wave: Option<(Rect, Color, Wave)>,
    record: Option<(Rect, crate::ui::RecordArt, Palette, Record)>,
    record_angle: f32,
    countdown: Option<(Rect, f32, f32, Color, Color, CountdownRing)>,
    marquee: Option<(Rect, String, Marquee)>,
    sprites: HashMap<String, Live>,
    /// Whether indeterminate `Busy` progress bars on app icons may animate on this screen.
    busy_animated: Cell<bool>,
    /// In what colours they are, and how large.
    pal: Palette,
    skin: Option<crate::skin::Skin>,
    /// It is the page of an island: all that is round on it goes with the corners of the glass.
    island: bool,
    /// And that lies on a panel now, whose edge is where that of the island was.
    pub lies: Cell<bool>,
    moving: Moving,
    /// On their way out: from where to take them, and when.
    gone: Vec<(ContainerVisual, Visual, Instant)>,
    turned: bool,
    /// Where its parts begin.
    stack: Vec<(u8, f32)>,
    /// The height, in pixels, that the glass is about to take on a spring.
    pub grows: Option<f32>,
    apart: Option<Split>,
    /// How far its content was from its place when it last changed its length, in pixels, since when and on what spring.
    slid: Option<(f32, Instant, Spring)>,
    /// Follows the pointer, so it is not told where to be.
    pub held: Option<String>,
    /// Active fly-out icon animation above Start's scrolled body.
    pin_flight: Option<PinFlight>,
    pub out: Out,
}

/// How far an icon at `at` is from the place where the others meet without it. `all`: where those that
/// stay were and will be. `leaves`: `at` is where it was, otherwise where it will be.
fn gap(all: &[(f32, f32)], at: f32, leaves: bool) -> Option<f32> {
    let side = |(was, will): &(f32, f32)| if leaves { (*was, *will) } else { (*will, *was) };
    let near = |far: bool| {
        let beside = all.iter().map(side).filter(|(here, _)| (*here > at) == far);
        beside.min_by(|a, b| (a.0 - at).abs().total_cmp(&(b.0 - at).abs()))
    };
    let half = |(here, there): (f32, f32)| there + (at - here) * 0.5;
    match (near(false), near(true)) {
        (Some(a), Some(b)) => Some((a.1 + b.1) * 0.5 - at),
        (Some(a), None) | (None, Some(a)) => Some(half(a) - at),
        (None, None) => None,
    }
}
/// Fade as slowly as something moves on that spring.
fn dissolve(v: &impl Interface, from: Option<f32>, to: f32, on: Option<Spring>) -> Result<()> {
    go(v, windows::core::h!("Opacity"), from, to, on, Duration::ZERO)
}

#[test]
fn an_icon_comes_from_and_goes_to_the_place_where_the_others_meet() {
    // Three stay, the one at 100 leaves, and the row closes up around its middle.
    let all = [(0.0, 25.0), (50.0, 75.0), (150.0, 125.0)];
    assert_eq!(gap(&all, 100.0, true), Some(0.0));
    let back = all.map(|(a, b)| (b, a));
    assert_eq!(gap(&back, 100.0, false), Some(0.0));
    // The last one goes towards its neighbour.
    assert_eq!(gap(&all[..2], 100.0, true), Some(0.0));
    assert_eq!(gap(&[(0.0, 0.0), (50.0, 50.0)], 100.0, true), Some(-25.0));
    assert_eq!(gap(&[], 100.0, true), None);
}

impl Page {
    fn new(cx: &Cx, glass: &Glass) -> Result<Page> {
        let c = &cx.gfx.compositor;
        let (root, above) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let chrome = cx.gfx.layer()?;
        root.Children()?.InsertAtTop(&chrome.visual)?;
        glass.content.Children()?.InsertAtTop(&root)?;
        glass.above.Children()?.InsertAtTop(&above)?;
        Ok(Page {
            root,
            above,
            chrome,
            sheet: None,
            passage: None,
            nav: None,
            search_query: String::new(),
            size: Rect::default(),
            body: None,
            body_key: None,
            retired_bodies: vec![],
            hover: None,
            hover_carry: None,
            hover_scroll: 0.0,
            ring: None,
            focus: None,
            caret: None,
            wave: None,
            record: None,
            record_angle: 0.0,
            countdown: None,
            marquee: None,
            sprites: HashMap::new(),
            slid: None,
            busy_animated: Cell::new(!cx.motion.reduced),
            pal: cx.pal(),
            skin: None,
            island: false,
            lies: Cell::new(false),
            moving: Moving::default(),
            gone: vec![],
            turned: false,
            stack: vec![],
            grows: None,
            apart: None,
            held: None,
            pin_flight: None,
            out: Out::default(),
        })
    }

    fn ensure_hover(&mut self, cx: &Cx) -> Result<&Frame> {
        if self.hover.is_none() {
            let f = Frame::new(cx.gfx, (self.size.w, self.size.h), 0.0, cx.pal().glow)?;
            self.root.Children()?.InsertAbove(&f.visual, &self.chrome.visual)?;
            self.hover = Some(f);
        }
        Ok(self.hover.as_ref().unwrap())
    }

    fn finish_hover_carry(&mut self) -> Result<()> {
        let Some(carry) = self.hover_carry.take() else { return Ok(()) };
        if let Some(b) = &self.body {
            b.hover.snap(carry.target.body_rect, carry.target.radius)?;
        }
        if let Some(f) = &self.hover {
            f.hide(Duration::ZERO)?;
        }
        Ok(())
    }

    fn cancel_hover_carry(&mut self) -> Result<()> {
        if self.hover_carry.take().is_some() {
            if let Some(f) = &self.hover {
                f.hide(Duration::ZERO)?;
            }
        }
        Ok(())
    }

    fn cancel_pin_flight(&mut self) {
        let Some(f) = self.pin_flight.take() else { return };
        self.drop_part(&f.clip);
        if let Some(c) = self.body.as_ref().and_then(|b| b.chips.get(&format!("start-pin:{}", f.app))) {
            let _ = put(&c.plain.visual, h!("Opacity"), 1.0);
            let _ = glide(&c.plain.visual, 0.0, 0.0, None);
            let _ = scale(&c.plain.visual, None, 1.0, None, Duration::ZERO);
            if let Some(ico) = &c.icon {
                let _ = put(&ico.visual, h!("Opacity"), 1.0);
            }
        }
    }

    /// The corners, in pixels, of a frame on `r` that would have the radius `q`.
    fn corner(&self, cx: &Cx, r: Rect, q: f32) -> f32 {
        let sh = &cx.gfx.shared;
        cx.scale * if self.island { sh.glass_corner(q.min(r.w.min(r.h) / 2.0)) } else { sh.corner(r.w, r.h, q) }
    }
    /// Everything that is not painted takes the colours of now.
    fn recolor(&mut self, cx: &Cx, w: &What) -> Result<()> {
        let pal = cx.pal();
        let ring = match w {
            What::Switcher => pal.glow.alpha(0.17),
            What::Start => soft_ring(&pal),
            _ => pal.accent,
        };
        let mut frames = vec![(self.hover.as_ref(), pal.glow), (self.ring.as_ref(), ring), (self.focus.as_ref(), pal.text)];
        if let Some(b) = &self.body {
            frames.extend([(Some(&b.hover), pal.glow), (b.ring.as_ref(), soft_ring(&pal)), (b.focus.as_ref(), pal.text)]);
            b.thumb.tint(pal.faint, cx.color_time())?;
        }
        for (f, col) in frames {
            f.map_or(Ok(()), |f| f.tint(col, cx.color_time()))?;
        }
        // These are made anew.
        let anew = [self.marquee.take().map(|m| m.2.visual.cast()), self.caret.take().map(|c| c.visual.cast()), if cx.changing_theme { None } else { self.wave.take().map(|w| w.2.visual.cast()) }];
        for v in anew.into_iter().flatten() {
            let v: Visual = v?;
            self.drop_part(&v);
        }
        Ok(())
    }
    fn drop_part(&self, v: &impl Interface) {
        if let Ok(v) = v.cast::<Visual>() {
            let _ = self.root.Children().and_then(|c| c.Remove(&v));
        }
    }

    /// The list that was there fades out under the new one, then goes.
    fn retire(&mut self, cx: &Cx, old: Body) -> Result<()> {
        let out = cx.motion.content_out();
        if self.sheet.is_some() {
            old.hover.hide(Duration::ZERO)?;
        }
        fade(&old.clip, None, 0.0, out, Duration::ZERO)?;
        self.gone.push((old.clip.Parent()?, old.clip.cast()?, Instant::now() + out));
        Ok(())
    }

    fn finish_passage(&mut self) -> Result<()> {
        if let Some(t) = self.passage.take() {
            self.drop_part(&t.old);
            if let Some(sheet) = &self.sheet {
                put(&sheet.root, h!("Opacity"), 1.0)?;
                put(&sheet.root, h!("Offset.X"), 0.0)?;
            }
        }
        Ok(())
    }

    fn heading(&mut self, cx: &Cx, page: SettingsPage, swap: bool, time: Duration, out: &mut Out) -> Result<()> {
        let island = matches!(page, SettingsPage::Island(_));
        let old_page = self.sheet.as_ref().map(|s| s.page);
        let slide = cx.motion.retreat().filter(|_| swap && old_page.is_some_and(|p| {
            matches!(p, SettingsPage::Island(_)) != island
        }));
        let c = &cx.gfx.compositor;
        if swap || cx.motion.reduced {
            if let Some(b) = &mut self.body { b.join()?; }
            if slide.is_none() { self.finish_passage()?; }
        }
        if let Some(spring) = slide {
            let old = self.sheet.take().unwrap();
            if let Some(b) = self.body.take() {
                b.hover.hide(Duration::ZERO)?;
                if let Some(f) = b.focus { f.hide(Duration::ZERO)?; }
            }
            // A second click reuses both position and velocity. Repaint the
            // returning page with today's values and its saved scroll position.
            let reverse = self.passage.take().and_then(|t| {
                self.drop_part(&t.old);
                (t.from == page).then_some((t.props, t.progress))
            });
            let to = island as u8 as f32;
            let (props, mut progress) = match reverse {
                Some(pair) => pair,
                None => {
                    let props = c.CreatePropertySet()?;
                    props.InsertScalar(h!("progress"), 1.0 - to)?;
                    (props, Animated::new(1.0 - to))
                }
            };
            smooth_compose::glass::drive(c, &props, h!("progress"), &mut progress, to, Some(spring), Instant::now())?;
            let t = Passage { from: old.page, old: old.root, props, progress };
            t.bind(&t.old, !island, cx.scale)?;
            self.passage = Some(t);
        }
        if self.sheet.is_none() {
            let root = c.CreateContainerVisual()?;
            let title = cx.gfx.layer()?;
            root.Children()?.InsertAtTop(&title.visual)?;
            self.root.Children()?.InsertAbove(&root, &self.chrome.visual)?;
            if let Some(t) = &self.passage { t.bind(&root, island, cx.scale)?; }
            self.sheet = Some(Sheet { page, root, title, tabs: Moving::default() });
        }
        let sheet = self.sheet.as_mut().unwrap();
        sheet.page = page;
        let mut parts = vec![];
        if let Some(r) = out.heading {
            sheet.title.visual.SetOpacity(1.0)?;
            sheet.title.turn(r.right(), r.bottom(), cx.scale, time, |p| {
                let mut ui = Ui::with_pal(p, cx.st, cx.ctx, cx.pal());
                settings::heading(&mut ui, page, r);
                out.spots.extend(ui.out.spots);
                parts = ui.out.parts;
            })?;
        } else {
            sheet.title.visual.SetOpacity(0.0)?;
        }
        sheet.tabs.sync(cx, &sheet.root, Next::Above(&sheet.title.visual.cast()?), &parts, None, None, &mut self.gone)
    }

    /// `at`: the glass' target in units of the interface. `swap`: another list under the same
    /// chrome, so the list cross-fades and starts at its top, however alike the two lists are.
    fn paint(&mut self, cx: &Cx, glass: &Glass, w: &What, at: Rect, swap: bool) -> Result<()> {
        let k = cx.scale;
        let p = surface_pixels(cx, w, at);
        // A text must not miss its place by a hair.
        let own = |v: f32| (v * cx.base / k * 256.0).round() / 256.0;
        self.island = matches!(w, What::Island(_));
        let stack = std::mem::replace(&mut self.stack, views::stack(cx.st, w));
        let grows = self.grows.take();
        let mut parting = false;
        let seam = grows.filter(|_| !swap && p.w == self.size.w).zip(views::seam(&stack, &self.stack));
        if seam.is_some() || (p.w, p.h) != (self.size.w, self.size.h) {
            match seam {
                Some((full, (old, new))) => {
                    parting = true;
                    // A little above the lower part, where nothing is.
                    let [was, seam] = [old, new].map(|y| ((y - 5.0) * k).round());
                    let over = (seam - was).max(0.0);
                    let (w, h) = (own(at.w), own(at.h) + over / k);
                    // The lower part of the old picture turns into that of the new one on the way.
                    let whole = match self.apart.take() {
                        Some(a) => {
                            a.whole.below(&a.whole, was as i32, seam as i32, w, h, k)?;
                            a.whole
                        }
                        None => {
                            let whole = cx.gfx.layer()?;
                            whole.below(&self.chrome, was as i32, seam as i32, w, h, k)?;
                            self.chrome.wipe(was as i32)?;
                            whole
                        }
                    };
                    glass.part(was, seam);
                    self.apart = Some(Split { whole, was, seam, full, over, scale: k });
                }
                None => self.join(glass)?,
            }
            if self.nav.is_some() {
                // A centred anchor pins the full page half a rail to the left of the main glass.
                glass.set_insets(-(settings::inset(own(at.w), own(at.h)) * k).round() * 0.5, 0.0);
            }
            if let Some(on) = cx.motion.apps().filter(|_| *w == What::Island(Island::Apps) && grows.is_some() && seam.is_none()) {
                // Its middle is held by the glass, so the icons would jump by half of what it gains or loses.
                let vert = cx.edge().vertical();
                let (new, old) = if vert { (p.h, self.size.h) } else { (p.w, self.size.w) };
                let left = self.slid.map_or(0.0, |(x, t, s)| s.sample(x, 0.0, 0.0, t.elapsed().as_secs_f32()).0);
                let from = left + (new - old) * 0.5;
                self.slid = Some((from, Instant::now(), on));
                let name = if vert { windows::core::h!("AnchorPoint.Y") } else { windows::core::h!("AnchorPoint.X") };
                for v in [&self.root, &self.above] {
                    go(v, name, Some(-from / new), 0.0, Some(on), Duration::ZERO)?;
                }
            }
            self.size = p;
            for v in [&self.root, &self.above] {
                match &self.apart {
                    Some(a) => glass.pin_top(v, p.w, p.h, a.full)?,
                    None => glass.pin(v, p.w, p.h)?,
                }
            }
            // These are as large as the page.
            self.hover_carry = None;
            for f in [self.hover.take(), self.ring.take(), self.focus.take()].into_iter().flatten() {
                self.drop_part(&f.visual);
            }
        }
        let mut out = Out::default();
        // The square image used to be part of the chrome. Never fade it behind a new disc.
        let to_disc = *w == What::Island(Island::Pill) && self.record.is_none()
            && cx.st.cfg.bar.music_record && cx.st.has_record_art() && cx.st.pill() == Pill::Media;
        let time = if !to_disc && (swap || cx.st.gentle || cx.changing_theme) { cx.color_time() } else { Duration::ZERO };
        let upper = self.apart.as_ref().map(|a| rect(0.0, 0.0, own(at.w), a.seam / k));
        self.chrome.turn(own(at.w), own(at.h), k, time, |p| {
            if let Some(r) = upper {
                p.clip(r);
            }
            let mut ui = Ui::with_pal(p, cx.st, cx.ctx, cx.pal());
            if let What::Settings(page) = w {
                settings::fixed(&mut ui, *page);
            } else {
                views::draw(&mut ui, w);
            }
            out = ui.out;
            if upper.is_some() {
                p.unclip();
            }
        })?;
        if let Some(a) = &self.apart {
            let page = rect(0.0, 0.0, own(at.w), own(at.h));
            a.whole.turn(page.w, page.h + a.over / k, k, time, |p| p.inner(page, |p| views::draw(&mut Ui::with_pal(p, cx.st, cx.ctx, cx.pal()), w)))?;
            if parting {
                let c = &cx.gfx.compositor;
                let (lower, upper) = (c.CreateInsetClip()?, c.CreateInsetClip()?);
                lower.SetTopInset(a.seam)?;
                glass.end(&lower, a.over, a.seam, a.full)?;
                a.whole.visual.SetClip(&lower)?;
                glass.hang(&a.whole.visual, 0.0, a.seam)?;
                glass.cut(&upper, p.h)?;
                self.chrome.visual.SetClip(&upper)?;
                if a.whole.visual.Parent().is_err() {
                    self.root.Children()?.InsertBelow(&a.whole.visual, &self.chrome.visual)?;
                }
            }
        }
        if let What::Settings(page) = w {
            self.heading(cx, *page, swap, time, &mut out)?;
        }
        if let (Some(nav), What::Settings(p)) = (&mut self.nav, w) {
            nav.scenery(cx, glass, own(at.w), own(at.h), time)?;
            nav.paint(cx, *p, own(at.w), own(at.h), time, &mut out)?;
        }
        if *w == What::Start {
            let query = cx.st.draft(Field::Search);
            // A new list starts in place, even if the old selection was still moving.
            if self.search_query != query || !result_labels(&self.out).eq(result_labels(&out)) {
                query.clone_into(&mut self.search_query);
                if let Some(f) = self.ring.take() {
                    self.drop_part(&f.visual);
                }
            }
        }
        let reveal_fold = matches!(w, What::Settings(_))
            .then(|| cx.st.settings_view.reveal_fold.take())
            .flatten();
        let fold_span = match (reveal_fold, w) {
            (Some((page, key)), What::Settings(now))
                if page == *now
                    && !swap
                    && out.found.is_none()
                    && !cx.st.settings_view.restore_cards.get()
                    && cx.st.draft(Field::FindSetting).is_empty() =>
            {
                out.folds.iter().copied().find(|&(k, _, _)| k == key).map(|(_, hy, ey)| (hy, ey))
            }
            _ => None,
        };
        if let (Some(b), Some((area, total))) = (&mut self.body, out.body) {
            if !swap && b.area == area && b.total != total && matches!(w, What::Settings(_)) {
                let change = list_change(&self.out.sections, &out.sections);
                if let Some(change) = change.filter(|_| grows.is_some() && cx.st.gentle && !cx.motion.reduced && out.found.is_none()) {
                    let card = card_change(&self.out.cards, &out.cards, change);
                    b.part(cx, glass, change, card, total)?;
                } else {
                    b.join()?;
                }
            }
        }
        self.out = out;
        self.parts(cx, w)?;
        self.sprites(cx)?;
        self.moving.sync(cx, &self.root, Next::Above(&self.chrome.visual.cast()?), &self.out.parts, None, self.apart.as_ref().map(|a| Apart { glass, was: a.was, seam: a.seam }), &mut self.gone)?;
        if let (Some(a), Some(b), Some((area, total))) = (self.apart.as_ref().filter(|_| parting), &mut self.body, self.out.body) {
            // The same list a little lower or higher goes there with all the rest.
            if b.total == total && b.area == (Rect { y: b.area.y, ..area }) && px(area, k).y >= a.seam {
                b.area = area;
                glass.hang(&b.clip, px(area, k).y, a.seam)?;
            }
        }
        match self.out.body {
            Some((area, total)) => {
                let previous_scroll = self.scrolled();
                let mut swapped_old: Option<Body> = None;
                let mut swapped_old_key: Option<String> = None;
                let mut swapped_open: Option<((f32, f32), bool)> = None;
                let mut closing_folder: Option<String> = None;
                let mut body_moved = false;
                let mut reclaimed = false;
                let new_body_key = (*w == What::Start).then(|| views::key(cx.st, w).content);
                let now = Instant::now();
                let clearing_recents = !swap
                    && *w == What::Start
                    && cx.st.showing_recents()
                    && (cx.st.results.is_empty() || !cx.st.cfg.search.remember)
                    && self.body.as_ref().is_some_and(|b| b.chips.values().any(|c| matches!(c.sprite.draw, Drawn::SearchRow { .. })));
                let keep_recents_body = !swap
                    && *w == What::Start
                    && cx.st.showing_recents()
                    && self.body.as_ref().is_some_and(|b| b.area == area && b.total != total);
                if keep_recents_body {
                    let b = self.body.as_mut().unwrap();
                    b.resize_total(cx, total, clearing_recents)?;
                } else if swap || self.body.as_ref().is_none_or(|b| b.area != area || b.total != total) {
                    if swap {
                        self.cancel_pin_flight();
                        self.hover_carry = None;
                        if let Some(b) = &self.body {
                            b.finish_landing()?;
                        }
                    }
                    let old_body_key = self.body_key.take();
                    let was = self.body.take();
                    body_moved = !swap && was.as_ref().is_some_and(|old| old.area != area);
                    let host = self.sheet.as_ref().map_or(&self.root, |s| &s.root);
                    let reuse = if swap {
                        new_body_key.as_ref().and_then(|key| {
                            self.retired_bodies
                                .iter()
                                .rposition(|(rk, rb, _)| rk == key && rb.area == area && rb.total == total)
                                .map(|idx| self.retired_bodies.remove(idx).1)
                        })
                    } else {
                        None
                    };
                    let mut b = match reuse {
                        Some(mut rb) => {
                            reclaimed = true;
                            let _ = host.Children()?.Remove(&rb.clip);
                            host.Children()?.InsertAtTop(&rb.clip)?;
                            rb.leaving_pin = None;
                            rb
                        }
                        None => Body::new(cx, host, area, total)?,
                    };
                    self.body_key = new_body_key.clone();
                    if let Some(a) = self.apart.as_ref().filter(|a| px(area, k).y >= a.seam) {
                        glass.hang(&b.clip, px(area, k).y, a.seam)?;
                    }
                    if swap {
                        if !reclaimed {
                            b.scroll = 0.0;
                            b.list.resize(area.h, total, None, now);
                            b.list.scroll_to(0.0, None, now);
                        }
                        let into = cx.motion.content_in();
                        if matches!(w, What::Start | What::Widget(Island::Sound)) && !into.is_zero() {
                            closing_folder = if *w == What::Start && cx.st.folder.is_none() {
                                cx.st.closing_folder.take()
                            } else {
                                if *w == What::Start {
                                    cx.st.closing_folder.set(None);
                                }
                                None
                            };
                            // A folder, the letters or the outputs open up from where they were clicked, and go back in there.
                            let default_deeper = if *w == What::Start {
                                cx.st.folder.is_some() || cx.st.letters || cx.st.search_recents
                            } else {
                                closing_folder.is_none()
                            };
                            swapped_open = Some(cx.st.opens.take().unwrap_or(((area.cx(), area.cy()), default_deeper)));
                            swapped_old_key = old_body_key;
                            swapped_old = was;
                        } else {
                            if *w == What::Start {
                                cx.st.closing_folder.set(None);
                                cx.st.opens.set(None);
                            }
                            if self.passage.is_none() {
                                fade(&b.clip, if reclaimed { None } else { Some(0.0) }, 1.0, into, Duration::ZERO)?;
                            }
                            if let Some(old) = was {
                                self.retire(cx, old)?;
                            }
                        }
                    } else if let Some(mut old) = was {
                        b.adopt(cx, &mut old)?;
                        let at = old.scroll;
                        // Something was installed, pinned or opened: the old list turns into the new one.
                        b.turned = matches!(w, What::Start);
                        self.gone.append(&mut old.gone);
                        host.Children()?.Remove(&old.clip)?;
                        b.scroll = at.clamp(0.0, b.limit());
                        b.list.resize(b.area.h, b.total, None, now);
                        b.list.scroll_to(b.scroll, None, now);
                        glide(&b.scroller, 0.0, -(b.scroll * k).round(), None)?;
                    } else if cx.st.gentle {
                        // What lay there goes at the same pace.
                        fade(&b.clip, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                    }
                    let resume = if *w == What::Notes {
                        Some(cx.st.pad.scroll.get())
                    } else if *w == What::Start && views::start::showing_pins(cx.st) {
                        cx.st.jump.take().or(Some(cx.st.start_pins_scroll.get()))
                    } else if matches!(w, What::Settings(crate::state::Page::Islands)) && cx.st.settings_view.restore_cards.take() {
                        Some(cx.st.settings_view.cards_scroll)
                    } else {
                        cx.st.jump.take()
                    };
                    if let Some(y) = resume {
                        b.scroll = y.clamp(0.0, b.limit());
                        b.list.resize(b.area.h, b.total, None, now);
                        b.list.scroll_to(b.scroll, None, now);
                        glide(&b.scroller, 0.0, -(b.scroll * k).round(), None)?;
                    }
                    // It must be in its place before it is seen for the first time.
                    if *w == What::Start { b.mark_with(k, cx.motion, None)?; } else { b.mark(k, None)?; }
                    self.body = Some(b);
                } else {
                    self.body_key = new_body_key;
                }
                let mut pin_out = if *w == What::Start && cx.st.folder.is_none() {
                    cx.st.pin_out.take()
                } else {
                    None
                };
                if pin_out.is_some() || (*w == What::Start && cx.st.lifted.is_some())
                    || self.pin_flight.as_ref().is_some_and(|f| !views::start::is_pinned(cx.st, &f.app)) {
                    self.cancel_pin_flight();
                }
                let b = self.body.as_mut().unwrap();
                let mut cancel_carry = body_moved || (!swap && b.scroll != previous_scroll);
                let mut finish_carry = false;
                // Keep the release point under the pointer if the scroll range changed.
                if let Some(po) = pin_out.as_mut().filter(|_| !swap) {
                    po.from.1 += b.scroll - previous_scroll;
                }
                if *w == What::Start && !swap && b.scroll != previous_scroll {
                    if let Some(mut land) = cx.st.pin_land.take() {
                        land.from.1 += b.scroll - previous_scroll;
                        cx.st.pin_land.set(Some(land));
                    }
                }
                if *w == What::Notes && b.scroll != cx.st.pad.scroll.get() {
                    let before = b.scroll;
                    b.go(cx, w, cx.st.pad.scroll.get(), cx.motion.follow())?;
                    finish_carry |= b.scroll != before;
                }
                let found = self.out.found.take();
                if let Some(r) = found {
                    cx.st.find.target.set(None);
                    b.hover.hide(Duration::ZERO)?;
                    cancel_carry = true;
                    b.scroll = (r.cy() - b.area.h * 0.5).clamp(0.0, b.limit());
                    b.list.resize(b.area.h, b.total, None, now);
                    b.list.scroll_to(b.scroll, None, now);
                    glide(&b.scroller, 0.0, -(b.scroll * k).round(), None)?;
                    if *w == What::Start { b.mark_with(k, cx.motion, None)?; } else { b.mark(k, None)?; }
                }
                let flight_ready = b.paint_with(cx, w, true, pin_out.as_ref(), Some(glass))?;
                if matches!(w, What::Settings(_)) && cx.st.find.reveal.take() {
                    if let Some((r, _)) = b.out.ring {
                        let before = b.scroll;
                        b.show(cx, w, r)?;
                        finish_carry |= b.scroll != before;
                    }
                }
                if let Some((header_y, end_y)) = fold_span {
                    cx.st.settings_view.fold_revealed.set(true);
                    let target = fold_target_scroll(header_y, end_y, b.area.h, b.scroll, b.limit());
                    if target != b.scroll {
                        let before = b.scroll;
                        let spring = if b.split.is_some() {
                            cx.motion.follow().map(|s| Spring::new(s.omega, 1.0))
                        } else {
                            grows.and_then(|_| cx.motion.follow()).filter(|_| cx.st.gentle).map(|s| Spring::new(s.omega, 1.0))
                        };
                        b.go_with_split(cx, w, target, spring, glass)?;
                        finish_carry |= b.scroll != before;
                    }
                }
                if let Some(carry) = self.hover_carry {
                    let still_there = b.out.spots.iter().any(|s| px(s.r, k) == carry.target.body_rect)
                        && !b.out.sprites.iter().any(|s| matches!(s.draw, Drawn::FolderTile { editing: true, .. }) && px(s.r.inset(4.0, 3.0), k) == carry.target.body_rect);
                    if !still_there {
                        cancel_carry = true;
                    }
                }
                let found_rad = b.skin.as_ref().map_or(12.0, |s| s.card_radius);
                let time = cx.motion.bloom() * 2;
                if let Some(r) = found.filter(|_| time.is_zero()) {
                    // Without effects the destination still needs a visible cue.
                    let f = Frame::new(cx.gfx, (b.area.w * k, b.total * k), 0.0, cx.pal().accent.alpha(0.25))?;
                    f.snap(px(r, k), cx.gfx.shared.corner(r.w, r.h, found_rad) * k)?;
                    b.scroller.Children()?.InsertBelow(&f.visual, &b.hover.visual)?;
                    b.ring = Some(f);
                }
                if let Some(r) = found.filter(|_| !time.is_zero()) {
                    let radius = cx.gfx.shared.corner(r.w, r.h, found_rad) * k;
                    let r = px(r, k);
                    let v = play::bloom(cx.gfx, r, radius, (r.cx(), r.cy()), cx.pal().accent.alpha(0.32), time)?;
                    b.scroller.Children()?.InsertAbove(&v, &b.hover.visual)?;
                    self.gone.push((b.scroller.clone(), v.cast()?, Instant::now() + time));
                }
                self.gone.append(&mut b.gone);
                if let Some(((ox, oy), deeper)) = swapped_open {
                    let into = cx.motion.content_in();
                    let tile_center = closing_folder.as_deref().and_then(|fname| {
                        let key = format!("start-folder:{fname}");
                        let r = b.out.sprites.iter().find(|s| s.key == key)?.r;
                        Some((r.cx(), r.y + 35.0 - b.scroll))
                    });
                    let from = match tile_center {
                        Some((fx, fy)) => Vector3 {
                            X: (fx * k).clamp(0.0, b.area.w * k),
                            Y: (fy * k).clamp(0.0, b.area.h * k),
                            Z: 0.0,
                        },
                        None => Vector3 {
                            X: ((ox - b.area.x) * k).clamp(0.0, b.area.w * k),
                            Y: ((oy - b.area.y) * k).clamp(0.0, b.area.h * k),
                            Z: 0.0,
                        },
                    };
                    let (small, large) = (0.84, 1.06);
                    fade(&b.clip, (!reclaimed).then_some(0.0), 1.0, into * 2, Duration::ZERO)?;
                    // Only what is in the view grows, so that nothing gets over its edges.
                    b.scroller.SetCenterPoint(Vector3 { Y: from.Y + (b.scroll * k).round(), ..from })?;
                    scale(&b.scroller, (!reclaimed).then_some(if deeper { small } else { large }), 1.0, cx.motion.panel(), Duration::ZERO)?;
                    if let Some(mut old) = swapped_old {
                        self.gone.append(&mut old.gone);
                        if closing_folder.is_some() {
                            if let Some(c) = pin_out.as_ref().and_then(|po| old.chips.get(&format!("start-pin:{}", po.app))) {
                                put(&c.holder, h!("Opacity"), 0.0)?;
                            }
                            // Collapse the open folder smoothly back into its tile above the emerging main grid.
                            let kids = self.root.Children()?;
                            kids.Remove(&old.clip)?;
                            kids.InsertAbove(&old.clip, &b.clip)?;
                            old.scroller.SetCenterPoint(Vector3 { Y: from.Y + (old.scroll * k).round(), ..from })?;
                            scale(&old.scroller, Some(1.0), 0.28, cx.motion.retreat(), Duration::ZERO)?;
                            fade(&old.clip, None, 0.0, into, Duration::ZERO)?;
                            self.gone.push((self.root.clone(), old.clip.cast()?, Instant::now() + into));
                        } else {
                            let out = cx.motion.popover();
                            old.scroller.SetCenterPoint(Vector3 { Y: from.Y + (old.scroll * k).round(), ..from })?;
                            let retreat = cx.motion.retreat();
                            if retreat.is_some() {
                                scale(&old.scroller, None, if deeper { large } else { small }, retreat, Duration::ZERO)?;
                            } else {
                                zoom(&old.scroller, None, if deeper { large } else { small }, out)?;
                            }
                            fade(&old.clip, None, 0.0, out, Duration::ZERO)?;
                            if let Some(old_k) = swapped_old_key {
                                self.retired_bodies.retain(|(rk, _, _)| rk != &old_k);
                                let _ = old.hover.hide(Duration::ZERO);
                                self.retired_bodies.push((old_k, old, Instant::now() + out));
                            } else {
                                self.gone.push((self.root.clone(), old.clip.cast()?, Instant::now() + out));
                            }
                        }
                    }
                }
                if let (Some(po), Some((tile_r, plan, handoff))) = (pin_out, flight_ready) {
                    let c = &cx.gfx.compositor;
                    let a = px(b.area, k);
                    let clip = c.CreateContainerVisual()?;
                    clip.SetOffset(Vector3 { X: a.x, Y: a.y, Z: 0.0 })?;
                    clip.SetSize(Vector2 { X: a.w, Y: a.h })?;
                    clip.SetClip(&c.CreateInsetClip()?)?;
                    let pic_r = pin_icon_rect(tile_r.w, tile_r.h);
                    let label_r = pin_label_rect(tile_r.w, tile_r.h);
                    let carrier = c.CreateContainerVisual()?;
                    carrier.SetCenterPoint(Vector3 { X: pic_r.cx() * k, Y: pic_r.cy() * k, Z: 0.0 })?;
                    let fly_name = cx.gfx.layer()?;
                    let fly_icon = cx.gfx.layer()?;
                    let key = cx.st.cfg.bar.icons.get(&po.app).map_or(po.app.as_str(), |s| s.as_str());
                    let bmp = cx.st.start_icon(key);
                    let app_name = cx.st.app_name(&po.app);
                    let pal = cx.pal();
                    fly_name.paint(tile_r.w, tile_r.h, k, |p| {
                        p.text(&app_name, label_r, Ui::style(12.0, 400, pal.text, smooth_compose::Align::Center));
                    })?;
                    fly_icon.paint(40.0, 40.0, k, |p| {
                        let a = p.area();
                        match &bmp {
                            Some(b) => p.image_fit(b, a, 1.0),
                            None => crate::ui::letter(p, &pal, &app_name, a),
                        }
                    })?;
                    fly_icon.visual.SetOffset(Vector3 { X: pic_r.x * k, Y: pic_r.y * k, Z: 0.0 })?;
                    if b.limit() > 0.0 {
                        let scroller: Visual = b.scroller.cast()?;
                        let carrier_v: Visual = carrier.cast()?;
                        viewport_edges(cx.gfx, &fly_name, &scroller, &carrier_v, 0.0, b.area.h * k, b.total * k, 26.0 * k)?;
                        viewport_edges(cx.gfx, &fly_icon, &scroller, &carrier_v, pic_r.y * k, b.area.h * k, b.total * k, 26.0 * k)?;
                    }
                    carrier.Children()?.InsertAtTop(&fly_name.visual)?;
                    carrier.Children()?.InsertAtTop(&fly_icon.visual)?;
                    clip.Children()?.InsertAtTop(&carrier)?;
                    self.root.Children()?.InsertAtTop(&clip)?;
                    let ((start_x, start_y), (end_x, end_y)) = pin_flight_carrier(plan, tile_r, b.scroll, k);
                    carrier.SetOffset(Vector3 { X: start_x, Y: start_y, Z: 0.0 })?;
                    let sp = cx.motion.follow();
                    go(&carrier, h!("Offset.X"), Some(start_x), end_x, sp, Duration::ZERO)?;
                    go(&carrier, h!("Offset.Y"), Some(start_y), end_y, sp, Duration::ZERO)?;
                    let keep = if plan.visible {
                        scale(&carrier, Some(1.12), 1.0, sp, Duration::ZERO)?;
                        reveal_name(&fly_name.visual, name_reveal_timing(sp, Duration::ZERO))?;
                        switch_opacity(&carrier, 1.0, 0.0, handoff)?;
                        handoff + Duration::from_millis(50)
                    } else {
                        fly_name.visual.SetOpacity(0.0)?;
                        scale(&carrier, Some(1.0), 0.65, sp, Duration::ZERO)?;
                        let fade_dur = cx.motion.popover().max(handoff.mul_f32(0.8));
                        fade(&carrier, Some(1.0), 0.0, fade_dur, Duration::ZERO)?;
                        fade_dur.max(handoff)
                    };
                    self.pin_flight = Some(PinFlight { app: po.app, dest: tile_r, clip, until: Instant::now() + keep });
                } else if let Some(f) = &self.pin_flight {
                    let still_there = b.chips.get(&format!("start-pin:{}", f.app)).is_some_and(|c| c.sprite.r == f.dest);
                    if !still_there {
                        self.cancel_pin_flight();
                    }
                }
                if cancel_carry {
                    self.cancel_hover_carry()?;
                } else if finish_carry {
                    self.finish_hover_carry()?;
                }
            }
            None => {
                self.body_key = None;
                self.cancel_pin_flight();
                self.cancel_hover_carry()?;
                if let Some(b) = self.body.take() {
                    if swap || cx.st.gentle {
                        self.retire(cx, b)?;
                    } else {
                        self.drop_part(&b.clip);
                    }
                }
            }
        }
        if swap {
            // Places have new numbers: no stale hover or focus may stay on the place it had.
            // Keep the settings sidebar steady because its own rows did not change.
            self.hover_carry = None;
            if let Some(f) = &self.hover {
                f.hide(cx.motion.content_out())?;
            }
            // Sidebar rows keep their position and the same live hover.
            self.focus(cx, w, None)?;
        }
        Ok(())
    }

    /// Everything has arrived: the two parts are one page again.
    fn join(&mut self, glass: &Glass) -> Result<()> {
        if let Some(b) = &mut self.body { b.join()?; }
        let Some(a) = self.apart.take() else { return Ok(()) };
        self.chrome.adopt(&a.whole)?;
        self.chrome.visual.SetClip(None)?;
        self.drop_part(&a.whole.visual);
        glass.pin(&self.root, self.size.w, self.size.h)?;
        glass.pin(&self.above, self.size.w, self.size.h)?;
        if let Some(b) = &self.body {
            put(&b.clip, h!("Offset.Y"), px(b.area, a.scale).y)?;
        }
        self.moving.land(a.scale)
    }

    fn parts(&mut self, cx: &Cx, w: &What) -> Result<()> {
        let (k, pal, kids) = (cx.scale, cx.pal(), self.root.Children()?);
        let area = (self.size.w, self.size.h);
        match self.out.ring {
            // Alt+Tab: a soft white plate that fades over from one window to the next. A frame in flight
            // would pass behind the pictures of the windows between them.
            Some((r, q)) if *w == What::Switcher => {
                let r = px(r, k);
                if self.ring.as_ref().is_none_or(|f| f.at() != Some(r)) {
                    let time = cx.motion.content_in();
                    if let Some(old) = self.ring.take() {
                        fade(&old.visual, None, 0.0, time, Duration::ZERO)?;
                        self.gone.push((self.root.clone(), old.visual.cast()?, Instant::now() + time));
                    }
                    let f = Frame::new(cx.gfx, area, 0.0, pal.glow.alpha(0.17))?;
                    kids.InsertBelow(&f.visual, &self.chrome.visual)?;
                    f.go(r, self.corner(cx, px(r, 1.0 / k), q), None, time * 2)?;
                    if !time.is_zero() {
                        f.visual.SetCenterPoint(Vector3 { X: r.cx(), Y: r.cy(), Z: 0.0 })?;
                        zoom(&f.visual, Some(0.9), 1.0, time * 2)?;
                    }
                    self.ring = Some(f);
                }
            }
            Some((r, q)) if *w == What::Start => {
                if self.ring.is_none() {
                    let f = Frame::new(cx.gfx, area, 0.0, soft_ring(&pal))?;
                    kids.InsertBelow(&f.visual, &self.chrome.visual)?;
                    self.ring = Some(f);
                }
                self.ring.as_ref().unwrap().follow_row(px(r, k), self.corner(cx, r, q), cx.motion.follow(), Duration::ZERO)?;
            }
            Some((r, q)) => {
                if self.ring.is_none() {
                    let f = Frame::new(cx.gfx, area, (2.0 * k).round(), pal.accent)?;
                    kids.InsertAtTop(&f.visual)?;
                    self.ring = Some(f);
                }
                self.ring.as_ref().unwrap().go(px(r, k), self.corner(cx, r, q), cx.motion.follow(), Duration::ZERO)?;
            }
            None => {
                if let Some(f) = self.ring.take() {
                    self.drop_part(&f.visual);
                }
            }
        }
        match self.out.wave {
            Some((r, c)) => {
                let r = px(r, k);
                match &mut self.wave {
                    Some((at, col, w)) if *at == r => {
                        if *col != c {
                            *col = c;
                            if cx.changing_theme {
                                w.tint(c, cx.color_time())?;
                            } else {
                                w.color(cx.gfx, c)?;
                            }
                        }
                    }
                    _ => {
                        if let Some(w) = self.wave.take() {
                            self.drop_part(&w.2.visual);
                        }
                        let w = Wave::new(cx.gfx, r, c)?;
                        kids.InsertAtTop(&w.visual)?;
                        self.wave = Some((r, c, w));
                    }
                }
            }
            None => {
                if let Some(w) = self.wave.take() {
                    self.drop_part(&w.2.visual);
                }
            }
        }
        match self.out.record.clone() {
            Some((r, bmp)) => {
                let r_px = px(r, k);
                let time = if cx.st.gentle || cx.changing_theme { cx.color_time() } else { Duration::ZERO };
                match &mut self.record {
                    Some((at, old_bmp, old_pal, rec)) => {
                        let moved = *at != r_px;
                        let changed = !old_bmp.same(&bmp) || *old_pal != pal || moved || rec.stale();
                        if moved {
                            rec.place(r_px)?;
                            *at = r_px;
                        }
                        if changed {
                            rec.paint(r.w, r.h, k * 2.0, r_px, time, |p| {
                                let a = p.area();
                                crate::ui::draw_record(p, &pal, &bmp, a);
                            })?;
                            *old_bmp = bmp;
                            *old_pal = pal;
                        }
                    }
                    None => {
                        let rec = Record::new(cx.gfx, r_px, self.record_angle)?;
                        rec.paint(r.w, r.h, k * 2.0, r_px, Duration::ZERO, |p| {
                            let a = p.area();
                            crate::ui::draw_record(p, &pal, &bmp, a);
                        })?;
                        kids.InsertAtTop(&rec.visual)?;
                        self.record = Some((r_px, bmp, pal, rec));
                    }
                }
            }
            None => {
                if let Some(rec) = self.record.take() {
                    rec.3.freeze();
                    self.record_angle = rec.3.angle();
                    self.drop_part(&rec.3.visual);
                }
            }
        }
        match self.out.countdown {
            Some(spec) => {
                let r_px = px(spec.r, k);
                let rad_px = spec.radius * k;
                let width_px = (spec.width * k).max(1.0);
                match &mut self.countdown {
                    Some((at, rad, width, col, track, ring)) => {
                        if *at != r_px || (*rad - rad_px).abs() > 0.01 || (*width - width_px).abs() > 0.01 {
                            ring.place(r_px, rad_px, width_px)?;
                            (*at, *rad, *width) = (r_px, rad_px, width_px);
                        }
                        if *col != spec.color || *track != spec.track {
                            if cx.changing_theme {
                                ring.tint(spec.color, spec.track, cx.color_time())?;
                            } else {
                                ring.color(cx.gfx, spec.color, spec.track)?;
                            }
                            (*col, *track) = (spec.color, spec.track);
                        }
                    }
                    None => {
                        let ring = CountdownRing::new(cx.gfx, r_px, rad_px, width_px, spec.color, spec.track, spec.fraction)?;
                        kids.InsertAtTop(&ring.visual)?;
                        self.countdown = Some((r_px, rad_px, width_px, spec.color, spec.track, ring));
                    }
                }
            }
            None => {
                if let Some((_, _, _, _, _, ring)) = self.countdown.take() {
                    ring.freeze(0.0);
                    self.drop_part(&ring.visual);
                }
            }
        }
        match self.out.marquee.clone() {
            Some((r, t, s)) => {
                let r = px(r, k);
                if self.marquee.as_ref().is_none_or(|m| m.0 != r || m.1 != t) {
                    if let Some(m) = self.marquee.take() {
                        self.drop_part(&m.2.visual);
                    }
                    let m = Marquee::new(cx.gfx, r, k, &t, s)?;
                    kids.InsertAtTop(&m.visual)?;
                    self.marquee = Some((r, t, m));
                }
            }
            None => {
                if let Some(m) = self.marquee.take() {
                    self.drop_part(&m.2.visual);
                }
            }
        }
        match self.out.caret {
            Some(r) => {
                if self.caret.is_none() {
                    let c = Caret::new(cx.gfx, pal.accent)?;
                    kids.InsertAtTop(&c.visual)?;
                    self.caret = Some(c);
                }
                self.caret.as_ref().unwrap().place(px(r, k))?;
            }
            None => {
                if let Some(c) = self.caret.take() {
                    self.drop_part(&c.visual);
                }
            }
        }
        Ok(())
    }

    /// Match the sprites on screen with the ones the view declared: move, change, add, remove.
    fn sprites(&mut self, cx: &Cx) -> Result<()> {
        let k = cx.scale;
        let kids = self.above.Children()?;
        let list = std::mem::take(&mut self.out.sprites);
        let first = self.sprites.is_empty();
        let mut old = std::mem::take(&mut self.sprites);
        // When an app opens or closes, everything moves on one spring. An icon grows out of the gap and leaves into it.
        let vert = cx.edge().vertical();
        let parts = !first
            && (list.iter().any(|s| s.magnify && !old.contains_key(&s.key)) || old.iter().any(|(k, l)| l.sprite.magnify && !list.iter().any(|s| s.key == *k)));
        let on = if parts { cx.motion.apps() } else { cx.motion.follow() };
        let stayed: Vec<(f32, f32)> = if parts {
            let along = |r: Rect| if vert { r.cy() } else { r.cx() };
            list.iter().filter(|s| !matches!(s.draw, Drawn::Dot(_))).filter_map(|s| Some((along(old.get(&s.key)?.sprite.r), along(s.r)))).collect()
        } else {
            vec![]
        };
        for s in &list {
            let r = px(s.r, k);
            let was = old.remove(&s.key);
            let fresh = was.is_none();
            let mut live = was.unwrap_or(Live { sprite: s.clone(), pic: None, dot: None, grew: Cell::new(None) });
            let q = r.w.min(r.h) / 2.0;
            match &s.draw {
                Drawn::Dot(col) => {
                    if live.dot.is_none() {
                        let f = Frame::new(cx.gfx, (self.size.w * 4.0, self.size.h * 2.0), 0.0, *col)?;
                        kids.InsertAtBottom(&f.visual)?;
                        live.dot = Some(f);
                    }
                    let d = live.dot.as_ref().unwrap();
                    let need_w = (self.size.w * 4.0).max(r.right() + 4.0);
                    let need_h = (self.size.h * 2.0).max(r.bottom() + 4.0);
                    d.visual.SetSize(Vector2 { X: need_w, Y: need_h })?;
                    if live.sprite.draw != s.draw {
                        if cx.changing_theme {
                            d.tint(*col, cx.color_time())?;
                        } else {
                            d.color(cx.gfx, *col)?;
                        }
                    }
                    d.go(r, q, on, cx.motion.content_in())?;
                }
                _ => {
                    let pal = cx.pal();
                    let skin = self.out.skin.clone();
                    let size_changed = live.sprite.r.w != s.r.w || live.sprite.r.h != s.r.h;
                    let changed = live.sprite.draw != s.draw || size_changed || self.pal != pal || self.skin.as_ref() != skin.as_deref();
                    if live.pic.is_none() {
                        let c = &cx.gfx.compositor;
                        let (holder, inner, layer) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, cx.gfx.layer()?);
                        inner.Children()?.InsertAtTop(&layer.visual)?;
                        holder.Children()?.InsertAtTop(&inner)?;
                        kids.InsertAtTop(&holder)?;
                        live.pic = Some(Pic { holder, inner, layer, mark: None, progress: None, badge: None, badge_layout: None });
                    }
                    let pic = live.pic.as_mut().unwrap();
                    if fresh || changed || pic.layer.stale() {
                        // Twice the pixels where the picture may grow.
                        let more = if s.magnify { 2.0 } else { 1.0 };
                        let time = if cx.st.gentle && !fresh { cx.color_time() } else { Duration::ZERO };
                        pic.layer.turn(s.r.w, s.r.h, k * more, time, |p| {
                            let a = p.area();
                            draw_sprite_in(p, &pal, skin.as_deref(), &s.draw, a)
                        })?;
                        pic.layer.stretch()?;
                        pic.layer.visual.SetSize(Vector2 { X: r.w, Y: r.h })?;
                        pic.inner.SetSize(Vector2 { X: r.w, Y: r.h })?;
                        pic.holder.SetSize(Vector2 { X: r.w, Y: r.h })?;
                    }
                    if fresh || size_changed {
                        // It stands on the edge of the screen; the mark turns around its middle.
                        let ground = if s.draw == Drawn::Mark { Vector3 { X: r.w / 2.0, Y: r.h / 2.0, Z: 0.0 } } else { self.ground(cx, r) };
                        pic.inner.SetCenterPoint(ground)?;
                        if s.magnify {
                            pic.holder.SetCenterPoint(self.ground(cx, r))?;
                        }
                    }
                    if fresh && s.magnify && cx.st.cfg.bar.magnify && !cx.motion.reduced {
                        cx.lens.attach_axis(&pic.holder.cast()?, 92.0 * k, GROWTH, cx.edge().vertical())?;
                    }
                    let next_mark = self.out.marks.get(&s.key);
                    let busy_animated = self.busy_animated.get() && !cx.motion.reduced;
                    sync_pic_mark(cx, pic, s.r, self.size, next_mark, fresh, size_changed, &pal, busy_animated, busy_period(cx.motion), &mut self.gone)?;
                    if self.held.as_deref() != Some(&s.key) {
                        let from = if fresh && parts && s.magnify { gap(&stayed, if vert { r.cy() } else { r.cx() } / k, false) } else { None };
                        if let Some(d) = from {
                            let (dx, dy) = if vert { (0.0, d * k) } else { (d * k, 0.0) };
                            glide(&pic.holder, r.x + dx, r.y + dy, None)?;
                        }
                        glide(&pic.holder, r.x, r.y, on.filter(|_| !fresh || from.is_some()))?;
                    }
                    if fresh && parts && s.magnify {
                        dissolve(&pic.holder, Some(0.0), 1.0, on)?;
                        scale(&pic.inner, Some(0.5), 1.0, on, Duration::ZERO)?;
                    } else if fresh && !first {
                        fade(&pic.holder, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                        scale(&pic.inner, Some(0.35), 1.0, cx.motion.bounce(), Duration::ZERO)?;
                    }
                }
            }
            live.sprite = s.clone();
            self.sprites.insert(s.key.clone(), live);
        }
        self.pal = cx.pal();
        self.skin = self.out.skin.as_deref().cloned();
        let out = cx.motion.popover();
        for (_, l) in old {
            let v: Visual = match (&l.pic, &l.dot) {
                (Some(pic), _) => {
                    if let Some(bar) = &pic.progress {
                        bar.freeze();
                    }
                    if let Some(on) = on.filter(|_| parts && l.sprite.magnify) {
                        let r = px(l.sprite.r, k);
                        if let Some(d) = gap(&stayed, if vert { r.cy() } else { r.cx() } / k, true) {
                            let (dx, dy) = if vert { (0.0, d * k) } else { (d * k, 0.0) };
                            glide(&pic.holder, r.x + dx, r.y + dy, Some(on))?;
                        }
                        dissolve(&pic.holder, None, 0.0, Some(on))?;
                        scale(&pic.inner, None, 0.5, Some(on), Duration::ZERO)?;
                        self.gone.push((self.above.clone(), pic.holder.cast()?, Instant::now() + Duration::from_secs_f32(on.settle(0.005))));
                        continue;
                    }
                    zoom(&pic.inner, None, 0.4, out)?;
                    pic.holder.cast()?
                }
                (_, Some(d)) => {
                    if let Some(on) = on.filter(|_| parts) {
                        let r = l.sprite.r;
                        let by = gap(&stayed, if vert { r.cy() } else { r.cx() }, true).unwrap_or(0.0);
                        let to = px(if vert { r.offset(0.0, by) } else { r.offset(by, 0.0) }, k);
                        d.go(to, to.w.min(to.h) / 2.0, Some(on), Duration::ZERO)?;
                        dissolve(&d.visual, None, 0.0, Some(on))?;
                        self.gone.push((self.above.clone(), d.visual.cast()?, Instant::now() + Duration::from_secs_f32(on.settle(0.005))));
                        continue;
                    }
                    d.visual.cast()?
                }
                _ => continue,
            };
            fade(&v, None, 0.0, out, Duration::ZERO)?;
            self.gone.push((self.above.clone(), v, Instant::now() + out));
        }
        self.out.sprites = list;
        Ok(())
    }
    /// Fast path when only taskbar marks changed: update tooltips and sprite overlays
    /// without repainting the island chrome or app icon bitmaps.
    fn update_marks(&mut self, cx: &Cx) -> Result<()> {
        let tasks = cx.st.tasks_on(cx.ctx.monitor);
        let mut next_marks = HashMap::new();
        for t in &tasks {
            if let Some(m) = cx.st.icon_mark(t) {
                next_marks.insert(t.id.clone(), m);
            }
        }
        for s in &mut self.out.spots {
            if let Some(id) = &s.drag {
                let name = cx.st.app_name(id);
                let progress = next_marks.get(id).and_then(|m| m.progress);
                s.tip = Some(views::bar::app_tip(&name, progress));
            }
        }
        self.out.marks = next_marks;
        let pal = cx.pal();
        let busy_animated = self.busy_animated.get() && !cx.motion.reduced;
        let period = busy_period(cx.motion);
        for (key, live) in &mut self.sprites {
            if let Some(pic) = live.pic.as_mut() {
                let s = &live.sprite;
                let next = self.out.marks.get(key);
                sync_pic_mark(cx, pic, s.r, self.size, next, false, false, &pal, busy_animated, period, &mut self.gone)?;
            }
        }
        Ok(())
    }
    pub fn sync_marks(&self, animated: bool, motion: Motion) {
        let animated = animated && !motion.reduced;
        self.busy_animated.set(animated);
        let period = busy_period(motion);
        for l in self.sprites.values() {
            if let Some(bar) = l.pic.as_ref().and_then(|p| p.progress.as_ref()) {
                let _ = bar.set_busy(animated, period);
            }
        }
    }
    /// Put a held sprite under the pointer.
    pub fn carry(&self, key: &str, along: f32, k: f32, edge: Edge) -> Result<()> {
        if let Some((p, s)) = self.sprites.get(key).and_then(|l| Some((l.pic.as_ref()?, &l.sprite))) {
            // Keep a marked icon with its badge when the pointer leaves the row.
            let along = if p.badge.is_some() {
                let end = 5.0 + views::bar::SLOT * 0.5;
                along.clamp(end, (edge.along(self.size.w, self.size.h) / k - end).max(end))
            } else { along };
            let (x, y) = edge.xy(along - edge.along(s.r.w, s.r.h) / 2.0, edge.along(s.r.y, s.r.x));
            glide(&p.holder, (x * k).round(), (y * k).round(), None)?;
        }
        Ok(())
    }

    /// Take an island of the settings off its strip, or with `None` let go of it.
    pub fn hold_chip(&mut self, cx: &Cx, key: Option<&str>) -> Result<()> {
        let Some(b) = self.body.as_mut() else { return Ok(()) };
        let was = std::mem::replace(&mut b.held, key.map(Into::into));
        let Some(c) = key.or(was.as_deref()).and_then(|k| b.chips.get(k)) else { return Ok(()) };
        if key.is_some() {
            // Above the others, also while it finds its place later.
            b.scroller.Children()?.Remove(&c.holder)?;
            b.scroller.Children()?.InsertAtTop(&c.holder)?;
        }
        fade(&c.lit.visual, None, key.is_some() as u8 as f32, cx.motion.content_in(), Duration::ZERO)?;
        scale(&c.inner, None, if key.is_some() && !cx.motion.reduced { 1.08 } else { 1.0 }, cx.motion.bounce(), Duration::ZERO)
    }
    /// Put the held one with its left edge at `x` of the page.
    pub fn carry_chip(&self, x: f32, k: f32) -> Result<()> {
        let Some((b, c)) = self.body.as_ref().and_then(|b| Some((b, b.chips.get(b.held.as_deref()?)?))) else { return Ok(()) };
        glide(&c.holder, ((x - b.area.x) * k).round(), (c.sprite.r.y * k).round(), None)
    }
    /// Put the held one at `(x, y)` of the page (for 2D grids inside a scrolled settings body).
    pub fn carry_chip_at(&self, x: f32, y: f32, k: f32) -> Result<()> {
        let Some((b, c)) = self.body.as_ref().and_then(|b| Some((b, b.chips.get(b.held.as_deref()?)?))) else { return Ok(()) };
        glide(&c.holder, ((x - b.area.x) * k).round(), ((y - b.area.y + b.scroll) * k).round(), None)
    }
    /// The scroll mark widens while the pointer is there or holds it.
    pub fn near_thumb(&mut self, cx: &Cx, on: bool) {
        if let Some(b) = self.body.as_mut().filter(|b| b.wide != on) {
            b.wide = on;
            let _ = go(&b.thumb.visual, h!("Scale.X"), None, if on { 1.8 } else { 1.0 }, cx.motion.follow(), Duration::ZERO);
        }
    }

    /// The side of a picture that is towards the edge of the screen.
    fn ground(&self, cx: &Cx, r: Rect) -> Vector3 {
        let edge = cx.edge();
        let (x, y) = edge.xy(edge.along(r.w, r.h) / 2.0, if edge.far() { edge.along(r.h, r.w) } else { 0.0 });
        Vector3 { X: x, Y: y, Z: 0.0 }
    }
    /// Let a picture feel what happened to it.
    pub fn poke(&self, cx: &Cx, key: &str, p: Poke) -> Result<()> {
        if let Some(c) = self.body.as_ref().and_then(|b| b.chips.get(key)) {
            return match p {
                _ if cx.motion.reduced => Ok(()),
                Poke::Down => scale(&c.inner, None, 0.93, cx.motion.feedback(), Duration::ZERO),
                _ => scale(&c.inner, None, 1.0, cx.motion.bounce(), Duration::ZERO),
            };
        }
        let Some((live, pic)) = self.sprites.get(key).and_then(|l| Some((l, l.pic.as_ref()?))) else { return Ok(()) };
        let edge = cx.edge();
        let up = if edge.far() { cx.scale } else { -cx.scale };
        let v: Visual = pic.inner.cast()?;
        match p {
            _ if cx.motion.reduced || cx.st.cfg.bar.press == Press::Still => Ok(()),
            _ if cx.st.cfg.bar.press == Press::Grow => {
                let now = Instant::now();
                match p {
                    Poke::Down => live.grew.set(Some(now)),
                    Poke::Up => return Ok(()),
                    // What this click does: it has been shown already.
                    _ if live.grew.take().is_some_and(|t| now - t < Duration::from_millis(900)) => return Ok(()),
                    _ => {}
                }
                play::swell(&v, SWELL, cx.motion.swell())
            }
            Poke::Down => scale(&v, None, 0.8, cx.motion.feedback(), Duration::ZERO),
            Poke::Up => scale(&v, None, 1.0, cx.motion.bounce(), Duration::ZERO),
            Poke::Hop(_) if cx.motion.hop().is_zero() => scale(&v, None, 1.0, cx.motion.bounce(), Duration::ZERO),
            // A smaller hop takes less time.
            Poke::Hop(high) => play::hop_axis(&v, high * up, cx.motion.hop().mul_f32((high / LEAP).sqrt().min(1.0)), edge.vertical()),
            Poke::Dip => play::dip_axis(&v, 7.0 * up, cx.motion.bounce(), edge.vertical()),
        }
    }
    /// The pictures come out one after another, starting at the pointer. `x` is where that is on the page.
    pub fn emerge(&self, cx: &Cx, x: f32, after: Duration) -> Result<()> {
        let edge = cx.edge();
        let down = if edge.far() { 30.0 } else { -30.0 } * cx.scale;
        for l in self.sprites.values().filter(|l| l.sprite.magnify) {
            let Some(p) = &l.pic else { continue };
            let far = (edge.along(l.sprite.r.cx(), l.sprite.r.cy()) - x).abs();
            let after = after + cx.motion.wave(far * 2.2);
            let on = cx.motion.emerge((1.0 - far / 400.0).max(0.0));
            go(&p.inner, edge.along(h!("Offset.Y"), h!("Offset.X")), on.map(|_| down), 0.0, on, after)?;
            scale(&p.inner, on.map(|_| 0.3), 1.0, on, after)?;
        }
        Ok(())
    }
    /// The mark lies on its side while Start is open.
    pub fn turn(&mut self, cx: &Cx, on: bool) -> Result<()> {
        if std::mem::replace(&mut self.turned, on) == on {
            return Ok(());
        }
        match self.sprites.values().find(|l| l.sprite.draw == Drawn::Mark).and_then(|l| l.pic.as_ref()) {
            Some(p) => go(&p.inner, h!("RotationAngleInDegrees"), None, if on { 90.0 } else { 0.0 }, cx.motion.panel(), Duration::ZERO),
            None => Ok(()),
        }
    }

    /// A place gives way under the finger and lights up from there; `None` when it is let go.
    pub fn press(&mut self, cx: &Cx, p: Place, at: Option<(f32, f32)>) -> Result<()> {
        let k = cx.scale;
        // Sidebar spots belong to the separate glass. Never
        // press the last chrome hover or paint into the main settings page.
        if self.nav_spot(p) {
            let time = cx.motion.bloom();
            let Some(((x, y), spot)) = at.zip(self.spot(p)).filter(|_| !time.is_zero()) else { return Ok(()) };
            let Some(nav) = &self.nav else { return Ok(()) };
            let skin = cx.st.skin_for(cx.ctx.monitor);
            let row = settings::nav_light(&skin, spot.r);
            let r = px(row, k);
            let c = skin.sidebar.glow;
            let light = c.alpha((c.a * 3.2).min(0.5));
            let origin = (x * k, y * k);
            let v = play::bloom(cx.gfx, r, self.corner(cx, row, skin.nav_row_radius), origin, light, time)?;
            play::fit_bloom(&v, &nav.pane, r.x)?;
            let host = nav.glass.content.clone();
            host.Children()?.InsertAbove(&v, &nav.hover.visual)?;
            self.gone.push((host, v.cast()?, Instant::now() + time));
            return Ok(());
        }
        let frame = match p {
            Place::Chrome(_) => self.hover.as_ref(),
            Place::Body(_) if self.hover_carry.is_some() => self.hover.as_ref(),
            Place::Body(_) => self.body.as_ref().map(|b| &b.hover),
        };
        if let Some(f) = frame {
            let (by, on) = if at.is_some() { (2.0 * k, cx.motion.feedback()) } else { (0.0, cx.motion.bounce()) };
            f.squeeze(by, on)?;
        }
        let time = cx.motion.bloom();
        let Some(((x, y), (r, q))) = at.zip(self.spot(p).filter(|s| !self.grows(cx, s)).and_then(|s| Some((s.hover_rect(), s.glow?)))).filter(|_| !time.is_zero()) else { return Ok(()) };
        let (r, q) = if matches!(p, Place::Chrome(_)) { self.light(cx, r, q) } else { (r, q) };
        let c = cx.pal().glow;
        let light = c.alpha((c.a * 3.2).min(0.5));
        // Above what is painted, below what moves.
        let (host, above, x, y): (_, Visual, _, _) = match (p, &self.body) {
            (Place::Body(_), Some(b)) => (b.scroller.clone(), b.hover.visual.cast()?, x - b.area.x, y - b.area.y + b.scroll),
            _ => (self.root.clone(), self.chrome.visual.cast()?, x, y),
        };
        let v = play::bloom(cx.gfx, px(r, k), self.corner(cx, r, q), (x * k, y * k), light, time)?;
        host.Children()?.InsertAbove(&v, &above)?;
        self.gone.push((host, v.cast()?, Instant::now() + time));
        Ok(())
    }

    pub fn levels(&self, v: &[f32; 5], time: Duration) {
        if let Some(w) = &self.wave {
            let _ = w.2.set(v, time);
        }
    }
    pub fn has_wave(&self) -> bool {
        self.wave.is_some()
    }
    pub(crate) fn record_angle(&self) -> f32 {
        self.record.as_ref().map_or(self.record_angle, |r| r.3.angle())
    }
    pub fn spin_record(&self, want: SpinWant, motion: Motion) {
        if let Some((_, _, _, rec)) = &self.record {
            let _ = rec.set_spin(want, motion.record(), motion.record_ease());
        }
    }
    pub fn sync_countdown(&self, want: RingWant) {
        if let Some((_, _, _, _, _, ring)) = &self.countdown {
            let _ = ring.set(want);
        }
    }

    /// Where the light behind a place on `r` goes. On an open panel it keeps clear of the edge, as in any list.
    fn light(&self, cx: &Cx, r: Rect, q: f32) -> (Rect, f32) {
        const CLEAR: f32 = 3.0;
        if !self.lies.get() {
            return (r, q);
        }
        // In a narrow column round ends would cut into what stands there.
        let q = if cx.edge().vertical() { q.min(11.0) } else { q };
        let (w, h) = (self.size.w / cx.scale, self.size.h / cx.scale);
        let (x, y) = (r.x.max(CLEAR), r.y.max(CLEAR));
        let at = rect(x, y, (r.right().min(w - CLEAR) - x).max(0.0), (r.bottom().min(h - CLEAR) - y).max(0.0));
        (at, q)
    }
    /// Whether a place answers the pointer by growing. A light plate behind it would only stick out.
    fn grows(&self, cx: &Cx, s: &Spot) -> bool {
        cx.st.cfg.bar.magnify && !cx.motion.reduced && s.pic.as_ref().and_then(|k| self.sprites.get(k)).is_some_and(|l| l.sprite.magnify)
    }

    pub fn nav_glass(&self) -> Option<&Glass> {
        self.nav.as_ref().map(|n| &n.glass)
    }
    pub fn nav_width(&self) -> f32 {
        self.nav.as_ref().map_or(0.0, Navigation::width)
    }
    #[allow(dead_code)] // no longer used since 1.3.0
    pub fn nav_retreat_until(&self) -> Option<Instant> {
        self.nav.as_ref()?.retreat_until.get()
    }
    pub fn preview_colour(&mut self, cx: &Cx, win: isize) -> Result<()> {
        use crate::colour::Channel;
        use crate::state::Slide;
        let (Some(b), Some(hsv)) = (&mut self.body, cx.st.settings_view.own_colour) else { return Ok(()) };
        b.moving.preview_colour(cx, &mut b.out.parts, hsv)?;
        let (values, degrees) = settings::colour_values(hsv);
        for spot in &mut b.out.spots {
            match spot.act {
                Act::Slide(Slide::Colour(Channel::Field)) => {
                    spot.value = hsv.saturation;
                    spot.detail.clone_from(&values);
                }
                Act::Slide(Slide::Colour(Channel::Hue)) => {
                    spot.value = hsv.hue;
                    spot.detail.clone_from(&degrees);
                }
                _ => {}
            }
        }
        crate::uia::preview_colour(win, &b.out.spots, cx.st.draft(Field::ColourCode));
        Ok(())
    }

    pub fn nav_right(&self) -> f32 {
        self.nav.as_ref().map_or(0.0, |n| n.compact)
    }
    pub fn nav_left(&self) -> f32 {
        self.nav_right() - self.nav_width()
    }
    #[allow(dead_code)] // no longer used since 1.3.0
    pub fn nav_pointer_changed(&self, inside: bool) -> bool {
        self.nav.as_ref().is_some_and(|n| n.pointer != inside)
    }
    pub fn thumb_changed(&self, near: bool) -> bool {
        self.body.as_ref().is_some_and(|b| b.wide != near)
    }
    #[allow(dead_code)] // no longer used since 1.3.0
    pub fn nav_pointer(&mut self, cx: &Cx, inside: bool) -> Result<()> {
        if let Some(nav) = &mut self.nav {
            if nav.pointer != inside {
                nav.pointer = inside;
                nav.reveal(cx)?;
            }
        }
        Ok(())
    }
    fn nav_spot(&self, p: Place) -> bool {
        matches!(p, Place::Chrome(i) if self.nav.as_ref().is_some_and(|nav| i < nav.count))
    }
    /// What is at a point of the page. Later spots lie on top of earlier ones.
    pub fn hit(&self, x: f32, y: f32) -> Option<Place> {
        let skip = if let Some(nav) = &self.nav {
            if x < nav.compact {
                return self.out.spots[..nav.count].iter().rposition(|s| s.r.contains(x, y)).map(Place::Chrome);
            }
            nav.count
        } else { 0 };
        if let Some(b) = self.body.as_ref().filter(|b| b.area.contains(x, y)) {
            let now = Instant::now();
            let (bx, by) = (x - b.area.x, y - b.area.y + b.seen_scroll(now));
            return b.out.spots.iter().rposition(|s| {
                let r = b.list.live_spot_rect(s, &b.out.sprites, now);
                // Allow grabbing the protruding half of a handle at an endpoint.
                // Keep the original rectangle for mapping coordinates during capture.
                if let Act::Slide(crate::state::Slide::Colour(channel)) = s.act {
                    let dy = if channel == crate::colour::Channel::Field { 11.0 } else { 0.0 };
                    r.inset(-11.0, -dy).contains(bx, by)
                } else {
                    r.contains(bx, by)
                }
            }).map(Place::Body);
        }
        self.out.spots[skip..].iter().rposition(|s| s.r.contains(x, y)).map(|i| Place::Chrome(skip + i))
    }
    /// Point in scrolled body coordinates plus the body's width, when inside the body viewport.
    pub fn body_point(&self, x: f32, y: f32) -> Option<(f32, f32, f32)> {
        let b = self.body.as_ref().filter(|b| b.area.contains(x, y))?;
        Some((x - b.area.x, y - b.area.y + b.seen_scroll(Instant::now()), b.area.w))
    }
    pub fn spot(&self, p: Place) -> Option<&Spot> {
        match p {
            Place::Chrome(i) => self.out.spots.get(i),
            Place::Body(i) => self.body.as_ref()?.out.spots.get(i),
        }
    }
    #[cfg(test)]
    pub(crate) fn body_hover_rect(&self) -> Option<Rect> {
        self.body.as_ref().and_then(|b| b.hover.at())
    }
    /// Where a spot is on the page, scrolling included.
    pub fn place(&self, p: Place) -> Option<Rect> {
        let spot = self.spot(p)?;
        let r = spot.r;
        Some(match (p, &self.body) {
            (Place::Body(_), Some(b)) => {
                let now = Instant::now();
                b.list.live_spot_rect(spot, &b.out.sprites, now).offset(b.area.x, b.area.y - b.seen_scroll(now))
            }
            _ if self.nav_spot(p) => rect(self.nav_left() + r.x, r.y, self.nav_width() - 2.0 * r.x, r.h),
            _ => r,
        })
    }
    pub fn recents_settled(&self, now: Instant) -> bool {
        self.body.as_ref().is_none_or(|b| b.list.settled(now))
    }
    pub fn next_recents_hit(&self, now: Instant, x: f32, y: f32) -> Option<Instant> {
        let b = self.body.as_ref()?;
        if b.area.contains(x, y) {
            return b.list.next_hit_change(now, y - b.area.y);
        }
        b.list.scroll.ends().into_iter().chain(b.list.rows.iter().filter_map(|r| r.y.ends())).max().filter(|&t| t > now)
    }
    /// Whether something in the scrolled part can be seen.
    pub fn in_view(&self, r: Rect) -> bool {
        self.body.as_ref().is_none_or(|b| r.bottom() > b.area.y + 2.0 && r.y < b.area.bottom() - 2.0)
    }
    /// All places in reading order: what is above the scrolled part, the part itself, the rest.
    pub fn order(&self) -> Vec<Place> {
        let chrome = (0..self.out.spots.len()).filter(|&i| !self.out.spots[i].tip_only()).map(Place::Chrome);
        let Some(b) = &self.body else { return chrome.collect() };
        let (top, bottom): (Vec<_>, Vec<_>) = chrome.partition(|p| self.nav_spot(*p) || matches!(p, Place::Chrome(i) if self.out.spots[*i].r.y < b.area.y));
        top.into_iter().chain((0..b.out.spots.len()).filter(|&i| !b.out.spots[i].tip_only()).map(Place::Body)).chain(bottom).collect()
    }
    /// The place of a field's text on the page and the size of its letters.
    pub fn edit(&self, f: Field) -> Option<(Rect, f32)> {
        let find = |o: &Out| o.edits.iter().find(|e| e.0 == f).map(|e| (e.1, e.2));
        find(&self.out).or_else(|| {
            let b = self.body.as_ref()?;
            find(&b.out).map(|(r, s)| (r.offset(b.area.x, b.area.y - b.scroll), s))
        })
    }
    /// The caret on the page, for input methods.
    pub fn caret(&self) -> Option<Rect> {
        self.out.caret.or_else(|| {
            let b = self.body.as_ref()?;
            b.out.caret.map(|r| r.offset(b.area.x, b.area.y - b.scroll))
        })
    }

    pub fn hover(&mut self, cx: &Cx, p: Option<Place>) -> Result<()> {
        let k = cx.scale;
        let t_in = cx.motion.content_in();
        let t_out = cx.motion.content_out();
        let spring = cx.motion.follow();
        let nav_place = p.filter(|p| self.nav_spot(*p));
        let p = p.filter(|_| nav_place.is_none());
        let chip = p.filter(|p| matches!(p, Place::Body(_))).and_then(|p| self.spot(p)?.pic.clone());
        if let Some(b) = self.body.as_mut() {
            b.raise(cx, chip)?;
        }
        let glow = p.and_then(|p| self.spot(p).filter(|s| !self.grows(cx, s)).and_then(|s| {
            if views::start::result_row(&s.act, s.role).is_some() {
                return None;
            }
            let q = p.hover_radius(&s.act, s.glow)?;
            let hr = s.hover_rect();
            let (r, q) = if matches!(p, Place::Chrome(_)) { self.light(cx, hr, q) } else { (hr, q) };
            Some((p, r, q))
        }));
        let active = nav_place.is_some() || glow.is_some();

        let nav_skin = self.nav.as_ref().map(|_| cx.st.skin_for(cx.ctx.monitor));
        if let (Some(nav), Some(skin)) = (&self.nav, &nav_skin) {
            if let Some(r) = nav_place.and_then(|p| self.spot(p)).map(|s| s.r) {
                let row = settings::nav_light(skin, r);
                nav.hover.follow_row(px(row, k), self.corner(cx, row, skin.nav_row_radius), spring, t_in)?;
            } else if active {
                nav.hover.hide(Duration::ZERO)?;
            } else {
                nav.hover.leave_row(t_in)?;
            }
        }

        let viewport = self.body.as_ref().map(|b| (px(b.area, k), (b.scroll * k).round()));
        let target = match glow {
            Some((Place::Chrome(_), r, q)) => HoverTarget::Chrome { rect: px(r, k), radius: self.corner(cx, r, q) },
            Some((Place::Body(_), r, q)) => match viewport {
                Some((area, scroll)) => HoverTarget::Body { rect: px(r, k), radius: self.corner(cx, r, q), area, scroll },
                None => HoverTarget::None { other_active: nav_place.is_some() },
            },
            None => HoverTarget::None { other_active: nav_place.is_some() },
        };
        let state = HoverState {
            chrome: self.hover.as_ref().and_then(Frame::active_rect),
            body: self.body.as_ref().and_then(|b| b.hover.active_rect()),
            viewport,
            carrying: self.hover_carry.map(|c| c.target),
            spring: spring.is_some(),
        };
        let plan = if nav_place.is_some() {
            HoverPlan { chrome: FrameCmd::HideNow, body: FrameCmd::HideNow, carry: CarryCmd::Clear }
        } else {
            route_hover(state, target)
        };

        match plan.body {
            FrameCmd::Follow { rect: r, radius: q } => {
                if let Some(b) = &self.body {
                    // The wheel moves the list under a pointer that rests. What counts is how far the light is from
                    // the new row on the screen; and it moves just as the list does, so it stays under the pointer.
                    let rolled = viewport.map_or(0.0, |v| v.1) - self.hover_scroll;
                    let with_list = spring.map(|s| Spring::new(s.omega, 1.0));
                    match (state.body.filter(|(old, _)| nearby(old.offset(0.0, rolled), r)), with_list) {
                        _ if rolled == 0.0 => b.hover.follow_row(r, q, spring, t_in)?,
                        (Some(_), k) => b.hover.go(r, q, k, t_in)?,
                        // Out of a heading: it comes up where the pointer is, not where the row still is.
                        (None, Some(k)) => {
                            b.hover.glide_from(r.offset(0.0, -rolled), q, r, q, k)?;
                            fade(&b.hover.visual, Some(0.0), 1.0, t_in, Duration::ZERO)?;
                        }
                        (None, None) => b.hover.follow_row(r, q, None, t_in)?,
                    }
                }
            }
            FrameCmd::GlideFrom { from, from_radius, to, to_radius } => {
                if let (Some(b), Some(sp)) = (&self.body, spring) {
                    b.hover.glide_from(from, from_radius, to, to_radius, sp)?;
                }
            }
            FrameCmd::LeaveRow => {
                if let Some(b) = &self.body {
                    b.hover.leave_row(t_in)?;
                }
            }
            FrameCmd::FadeOut => {
                if let Some(b) = &self.body {
                    b.hover.hide(t_out)?;
                }
            }
            FrameCmd::HideNow => {
                if let Some(b) = &self.body {
                    b.hover.hide(Duration::ZERO)?;
                }
            }
        }

        match plan.chrome {
            FrameCmd::Follow { rect: r, radius: q } => {
                self.ensure_hover(cx)?.follow_row(r, q, spring, t_in)?;
            }
            FrameCmd::GlideFrom { from, from_radius, to, to_radius } => {
                if let Some(sp) = spring {
                    self.ensure_hover(cx)?.glide_from(from, from_radius, to, to_radius, sp)?;
                }
            }
            FrameCmd::LeaveRow => {
                if let Some(f) = &self.hover {
                    f.leave_row(t_in)?;
                }
            }
            FrameCmd::FadeOut => {
                if let Some(f) = &self.hover {
                    f.hide(t_out)?;
                }
            }
            FrameCmd::HideNow => {
                if let Some(f) = &self.hover {
                    f.hide(Duration::ZERO)?;
                }
            }
        }

        match plan.carry {
            CarryCmd::Clear => self.hover_carry = None,
            CarryCmd::Set(target) => {
                if self.hover_carry.as_ref().is_none_or(|c| c.target != target) {
                    let wait = hover_carry_duration(spring, t_in);
                    self.hover_carry = Some(HoverCarry { target, until: Instant::now() + wait });
                }
            }
        }
        self.hover_scroll = viewport.map_or(0.0, |v| v.1);
        Ok(())
    }

    /// The pointer has left this surface altogether: fade out softly and drop any stale destination.
    pub fn unhover(&mut self, cx: &Cx) -> Result<()> {
        self.hover_carry = None;
        let t = cx.motion.content_out();
        if let Some(nav) = &self.nav {
            nav.hover.hide(t)?;
        }
        if let Some(f) = &self.hover {
            f.hide(t)?;
        }
        if let Some(b) = self.body.as_mut() {
            b.raise(cx, None)?;
            b.hover.hide(t)?;
        }
        Ok(())
    }

    /// The frame that shows where the keyboard is.
    pub fn focus(&mut self, cx: &Cx, w: &What, p: Option<Place>) -> Result<()> {
        self.focus_mode(cx, w, p, true)
    }
    pub fn focus_mode(&mut self, cx: &Cx, w: &What, p: Option<Place>, scroll: bool) -> Result<()> {
        if let Some(f) = &self.focus {
            f.hide(Duration::ZERO)?;
        }
        if let Some(f) = self.body.as_ref().and_then(|b| b.focus.as_ref()) {
            f.hide(Duration::ZERO)?;
        }
        let nav_rect = p.filter(|p| self.nav_spot(*p)).and_then(|p| self.spot(p)).map(|s| s.r);
        let nav_skin = nav_rect.map(|_| cx.st.skin_for(cx.ctx.monitor));
        if let Some(nav) = &mut self.nav {
            if let (Some(r), Some(skin)) = (nav_rect, &nav_skin) {
                let row = settings::nav_light(skin, r);
                let q = cx.scale * cx.gfx.shared.corner(row.w, row.h, skin.nav_row_radius);
                return nav.focus.go(px(row, cx.scale), q, cx.motion.feedback(), cx.motion.content_in());
            }
            nav.focus.hide(Duration::ZERO)?;
        }
        let Some((p, r, hr, q)) = p.and_then(|p| self.spot(p).map(|s| (p, s.r, s.hover_rect(), s.glow.unwrap_or(10.0)))) else { return Ok(()) };
        let k = cx.scale;
        let q = self.corner(cx, hr, q);
        let make = |w: f32, h: f32| Frame::new(cx.gfx, (w, h), (2.0 * k).round(), cx.pal().text);
        match p {
            Place::Chrome(_) => {
                if self.focus.is_none() {
                    let f = make(self.size.w, self.size.h)?;
                    self.root.Children()?.InsertAtTop(&f.visual)?;
                    self.focus = Some(f);
                }
                self.focus.as_ref().unwrap().go(px(hr, k), q, None, Duration::ZERO)
            }
            Place::Body(_) => {
                let scrolled = {
                    let Some(b) = &mut self.body else { return Ok(()) };
                    if b.focus.is_none() {
                        let f = make(b.area.w * k, b.total * k)?;
                        b.scroller.Children()?.InsertAtTop(&f.visual)?;
                        b.focus = Some(f);
                    }
                    b.focus.as_ref().unwrap().go(px(hr, k), q, None, Duration::ZERO)?;
                    if scroll {
                        let before = b.scroll;
                        b.show(cx, w, r)?;
                        b.scroll != before
                    } else {
                        false
                    }
                };
                if scrolled {
                    self.finish_hover_carry()?;
                }
                Ok(())
            }
        }
    }

    /// Bring what is selected in the scrolled part into view.
    pub fn reveal(&mut self, cx: &Cx, w: &What) -> Result<()> {
        let scrolled = match self.body.as_mut().and_then(|b| Some((b.out.ring?.0, b))) {
            Some((r, b)) => {
                let before = b.scroll;
                b.show(cx, w, r)?;
                b.scroll != before
            }
            None => false,
        };
        if scrolled {
            self.finish_hover_carry()?;
        }
        Ok(())
    }
    /// How far the list has been scrolled, and going there at once.
    pub fn scrolled(&self) -> f32 {
        self.body.as_ref().map_or(0.0, |b| b.scroll)
    }
    pub fn scroll_to(&mut self, cx: &Cx, w: &What, at: f32) -> Result<()> {
        self.cancel_pin_flight();
        self.cancel_hover_carry()?;
        self.body.as_mut().map_or(Ok(()), |b| b.resume(cx, w, at))
    }
    /// Whether a point of the page is on the track of the scroll mark.
    pub fn on_thumb(&self, x: f32, y: f32) -> bool {
        self.body.as_ref().is_some_and(|b| b.limit() > 0.0 && x >= b.area.right() + 1.0 && x <= b.area.right() + GUTTER + 2.0 && y >= b.area.y && y <= b.area.bottom())
    }
    /// Put the middle of the scroll mark at this height of the page.
    pub fn drag_thumb(&mut self, cx: &Cx, w: &What, y: f32) -> Result<()> {
        self.cancel_pin_flight();
        self.cancel_hover_carry()?;
        match self.body.as_mut() {
            Some(b) => {
                let h = (b.area.h * b.area.h / b.total.max(1.0)).max(24.0);
                let at = ((y - b.area.y - h / 2.0) / (b.area.h - h).max(1.0)).clamp(0.0, 1.0);
                b.go(cx, w, at * b.limit(), None)
            }
            None => Ok(()),
        }
    }
    /// Returns whether there was anything to scroll. The pointer may be anywhere on the page.
    pub fn scroll(&mut self, cx: &Cx, w: &What, by: f32) -> Result<bool> {
        let spring = cx.motion.follow().map(|s| Spring::new(s.omega, 1.0));
        if self.body.as_ref().is_some_and(|b| b.limit() > 0.0) {
            self.cancel_pin_flight();
        }
        let scrolled = match self.body.as_mut().filter(|b| b.limit() > 0.0) {
            Some(b) => {
                let before = b.scroll;
                b.go(cx, w, b.scroll + by, spring)?;
                b.scroll != before
            }
            None => return Ok(false),
        };
        if scrolled {
            self.finish_hover_carry()?;
        }
        Ok(true)
    }

    fn enter_start(&self, cx: &Cx) -> Result<()> {
        let into = cx.motion.content_in();
        for v in [&self.root, &self.above] {
            fade(v, Some(0.0), 1.0, into, Duration::ZERO)?;
            scale(v, None, 1.0, None, Duration::ZERO)?;
        }
        Ok(())
    }
    fn enter(&self, cx: &Cx, glass: &Glass, wait_for_exit: bool) -> Result<()> {
        let (out, into) = (cx.motion.content_out(), cx.motion.content_in());
        if into.is_zero() {
            return Ok(());
        }
        let (ax, ay) = glass.anchor();
        for v in [&self.root, &self.above] {
            fade(v, Some(0.0), 1.0, into, if wait_for_exit { out } else { out.mul_f32(0.5) })?;
            // It opens up together with the glass.
            v.SetCenterPoint(Vector3 { X: self.size.w * ax, Y: self.size.h * ay, Z: 0.0 })?;
            zoom(v, Some(0.95), 1.0, into * 3)?;
        }
        Ok(())
    }
    /// It has been painted anew in another size, and comes from the old one, `was` times as large, with the glass.
    fn resize(&self, glass: &Glass, was: f32, on: Option<Spring>) -> Result<()> {
        let (ax, ay) = glass.anchor();
        for v in [&self.root, &self.above] {
            v.SetCenterPoint(Vector3 { X: self.size.w * ax, Y: self.size.h * ay, Z: 0.0 })?;
            scale(v, Some(was).filter(|_| on.is_some()), 1.0, on, Duration::ZERO)?;
        }
        Ok(())
    }
    fn leave(&self, time: Duration) -> Result<()> {
        if let Some(b) = &self.body {
            b.finish_landing()?;
        }
        if let Some((_, _, _, rec)) = &self.record {
            rec.freeze();
        }
        if let Some((_, _, _, _, _, ring)) = &self.countdown {
            ring.freeze(0.0);
        }
        for l in self.sprites.values() {
            if let Some(bar) = l.pic.as_ref().and_then(|p| p.progress.as_ref()) {
                bar.freeze();
            }
        }
        fade(&self.root, None, 0.0, time, Duration::ZERO)?;
        fade(&self.above, None, 0.0, time, Duration::ZERO)
    }
    fn remove(&self, glass: &Glass) {
        if let Some((_, _, _, rec)) = &self.record {
            rec.freeze();
        }
        if let Some((_, _, _, _, _, ring)) = &self.countdown {
            ring.freeze(0.0);
        }
        for l in self.sprites.values() {
            if let Some(bar) = l.pic.as_ref().and_then(|p| p.progress.as_ref()) {
                bar.freeze();
            }
        }
        let _ = glass.content.Children().and_then(|c| c.Remove(&self.root));
        let _ = glass.above.Children().and_then(|c| c.Remove(&self.above));
    }
    fn tick(&mut self, now: Instant) -> Option<Instant> {
        // Touching the compositor without need would wake this thread again, forever.
        self.gone.retain(|(host, v, t)| {
            if now >= *t {
                let _ = host.Children().and_then(|c| c.Remove(v));
                if let Some(b) = &mut self.body {
                    if b.leaving_pin.as_ref().is_some_and(|(_, holder)| holder == v) {
                        b.leaving_pin = None;
                    }
                    if b.landing.as_ref().is_some_and(|(_, fly)| fly == v) {
                        b.landing = None;
                    }
                }
            }
            now < *t
        });
        self.retired_bodies.retain(|(_, b, t)| {
            if now >= *t {
                let _ = b.clip.Parent().and_then(|p| p.Children()).and_then(|c| c.Remove(&b.clip));
            }
            now < *t
        });
        if self.pin_flight.as_ref().is_some_and(|f| now >= f.until) {
            if let Some(f) = self.pin_flight.take() {
                self.drop_part(&f.clip);
            }
        }
        if self.hover_carry.as_ref().is_some_and(|c| now >= c.until) {
            let _ = self.finish_hover_carry();
        }
        let mut next = self.gone.iter().map(|g| g.2)
            .chain(self.retired_bodies.iter().map(|b| b.2))
            .chain(self.pin_flight.as_ref().map(|f| f.until))
            .chain(self.hover_carry.as_ref().map(|c| c.until))
            .min();
        if let Some(t) = &self.passage {
            if t.progress.settled(now) {
                let _ = self.finish_passage();
            } else {
                next = next.into_iter().chain(t.progress.ends()).min();
            }
        }
        if let Some(s) = &self.sheet {
            next = next.into_iter().chain(s.title.settle(now)).chain(s.tabs.settle(now)).min();
        }
        if let Some(n) = &self.nav {
            if let Some((_, layers)) = &n.scenery {
                next = next.into_iter().chain(layers.iter().filter_map(|l| l.settle(now))).min();
            }
            next = next.into_iter().chain(n.glass.tick(now).ok().flatten()).chain([&n.ink, &n.plate].into_iter().filter_map(|l| l.settle(now))).min();
        }
        let strips = self.body.iter().flat_map(|b| b.strips.values().map(|l| l.settle(now)).chain([b.moving.settle(now)]));
        let icons = self.sprites.values().filter_map(|s| s.pic.as_ref()).flat_map(|p| [p.layer.settle(now), p.badge.as_ref().and_then(|b| b.settle(now))]);
        let record = self.record.as_ref().and_then(|r| r.3.settle(now));
        let whole = self.apart.as_ref().and_then(|a| a.whole.settle(now));
        for t in strips.chain(icons).chain([self.chrome.settle(now), self.moving.settle(now), record, whole]).flatten() {
            next = Some(next.map_or(t, |n| n.min(t)));
        }
        next
    }
}

pub struct Surface {
    pub what: What,
    pub row_tip: bool,
    /// Only set on a released Start card while it is in Overlay::leaving.
    pub melting_pin: Option<String>,
    /// Source centre in overlay pixels, independent of the popup's final bounds.
    pub popup_origin: Option<(f32, f32)>,
    key: views::Key,
    /// The list under the chrome changed since anyone asked: places have new numbers.
    pub swapped: bool,
    pub glass: Glass,
    pub page: Page,
    old: Vec<(views::Key, Page, Instant)>,
    /// Where it is or is heading, in units of the interface.
    pub rect: Rect,
    /// How large what is on it is drawn: islands go by the size of the bar.
    pub zoom: f32,
    /// How much more glass there is: the apps lie on it.
    head: (f32, f32),
    /// The island that lies on it, if any. Its glass has turned into this.
    host: Option<Island>,
    /// It has come out of that glass and lies beside it.
    beside: bool,
    /// How far this glass reaches out to the panel beside it, towards the right or the bottom, or the other way when negative.
    neck: (f32, f32),
    /// The palette currently applied to this surface's glass.
    pal: Palette,
}

impl Surface {
    /// `anchor`: the point that stays while the glass grows.
    /// `head`: extra glass on the top/left, or bottom/right when negative.
    pub fn new(cx: &Cx, style: &GlassStyle, overlay: (f32, f32), what: &What, r: Rect, anchor: (f32, f32), head: f32) -> Result<Surface> {
        let glass = Glass::new(cx.gfx, overlay)?;
        if matches!(what, What::Menu(_)) {
            glass.over()?;
        }
        let pal = cx.st.pal_for(cx.ctx.monitor, what);
        Self::style(&glass, style, what, &pal, Duration::ZERO)?;
        if matches!(what, What::Tip(_)) {
            glass.quiet_rim(0.4)?;
        }
        glass.set_anchor(anchor.0, anchor.1)?;
        let head = cx.edge().xy(0.0, head);
        glass.set_insets((head.0 * cx.base).round(), (head.1 * cx.base).round());
        let zoom = Self::zoom(cx, what);
        let inner = cx.inside(zoom).with_pal(pal);
        let mut s = Surface { head, row_tip: false, popup_origin: None, melting_pin: None, host: None, beside: false, neck: (0.0, 0.0), pal, what: what.clone(), key: views::key(cx.st, what), swapped: false, page: Page::new(&inner, &glass)?, glass, old: vec![], rect: r, zoom };
        if matches!(what, What::Settings(_)) {
            s.page.nav = Some(Navigation::new(cx, style, overlay, &s.page.above)?);
        }
        s.glass.move_to(s.shape(cx, r), None)?;
        s.page.paint(&inner, &s.glass, what, r, false)?;
        Ok(s)
    }
    fn style(glass: &Glass, style: &GlassStyle, what: &What, pal: &Palette, time: Duration) -> Result<()> {
        if what.is_settings_tip() {
            glass.solid_style(style, pal)
        } else {
            glass.style(style, pal, time)
        }
    }
    pub fn release_pin(&mut self, app: &str, motion: Motion) -> Result<()> {
        let r = self.glass.target().rect;
        let root = &self.glass.root;
        self.glass.hide_after(melt_pin(root, root, (r.cx(), r.cy()), motion)?);
        self.melting_pin = Some(app.into());
        Ok(())
    }
    pub fn show_popup(&self, motion: Motion, fallback: (f32, f32)) -> Result<()> {
        if let Some(origin) = self.popup_origin.filter(|_| self.what.is_tip()) {
            // A few words need no leap out of a point.
            return self.glass.pop_in(origin, motion.popover());
        }
        if let Some(origin) = self.popup_origin {
            return self.glass.grow_in(origin, motion.feedback(), motion.popover());
        }
        let time = if self.what == What::Switcher { motion.popover().mul_f32(0.6) } else { motion.popover() };
        self.glass.pop_in(fallback, time)
    }
    pub fn hide_popup(&self, motion: Motion) -> Result<()> {
        if let Some(b) = &self.page.body {
            b.finish_landing()?;
        }
        match self.popup_origin {
            Some(origin) if !self.what.is_tip() => self.glass.shrink_to(origin, motion.feedback(), motion.popover()),
            _ => self.glass.pop_out(motion.popover().mul_f32(0.8)),
        }
    }
    fn zoom(cx: &Cx, what: &What) -> f32 {
        match what {
            What::Island(_) => cx.ctx.zoom,
            What::Settings(_) => settings::fit(cx.st, cx.ctx).2,
            _ => 1.0,
        }
    }
    /// A point of the overlay in units of the page, wherever it is, and a place on the page as one of the overlay.
    pub fn within(&self, x: f32, y: f32) -> (f32, f32) {
        ((x - self.rect.x) / self.zoom, (y - self.rect.y) / self.zoom)
    }
    pub fn outer(&self, r: Rect) -> Rect {
        let z = self.zoom;
        rect(self.rect.x + r.x * z, self.rect.y + r.y * z, r.w * z, r.h * z)
    }
    /// Begin as the glass of the island at `from` and grow to where it is.
    pub fn unfold(&self, cx: &Cx, from: Shape, on: Option<Spring>) -> Result<()> {
        self.glass.show()?;
        if on.is_some() {
            self.glass.move_to(from, None)?;
            self.page.enter(&cx.inside(self.zoom), &self.glass, false)?;
        }
        self.glass.move_to(self.shape(cx, self.rect), on)
    }
    /// The way back: become the glass of the island at `to`.
    pub fn fold(&self, cx: &Cx, to: Rect, on: Option<Spring>) -> Result<()> {
        let island = What::Island(self.host.unwrap_or(Island::Apps));
        self.glass.move_to(Shape { rect: surface_pixels(cx, &island, to), radius: views::radius_on(cx.st, cx.ctx.monitor, &island, to.w.min(to.h), cx.ctx.zoom) * cx.base }, on)
    }
    /// The island takes its glass back at once; only the page is still to be seen, for `time`.
    pub fn part(&mut self, time: Duration) -> Result<()> {
        self.host = None;
        self.glass.hide_after(time);
        self.glass.frame(false)
    }
    /// What it was the glass of is no longer there: it goes the way that goes.
    pub fn vanish(&mut self, time: Duration) -> Result<()> {
        self.host = None;
        self.glass.pop_out(time)
    }
    pub fn fade_page(&self, cx: &Cx) -> Result<()> {
        self.page.leave(cx.motion.content_out())
    }
    /// Physical bounds include both panes and their gap.
    pub fn settings_bounds(&self, scale: f32) -> Rect {
        px(self.full(self.rect), scale)
    }

    /// All of the glass, with what is above or below the page.
    pub fn full(&self, r: Rect) -> Rect {
        rect(r.x - self.head.0.max(0.0), r.y - self.head.1.max(0.0), r.w + self.head.0.abs(), r.h + self.head.1.abs())
    }
    /// From now on this is the glass of an island, which lies on it.
    pub fn host(&mut self, i: Island, beside: bool) {
        (self.host, self.beside) = (Some(i), beside);
    }
    /// Whether it lies beside the island that it has come out of.
    pub fn beside(&self) -> bool {
        self.beside
    }
    /// How far to reach out the next time it moves.
    pub fn reach(&mut self, by: (f32, f32)) {
        self.neck = by;
    }
    /// The island whose glass this is.
    pub fn hosts(&self) -> Option<Island> {
        self.host
    }
    fn shape(&self, cx: &Cx, r: Rect) -> Shape {
        let mut r = self.full(r);
        if self.page.nav.is_some() {
            r.cut_left(settings::inset(r.w / self.zoom, r.h / self.zoom) * self.zoom);
        }
        let radius = views::radius_on(cx.st, cx.ctx.monitor, &self.what, r.w.min(r.h), self.zoom) * cx.base;
        let (x, y) = self.neck;
        Shape { rect: surface_pixels(cx, &self.what, rect(r.x + x.min(0.0), r.y + y.min(0.0), r.w + x.abs(), r.h + y.abs())), radius }
    }
    /// Show `what` at `r`. Paints only when `dirty` touches what is shown.
    pub fn update(&mut self, cx: &Cx, style: &GlassStyle, what: &What, r: Rect, dirty: u32, spring: Option<Spring>) -> Result<()> {
        let key = views::key(cx.st, what);
        let mut change = views::change(&self.key, &key);
        let other = self.what != *what;
        if self.row_tip {
            // Only the words change while the hint follows the pointer.
            change = views::Change::InPlace;
        } else if change == views::Change::InPlace && other && !views::flows(&self.what, what) {
            change = views::Change::Page;
        }
        self.what = what.clone();
        let was = std::mem::replace(&mut self.zoom, Self::zoom(cx, what));
        let pal = cx.st.pal_for(cx.ctx.monitor, what);
        let pal_changed = self.pal != pal;
        let mut inner = cx.inside(self.zoom).with_pal(pal);
        if pal_changed {
            self.pal = pal;
            inner.changing_theme = true;
            let time = if self.glass.visible() { inner.color_time() } else { Duration::ZERO };
            Self::style(&self.glass, style, what, &pal, time)?;
            if change == views::Change::InPlace {
                self.page.recolor(&inner, what)?;
            }
        }
        if let Some(n) = &mut self.page.nav {
            let nav_pal = cx.st.skin_for(cx.ctx.monitor).sidebar;
            if n.pal != nav_pal {
                n.pal = nav_pal;
                let time = if self.glass.visible() { cx.color_time() } else { Duration::ZERO };
                n.glass.style(style, &nav_pal, time)?;
                n.hover.tint(nav_pal.glow, time)?;
                n.focus.tint(nav_pal.text, time)?;
            }
        }
        let inner = &inner;
        let to = surface_pixels(cx, what, r);
        let sized = (to.w, to.h) != (self.page.size.w, self.page.size.h);
        if change == views::Change::Content {
            // The chrome is painted again where it stands; only the list cross-fades.
            self.key = key;
            self.swapped = true;
            self.page.paint(inner, &self.glass, what, r, true)?;
        } else if change == views::Change::Page {
            let was_key = std::mem::replace(&mut self.key, key);
            let out = cx.motion.content_out();
            if *what == What::Start {
                if let Some(pos) = self.old.iter().rposition(|(k, _, _)| *k == self.key) {
                    let (_, mut next, _) = self.old.remove(pos);
                    for parent_and_child in [(&self.glass.content, &next.root), (&self.glass.above, &next.above)] {
                        let kids = parent_and_child.0.Children()?;
                        let _ = kids.Remove(parent_and_child.1);
                        kids.InsertAtTop(parent_and_child.1)?;
                    }
                    next.busy_animated.set(!inner.motion.reduced);
                    next.paint(inner, &self.glass, what, r, false)?;
                    let into = inner.motion.content_in();
                    for v in [&next.root, &next.above] {
                        fade(v, None, 1.0, into, Duration::ZERO)?;
                        scale(v, None, 1.0, inner.motion.panel(), Duration::ZERO)?;
                    }
                    let was = std::mem::replace(&mut self.page, next);
                    was.leave(out)?;
                    self.old.push((was_key, was, Instant::now() + out));
                } else {
                    let mut next = Page::new(inner, &self.glass)?;
                    next.paint(inner, &self.glass, what, r, false)?;
                    next.enter_start(inner)?;
                    let was = std::mem::replace(&mut self.page, next);
                    was.leave(out)?;
                    self.old.push((was_key, was, Instant::now() + out));
                }
            } else {
                let ring = self.page.ring.as_ref().and_then(|f| f.at());
                let mut next = Page::new(inner, &self.glass)?;
                next.record_angle = self.page.record_angle();
                // The selection frame crosses over from the old page.
                if let Some(at) = ring {
                    let k = inner.scale;
                    let f = Frame::new(cx.gfx, (to.w, to.h), (2.0 * k).round(), inner.pal().accent)?;
                    f.go(at, 12.0 * k, None, Duration::ZERO)?;
                    next.root.Children()?.InsertAtTop(&f.visual)?;
                    next.size = to;
                    self.glass.pin(&next.root, next.size.w, next.size.h)?;
                    self.glass.pin(&next.above, next.size.w, next.size.h)?;
                    next.ring = Some(f);
                }
                next.paint(inner, &self.glass, what, r, false)?;
                next.enter(inner, &self.glass, self.page.record.is_some() != next.record.is_some())?;
                let was = std::mem::replace(&mut self.page, next);
                was.leave(out)?;
                self.old.push((was_key, was, Instant::now() + out));
            }
        } else if was != self.zoom {
            self.rect = r;
            self.anew(inner)?;
            self.page.resize(&self.glass, was / self.zoom, spring)?;
        } else if !sized && !other && !pal_changed && dirty == views::topic::MARKS && *what == What::Island(Island::Apps) && !self.page.chrome.stale() {
            self.page.update_marks(inner)?;
        } else if sized || other || pal_changed || dirty & views::topics(what) != 0 {
            if self.row_tip { self.key = key; }
            self.page.grows = spring.filter(|_| !other && self.glass.visible()).map(|_| self.shape(cx, r).rect.h);
            self.page.paint(inner, &self.glass, what, r, false)?;
        }
        self.rect = r;
        self.glass.move_to(self.shape(cx, r), spring)
    }
    /// The same page made from nothing, in place of the one that is there. `cx` is that of the page.
    fn anew(&mut self, cx: &Cx) -> Result<()> {
        for (_, p, _) in self.old.drain(..) {
            p.remove(&self.glass);
        }
        let mut next = Page::new(cx, &self.glass)?;
        next.record_angle = self.page.record_angle();
        if let Some(nav) = self.page.nav.take() {
            nav.hover.hide(Duration::ZERO)?;
            self.page.above.Children()?.Remove(&nav.glass.root)?;
            next.above.Children()?.InsertAtTop(&nav.glass.root)?;
            next.nav = Some(nav);
        }
        next.paint(cx, &self.glass, &self.what, self.rect, false)?;
        if let (Some(b), Some(old)) = (&mut next.body, &self.page.body) {
            b.resume(cx, &self.what, old.scroll)?;
        }
        std::mem::replace(&mut self.page, next).remove(&self.glass);
        Ok(())
    }
    /// Colours or sizes changed: start over, without a transition.
    pub fn redo(&mut self, cx: &Cx, style: &GlassStyle) -> Result<()> {
        let pal = cx.st.pal_for(cx.ctx.monitor, &self.what);
        self.pal = pal;
        let soft = cx.st.gentle && self.glass.visible();
        Self::style(&self.glass, style, &self.what, &pal, if soft { cx.color_time() } else { Duration::ZERO })?;
        if let Some(n) = &mut self.page.nav {
            let nav_pal = cx.st.skin_for(cx.ctx.monitor).sidebar;
            n.pal = nav_pal;
            let time = if soft { cx.color_time() } else { Duration::ZERO };
            n.glass.style(style, &nav_pal, time)?;
            n.hover.tint(nav_pal.glow, time)?;
            n.focus.tint(nav_pal.text, time)?;
        }
        // Preserve the magnification holders across palette changes. Rebuild them
        // when magnification itself changes so the lens can attach again.
        let cx = &cx.inside(self.zoom).with_pal(pal);
        if soft && (cx.changing_theme || !self.page.sprites.values().any(|l| l.sprite.magnify)) {
            self.page.recolor(cx, &self.what)?;
            let what = self.what.clone();
            return self.page.paint(cx, &self.glass, &what, self.rect, false);
        }
        self.anew(cx)
    }
    /// A point of the overlay as a point of the page, if it is on this glass.
    pub fn local(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        let (u, v) = self.within(x, y);
        if self.page.nav.is_some() && u < settings::inset(self.rect.w / self.zoom, self.rect.h / self.zoom) {
            return (u >= self.page.nav_left() && u < self.page.nav_right() && y >= self.rect.y && y < self.rect.bottom()).then_some((u, v));
        }
        self.full(self.rect).contains(x, y).then_some((u, v))
    }
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let glass = &self.glass;
        self.old.retain(|(_, p, t)| {
            if now >= *t {
                p.remove(glass);
            }
            now < *t
        });
        let a = self.glass.tick(now).ok().flatten();
        let mut rest = None;
        if self.page.apart.is_some() || self.page.body.as_ref().is_some_and(|b| b.split.is_some()) {
            rest = self.glass.ends().filter(|t| now < *t);
            if rest.is_none() {
                let _ = self.page.join(&self.glass);
            }
        }
        let b = self.page.tick(now);
        self.old.iter().map(|o| o.2).chain(a).chain(b).chain(rest).min()
    }
}

#[test]
fn recents_row_under_pointer_and_scroll_limit_after_removal() {
    let t0 = Instant::now();
    let m = Motion::default();
    let spring = m.aside().map(|s| Spring::new(s.omega, 1.0));
    let mut list = AnimatedList::new(200.0, 600.0);
    let targets = |n: usize| -> Vec<(String, f32, f32)> {
        (0..n).map(|i| (format!("search:k{i}"), i as f32 * 50.0 + 1.5, 47.0)).collect()
    };
    list.sync(&targets(12), None, t0);
    assert_eq!(list.limit(), 400.0);

    // Middle removal: row 2 glides up into row 1's spot and comes under stationary pointer at y=75.
    assert_eq!(list.row_index_at(75.0, t0), Some(1));
    let mut next: Vec<_> = (0..12).filter(|&i| i != 1).enumerate().map(|(pos, orig)| (format!("search:k{orig}"), pos as f32 * 50.0 + 1.5, 47.0)).collect();
    list.resize(200.0, 550.0, spring, t0);
    list.sync(&next, spring, t0);
    assert_eq!(list.limit(), 350.0);
    // At t=0 row 2 has not reached y=75 yet; once it crosses, row 1 (former k2) is under the pointer.
    assert_eq!(list.row_index_at(75.0, t0), None);
    let cross = list.next_hit_change(t0, 75.0).expect("row crosses under pointer");
    assert_eq!(list.row_index_at(75.0, cross), Some(1));
    let settled = t0 + Duration::from_secs(2);
    assert_eq!(list.row_index_at(75.0, settled), Some(1));

    // Removing the bottom row while scrolled to the bottom clamps scroll smoothly and brings previous row under bottom pointer.
    let mut bottom = AnimatedList::new(200.0, 500.0); // 10 rows, limit = 300
    bottom.sync(&targets(10), None, t0);
    bottom.scroll_to(300.0, None, t0);
    assert_eq!(bottom.row_index_at(175.0, t0), Some(9));
    let nine: Vec<_> = (0..9).map(|i| (format!("search:k{i}"), i as f32 * 50.0 + 1.5, 47.0)).collect();
    let new_limit = bottom.resize(200.0, 450.0, spring, t0);
    assert_eq!(new_limit, 250.0);
    bottom.sync(&nine, spring, t0);
    // Still at ~300 at t0 (no jump), glides smoothly to 250 and brings row 8 under y=175.
    assert!((bottom.scroll.value(t0) - 300.0).abs() < 1e-2);
    assert!(bottom.scroll.value(t0 + Duration::from_millis(80)) < 300.0 && bottom.scroll.value(t0 + Duration::from_millis(80)) > 250.0);
    assert_eq!(bottom.row_index_at(175.0, settled), Some(8));
    assert_eq!(bottom.scroll.value(settled), 250.0);

    // Unscrollable bottom removal: pointer below shortened list sees None.
    let mut short = AnimatedList::new(300.0, 300.0);
    short.sync(&targets(3), None, t0);
    assert_eq!(short.row_index_at(125.0, t0), Some(2));
    short.sync(&targets(2), spring, t0);
    assert_eq!(short.row_index_at(125.0, settled), None);
    let _ = &mut next;
}

#[test]
fn recents_scroll_to_selection_and_rapid_removals_stay_smooth() {
    let t0 = Instant::now();
    let m = Motion::default();
    let spring = m.aside().map(|s| Spring::new(s.omega, 1.0));
    let mut list = AnimatedList::new(300.0, 1500.0); // 30 rows
    let rows: Vec<_> = (0..30).map(|i| (format!("search:k{i}"), i as f32 * 50.0 + 1.5, 47.0)).collect();
    list.sync(&rows, None, t0);

    // Selection wraps to row 29 (bottom): reveal brings bottom into view clearing 24px edge.
    let row29 = rect(0.0, 29.0 * 50.0 + 1.5, 500.0, 47.0);
    let to_bottom = reveal_scroll_target(row29, 300.0, list.limit(), 0.0);
    assert_eq!(to_bottom, 1200.0);
    let row15 = rect(0.0, 15.0 * 50.0 + 1.5, 500.0, 47.0);
    let up_to_15 = reveal_scroll_target(row15, 300.0, list.limit(), 1200.0);
    assert_eq!(up_to_15, 751.5 - 24.0);
    let back_to_row1 = reveal_scroll_target(rect(0.0, 51.5, 500.0, 47.0), 300.0, list.limit(), up_to_15);
    assert_eq!(back_to_row1, 0.0);

    // Rapid removals mid-flight preserve live position & hit-test against moving rows.
    let mut rapid: Vec<usize> = (0..10).collect();
    list = AnimatedList::new(300.0, 500.0);
    let map_ids = |ids: &[usize]| -> Vec<(String, f32, f32)> {
        ids.iter().enumerate().map(|(pos, id)| (format!("search:k{id}"), pos as f32 * 50.0 + 1.5, 47.0)).collect()
    };
    list.sync(&map_ids(&rapid), None, t0);
    rapid.remove(0);
    list.sync(&map_ids(&rapid), spring, t0);

    let t1 = t0 + Duration::from_millis(45);
    let pos_k3_before = list.row_y("search:k3", t1).unwrap();
    // Clicks hit where the row visually is right now, not the shifted target index.
    let hit_idx = list.row_index_at(pos_k3_before + 10.0, t1).unwrap();
    assert_eq!(rapid[hit_idx], 3);
    rapid.remove(0);
    list.sync(&map_ids(&rapid), spring, t1);
    let pos_k3_after = list.row_y("search:k3", t1).unwrap();
    assert!((pos_k3_before - pos_k3_after).abs() < 1e-3);

    let t2 = t1 + Duration::from_millis(45);
    let pos_k3_t2 = list.row_y("search:k3", t2).unwrap();
    assert!(pos_k3_t2 < pos_k3_after);
    rapid.remove(0);
    list.sync(&map_ids(&rapid), spring, t2);
    assert!((pos_k3_t2 - list.row_y("search:k3", t2).unwrap()).abs() < 1e-3);

    let settled = t2 + Duration::from_secs(2);
    assert_eq!(list.row_y("search:k3", settled), Some(1.5));

    // Reduced motion jumps immediately.
    let mut inst = AnimatedList::new(200.0, 500.0);
    inst.sync(&map_ids(&[0, 1, 2, 3, 4]), None, t0);
    inst.resize(200.0, 450.0, Motion { reduced: true, ..m }.aside(), t0);
    inst.sync(&map_ids(&[1, 2, 3, 4]), Motion { reduced: true, ..m }.aside(), t0);
    assert!(inst.settled(t0));
    assert_eq!(inst.row_y("search:k2", t0), Some(51.5));
}
