//! A piece of glass together with what is in it. Painting happens only here; everything that
//! moves is handed to the compositor.
use crate::moving::{Apart, Edges, Moving, Next};
use crate::state::{Act, Field, Pill, State, What};
use crate::ui::{draw_sprite, Ctx, Drawn, Out, Spot, Sprite, Ui};
use crate::views::{self, settings};
use smooth_compose::glass::{fade, go, put, scale, zoom};
use smooth_compose::parts::{glide, soft_edges, Caret, CountdownRing, Frame, Lens, Mark, Marquee, Record, RingWant, SpinWant, Wave};
use smooth_compose::play;
use smooth_compose::{Gfx, Glass, GlassStyle, Layer, Shape};
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Edge, Island, Press};
use smooth_core::{rect, Rect};
use smooth_motion::{Motion, Spring};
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
/// How much an icon grows right under the pointer.
const GROWTH: f32 = 1.4;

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
    fn hover_radius(self, act: &Act, glow: Option<f32>) -> Option<f32> {
        match (self, act) {
            (Place::Body(_), Act::Paste(_) | Act::PasteEmoji(_) | Act::Memo(crate::notes::Action::Row(_))) => None,
            _ => glow,
        }
    }
}

fn result_labels(out: &Out) -> impl Iterator<Item = &str> {
    out.spots.iter().filter(|s| views::start::result_row(&s.act, s.role).is_some()).map(|s| s.label.as_str())
}

fn nearby_clip(old: Rect, next: Rect) -> bool {
    (old.cx() - next.cx()).abs() <= next.w * 2.5 && (old.cy() - next.cy()).abs() <= next.h * 2.5
}

#[test]
fn pointed_clip_has_only_selection_but_its_icons_keep_hover() {
    let entry = Place::Body(0);
    for act in [Act::Paste(1), Act::PasteEmoji(0)] {
        assert_eq!(entry.hover_radius(&act, Some(12.0)), None);
    }
    for act in [Act::StashPin(1), Act::StashDelete(1)] {
        assert_eq!(Place::Body(1).hover_radius(&act, Some(8.0)), Some(8.0));
    }
    assert_eq!(Place::Chrome(0).hover_radius(&Act::Paste(1), Some(8.0)), Some(8.0));
}

#[test]
fn clip_selection_glides_a_wheel_step_but_skips_long_jumps() {
    let row = rect(0.0, 0.0, 420.0, 53.0);
    assert!(nearby_clip(row, row.offset(0.0, 112.0)));
    assert!(!nearby_clip(row, row.offset(0.0, 336.0)));
    let emoji = rect(0.0, 0.0, 54.0, 48.0);
    assert!(nearby_clip(emoji, emoji.offset(60.0, 52.0)));
    assert!(!nearby_clip(emoji, emoji.offset(540.0, 0.0)));
}

