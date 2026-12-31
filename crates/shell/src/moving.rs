//! The pieces of controls that move: how full a slider is, the knob of a switch, the plate under what is chosen.
//! The painted content has only what stays where it is; these lie on it, and the compositor takes them to their
//! new places.
use crate::surface::{px, Cx};
use crate::ui::{cell, draw_piece, Is, Part};
use smooth_compose::glass::{fade, go, put};
use smooth_compose::parts::{glide, soft_edges, Pill};
use smooth_compose::{Glass, Layer};
use smooth_core::color::Palette;
use smooth_core::Rect;
use smooth_motion::Spring;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::Vector3;
use windows_numerics::Vector2;

#[cfg(test)]
thread_local! {
    pub(crate) static FIELD_PAINTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The list they are in, in pixels: at its edges they fade like all the rest.
pub struct Edges<'a> {
    pub scroller: &'a ContainerVisual,
    pub view: f32,
    pub total: f32,
    pub soft: f32,
}
/// The page is coming apart: what begins at `seam` or lower goes there together, from `was` on.
pub struct Apart<'a> {
    pub glass: &'a Glass,
    pub was: f32,
    pub seam: f32,
}
/// Where they lie among the other things.
pub enum Next<'a> {
    Above(&'a Visual),
    Below(&'a Visual),
}
type Gone = Vec<(ContainerVisual, Visual, Instant)>;

#[derive(Default)]
pub struct Moving(HashMap<String, Live>);

struct Live {
    part: Part,
    pal: Palette,
    holder: ContainerVisual,
    /// What goes from place to place in it.
    run: ContainerVisual,
    /// Ends where the value does.
    cut: CompositionRoundedRectangleGeometry,
    /// The full part of a slider. It is stretched, not cut, because a cut round end has steps.
    pill: Option<Pill>,
    layers: Vec<Layer>,
    soft: bool,
    /// It goes with the lower part of the page.
    hangs: bool,
    /// Something else lies over it, or did not make room yet.
    covered: bool,
}

/// Width and height of a piece, and how far it is from the top of its part.
fn piece(p: &Part, n: usize) -> (f32, f32, f32) {
    let r = p.r;
    if p.knob_slider() {
        let s = p.skin.as_ref().unwrap();
        let h = s.track_height(r);
        return match n {
            0 => (r.w, h, (r.h - h) * 0.5),
            1 => (r.w, r.h, 0.0),
            _ => ((s.slider_knob_w + if s.slider_halo.is_some() { 8.0 } else { 4.0 }).min(r.w), r.h, 0.0),
        };
    }
    match (&p.is, n) {
        (Is::Colour { y, .. }, 0) => (30.0, 30.0, y - 15.0),
        (Is::Line { .. }, 1) => (16.0, 16.0, r.h / 2.0 - 8.0),
        (Is::Switch(_), 1 | 2) => {
            if let Some(s) = &p.skin {
                let (_, thumb_w, _, pad_x) = s.switch_metrics(r);
                ((thumb_w + pad_x * 2.0).min(r.w), r.h, 0.0)
            } else {
                (r.h, r.h, 0.0)
            }
        }
        (Is::Choice(_, names), 0) => {
            let c = cell(r, names.len(), 0);
            (c.w, c.h, c.y - r.y)
        }
        _ => (r.w, r.h, 0.0),
    }
}
pub(crate) fn piece_size(p: &Part, n: usize) -> (f32, f32, f32) {
    piece(p, n)
}
/// How wide the full piece is, and where the running one is.
fn state(p: &Part) -> (f32, f32) {
    let r = p.r;
    match &p.is {
        Is::Swatch { .. } | Is::ColourCode { .. } => (r.w, 0.0),
        Is::Colour { x, .. } => (r.w, x - piece(p, 0).0 / 2.0),
        Is::Level { value, .. } if p.knob_slider() => {
            let cx = p.skin.as_ref().map_or_else(
                || r.x + r.h * 0.5 + (r.w - r.h).max(0.0) * value,
                |s| s.slider_knob_center(r, *value),
            );
            let center = cx - r.x;
            let full = if p.thick_slider() {
                // Leave room for the mark even at zero. At one the fill
                // meets the end of the track, with the pointer centre unchanged.
                let min_w = (r.h * 0.5 + 6.0).min(r.w);
                min_w + (r.w - min_w) * value.clamp(0.0, 1.0)
            } else { center };
            let (kw, _, _) = piece(p, 2);
            (full, center - kw * 0.5)
        }
        Is::Level { value, .. } => (r.h + (r.w - r.h) * value, 0.0),
        Is::Line { value, knob, .. } => ((r.w * value).max(if *knob || *value > 0.0 { r.h } else { 0.0 }), 6.0 + (r.w - 12.0) * value - 8.0),
        Is::Switch(on) => {
            let (tw, _, _) = piece(p, 1);
            (r.w, if *on { (r.w - tw).max(0.0) } else { 0.0 })
        }
        Is::Choice(n, names) => (r.w, cell(r, names.len(), n.unwrap_or(0)).x - r.x),
    }
}
/// Whether the pieces have to be painted again to become those of `b`.
fn looks(a: &Part, b: &Part) -> bool {
    match (&a.is, &b.is) {
        (Is::Colour { colour: a, field: f, .. }, Is::Colour { colour: b, field: g, .. }) => a == b && f == g,
        (Is::Swatch { .. } | Is::ColourCode { .. }, _) => a.is == b.is,
        (Is::Level { glyph, says, mark, .. }, Is::Level { glyph: g, says: s, mark: m, .. }) => glyph == g && says == s && mark == m,
        (Is::Choice(n, a), Is::Choice(m, b)) => n == m && a == b,
        _ => true,
    }
}

impl Live {
    fn new(cx: &Cx, part: &Part) -> Result<Live> {
        let c = &cx.gfx.compositor;
        let (holder, run, full) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let cut = c.CreateRoundedRectangleGeometry()?;
        let count = part.piece_count();
        let pill = matches!(part.is, Is::Level { .. } | Is::Line { .. }).then(|| Pill::new(cx.gfx, &cut)).transpose()?;
        if let Some(p) = &pill {
            holder.Children()?.InsertAtTop(&p.visual)?;
        }
        let layers = (0..count).map(|_| cx.gfx.layer()).collect::<Result<Vec<_>>>()?;
        holder.Children()?.InsertAtTop(&full)?;
        holder.Children()?.InsertAtTop(&run)?;
        match part.is {
            Is::Level { .. } => {
                // What is written on the full part ends with it.
                full.SetBorderMode(CompositionBorderMode::Soft)?;
                full.SetClip(&c.CreateGeometricClipWithGeometry(&cut)?)?;
                full.Children()?.InsertAtTop(&layers[0].visual)?;
                if part.knob_slider() {
                    run.Children()?.InsertAtTop(&layers[1].visual)?;
                }
            }
            Is::Colour { field, .. } => {
                // Keep the field behind its handle even when a fold carries the holder away.
                if field.is_some() { full.Children()?.InsertAtTop(&layers[1].visual)?; }
                run.Children()?.InsertAtTop(&layers[0].visual)?;
            }
            Is::Line { .. } | Is::Swatch { .. } | Is::ColourCode { .. } => run.Children()?.InsertAtTop(&layers[0].visual)?,
            Is::Switch(_) => {
                full.Children()?.InsertAtTop(&layers[0].visual)?;
                run.Children()?.InsertAtTop(&layers[1].visual)?;
                run.Children()?.InsertAtTop(&layers[2].visual)?;
            }
            Is::Choice(..) => {
                // The names lie on the plate.
                run.Children()?.InsertAtTop(&layers[0].visual)?;
                holder.Children()?.InsertAtTop(&layers[1].visual)?;
            }
        }
        let size = px(part.r, cx.scale);
        full.SetSize(Vector2 { X: size.w, Y: size.h })?;
        Ok(Live { part: part.clone(), pal: cx.pal(), holder, run, cut, pill, layers, soft: false, hangs: false, covered: false })
    }

    /// Which piece the first of the layers is.
    fn first(&self) -> usize {
        self.pill.is_some() as usize
    }
    fn stale(&self) -> bool {
        self.layers.iter().any(|x| x.stale()) || self.pill.as_ref().is_some_and(|p| p.stale())
    }
    /// `plain`: only what is written has changed, not the full part of a slider.
    fn paint(&mut self, cx: &Cx, turn: bool, plain: bool, before: Option<&Part>) -> Result<()> {
        let pal = cx.pal();
        let time = if turn { cx.color_time() } else { Duration::ZERO };
        if let Some(pill) = self.pill.as_mut().filter(|_| !plain) {
            let part = &self.part;
            let (_, pill_h, pill_top) = piece(part, 0);
            pill.paint(cx.gfx, (pill_h * cx.scale).round(), cx.scale, time, |p| {
                let a = p.area();
                draw_piece(p, &pal, part, 0, a)
            })?;
            pill.visual.SetOffset(Vector3 { X: 0.0, Y: (pill_top * cx.scale).round(), Z: 0.0 })?;
            self.soft = false;
        }
        for (n, l) in self.layers.iter().enumerate().map(|(n, l)| (n + self.first(), l)) {
            if let (Is::Colour { colour, field, .. }, Some(Is::Colour { colour: old, field: base, .. })) =
                (&self.part.is, before.map(|p| &p.is))
            {
                if (n == 0 && colour == old) || (n == 1 && field == base) { continue; }
            }
            #[cfg(test)]
            if n == 1 && matches!(self.part.is, Is::Colour { .. }) { FIELD_PAINTS.set(FIELD_PAINTS.get() + 1); }
            let (w, h, _) = piece(&self.part, n);
            l.turn(w, h, cx.scale, time, |p| {
                let a = p.area();
                draw_piece(p, &pal, &self.part, n, a)
            })?;
        }
        Ok(())
    }
    /// Take the pieces to where they belong now: from where they are, or at once when they are new.
    fn go(&self, cx: &Cx, was: Option<&Part>) -> Result<()> {
        let k = cx.scale;
        let r = px(self.part.r, k);
        let (full, x) = state(&self.part);
        let top = match self.part.is {
            Is::Level { .. } if self.part.knob_slider() => piece(&self.part, 2).2,
            Is::Line { .. } | Is::Choice(..) => piece(&self.part, matches!(self.part.is, Is::Line { .. }) as usize).2,
            _ => 0.0,
        };
        match &self.part.is {
            Is::Swatch { .. } | Is::ColourCode { .. } => Ok(()),
            Is::Colour { held, .. } => {
                let (w, _, top) = piece(&self.part, 0);
                let centre = w * k * 0.5;
                self.run.SetCenterPoint(Vector3 { X: centre, Y: centre, Z: 0.0 })?;
                let pressed = was.is_some_and(|p| matches!(p.is, Is::Colour { held: true, .. }));
                if was.is_none() || pressed != *held {
                    let on = cx.motion.feedback().filter(|_| was.is_some());
                    smooth_compose::glass::scale(&self.run, None, if *held { 1.15 } else { 1.0 }, on, Duration::ZERO)?;
                }
                // Releasing the handle must not interrupt a long click-to-position glide.
                if was.is_some_and(|p| state(p).1 == x && piece(p, 0).2 == top) { return Ok(()); }
                let loose = !*held || cx.st.finger.is_none_or(|f| f.runs(Instant::now()));
                glide(&self.run, x * k, top * k, cx.motion.retreat().filter(|_| was.is_some() && loose))
            }
            Is::Level { .. } | Is::Line { .. } => {
                // It runs to its new place, without a bounce at the end, and to a finger that comes down far from it.
                // From then on, or as soon as that moves, it stays under the finger.
                let loose = cx.st.finger.is_none_or(|f| f.runs(Instant::now()));
                let on = cx.motion.retreat().filter(|_| was.is_some() && loose);
                if was.is_none_or(|w| (w.r.w, w.r.h) != (self.part.r.w, self.part.r.h) || w.skin != self.part.skin) {
                    let cut_r = if self.part.knob_slider() { 0.0 } else { r.h / 2.0 };
                    self.cut.SetCornerRadius(Vector2 { X: cut_r, Y: cut_r })?;
                    self.cut.SetSize(Vector2 { X: (full * k).round(), Y: r.h })?;
                    put(&self.cut, h!("Size.Y"), r.h)?;
                }
                go(&self.cut, h!("Size.X"), None, (full * k).round(), on, Duration::ZERO)?;
                glide(&self.run, (x * k).round(), (top * k).round(), on)
            }
            Is::Switch(on) => {
                let time = if was.is_some() { cx.motion.content_in() } else { Duration::ZERO };
                let lit = *on as u8 as f32;
                for (l, to) in self.layers.iter().zip([lit, 1.0 - lit, lit]) {
                    fade(&l.visual, None, to, time, Duration::ZERO)?;
                }
                glide(&self.run, (x * k).round(), 0.0, cx.motion.follow().filter(|_| was.is_some()))
            }
            Is::Choice(n, _) => {
                fade(&self.run, None, n.is_some() as u8 as f32, if was.is_some() { cx.motion.content_in() } else { Duration::ZERO }, Duration::ZERO)?;
                // With nothing chosen it fades where it is, and comes back at once where it belongs.
                if n.is_none() && was.is_some() {
                    return Ok(());
                }
                let there = was.is_some_and(|w| matches!(w.is, Is::Choice(Some(_), _)));
                glide(&self.run, (x * k).round(), (top * k).round(), cx.motion.follow().filter(|_| there))
            }
        }
    }
    /// Take all of it to `r`.
    fn place(&mut self, r: Rect, on: Option<Spring>, apart: Option<&Apart>) -> Result<()> {
        let apart = apart.filter(|a| r.y >= a.seam);
        self.hangs = apart.is_some();
        match apart {
            Some(a) => {
                put(&self.holder, h!("Offset.X"), r.x)?;
                a.glass.hang(&self.holder, r.y, a.seam)
            }
            None => glide(&self.holder, r.x, r.y, on),
        }
    }
    /// What stays with the upper part ends where the lower one is just now.
    fn cover(&mut self, r: Rect, a: &Apart) -> Result<()> {
        if self.hangs || r.bottom() <= a.seam.min(a.was) {
            return Ok(());
        }
        let clip = self.holder.Compositor()?.CreateInsetClip()?;
        self.holder.SetSize(Vector2 { X: r.w, Y: r.h })?;
        a.glass.cut(&clip, r.bottom())?;
        self.holder.SetClip(&clip)?;
        self.covered = true;
        Ok(())
    }
    fn soften(&mut self, cx: &Cx, e: &Edges) -> Result<()> {
        let y = px(self.part.r, cx.scale).y;
        if let Some(p) = &self.pill {
            let scroller = e.scroller.cast()?;
            let top = (piece(&self.part, 0).2 * cx.scale).round();
            p.soften(cx.gfx, (e.total > e.view).then_some((&scroller, y + top, e.view, e.total, e.soft)))?;
        }
        for (n, l) in self.layers.iter().enumerate().map(|(n, l)| (n + self.first(), l)) {
            let top = (piece(&self.part, n).2 * cx.scale).round();
            l.visual.SetBrush(l.brush())?;
            if e.total > e.view {
                if n == 0 && matches!(self.part.is, Is::Colour { .. }) {
                    smooth_compose::parts::carried_edges(cx.gfx, &l.visual, l.brush(), &e.scroller.cast()?, &self.run.cast()?, y, e.view, e.total, e.soft)?;
                } else {
                    soft_edges(cx.gfx, l, &e.scroller.cast()?, y + top, e.view, e.total, e.soft)?;
                }
            }
        }
        self.soft = true;
        Ok(())
    }
}

impl Moving {
    /// During capture the layout and edge masks stay put. Update just the editor's textures and offsets.
    pub fn preview_colour(&mut self, cx: &Cx, parts: &mut [Part], hsv: crate::colour::Hsv) -> Result<()> {
        use crate::colour::Channel;
        let pressed = cx.st.finger.and_then(|f| f.colour).map(|p| p.0);
        for p in parts {
            match &mut p.is {
                Is::Colour { x, y, colour, held, field } => {
                    let channel = if let Some((base, _)) = field {
                        *base = hsv.pure();
                        *colour = hsv.colour();
                        Channel::Field
                    } else {
                        *colour = hsv.pure();
                        Channel::Hue
                    };
                    (*x, *y) = hsv.point(channel, smooth_core::rect(0.0, 0.0, p.r.w, p.r.h));
                    *held = pressed == Some(channel);
                }
                Is::Swatch { colour, .. } => *colour = hsv.colour(),
                Is::ColourCode { text, shift, ink, .. } => {
                    cx.st.draft(crate::state::Field::ColourCode).clone_into(text);
                    *shift = 0.0;
                    *ink = cx.pal().text;
                }
                _ => continue,
            }
            let Some(l) = self.0.get_mut(&p.key) else { continue };
            if l.part.is == p.is { continue; }
            let before = std::mem::replace(&mut l.part, p.clone());
            if !looks(&before, p) { l.paint(cx, false, false, Some(&before))?; }
            l.go(cx, Some(&before))?;
        }
        Ok(())
    }

    /// Keep retiring controls inside the same clipped band as their labels.
    pub fn lift(&mut self, k: f32, from: &ContainerVisual, to: &ContainerVisual, start: f32, end: f32) -> Result<()> {
        for (key, mut l) in std::mem::take(&mut self.0) {
            if (start..end).contains(&px(l.part.r, k).y) {
                from.Children()?.Remove(&l.holder)?;
                to.Children()?.InsertAtTop(&l.holder)?;
            } else {
                // The fade at the bottom depends on the new length, even above the split.
                l.soft = false;
                self.0.insert(key, l);
            }
        }
        Ok(())
    }

    /// Match what is there with what the view declared.
    pub fn sync(&mut self, cx: &Cx, host: &ContainerVisual, next: Next, parts: &[Part], edges: Option<Edges>, apart: Option<Apart>, gone: &mut Gone) -> Result<()> {
        if parts.is_empty() && self.0.is_empty() {
            return Ok(());
        }
        let (k, kids) = (cx.scale, host.Children()?);
        let first = self.0.is_empty();
        let into = if cx.st.gentle { cx.motion.content_in() } else { Duration::ZERO };
        let mut old = std::mem::take(&mut self.0);
        for p in parts {
            // Two may have the same name.
            let mut key = p.key.clone();
            while self.0.contains_key(&key) {
                key.push('\'');
            }
            let r = px(p.r, k);
            let was = match old.remove(&key) {
                Some(l)
                    if std::mem::discriminant(&l.part.is) != std::mem::discriminant(&p.is)
                        || l.part.piece_count() != p.piece_count()
                        || l.stale() =>
                {
                    kids.Remove(&l.holder)?;
                    None
                }
                // The rows around it turn into the new ones where they are. So does it, instead of running after them.
                Some(l) if apart.is_none() && !into.is_zero() && (l.part.r.x, l.part.r.y) != (p.r.x, p.r.y) => {
                    fade(&l.holder, None, 0.0, into, Duration::ZERO)?;
                    gone.push((host.clone(), l.holder.cast()?, Instant::now() + into));
                    None
                }
                was => was,
            };
            let mut l = match was {
                Some(mut l) => {
                    let before = std::mem::replace(&mut l.part, p.clone());
                    let sized = (before.r.w, before.r.h) == (p.r.w, p.r.h);
                    let skin_same = before.skin == p.skin;
                    let editor = matches!(p.is, Is::Colour { .. } | Is::Swatch { .. } | Is::ColourCode { .. });
                    let palette_changed = !editor && l.pal != cx.pal();
                    if !sized || palette_changed || !skin_same || !looks(&before, p) {
                        let plain = sized && l.pal == cx.pal() && skin_same;
                        l.pal = cx.pal();
                        // The plate never jumps, so the names on it do not either, also while a slider chooses.
                        let chosen = matches!((&before.is, &p.is), (Is::Choice(n, _), Is::Choice(m, _)) if n != m);
                        l.paint(cx, sized && !editor && (cx.st.gentle || chosen), plain, sized.then_some(&before))?;
                    }
                    if before != *p {
                        l.go(cx, Some(&before))?;
                    }
                    if (before.r.x, before.r.y) != (p.r.x, p.r.y) {
                        l.soft = false;
                        l.place(r, cx.motion.retreat().filter(|_| cx.st.gentle), apart.as_ref())?;
                    }
                    l
                }
                None => {
                    let mut l = Live::new(cx, p)?;
                    l.paint(cx, false, false, None)?;
                    l.go(cx, None)?;
                    l.place(r, None, apart.as_ref())?;
                    match next {
                        Next::Above(v) => kids.InsertAbove(&l.holder, v)?,
                        Next::Below(v) => kids.InsertBelow(&l.holder, v)?,
                    }
                    if !first && !into.is_zero() && !(edges.is_some() && apart.is_some()) {
                        fade(&l.holder, Some(0.0), 1.0, into, Duration::ZERO)?;
                    }
                    l
                }
            };
            if let Some(a) = &apart {
                l.cover(r, a)?;
                if edges.is_some() && l.covered {
                    a.glass.along(&l.holder, h!("Opacity"), (a.was, a.seam), (0.0, 1.0))?;
                }
            }
            if let Some(e) = edges.as_ref().filter(|_| !l.soft) {
                l.soften(cx, e)?;
            }
            self.0.insert(key, l);
        }
        for mut l in old.into_values() {
            if let Some(a) = &apart {
                let r = px(l.part.r, k);
                if r.y >= a.was {
                    a.glass.hang(&l.holder, r.y, a.was)?;
                } else {
                    l.cover(r, a)?;
                }
            }
            fade(&l.holder, None, 0.0, into, Duration::ZERO)?;
            gone.push((host.clone(), l.holder.cast()?, Instant::now() + into));
        }
        Ok(())
    }
    /// The list became longer or shorter: take them over, so that they do not start anew.
    pub fn adopt(&mut self, old: &mut Moving, from: &ContainerVisual, to: &ContainerVisual, below: &Visual) -> Result<()> {
        for l in old.0.values_mut() {
            from.Children()?.Remove(&l.holder)?;
            to.Children()?.InsertBelow(&l.holder, below)?;
            l.soft = false;
        }
        self.0 = std::mem::take(&mut old.0);
        Ok(())
    }
    /// The page is whole again.
    pub fn land(&mut self, k: f32) -> Result<()> {
        for l in self.0.values_mut() {
            if std::mem::take(&mut l.hangs) {
                put(&l.holder, h!("Offset.Y"), px(l.part.r, k).y)?;
            }
            if std::mem::take(&mut l.covered) {
                l.holder.SetClip(None)?;
                put(&l.holder, h!("Opacity"), 1.0)?;
            }
        }
        Ok(())
    }
    /// When something has to be looked after next.
    pub fn settle(&self, now: Instant) -> Option<Instant> {
        self.0.values().flat_map(|l| &l.layers).filter_map(|l| l.settle(now)).min()
    }
}

/// The full piece of a slider, in units of the interface.
pub fn end(p: &Part) -> Rect {
    if p.knob_slider() {
        let (_, h, top) = piece(p, 0);
        return Rect { y: p.r.y + top, h, w: state(p).0, ..p.r };
    }
    Rect { w: state(p).0, ..p.r }
}
/// Where the middle of the running piece is.
pub fn middle(p: &Part) -> f32 {
    let n = if p.knob_slider() { 2 } else { 1 };
    let (w, _, _) = piece(p, n);
    p.r.x + state(p).1 + w / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::color::rgb;
    use smooth_core::config::SettingsSkin;
    use smooth_core::rect;
    use std::rc::Rc;

    #[test]
    fn settings_controls_follow_pointer_at_both_sizes() {
        for kind in SettingsSkin::ALL {
            for dark in [true, false] {
                let skin = Rc::new(crate::skin::of(kind, dark, rgb(0x2070cc), [rgb(0); 2], 0.62, true, 1.0, true));
                for w in [150.0, 212.0] {
                    let r = rect(21.0, 5.0, w, 28.0);
                    for value in [0.0, 0.078, 0.5, 0.97, 1.0] {
                        let p = Part { skin: Some(skin.clone()), key: String::new(), r,
                            is: Is::Level { value, glyph: ' ', says: String::new(), mark: Some(0.5) } };
                        if !p.thick_slider() {
                            assert!((middle(&p) - end(&p).right()).abs() < 1e-4);
                        }
                        assert!(((middle(&p) - r.x - r.h/2.0) / (r.w - r.h) - value).abs() < 1e-5);
                    }
                }
                for (w, h) in [(60.0, 31.0), (42.0, 23.0)] {
                    let r = rect(13.0, 2.0, w, h);
                    let x = |on| middle(&Part { skin: Some(skin.clone()), key: String::new(), r, is: Is::Switch(on) });
                    let (_, thumb, _, _) = skin.switch_metrics(r);
                    assert!(x(false) - thumb*0.5 >= r.x && x(true) + thumb*0.5 <= r.right());
                    assert!(x(false) < x(true));
                    assert!((x(false) + x(true) - 2.0*r.cx()).abs() < 1e-4);
                }
            }
        }
    }

    #[test]
    fn thick_slider_keeps_the_mark_inside_its_fill_at_both_ends() {
        let skin = Rc::new(crate::skin::of(SettingsSkin::Plain, false, rgb(0xe74476), [rgb(0); 2], 0.62, true, 1.0, true));
        for (w, h) in [(212.0, 28.0), (132.0, 28.0), (54.0, 20.0)] {
            let r = rect(21.0, 5.0, w, h);
            for value in [0.0, 0.1, 0.5, 0.9, 1.0] {
                let part = Part { skin: Some(skin.clone()), key: "size".into(), r,
                    is: Is::Level { value, glyph: ' ', says: String::new(), mark: Some(0.4) } };
                let center = middle(&part);
                let fill = end(&part);
                assert!((center - (r.x + h * 0.5 + (w - h) * value)).abs() < 1e-4);
                assert_eq!(fill.h, h);
                assert!(center - skin.slider_knob_w * 0.5 > fill.x);
                assert!(center + skin.slider_knob_w * 0.5 < fill.right());
                assert!(fill.right() <= r.right());
                if value == 1.0 { assert_eq!(fill, r); }
            }
        }
    }

    #[test]
    fn nothing_leaves_its_track() {
        let r = rect(10.0, 20.0, 280.0, 38.0);
        let level = |value| Part { skin: None, key: String::new(), r, is: Is::Level { value, glyph: ' ', says: String::new(), mark: None } };
        assert_eq!((end(&level(0.0)).w, end(&level(1.0)).w), (38.0, 280.0));
        let line = |value| Part { skin: None, key: String::new(), r: rect(10.0, 20.0, 280.0, 6.0), is: Is::Line { value, knob: true } };
        assert_eq!((end(&line(0.0)).w, end(&line(1.0)).w), (6.0, 280.0));
        assert_eq!((middle(&line(0.0)), middle(&line(1.0))), (16.0, 284.0));
        let switch = |on| Part { skin: None, key: String::new(), r: rect(10.0, 20.0, 42.0, 24.0), is: Is::Switch(on) };
        assert_eq!((middle(&switch(false)), middle(&switch(true))), (22.0, 40.0));

        // Skinned track + capsule knob slider: fill & running knob never leave their track.
        let skin = Rc::new(crate::skin::of(SettingsSkin::Frosted, true, rgb(0x0a84ff), [rgb(0x111111), rgb(0x222222)], 0.62, true, 1.0, true));
        let sr = rect(10.0, 20.0, 280.0, 28.0);
        let slevel = |value| Part { skin: Some(skin.clone()), key: String::new(), r: sr, is: Is::Level { value, glyph: ' ', says: String::new(), mark: None } };
        let e0 = end(&slevel(0.0));
        let e1 = end(&slevel(1.0));
        assert!(e0.x >= sr.x && e0.right() <= sr.right());
        assert!(e1.x >= sr.x && e1.right() <= sr.right());
        assert_eq!((middle(&slevel(0.0)), middle(&slevel(1.0))), (sr.x + 14.0, sr.right() - 14.0));

        // Skinned capsule switch: thumb centres stay well inside 60x31 bounds.
        let sswitch = |on| Part { skin: Some(skin.clone()), key: String::new(), r: rect(10.0, 20.0, 60.0, 31.0), is: Is::Switch(on) };
        let (kw, _, _) = piece_size(&sswitch(false), 1);
        assert!(middle(&sswitch(false)) - kw * 0.5 >= 10.0);
        assert!(middle(&sswitch(true)) + kw * 0.5 <= 70.0);
    }

    #[test]
    fn knob_center_matches_pointer_input_mapping() {
        let skin = Rc::new(crate::skin::of(SettingsSkin::Frosted, false, rgb(0x007aff), [rgb(0xffffff); 2], 0.62, true, 1.0, true));
        let r = rect(24.0, 100.0, 210.0, 28.0);
        for v in [0.0_f32, 0.37, 1.0] {
            let p = Part { skin: Some(skin.clone()), key: String::new(), r, is: Is::Level { value: v, glyph: ' ', says: String::new(), mark: None } };
            let cx = middle(&p);
            let mapped = (cx - r.x - r.h / 2.0) / (r.w - r.h);
            assert!((mapped - v).abs() < 1e-5, "v={v} cx={cx} mapped={mapped}");
            assert!((skin.slider_knob_center(r, v) - cx).abs() < 1e-5);
        }
    }
}