/// The scrolled part. It is painted in strips, and only the ones near the view exist.
struct Body {
    clip: ContainerVisual,
    scroller: ContainerVisual,
    strips: BTreeMap<i32, Layer>,
    hover: Frame,
    ring: Option<Frame>,
    focus: Option<Frame>,
    caret: Option<Caret>,
    thumb: Mark,
    area: Rect,
    total: f32,
    scroll: f32,
    out: Out,
    chips: HashMap<String, Chip>,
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
        Ok(Body { clip, scroller, strips: BTreeMap::new(), hover, ring: None, focus: None, caret: None, thumb, area, total, scroll: 0.0, out: Out::default(), chips: HashMap::new(), pal: cx.pal(), moving: Moving::default(), turned: false, held: None, raised: None, wide: false, gone: vec![] })
    }
    fn paint(&mut self, cx: &Cx, w: &What, again: bool) -> Result<()> {
        let k = cx.scale;
        if *w == What::Notes { cx.st.pad.scroll.set(self.scroll); }
        let last = ((self.total / TILE).ceil() as i32 - 1).max(0);
        let from = (((self.scroll - TILE * 0.5) / TILE).floor() as i32).clamp(0, last);
        let to = (((self.scroll + self.area.h + TILE * 0.5) / TILE).floor() as i32).clamp(0, last);
        let kids = self.scroller.Children()?;
        let time = if again && (std::mem::take(&mut self.turned) || cx.st.gentle) { cx.color_time() } else { Duration::ZERO };
        self.strips.retain(|i, l| {
            let keep = (from - !again as i32..=to + !again as i32).contains(i);
            if !keep {
                let _ = kids.Remove(&l.visual);
            }
            keep
        });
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
            l.turn(self.area.w, h, k, time, |p| {
                p.inner(rect(0.0, -y, self.area.w, self.total), |p| {
                    let mut ui = Ui::with_pal(p, cx.st, cx.ctx, cx.pal());
                    views::body(&mut ui, w);
                    *out = ui.out;
                })
            })?;
            if fresh {
                let top = (y * k).round();
                l.visual.SetOffset(Vector3 { X: 0.0, Y: top, Z: 0.0 })?;
                if self.limit() > 0.0 {
                    soft_edges(cx.gfx, l, &self.scroller.cast()?, top, self.area.h * k, self.total * k, 26.0 * k)?;
                }
                kids.InsertAtBottom(&l.visual)?;
            }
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
                if matches!(w, What::Clips | What::Notes) {
                    // Match the wheel spring so the plate and the scrolling list move together.
                    let spring = cx.motion.follow().filter(|_| f.at().is_some_and(|old| nearby_clip(old, r)))
                        .map(|s| Spring::new(s.omega, 1.0));
                    f.follow_row(r, radius, spring, Duration::ZERO)?;
                } else {
                    f.go(r, radius, cx.motion.follow(), Duration::ZERO)?;
                }
            }
            None => {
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
        let edges = Edges { scroller: &self.scroller, view: self.area.h * k, total: self.total * k, soft: 26.0 * k };
        self.moving.sync(cx, &self.scroller, Next::Below(&self.hover.visual.cast()?), &self.out.parts, Some(edges), None, &mut self.gone)?;
        self.chips(cx)
    }
    /// Match the moving sprites in the scrolled body (settings islands, Start tiles) with the ones the view declared.
    fn chips(&mut self, cx: &Cx) -> Result<()> {
        if self.out.sprites.is_empty() && self.chips.is_empty() {
            return Ok(());
        }
        let k = cx.scale;
        let kids = self.scroller.Children()?;
        let first = self.chips.is_empty();
        let land = cx.st.pin_land.take();
        let mut old = std::mem::take(&mut self.chips);
        for s in &self.out.sprites {
            if !matches!(&s.draw, Drawn::Chip(..) | Drawn::PinTile { .. } | Drawn::FolderTile { .. }) {
                continue;
            }
            let r = px(s.r, k);
            let was = old.remove(&s.key);
            let fresh = was.is_none();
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
                    let q = rect(0.0, 0.0, s.r.w, s.r.h).inset(4.0, 3.0);
                    let back_r = rect(q.cx() - 24.0, q.y + 8.0, 48.0, 48.0);
                    let pic_r = rect(q.cx() - 20.0, q.y + 12.0, 40.0, 40.0);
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
                                    rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0),
                                    Ui::style(12.0, 400, pal.text, smooth_compose::Align::Center),
                                );
                            }
                        })?;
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
                    if fresh || was_preview != now_preview || size_changed {
                        let spring = if fresh {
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
                            let (ix, iy, is) = if now_preview {
                                ((pic_r.x - 9.5) * k, (pic_r.y - 9.5) * k, 17.0 / 40.0)
                            } else {
                                (pic_r.x * k, pic_r.y * k, 1.0)
                            };
                            glide(&ico.visual, ix, iy, spring)?;
                            scale(&ico.visual, fresh.then_some(is), is, spring, Duration::ZERO)?;
                        }
                    }
                    if (!c.soft || prev_px.y != r.y) && self.limit() > 0.0 {
                        soft_edges(cx.gfx, &c.plain, &self.scroller.cast()?, r.y, self.area.h * k, self.total * k, 26.0 * k)?;
                        if let Some(back) = &c.back {
                            soft_edges(cx.gfx, back, &self.scroller.cast()?, r.y + back_r.y * k, self.area.h * k, self.total * k, 26.0 * k)?;
                        }
                        if let Some(ico) = &c.icon {
                            soft_edges(cx.gfx, ico, &self.scroller.cast()?, r.y + pic_r.y * k, self.area.h * k, self.total * k, 26.0 * k)?;
                        }
                        c.soft = true;
                    }
                }
                _ => {
                    let stale = c.plain.stale() || (is_chip && c.lit.stale());
                    if fresh || self.pal != pal || c.sprite.draw != s.draw || size_changed || stale {
                        match &s.draw {
                            Drawn::Chip(glyph, name, _) => {
                                for (l, held) in [(&c.plain, false), (&c.lit, true)] {
                                    l.paint(s.r.w, s.r.h, k, |p| {
                                        let a = p.area();
                                        draw_sprite(p, &pal, &Drawn::Chip(*glyph, name.clone(), held), a)
                                    })?;
                                }
                            }
                            _ => {
                                c.plain.paint(s.r.w, s.r.h, k, |p| {
                                    let a = p.area();
                                    draw_sprite(p, &pal, &s.draw, a)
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
                Drawn::FolderTile { name, .. } => land.as_ref().filter(|l| l.folder == *name),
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
                    match &self.caret {
                        Some(ct) => kids.InsertBelow(&fly.visual, &ct.visual)?,
                        None => kids.InsertAtTop(&fly.visual)?,
                    }
                    let q = s.r.inset(4.0, 3.0);
                    let back = rect(q.cx() - 24.0, q.y + 8.0, 48.0, 48.0);
                    let (end_x, end_y, end_scale) = if l.slot < 4 {
                        let mr = rect(
                            back.x + 6.0 + (l.slot % 2) as f32 * 19.0,
                            back.y + 6.0 + (l.slot / 2) as f32 * 19.0,
                            17.0,
                            17.0,
                        );
                        ((mr.cx() - 20.0) * k, (mr.cy() - 20.0) * k, 17.0 / 40.0)
                    } else {
                        ((back.cx() - 20.0) * k, (back.cy() - 20.0) * k, 0.25)
                    };
                    let (start_x, start_y) = ((l.from.0 - 20.0) * k, (l.from.1 - 20.0) * k);
                    let sp = cx.motion.follow();
                    go(&fly.visual, h!("Offset.X"), Some(start_x), end_x, sp, Duration::ZERO)?;
                    go(&fly.visual, h!("Offset.Y"), Some(start_y), end_y, sp, Duration::ZERO)?;
                    scale(&fly.visual, Some(1.0), end_scale, sp, Duration::ZERO)?;
                    if l.slot >= 4 {
                        fade(&fly.visual, Some(1.0), 0.0, cx.motion.popover(), Duration::ZERO)?;
                    }
                    let dur = sp.map_or(Duration::ZERO, |sp| Duration::from_secs_f32(sp.settle(0.01).min(0.45)));
                    self.gone.push((self.scroller.clone(), fly.visual.cast()?, Instant::now() + dur));
                }
            }
            if self.held.as_deref() != Some(&s.key) {
                let on = if is_chip { cx.motion.follow() } else { cx.motion.aside() };
                glide(&c.holder, r.x, r.y, on.filter(|_| !fresh))?;
            }
            if fresh && !first {
                if seamless_folder {
                    fade(&c.holder, Some(1.0), 1.0, Duration::ZERO, Duration::ZERO)?;
                    scale(&c.inner, Some(1.0), 1.0, None, Duration::ZERO)?;
                } else if landing.is_some_and(|l| l.from_app.is_some()) {
                    fade(&c.holder, Some(1.0), 1.0, Duration::ZERO, Duration::ZERO)?;
                    scale(&c.inner, Some(0.86), 1.0, cx.motion.follow(), Duration::ZERO)?;
                } else {
                    fade(&c.holder, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                    scale(&c.inner, Some(0.35), 1.0, cx.motion.bounce(), Duration::ZERO)?;
                }
            }
            c.sprite = s.clone();
            self.chips.insert(s.key.clone(), c);
        }
        self.pal = cx.pal();
        let out = cx.motion.popover();
        // One tile taken off Start shrinks into its own place while the others close up.
        let alone = old.len() == 1;
        for c in old.into_values() {
            let unpinned = matches!(&c.sprite.draw, Drawn::PinTile { lifted: false, .. } | Drawn::FolderTile { lifted: false, .. });
            if alone && unpinned && !cx.motion.reduced {
                let (wait, time) = (cx.motion.content_in(), cx.motion.content_in());
                c.inner.SetCenterPoint(Vector3 { X: c.sprite.r.w * k / 2.0, Y: 35.0 * k, Z: 0.0 })?;
                scale(&c.inner, None, 0.1, cx.motion.swell(), Duration::ZERO)?;
                fade(&c.holder, None, 0.0, time, wait)?;
                self.gone.push((self.scroller.clone(), c.holder.cast()?, Instant::now() + wait + time));
                continue;
            }
            zoom(&c.inner, None, 0.4, out)?;
            fade(&c.holder, None, 0.0, out, Duration::ZERO)?;
            self.gone.push((self.scroller.clone(), c.holder.cast()?, Instant::now() + out));
        }
        Ok(())
    }
    /// The page became longer or shorter: take what moves over from the list before, so it does not start anew,
    /// and what is painted, to go from the one to the other.
    fn adopt(&mut self, cx: &Cx, old: &mut Body) -> Result<()> {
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
        Ok(())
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
        // Clear of the edges, where everything fades. At the top the heading above it comes along.
        const EDGE: f32 = 24.0;
        if r.y < 60.0 {
            self.go(cx, w, 0.0, spring)
        } else if r.y - EDGE < self.scroll {
            self.go(cx, w, r.y - EDGE, spring)
        } else if r.bottom() + EDGE > self.scroll + self.area.h {
            self.go(cx, w, r.bottom() + EDGE - self.area.h, spring)
        } else {
            Ok(())
        }
    }
    fn limit(&self) -> f32 {
        (self.total - self.area.h).max(0.0)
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
    fn go(&mut self, cx: &Cx, w: &What, to: f32, spring: Option<Spring>) -> Result<()> {
        let to = to.clamp(0.0, self.limit());
        if to == self.scroll {
            return Ok(());
        }
        self.scroll = to;
        self.paint(cx, w, false)?;
        glide(&self.scroller, 0.0, -(to * cx.scale).round(), spring)?;
        self.mark(cx.scale, spring)
    }
    /// Begin where the page before this one had got to.
    fn resume(&mut self, cx: &Cx, w: &What, at: f32) -> Result<()> {
        self.scroll = at.clamp(0.0, self.limit());
        self.paint(cx, w, false)?;
        glide(&self.scroller, 0.0, -(self.scroll * cx.scale).round(), None)?;
        self.mark(cx.scale, None)
    }
}

/// A sprite on screen. A picture has two parts: the outer one glides to its place and grows under
/// the pointer, the picture inside gives way and hops.
struct Live {
    sprite: Sprite,
    pic: Option<(ContainerVisual, Layer)>,
    dot: Option<Frame>,
    /// When it was pressed and grew.
    grew: Cell<Option<Instant>>,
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

/// One glass, with fixed icons and a separate label layer tied to its actual width.
struct Navigation {
    pane: CompositionRoundedRectangleGeometry,
    glass: Glass,
    wash: Layer,
    plate: Layer,
    selected: Option<Rect>,
    ink: Layer,
    labels: Layer,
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
        // Grow left from the rail. The two panes never share a backdrop.
        glass.set_anchor(1.0, 0.0)?;
        glass.style(style, &cx.pal(), Duration::ZERO)?;
        glass.show()?;
        parent.Children()?.InsertAtTop(&glass.root)?;
        let wash = cx.gfx.layer()?;
        let plate = cx.gfx.layer()?;
        let ink = cx.gfx.layer()?;
        let labels = cx.gfx.layer()?;
        let mut hover = Frame::new(cx.gfx, overlay, 0.0, cx.pal().glow)?;
        let mut focus = Frame::new(cx.gfx, overlay, (2.0 * cx.scale).round(), cx.pal().text)?;
        let clip = glass.content.Parent()?.Clip()?.cast::<CompositionGeometricClip>()?;
        let pane = clip.Geometry()?.cast::<CompositionRoundedRectangleGeometry>()?;
        hover.fit_width(&pane)?;
        focus.fit_width(&pane)?;
        // Use the moving clip itself, so reversing mid-spring never exposes half a label.
        let opacity = cx.gfx.compositor.CreateExpressionAnimationWithExpression(
            h!("Clamp(1 - (this.Target.Size.X - pane.Size.X) / Max(1, this.Target.Size.X * margin), 0, 1)")
        )?;
        opacity.SetReferenceParameter(h!("pane"), &pane)?;
        opacity.SetScalarParameter(h!("margin"), (settings::LABEL_MARGIN - 3.0) / settings::EXPANDED)?;
        labels.visual.StartAnimation(h!("Opacity"), &opacity)?;
        let kids = glass.content.Children()?;
        kids.InsertAtTop(&wash.visual)?;
        kids.InsertAtTop(&plate.visual)?;
        kids.InsertAtTop(&ink.visual)?;
        kids.InsertAtTop(&labels.visual)?;
        kids.InsertAtTop(&hover.visual)?;
        kids.InsertAtTop(&focus.visual)?;
        Ok(Self { pane, glass, wash, plate, selected: None, ink, labels, hover, focus, count: 0, compact: 0.0, scale: cx.scale, pointer: false, keyboard: false, retreat_until: Cell::new(None) })
    }
    fn width(&self) -> f32 {
        if self.pointer || self.keyboard { settings::EXPANDED } else { self.compact }
    }
    fn reveal(&self, cx: &Cx) -> Result<()> {
        let mut to = self.glass.target();
        to.rect.w = (self.width() * cx.scale).round();
        to.rect.x = (settings::EXPANDED * cx.scale).round() - to.rect.w;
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
        self.compact = settings::nav_width(w);
        let target = Shape {
            rect: px(rect(settings::EXPANDED - self.width(), 0.0, self.width(), h), cx.scale),
            radius: settings::nav_radius(cx.st, cx.ctx.monitor) * cx.scale,
        };
        let was = self.glass.target();
        if old_width != self.compact || old_scale != cx.scale || was.rect.h != target.rect.h || was.radius != target.radius {
            let x = (self.compact * cx.scale).round() - (settings::EXPANDED * cx.scale).round();
            self.glass.root.SetOffset(Vector3 { X: x, Y: 0.0, Z: 0.0 })?;
            self.glass.move_to(target, None)?;
            self.retreat_until.set(None);
        }
        self.wash.turn(settings::EXPANDED, h, cx.scale, time, |brush| {
            settings::nav_wash(&Ui::new(brush, cx.st, cx.ctx), 0.0);
        })?;
        let mut spots = vec![];
        let mut selected = None;
        self.ink.turn(settings::EXPANDED, h, cx.scale, time, |brush| {
            let mut ui = Ui::new(brush, cx.st, cx.ctx);
            settings::sidebar(&mut ui, w, p, false);
            spots = ui.out.spots;
            selected = ui.out.ring.map(|v| v.0);
        })?;
        self.labels.turn(settings::EXPANDED, h, cx.scale, time, |brush| {
            settings::nav_labels(&Ui::new(brush, cx.st, cx.ctx), w, &spots, 1.0);
        })?;
        let next = selected.map(|r| px(r, cx.scale));
        if let (Some(r), Some(to)) = (selected, next) {
            self.plate.turn(r.w, r.h, cx.scale, time, |brush| {
                let area = brush.area();
                settings::nav_plate(&Ui::new(brush, cx.st, cx.ctx), area);
            })?;
            if self.selected != next {
                let spring = self.selected.and(cx.motion.follow());
                glide(&self.plate.visual, to.x, to.y, spring)?;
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

/// One content of the glass. Another panel is a new page fading in; another list under the
/// same chrome keeps this page and cross-fades only the list.
pub struct Page {
    root: ContainerVisual,
    above: ContainerVisual,
    chrome: Layer,
    nav: Option<Navigation>,
    search_query: String,
    size: Rect,
    body: Option<Body>,
    hover: Option<Frame>,
    ring: Option<Frame>,
    focus: Option<Frame>,
    caret: Option<Caret>,
    wave: Option<(Rect, Color, Wave)>,
    record: Option<(Rect, crate::ui::RecordArt, Palette, Record)>,
    record_angle: f32,
    countdown: Option<(Rect, f32, f32, Color, Color, CountdownRing)>,
    marquee: Option<(Rect, String, Marquee)>,
    sprites: HashMap<String, Live>,
    /// In what colours they are, and how large.
    pal: Palette,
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
    /// Follows the pointer, so it is not told where to be.
    pub held: Option<String>,
    pub out: Out,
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
            nav: None,
            search_query: String::new(),
            size: Rect::default(),
            body: None,
            hover: None,
            ring: None,
            focus: None,
            caret: None,
            wave: None,
            record: None,
            record_angle: 0.0,
            countdown: None,
            marquee: None,
            sprites: HashMap::new(),
            pal: cx.pal(),
            island: false,
            lies: Cell::new(false),
            moving: Moving::default(),
            gone: vec![],
            turned: false,
            stack: vec![],
            grows: None,
            apart: None,
            held: None,
            out: Out::default(),
        })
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
        fade(&old.clip, None, 0.0, out, Duration::ZERO)?;
        self.gone.push((self.root.clone(), old.clip.cast()?, Instant::now() + out));
        Ok(())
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
                glass.set_insets(-(settings::inset(own(at.w)) * k).round() * 0.5, 0.0);
            }
            self.size = p;
            for v in [&self.root, &self.above] {
                match &self.apart {
                    Some(a) => glass.pin_top(v, p.w, p.h, a.full)?,
                    None => glass.pin(v, p.w, p.h)?,
                }
            }
            // These are as large as the page.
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
            views::draw(&mut ui, w);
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
        if let (Some(nav), What::Settings(p)) = (&mut self.nav, w) {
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
                if swap || self.body.as_ref().is_none_or(|b| b.area != area || b.total != total) {
                    let was = self.body.take();
                    let mut b = Body::new(cx, &self.root, area, total)?;
                    if let Some(a) = self.apart.as_ref().filter(|a| px(area, k).y >= a.seam) {
                        glass.hang(&b.clip, px(area, k).y, a.seam)?;
                    }
                    // The point the list opens from, and how large it is at first.
                    let mut opening = None;
                    if swap {
                        b.scroll = 0.0;
                        let into = cx.motion.content_in();
                        if matches!(w, What::Start | What::Widget(Island::Sound)) && !into.is_zero() {
                            // A folder, the letters or the outputs open up from where they were clicked, and go back in there.
                            let ((x, y), deeper) = cx.st.opens.take().unwrap_or(((area.cx(), area.cy()), true));
                            let from = Vector3 { X: ((x - area.x) * k).clamp(0.0, area.w * k), Y: ((y - area.y) * k).clamp(0.0, area.h * k), Z: 0.0 };
                            let (small, large) = (0.84, 1.06);
                            fade(&b.clip, Some(0.0), 1.0, into * 2, Duration::ZERO)?;
                            opening = Some((from, if deeper { small } else { large }));
                            if let Some(old) = was {
                                let out = cx.motion.popover();
                                old.scroller.SetCenterPoint(Vector3 { Y: from.Y + (old.scroll * k).round(), ..from })?;
                                zoom(&old.scroller, None, if deeper { large } else { small }, out)?;
                                fade(&old.clip, None, 0.0, out, Duration::ZERO)?;
                                self.gone.push((self.root.clone(), old.clip.cast()?, Instant::now() + out));
                            }
                        } else {
                            fade(&b.clip, Some(0.0), 1.0, into, Duration::ZERO)?;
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
                        self.drop_part(&old.clip);
                        b.scroll = at.clamp(0.0, b.limit());
                        glide(&b.scroller, 0.0, -(b.scroll * k).round(), None)?;
                    } else if cx.st.gentle {
                        // What lay there goes at the same pace.
                        fade(&b.clip, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                    }
                    if let Some(y) = if *w == What::Notes { Some(cx.st.pad.scroll.get()) } else { cx.st.jump.take() } {
                        b.scroll = y.min(b.limit()).max(0.0);
                        glide(&b.scroller, 0.0, -(b.scroll * k).round(), None)?;
                    }
                    if let Some((from, size)) = opening {
                        // Only what is in the view grows, so that nothing gets over its edges.
                        b.scroller.SetCenterPoint(Vector3 { Y: from.Y + (b.scroll * k).round(), ..from })?;
                        scale(&b.scroller, Some(size), 1.0, cx.motion.panel(), Duration::ZERO)?;
                    }
                    // It must be in its place before it is seen for the first time.
                    b.mark(k, None)?;
                    self.body = Some(b);
                }
                let b = self.body.as_mut().unwrap();
                if *w == What::Notes && b.scroll != cx.st.pad.scroll.get() {
                    b.go(cx, w, cx.st.pad.scroll.get(), cx.motion.follow())?;
                }
                b.paint(cx, w, true)?;
                self.gone.append(&mut b.gone);
            }
            None => {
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
            // Places have new numbers: no frame may stay on the place it had.
            self.hover(cx, None)?;
            self.focus(cx, w, None)?;
        }
        Ok(())
    }

    /// Everything has arrived: the two parts are one page again.
    fn join(&mut self, glass: &Glass) -> Result<()> {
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
                    d.go(r, q, cx.motion.follow(), cx.motion.content_in())?;
                }
                _ => {
                    let pal = cx.pal();
                    let changed = live.sprite.draw != s.draw || live.sprite.r.w != s.r.w || self.pal != pal;
                    if live.pic.is_none() {
                        let (holder, l) = (cx.gfx.compositor.CreateContainerVisual()?, cx.gfx.layer()?);
                        holder.Children()?.InsertAtTop(&l.visual)?;
                        kids.InsertAtTop(&holder)?;
                        live.pic = Some((holder, l));
                    }
                    let (holder, l) = live.pic.as_ref().unwrap();
                    if fresh || changed || l.stale() {
                        // Twice the pixels where the picture may grow.
                        let more = if s.magnify { 2.0 } else { 1.0 };
                        let time = if cx.st.gentle && !fresh { cx.color_time() } else { Duration::ZERO };
                        l.turn(s.r.w, s.r.h, k * more, time, |p| {
                            let a = p.area();
                            draw_sprite(p, &pal, &s.draw, a)
                        })?;
                        l.stretch()?;
                        l.visual.SetSize(Vector2 { X: r.w, Y: r.h })?;
                        holder.SetSize(Vector2 { X: r.w, Y: r.h })?;
                    }
                    if fresh {
                        // It stands on the edge of the screen; the mark turns around its middle.
                        let ground = if s.draw == Drawn::Mark { Vector3 { X: r.w / 2.0, Y: r.h / 2.0, Z: 0.0 } } else { self.ground(cx, r) };
                        l.visual.SetCenterPoint(ground)?;
                    }
                    if fresh && s.magnify {
                        holder.SetCenterPoint(self.ground(cx, r))?;
                        if cx.st.cfg.bar.magnify && !cx.motion.reduced {
                            cx.lens.attach_axis(&holder.cast()?, 92.0 * k, GROWTH, cx.edge().vertical())?;
                        }
                    }
                    if self.held.as_deref() != Some(&s.key) {
                        glide(holder, r.x, r.y, cx.motion.follow().filter(|_| !fresh))?;
                    }
                    if fresh && !first {
                        fade(holder, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                        scale(&l.visual, Some(0.35), 1.0, cx.motion.bounce(), Duration::ZERO)?;
                    }
                }
            }
            live.sprite = s.clone();
            self.sprites.insert(s.key.clone(), live);
        }
        self.pal = cx.pal();
        let out = cx.motion.popover();
        for (_, l) in old {
            let v: Visual = match (&l.pic, &l.dot) {
                (Some((holder, l)), _) => {
                    zoom(&l.visual, None, 0.4, out)?;
                    holder.cast()?
                }
                (_, Some(d)) => d.visual.cast()?,
                _ => continue,
            };
            fade(&v, None, 0.0, out, Duration::ZERO)?;
            self.gone.push((self.above.clone(), v, Instant::now() + out));
        }
        self.out.sprites = list;
        Ok(())
    }
    /// Put a held sprite under the pointer.
    pub fn carry(&self, key: &str, along: f32, k: f32, edge: Edge) -> Result<()> {
        if let Some((l, s)) = self.sprites.get(key).and_then(|l| Some((l.pic.as_ref()?, &l.sprite))) {
            let (x, y) = edge.xy(along - edge.along(s.r.w, s.r.h) / 2.0, edge.along(s.r.y, s.r.x));
            glide(&l.0, (x * k).round(), (y * k).round(), None)?;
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
        let Some((live, (_, l))) = self.sprites.get(key).and_then(|l| Some((l, l.pic.as_ref()?))) else { return Ok(()) };
        let edge = cx.edge();
        let up = if edge.far() { cx.scale } else { -cx.scale };
        let v: Visual = l.visual.cast()?;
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
            let Some((_, p)) = &l.pic else { continue };
            let far = (edge.along(l.sprite.r.cx(), l.sprite.r.cy()) - x).abs();
            let after = after + cx.motion.wave(far * 2.2);
            let on = cx.motion.emerge((1.0 - far / 400.0).max(0.0));
            go(&p.visual, edge.along(h!("Offset.Y"), h!("Offset.X")), on.map(|_| down), 0.0, on, after)?;
            scale(&p.visual, on.map(|_| 0.3), 1.0, on, after)?;
        }
        Ok(())
    }
    /// The mark lies on its side while Start is open.
    pub fn turn(&mut self, cx: &Cx, on: bool) -> Result<()> {
        if std::mem::replace(&mut self.turned, on) == on {
            return Ok(());
        }
        match self.sprites.values().find(|l| l.sprite.draw == Drawn::Mark).and_then(|l| l.pic.as_ref()) {
            Some((_, l)) => go(&l.visual, h!("RotationAngleInDegrees"), None, if on { 90.0 } else { 0.0 }, cx.motion.panel(), Duration::ZERO),
            None => Ok(()),
        }
    }

    /// A place gives way under the finger and lights up from there; `None` when it is let go.
    pub fn press(&mut self, cx: &Cx, p: Place, at: Option<(f32, f32)>) -> Result<()> {
        let k = cx.scale;
        // Sidebar spots belong to the separate left-opening glass. Never
        // press the last chrome hover or paint into the main settings page.
        if self.nav_spot(p) {
            let time = cx.motion.bloom();
            let Some(((x, y), spot)) = at.zip(self.spot(p)).filter(|_| !time.is_zero()) else { return Ok(()) };
            let Some(nav) = &self.nav else { return Ok(()) };
            let row = settings::nav_light(spot.r, nav.compact, settings::EXPANDED);
            let r = px(row, k);
            let c = cx.pal().glow;
            let light = c.alpha((c.a * 3.2).min(0.5));
            let origin = (x * k + (settings::EXPANDED * k).round() - (nav.compact * k).round(), y * k);
            let v = play::bloom(cx.gfx, r, self.corner(cx, row, 12.0), origin, light, time)?;
            play::fit_bloom(&v, &nav.pane, r.x)?;
            let host = nav.glass.content.clone();
            host.Children()?.InsertAbove(&v, &nav.hover.visual)?;
            self.gone.push((host, v.cast()?, Instant::now() + time));
            return Ok(());
        }
        let frame = match p {
            Place::Chrome(_) => self.hover.as_ref(),
            Place::Body(_) => self.body.as_ref().map(|b| &b.hover),
        };
        if let Some(f) = frame {
            let (by, on) = if at.is_some() { (2.0 * k, cx.motion.feedback()) } else { (0.0, cx.motion.bounce()) };
            f.squeeze(by, on)?;
        }
        let time = cx.motion.bloom();
        let Some(((x, y), (r, q))) = at.zip(self.spot(p).filter(|s| !self.grows(cx, s)).and_then(|s| Some((s.r, s.glow?)))).filter(|_| !time.is_zero()) else { return Ok(()) };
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
    pub fn nav_retreat_until(&self) -> Option<Instant> {
        self.nav.as_ref()?.retreat_until.get()
    }
    pub fn nav_right(&self) -> f32 {
        self.nav.as_ref().map_or(0.0, |n| n.compact)
    }
    pub fn nav_left(&self) -> f32 {
        self.nav_right() - self.nav_width()
    }
    pub fn nav_pointer_changed(&self, inside: bool) -> bool {
        self.nav.as_ref().is_some_and(|n| n.pointer != inside)
    }
    pub fn thumb_changed(&self, near: bool) -> bool {
        self.body.as_ref().is_some_and(|b| b.wide != near)
    }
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
                // Icon coordinates never move. Consult the current clip only
                // for the newly revealed area, never over the form itself.
                if x < self.nav_left() || (x < 0.0 && x < nav.compact - nav.glass.shape(Instant::now()).rect.w / nav.scale) {
                    return None;
                }
                let local = x + settings::EXPANDED - nav.compact;
                return self.out.spots[..nav.count].iter().rposition(|s| s.r.contains(local, y)).map(Place::Chrome);
            }
            nav.count
        } else { 0 };
        if let Some(b) = self.body.as_ref().filter(|b| b.area.contains(x, y)) {
            let (bx, by) = (x - b.area.x, y - b.area.y + b.scroll);
            return b.out.spots.iter().rposition(|s| s.r.contains(bx, by)).map(Place::Body);
        }
        self.out.spots[skip..].iter().rposition(|s| s.r.contains(x, y)).map(|i| Place::Chrome(skip + i))
    }
    /// Point in scrolled body coordinates plus the body's width, when inside the body viewport.
    pub fn body_point(&self, x: f32, y: f32) -> Option<(f32, f32, f32)> {
        let b = self.body.as_ref().filter(|b| b.area.contains(x, y))?;
        Some((x - b.area.x, y - b.area.y + b.scroll, b.area.w))
    }
    pub fn spot(&self, p: Place) -> Option<&Spot> {
        match p {
            Place::Chrome(i) => self.out.spots.get(i),
            Place::Body(i) => self.body.as_ref()?.out.spots.get(i),
        }
    }
    /// Where a spot is on the page, scrolling included.
    pub fn place(&self, p: Place) -> Option<Rect> {
        let r = self.spot(p)?.r;
        Some(match (p, &self.body) {
            (Place::Body(_), Some(b)) => r.offset(b.area.x, b.area.y - b.scroll),
            _ if self.nav_spot(p) => rect(self.nav_left() + r.x, r.y, self.nav_width() - 2.0 * r.x, r.h),
            _ => r,
        })
    }
    /// Whether something in the scrolled part can be seen.
    pub fn in_view(&self, r: Rect) -> bool {
        self.body.as_ref().is_none_or(|b| r.bottom() > b.area.y + 2.0 && r.y < b.area.bottom() - 2.0)
    }
    /// All places in reading order: what is above the scrolled part, the part itself, the rest.
    pub fn order(&self) -> Vec<Place> {
        let chrome = (0..self.out.spots.len()).map(Place::Chrome);
        let Some(b) = &self.body else { return chrome.collect() };
        let (top, bottom): (Vec<_>, Vec<_>) = chrome.partition(|p| self.nav_spot(*p) || matches!(p, Place::Chrome(i) if self.out.spots[*i].r.y < b.area.y));
        top.into_iter().chain((0..b.out.spots.len()).map(Place::Body)).chain(bottom).collect()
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
        let nav_place = p.filter(|p| self.nav_spot(*p));
        if let Some(nav) = &self.nav {
            let t = cx.motion.content_in();
            if let Some(r) = nav_place.and_then(|p| self.spot(p)).map(|s| s.r) {
                let row = settings::nav_light(r, nav.compact, settings::EXPANDED);
                nav.hover.follow_row(px(row, k), self.corner(cx, row, 12.0), cx.motion.follow(), t)?;
            } else {
                nav.hover.leave_row(t)?;
            }
        }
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
            let (r, q) = if matches!(p, Place::Chrome(_)) { self.light(cx, s.r, q) } else { (s.r, q) };
            Some((p, r, q))
        }));
        let (time, spring) = (cx.motion.content_in().mul_f32(0.6), cx.motion.feedback());
        // Within a list the highlight slides, across the page it does not.
        let island = self.island;
        let near = |f: &Frame, r: Rect| {
            spring.filter(|_| {
                // The same place, only that its panel has opened or closed.
                let same = |a: Rect| island && (a.cx() - r.cx()).abs() < 1.0 && (a.cy() - r.cy()).abs() < 1.0;
                f.at().is_some_and(|a| same(a) || (a.w - r.w).abs() < 1.0 && (a.cx() - r.cx()).abs().min((a.cy() - r.cy()).abs()) < 1.0 && (a.cx() - r.cx()).hypot(a.cy() - r.cy()) < r.w.max(r.h) * 1.6)
            })
        };
        let follow = |f: &Frame, r: Rect, q: f32| {
            if self.nav.is_some() {
                f.follow_row(r, q, cx.motion.follow(), cx.motion.content_in())
            } else {
                f.go(r, q, near(f, r), time)
            }
        };
        let leave = |f: &Frame| {
            if self.nav.is_some() { f.leave_row(cx.motion.content_in()) } else { f.hide(time) }
        };
        let mut done = [false; 2];
        match glow {
            Some((Place::Chrome(_), r, q)) => {
                if self.hover.is_none() {
                    let f = Frame::new(cx.gfx, (self.size.w, self.size.h), 0.0, cx.pal().glow)?;
                    self.root.Children()?.InsertAbove(&f.visual, &self.chrome.visual)?;
                    self.hover = Some(f);
                }
                let f = self.hover.as_ref().unwrap();
                let q = self.corner(cx, r, q);
                let r = px(r, k);
                follow(f, r, q)?;
                done[0] = true;
            }
            Some((Place::Body(_), r, q)) => {
                if let Some(b) = &self.body {
                    let q = self.corner(cx, r, q);
                    let r = px(r, k);
                    follow(&b.hover, r, q)?;
                    done[1] = true;
                }
            }
            None => {}
        }
        if let Some(f) = self.hover.as_ref().filter(|_| !done[0]) {
            leave(f)?;
        }
        if let Some(b) = self.body.as_ref().filter(|_| !done[1]) {
            leave(&b.hover)?;
        }
        Ok(())
    }

    /// The frame that shows where the keyboard is.
    pub fn focus(&mut self, cx: &Cx, w: &What, p: Option<Place>) -> Result<()> {
        if let Some(f) = &self.focus {
            f.hide(Duration::ZERO)?;
        }
        if let Some(f) = self.body.as_ref().and_then(|b| b.focus.as_ref()) {
            f.hide(Duration::ZERO)?;
        }
        let nav_rect = p.filter(|p| self.nav_spot(*p)).and_then(|p| self.spot(p)).map(|s| s.r);
        if let Some(nav) = &mut self.nav {
            if nav.keyboard != nav_rect.is_some() {
                nav.keyboard = nav_rect.is_some();
                nav.reveal(cx)?;
            }
            if let Some(r) = nav_rect {
                return nav.focus.go(px(r, cx.scale), 11.0 * cx.scale, cx.motion.feedback(), cx.motion.content_in());
            }
            nav.focus.hide(Duration::ZERO)?;
        }
        let Some((p, r, q)) = p.and_then(|p| self.spot(p).map(|s| (p, s.r, s.glow.unwrap_or(10.0)))) else { return Ok(()) };
        let k = cx.scale;
        let q = self.corner(cx, r, q);
        let make = |w: f32, h: f32| Frame::new(cx.gfx, (w, h), (2.0 * k).round(), cx.pal().text);
        match p {
            Place::Chrome(_) => {
                if self.focus.is_none() {
                    let f = make(self.size.w, self.size.h)?;
                    self.root.Children()?.InsertAtTop(&f.visual)?;
                    self.focus = Some(f);
                }
                self.focus.as_ref().unwrap().go(px(r, k), q, None, Duration::ZERO)
            }
            Place::Body(_) => {
                let Some(b) = &mut self.body else { return Ok(()) };
                if b.focus.is_none() {
                    let f = make(b.area.w * k, b.total * k)?;
                    b.scroller.Children()?.InsertAtTop(&f.visual)?;
                    b.focus = Some(f);
                }
                b.focus.as_ref().unwrap().go(px(r, k), q, None, Duration::ZERO)?;
                b.show(cx, w, r)
            }
        }
    }

    /// Bring what is selected in the scrolled part into view.
    pub fn reveal(&mut self, cx: &Cx, w: &What) -> Result<()> {
        match self.body.as_mut().and_then(|b| Some((b.out.ring?.0, b))) {
            Some((r, b)) => b.show(cx, w, r),
            None => Ok(()),
        }
    }
    /// How far the list has been scrolled, and going there at once.
    pub fn scrolled(&self) -> f32 {
        self.body.as_ref().map_or(0.0, |b| b.scroll)
    }
    pub fn scroll_to(&mut self, cx: &Cx, w: &What, at: f32) -> Result<()> {
        self.body.as_mut().map_or(Ok(()), |b| b.resume(cx, w, at))
    }
    /// Whether a point of the page is on the track of the scroll mark.
    pub fn on_thumb(&self, x: f32, y: f32) -> bool {
        self.body.as_ref().is_some_and(|b| b.limit() > 0.0 && x >= b.area.right() + 1.0 && x <= b.area.right() + GUTTER + 2.0 && y >= b.area.y && y <= b.area.bottom())
    }
    /// Put the middle of the scroll mark at this height of the page.
    pub fn drag_thumb(&mut self, cx: &Cx, w: &What, y: f32) -> Result<()> {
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
        match self.body.as_mut().filter(|b| b.limit() > 0.0) {
            Some(b) => b.go(cx, w, b.scroll + by, spring).map(|_| true),
            None => Ok(false),
        }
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
        if let Some((_, _, _, rec)) = &self.record {
            rec.freeze();
        }
        if let Some((_, _, _, _, _, ring)) = &self.countdown {
            ring.freeze(0.0);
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
        let _ = glass.content.Children().and_then(|c| c.Remove(&self.root));
        let _ = glass.above.Children().and_then(|c| c.Remove(&self.above));
    }
    fn tick(&mut self, now: Instant) -> Option<Instant> {
        // Touching the compositor without need would wake this thread again, forever.
        self.gone.retain(|(host, v, t)| {
            if now >= *t {
                let _ = host.Children().and_then(|c| c.Remove(v));
            }
            now < *t
        });
        let mut next = self.gone.iter().map(|g| g.2).min();
        if let Some(n) = &self.nav {
            next = next.into_iter().chain(n.glass.tick(now).ok().flatten()).chain([&n.ink, &n.wash, &n.plate, &n.labels].into_iter().filter_map(|l| l.settle(now))).min();
        }
        let strips = self.body.iter().flat_map(|b| b.strips.values().map(|l| l.settle(now)).chain([b.moving.settle(now)]));
        let icons = self.sprites.values().filter_map(|s| s.pic.as_ref()).map(|(_, l)| l.settle(now));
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
    /// Source centre in overlay pixels, independent of the popup's final bounds.
    pub popup_origin: Option<(f32, f32)>,
    key: views::Key,
    /// The list under the chrome changed since anyone asked: places have new numbers.
    pub swapped: bool,
    pub glass: Glass,
    pub page: Page,
    old: Vec<(Page, Instant)>,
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
        glass.style(style, &pal, Duration::ZERO)?;
        glass.set_anchor(anchor.0, anchor.1)?;
        let head = cx.edge().xy(0.0, head);
        glass.set_insets((head.0 * cx.base).round(), (head.1 * cx.base).round());
        let zoom = Self::zoom(cx, what);
        let inner = cx.inside(zoom).with_pal(pal);
        let mut s = Surface { head, popup_origin: None, host: None, beside: false, neck: (0.0, 0.0), pal, what: what.clone(), key: views::key(cx.st, what), swapped: false, page: Page::new(&inner, &glass)?, glass, old: vec![], rect: r, zoom };
        if matches!(what, What::Settings(_)) {
            s.page.nav = Some(Navigation::new(cx, style, overlay, &s.page.above)?);
        }
        s.glass.move_to(s.shape(cx, r), None)?;
        s.page.paint(&inner, &s.glass, what, r, false)?;
        Ok(s)
    }
    pub fn show_popup(&self, motion: Motion, fallback: (f32, f32)) -> Result<()> {
        if let Some(origin) = self.popup_origin {
            return self.glass.grow_in(origin, motion.feedback(), motion.popover());
        }
        let time = if self.what == What::Switcher { motion.popover().mul_f32(0.6) } else { motion.popover() };
        self.glass.pop_in(fallback, time)
    }
    pub fn hide_popup(&self, motion: Motion) -> Result<()> {
        match self.popup_origin {
            Some(origin) => self.glass.shrink_to(origin, motion.feedback(), motion.popover()),
            None => self.glass.pop_out(motion.popover().mul_f32(0.8)),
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
    /// Physical content bounds, with room for the drawer at either end of its spring.
    pub fn settings_bounds(&self, scale: f32) -> Rect {
        let r = self.full(self.rect);
        let reach = (settings::EXPANDED - self.page.nav_right()).max(0.0) * self.zoom;
        px(rect(r.x - reach, r.y, r.w + reach, r.h), scale)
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
            r.cut_left(settings::inset(r.w / self.zoom) * self.zoom);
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
        if change == views::Change::InPlace && other && !views::flows(&self.what, what) {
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
            self.glass.style(style, &pal, time)?;
            if change == views::Change::InPlace {
                self.page.recolor(&inner, what)?;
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
            self.key = key;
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
            let out = cx.motion.content_out();
            let was = std::mem::replace(&mut self.page, next);
            was.leave(out)?;
            self.old.push((was, Instant::now() + out));
        } else if was != self.zoom {
            self.rect = r;
            self.anew(inner)?;
            self.page.resize(&self.glass, was / self.zoom, spring)?;
        } else if sized || other || pal_changed || dirty & views::topics(what) != 0 {
            self.page.grows = spring.filter(|_| !other && self.glass.visible()).map(|_| self.shape(cx, r).rect.h);
            self.page.paint(inner, &self.glass, what, r, false)?;
        }
        self.rect = r;
        self.glass.move_to(self.shape(cx, r), spring)
    }
    /// The same page made from nothing, in place of the one that is there. `cx` is that of the page.
    fn anew(&mut self, cx: &Cx) -> Result<()> {
        for (p, _) in self.old.drain(..) {
            p.remove(&self.glass);
        }
        let mut next = Page::new(cx, &self.glass)?;
        next.record_angle = self.page.record_angle();
        if let Some(nav) = self.page.nav.take() {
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
        self.glass.style(style, &pal, if soft { cx.color_time() } else { Duration::ZERO })?;
        if let Some(n) = &self.page.nav {
            let time = if soft { cx.color_time() } else { Duration::ZERO };
            n.glass.style(style, &cx.pal(), time)?;
            n.hover.tint(cx.pal().glow, time)?;
            n.focus.tint(cx.pal().text, time)?;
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
        if self.page.nav.is_some() && u < settings::inset(self.rect.w / self.zoom) {
            return (u >= self.page.nav_left() && u < self.page.nav_right() && y >= self.rect.y && y < self.rect.bottom()).then_some((u, v));
        }
        self.full(self.rect).contains(x, y).then_some((u, v))
    }
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let glass = &self.glass;
        self.old.retain(|(p, t)| {
            if now >= *t {
                p.remove(glass);
            }
            now < *t
        });
        let a = self.glass.tick(now).ok().flatten();
        let mut rest = None;
        if self.page.apart.is_some() {
            rest = self.glass.ends().filter(|t| now < *t);
            if rest.is_none() {
                let _ = self.page.join(&self.glass);
            }
        }
        let b = self.page.tick(now);
        self.old.iter().map(|o| o.1).chain(a).chain(b).chain(rest).min()
    }
}
