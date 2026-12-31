//! Where the islands of one screen go.
use crate::state::State;
use crate::ui::Ctx;
use crate::views::bar;
use smooth_compose::painter::Shared;
use smooth_core::config::{Centre, Edge, Island};
use smooth_core::layout::{centre_on, fit_apps, grow, row, Item, Placed};
use smooth_core::{rect, Rect};

pub const GAP: f32 = 8.0;
pub const MARGIN: f32 = 8.0;
/// The corners of a panel take no more than this.
pub const ROUND: f32 = 28.0;
/// The strip kept free for a bar of the usual size.
const ROW_H: f32 = bar::H + 6.0;
const STRIP: f32 = ROW_H + MARGIN * 2.0 - 4.0;

// The bar has units of its own, `ctx.zoom` times as large as those of the interface. What is not `pub` here counts in
// them; everything others see is in units of the interface.

/// The strip kept free for the bar, and the least there is between its islands and the edges of the screen.
pub fn strip(ctx: Ctx) -> f32 {
    STRIP * ctx.zoom
}
pub fn margin(ctx: Ctx) -> f32 {
    MARGIN * ctx.zoom
}
/// The other way round. Without the last bits, or a text could be a hair too wide for its place.
fn whole(v: f32) -> f32 {
    (v * 256.0).round() / 256.0
}
/// Do something in the units of the bar.
fn on_bar<T>(ctx: &mut Ctx, f: impl FnOnce(&mut Ctx) -> T) -> T {
    let mut own = ctx.inside(ctx.zoom);
    let out = f(&mut own);
    ctx.apps = own.apps;
    out
}
fn large(z: f32, r: Rect) -> Rect {
    rect(whole(r.x * z), whole(r.y * z), whole(r.w * z), whole(r.h * z))
}
fn all_large(z: f32, v: Vec<(Island, Rect)>) -> Vec<(Island, Rect)> {
    v.into_iter().map(|(i, r)| (i, large(z, r))).collect()
}

/// Places in units of the interface, on a screen of `w`×`h` such units. Fills in `ctx.apps`.
/// `grown`: an island that has turned into a panel of that size; the others make room for it.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    let _scr = st.on_screen(ctx.monitor);
    let z = ctx.zoom;
    let grown = grown.map(|(i, s)| (i, (s.0 / z, s.1 / z)));
    all_large(z, on_bar(ctx, |ctx| lay(st, sh, ctx, grown, true).0))
}
/// The islands that are switched on but find no room on one of the screens with a bar.
pub fn left_out(st: &State, sh: &Shared) -> Vec<Island> {
    let mut out: Vec<Island> = vec![];
    for (n, m) in st.monitors.iter().enumerate() {
        if n > 0 && !st.cfg.bar.all_screens {
            break;
        }
        let k = m.scale * st.cfg.general.size.factor();
        let ctx = Ctx { apps: 0, monitor: m.id, w: m.w as f32 / k, h: m.h as f32 / k, zoom: st.scale_on(m.id) };
        out.extend(missing(st, sh, ctx).into_iter().filter(|i| !out.contains(i)).collect::<Vec<_>>());
    }
    out
}
fn missing(st: &State, sh: &Shared, mut ctx: Ctx) -> Vec<Island> {
    let there = islands(st, sh, &mut ctx, None);
    // These come and go by themselves.
    let quiet = |i: Island| matches!(i, Island::Tray | Island::Language | Island::Discord);
    st.cfg.bar.order.iter().copied().filter(|i| !quiet(*i) && st.cfg.bar.shows(*i) && !there.iter().any(|p| p.0 == *i)).collect()
}
/// How much of a panel that has an island in it is the island's.
pub fn head(ctx: Ctx, i: Island) -> f32 {
    top(i) * ctx.zoom
}
fn top(i: Island) -> f32 {
    if i == Island::Pill { bar::PILL_H - 4.0 } else { bar::H - 4.0 }
}
/// What is left of a screen for the page of a panel around that island.
pub fn beside(st: &State, ctx: Ctx, i: Island) -> Ctx {
    let (dx, dy) = st.edge_on(ctx.monitor).xy(0.0, head(ctx, i));
    Ctx { w: ctx.w - dx, h: ctx.h - dy, ..ctx }
}
/// The line all islands have their middle on.
fn line(edge: Edge, depth: f32) -> f32 {
    if edge.far() { depth - MARGIN - ROW_H / 2.0 } else { MARGIN + ROW_H / 2.0 }
}
/// Swap the placement axes for a column. Views themselves always draw upright.
fn axes(edge: Edge, r: Rect) -> Rect {
    if edge.vertical() { rect(r.y, r.x, r.h, r.w) } else { r }
}

/// The same with a panel of size `s` that the glass of an island turns into, while what is on it stays at the edge
/// of the panel. Also where the page of that panel goes. The others part; those for whom there is no
/// room are gone until it closes.
pub fn around(st: &State, sh: &Shared, ctx: &mut Ctx, i: Island, s: (f32, f32)) -> Option<(Vec<(Island, Rect)>, Rect)> {
    let _scr = st.on_screen(ctx.monitor);
    let z = ctx.zoom;
    on_bar(ctx, |ctx| around_own(st, sh, ctx, i, (s.0 / z, s.1 / z))).map(|(all, page)| (all_large(z, all), large(z, page)))
}
fn around_own(st: &State, sh: &Shared, ctx: &mut Ctx, i: Island, s: (f32, f32)) -> Option<(Vec<(Island, Rect)>, Rect)> {
    let edge = st.edge_on(ctx.monitor);
    let (length, depth) = edge.xy(s.0, s.1);
    let room = edge.along(ctx.h, ctx.w) - 2.0 * (MARGIN + (ROW_H - bar::H) / 2.0);
    let across = (depth + top(i)).min(room);
    let (w, h) = bar::size(st, sh, *ctx, i);
    let (long, thick) = edge.xy(w, h);
    // With many apps the icons can span more than the page.
    let grown = Some((i, edge.xy(length.max(long), across)));
    let (mut all, start) = lay(st, sh, ctx, grown, true);
    let line = line(edge, edge.along(ctx.h, ctx.w));
    let own = all.iter_mut().find(|p| p.0 == i)?;
    let full = axes(edge, own.1);
    // The icons of the apps are centred on their panel, also when the neighbours leave it no room to grow evenly.
    // Anything else stays under the pointer.
    let at = if i == Island::Apps {
        (full.cx() - long / 2.0).round().clamp(full.x, (full.right() - long).max(full.x))
    } else {
        start.clamp(full.x, (full.right() - long).max(full.x))
    };
    own.1 = axes(edge, rect(at, line - thick / 2.0, long, thick));
    let page = rect(full.x, if edge.far() { full.y } else { full.y + top(i) }, full.w, full.h - top(i));
    Some((all, axes(edge, page)))
}
/// What is left of a screen for a panel before the row.
pub fn clear(st: &State, ctx: Ctx) -> Ctx {
    let (dx, dy) = st.edge_on(ctx.monitor).xy(0.0, (ROW_H + GAP) * ctx.zoom);
    Ctx { w: ctx.w - dx, h: ctx.h - dy, ..ctx }
}
/// Another way: nobody moves, the panel comes out of the island towards the screen and stops before the row.
pub fn before(st: &State, sh: &Shared, ctx: &mut Ctx, i: Island, s: (f32, f32)) -> Option<(Vec<(Island, Rect)>, Rect)> {
    let _scr = st.on_screen(ctx.monitor);
    let z = ctx.zoom;
    on_bar(ctx, |ctx| before_own(st, sh, ctx, i, (s.0 / z, s.1 / z))).map(|(all, page)| (all_large(z, all), large(z, page)))
}
fn before_own(st: &State, sh: &Shared, ctx: &mut Ctx, i: Island, s: (f32, f32)) -> Option<(Vec<(Island, Rect)>, Rect)> {
    let edge = st.edge_on(ctx.monitor);
    let (length, depth) = edge.xy(s.0, s.1);
    let all = lay(st, sh, ctx, None, true).0;
    let own = axes(edge, all.iter().find(|p| p.0 == i)?.1);
    let (most, across) = edge.xy(ctx.w, ctx.h);
    let (most, off) = (most - 2.0 * MARGIN, MARGIN + ROW_H + GAP);
    // Its line is straight where the island meets it.
    let long = length.max(own.w + 2.0 * ROUND).min(most);
    let deep = depth.min((across - off - MARGIN).max(1.0));
    let x = (own.cx() - long / 2.0).round().clamp(MARGIN, MARGIN + most - long);
    Some((all, axes(edge, rect(x, if edge.far() { across - off - deep } else { off }, long, deep))))
}
/// The places, and where the one that has grown would begin if it had not. Without `part` it has not yet: this is the
/// row it is about to grow in.
fn lay(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>, part: bool) -> (Vec<(Island, Rect)>, f32) {
    let _scr = st.on_screen(ctx.monitor);
    let edge = st.edge_on(ctx.monitor);
    let (length, depth) = edge.xy(ctx.w, ctx.h);
    let gap = st.cfg.bar.gap;
    let grown = grown.map(|(i, s)| {
        let (w, h) = edge.xy(s.0, s.1);
        let s = if edge.vertical() { (w.min(length - 2.0 * MARGIN), h.min(depth - 2.0 * MARGIN - (ROW_H - bar::H) / 2.0)) } else { (w, h) };
        (i, s)
    });
    let span = |ctx, i| {
        let (w, h) = bar::size(st, sh, ctx, i);
        edge.along(w, h)
    };
    // A dormant call must not change which widgets fit on a narrow screen.
    let order: Vec<_> = st.cfg.bar.order.iter().copied().filter(|i| *i != Island::Discord || st.discord.active() && st.cfg.bar.discord == smooth_core::config::DiscordPlace::Island).collect();
    let mid = order.iter().position(|i| *i == Island::Pill).unwrap_or(0);
    // One that was taken off the bar is there only as long as a panel grows out of it. The pill also comes
    // when it has something to say, but not next to an open panel: that would have to move aside.
    let here = |i: &&Island| !st.cfg.bar.hidden.contains(i) || grown.map_or(**i == Island::Pill && st.speaks(), |g| g.0 == **i);
    let mut items: Vec<_> = order.iter().filter(here).map(|i| Item { kind: *i, w: if *i == Island::Apps { 0.0 } else { span(*ctx, *i) } }).collect();
    // Keep the user's position in the order even when all favourite apps are closed.
    // With one language there is nothing to show or to change.
    items.retain(|i| !matches!(i.kind, Island::Tray | Island::Language) || i.w > 0.0);
    // The apps take what the others leave.
    let n = st.tasks_on(ctx.monitor).len();
    loop {
        let others: f32 = items.iter().filter(|i| i.kind != Island::Apps).map(|i| i.w + gap).sum();
        let (least, room) = (10.0 + bar::SLOT, length - MARGIN * 2.0 - others);
        ctx.apps = fit_apps(n, bar::SLOT, least, room);
        if ctx.apps >= n.min(4) && room >= least {
            break;
        }
        // Too tight: apps matter more than the widgets, and those furthest from the pill go first.
        let far = |i: &Item<Island>| order.iter().position(|o| *o == i.kind).unwrap_or(mid).abs_diff(mid);
        // The shortcut can open Notes on a screen too small for its resting island.
        // Leave the host in the row until grow() has made space for the page.
        let notes = matches!(grown, Some((Island::Notes, _)));
        let Some(out) = items.iter().filter(|i| !i.kind.fixed() && !(notes && i.kind == Island::Notes)).max_by_key(|i| far(i)).map(|i| i.kind) else { break };
        items.retain(|i| i.kind != out);
    }
    for i in items.iter_mut().filter(|i| i.kind == Island::Apps) {
        i.w = span(*ctx, Island::Apps);
    }
    let mut placed = row(&items, length, gap);
    match st.cfg.bar.centred() {
        Centre::Row => {}
        Centre::Apps => centre_on(&mut placed, Island::Apps, length, MARGIN),
        Centre::Pill => centre_on(&mut placed, Island::Pill, length, MARGIN),
        Centre::Status => centre_on(&mut placed, Island::Status, length, MARGIN),
    }
    let mut was = 0.0;
    let grown = grown.filter(|_| part);
    if let Some((i, s)) = grown {
        // The middle of it stays where it is: the others part to both sides alike, and the row keeps its centre.
        was = placed.iter().find(|p| p.kind == i).map_or(0.0, |p| p.x);
        placed = grow(&placed, i, s.0, 0.5, length, gap, MARGIN);
    }
    let line = line(edge, depth);
    let place = |p: Placed<Island>| {
        // What opens around the pill begins where the pill does at its usual size, also when that is small just now.
        let rest = if p.kind == Island::Pill && (!st.small() || grown.is_some_and(|g| g.0 == p.kind)) { bar::PILL_H } else { bar::H };
        let h = match grown {
            Some((i, s)) if i == p.kind => s.1,
            _ if p.kind == Island::Pill && edge.vertical() => bar::size(st, sh, *ctx, p.kind).0,
            _ if p.kind == Island::Pill => bar::pill_height(st),
            _ => bar::H,
        };
        // Panels grow away from the edge.
        let y = if edge.far() { line + rest / 2.0 - h } else { line - rest / 2.0 };
        (p.kind, axes(edge, rect(p.x, y, p.w, h)))
    };
    (placed.into_iter().map(place).collect(), was)
}

/// Keep the whole row clear, including any notification extending into the screen.
pub fn popover_clear(st: &State, ctx: Ctx, from: Rect, size: (f32, f32), thickness: f32) -> Rect {
    let edge = st.edge_on(ctx.monitor);
    let (length, depth) = edge.xy(ctx.w, ctx.h);
    let (w, h) = edge.xy(size.0, size.1);
    let gap = if st.cfg.bar.magnify { 10.0 + 6.0 * ctx.zoom } else { 10.0 };
    let inset = margin(ctx) + thickness.max(bar::PILL_H * ctx.zoom) + gap;
    let w = w.min((length - 2.0 * MARGIN).max(1.0));
    let h = h.min((depth - inset - MARGIN).max(1.0));
    let x = (axes(edge, from).cx() - w / 2.0).clamp(MARGIN, (length - w - MARGIN).max(MARGIN));
    let y = if edge.far() { depth - inset - h } else { inset };
    axes(edge, rect(x, y, w, h))
}

#[cfg(test)]
fn popover(st: &State, ctx: Ctx, from: Rect, size: (f32, f32)) -> Rect {
    popover_clear(st, ctx, from, size, bar::pill_height(st) * ctx.zoom)
}

/// A panel of size `s` that floats next to `from`, away from the edge.
pub fn above(st: &State, ctx: Ctx, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let edge = st.edge_on(ctx.monitor);
    let (length, depth) = edge.xy(ctx.w, ctx.h);
    let from = axes(edge, from);
    let (w, h) = edge.xy(s.0, s.1);
    let w = w.min(length - 2.0 * MARGIN);
    let h = h.min(depth - 2.0 * MARGIN);
    let x = (from.cx() - w / 2.0).clamp(MARGIN, (length - w - MARGIN).max(MARGIN));
    let bar = (MARGIN + ROW_H) * ctx.zoom;
    let y = if edge.far() { from.y.min(depth - bar + 3.0) - gap - h } else { from.bottom().max(bar - 3.0) + gap };
    axes(edge, rect(x, y.clamp(MARGIN, (depth - h - MARGIN).max(MARGIN)), w, h))
}
/// Keep the neighbouring rows readable. On a narrow screen use the usual button placement.
pub fn by_row(st: &State, ctx: Ctx, panel: Rect, row: Rect, size: (f32, f32), gap: f32) -> Rect {
    let edge = st.edge_on(ctx.monitor);
    let left = if edge == Edge::Left { strip(ctx) } else { MARGIN };
    let right = ctx.w - if edge == Edge::Right { strip(ctx) } else { MARGIN };
    let (w, h) = size;
    let x = if panel.x - left > right - panel.right() { panel.x - gap - w } else { panel.right() + gap };
    let y = row.cy() - h * 0.5;
    if x >= left && x + w <= right && y >= MARGIN && y + h <= ctx.h - MARGIN {
        rect(x, y, w, h)
    } else {
        by_button(st, ctx, row, size, gap)
    }
}

/// Prefer the side facing into the screen. If there is no room, try
/// beside the button before ever allowing the popup to cover its source.
pub fn by_button(st: &State, ctx: Ctx, from: Rect, size: (f32, f32), gap: f32) -> Rect {
    if from.w <= 0.0 || from.h <= 0.0 {
        return at(st, ctx, from.x, from.y, size);
    }
    let edge = st.edge_on(ctx.monitor);
    let b = axes(edge, from);
    let (length, depth) = edge.xy(ctx.w, ctx.h);
    let (w, h) = edge.xy(size.0, size.1);
    let w = w.min((length - MARGIN * 2.0).max(1.0));
    let h = h.min((depth - MARGIN * 2.0).max(1.0));
    let fit = |v: f32, max: f32| v.clamp(MARGIN, max.max(MARGIN));
    let x = fit(b.cx() - w * 0.5, length - w - MARGIN);
    let y = fit(b.cy() - h * 0.5, depth - h - MARGIN);
    let lower = b.bottom() + gap;
    let upper = b.y - gap - h;
    let (first, last) = if edge.far() { (upper, lower) } else { (lower, upper) };
    let right = b.right() + gap;
    let left = b.x - gap - w;
    let (a, c) = if b.cx() >= length * 0.5 { (right, left) } else { (left, right) };
    let options = [(x, first), (a, y), (c, y), (x, last)];
    for (u, v) in options {
        if u >= MARGIN && u + w <= length - MARGIN && v >= MARGIN && v + h <= depth - MARGIN {
            return axes(edge, rect(u, v, w, h));
        }
    }
    // On very small screens keep the whole popup accessible and overlap
    // as little of the button as possible.
    let mut best = rect(x, y, w, h);
    let mut overlap = f32::INFINITY;
    for (u, v) in options {
        let r = rect(fit(u, length - w - MARGIN), fit(v, depth - h - MARGIN), w, h);
        let covered = (r.right().min(b.right()) - r.x.max(b.x)).max(0.0)
            * (r.bottom().min(b.bottom()) - r.y.max(b.y)).max(0.0);
        if covered < overlap {
            best = r;
            overlap = covered;
        }
    }
    axes(edge, best)
}

/// A menu at a point: beside the pointer, or next to the bar, never off the screen.
pub fn at(st: &State, ctx: Ctx, x: f32, y: f32, s: (f32, f32)) -> Rect {
    let edge = st.edge_on(ctx.monitor);
    let (along, across) = edge.xy(x, y);
    let (depth, strip) = (edge.along(ctx.h, ctx.w), strip(ctx));
    if if edge.far() { across > depth - strip } else { across < strip } {
        let from = axes(edge, rect(along, if edge.far() { depth - strip } else { strip }, 0.0, 0.0));
        return above(st, ctx, from, s, 4.0);
    }
    let top = if y + s.1 > ctx.h - MARGIN { y - s.1 } else { y };
    rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), top.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    rect(((ctx.w - s.0) / 2.0).round(), ((ctx.h - s.1) / 2.0 - 12.0).max(MARGIN).round(), s.0, s.1)
}

/// The settings, moved this far from the middle. All of them stay on the screen, clear of the bar even when
/// it has a notification to show.
pub fn desk(st: &State, ctx: Ctx, s: (f32, f32), by: (f32, f32)) -> Rect {
    let m = middle(ctx, s);
    let edge = st.edge_on(ctx.monitor);
    let pad = |side| if edge == side { strip(ctx) + MARGIN } else { MARGIN };
    // The bar sits above settings. When there is room, protect both the
    // left navigation rail and the right edge of the controls from that strip.
    let hold = |at: f32, by: f32, low: f32, high: f32| {
        // A fractional compact width can leave less than a pixel of slack.
        // Clamp the rounded position so rounding never pushes a control outside.
        if low <= high { (at + by).round().clamp(low, high) }
        else { (at + by).clamp(low.min(at), high.max(at)).round() }
    };
    rect(hold(m.x, by.0, pad(Edge::Left), ctx.w - s.0 - pad(Edge::Right)), hold(m.y, by.1, pad(Edge::Top), ctx.h - s.1 - pad(Edge::Bottom)), s.0, s.1)
}

/// The two panes move as one window, with a fixed gutter.
pub fn settings_desk(st: &State, ctx: Ctx, s: (f32, f32), by: (f32, f32)) -> Rect {
    desk(st, ctx, s, by)
}

/// Physical pixels on the virtual desktop. Keep the point in the title
/// bar under the pointer, even for screens above or left of the primary.
pub fn dragged_settings(cursor: (i32, i32), grip: (f32, f32), factor: f32) -> (i32, i32, f32) {
    (cursor.0 - (grip.0 * factor).round() as i32, cursor.1 - (grip.1 * factor).round() as i32, factor)
}

#[test]
fn desktop_drag_keeps_the_grip_across_seams() {
    for cursor in [(-90, -400), (0, 0), (1919, 900), (1921, 900), (3900, 100)] {
        for factor in [0.8, 1.0, 1.25, 1.5, 2.0] {
            let (x, y, _) = dragged_settings(cursor, (320.0, 20.0), factor);
            assert_eq!((x + (320.0 * factor).round() as i32, y + (20.0 * factor).round() as i32), cursor);
        }
    }
}

/// Where between its neighbours a new island grows from: `was` is where the islands are now, `places`
/// where they go.
pub fn sprout_along(was: &[(Island, Rect)], places: &[(Island, Rect)], i: Island, vertical: bool, gap: f32) -> f32 {
    let Some(at) = places.iter().position(|p| p.0 == i) else { return 0.0 };
    let now = |p: &(Island, Rect)| was.iter().find(|w| w.0 == p.0).map(|w| w.1);
    let left = places[..at].iter().rev().find_map(now).map(|r| if vertical { r.bottom() } else { r.right() });
    let right = places[at + 1..].iter().find_map(now).map(|r| if vertical { r.y } else { r.x });
    match (left, right) {
        (Some(l), Some(r)) => (l + r) / 2.0,
        (Some(l), None) => l + gap / 2.0,
        (None, Some(r)) => r - gap / 2.0,
        _ if vertical => places[at].1.cy(),
        _ => places[at].1.cx(),
    }
}

#[cfg(test)]
fn sprout(was: &[(Island, Rect)], places: &[(Island, Rect)], i: Island) -> f32 {
    sprout_along(was, places, i, false, GAP)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_compose::Gfx;
    fn screen(w: f32, h: f32) -> (Ctx, State) {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        (Ctx { apps: 0, monitor: 0, w, h, zoom: 1.0 }, State::new(Default::default(), look))
    }
    fn shared() -> Shared {
        Gfx::fonts().unwrap()
    }
    #[test]
    fn button_popups_stay_near_their_source_on_every_edge() {
        let (ctx, mut st) = screen(1419.0, 993.0);
        let size = (188.0, 235.0);
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            st.cfg.bar.edge = edge;
            let source = rect(1038.0, 615.0, 36.0, 36.0);
            let menu = by_button(&st, ctx, source, size, 7.0);
            match edge {
                Edge::Top => assert_eq!((menu.cx(), menu.y), (source.cx(), source.bottom() + 7.0)),
                Edge::Bottom => assert_eq!((menu.cx(), menu.bottom()), (source.cx(), source.y - 7.0)),
                Edge::Left => assert_eq!((menu.x, menu.cy()), (source.right() + 7.0, source.cy())),
                Edge::Right => assert_eq!((menu.right(), menu.cy()), (source.x - 7.0, source.cy())),
            }
            for x in [9.0, 680.0, 1374.0] {
                for y in [9.0, 470.0, 948.0] {
                    let b = rect(x, y, 36.0, 36.0);
                    let r = by_button(&st, ctx, b, size, 7.0);
                    assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() <= ctx.h - MARGIN);
                    assert!(r.bottom() + 7.0 <= y || r.y >= b.bottom() + 7.0 || r.right() + 7.0 <= x || r.x >= b.right() + 7.0);
                }
            }
            let point = rect(410.0, 310.0, 0.0, 0.0);
            assert_eq!(by_button(&st, ctx, point, size, 7.0), at(&st, ctx, point.x, point.y, size));
        }
    }

    #[test]
    fn the_settings_go_anywhere_but_off_the_screen() {
        let size = (crate::views::settings::W, crate::views::settings::H);
        for edge in [Edge::Top, Edge::Bottom] {
            for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1280.0, 720.0), (1097.0, 617.0)] {
                let (ctx, mut st) = screen(w, h);
                st.cfg.bar.edge = edge;
                let home = middle(ctx, size);
                assert_eq!(desk(&st, ctx, size, (0.0, 0.0)), home);
                for by in [(-9e3, -9e3), (9e3, 9e3), (-9e3, 9e3), (9e3, -9e3)] {
                    let r = desk(&st, ctx, size, by);
                    assert!((r.w, r.h) == size && r.x >= MARGIN.min(home.x) && r.right() <= (w - MARGIN).max(home.right()), "{r:?}");
                    let (top, bottom) = if edge == Edge::Top { (62.0, h - MARGIN) } else { (MARGIN, h - 62.0) };
                    assert!(r.y >= top.min(home.y) && r.bottom() <= bottom.max(home.bottom()), "{r:?}");
                }
            }
        }
        let (ctx, st) = screen(1920.0, 1080.0);
        let (home, r) = (middle(ctx, size), desk(&st, ctx, size, (-120.0, 75.0)));
        assert_eq!((r.x - home.x, r.y - home.y), (-120.0, 75.0));
    }
    #[test]
    fn settings_and_navigation_stay_clear_of_all_four_bar_edges() {
        let sh = shared();
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            for zoom in [0.6, 1.0, 1.5] {
                let (mut ctx, mut st) = screen(800.0, 600.0);
                ctx.zoom = zoom;
                st.cfg.bar.edge = edge;
                let view = crate::state::What::Settings(crate::state::Page::General);
                let size = crate::views::size(&st, &sh, ctx, &view);
                for by in [(0.0, 0.0), (-1e4, -1e4), (1e4, 1e4)] {
                    let r = desk(&st, ctx, size, by);
                    let space = match edge {
                        Edge::Top => r.y, Edge::Bottom => ctx.h - r.bottom(),
                        Edge::Left => r.x, Edge::Right => ctx.w - r.right(),
                    };
                    assert!(space >= strip(ctx), "{edge:?} {zoom} {r:?}");
                    assert!(r.x >= MARGIN && r.y >= MARGIN && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h - MARGIN);
                }
            }
        }
    }

    #[test]
    fn settings_fit_even_after_dragging_to_an_edge() {
        use crate::views::settings;
        for (w, h) in [(640.0, 480.0), (800.0, 600.0), (1097.0, 617.0), (1152.0, 864.0), (1920.0, 1080.0)] {
            let (mut ctx, mut st) = screen(w, h);
            for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
                st.cfg.bar.edge = edge;
                for scale in [0.6, 1.0, 1.5] {
                    ctx.zoom = scale;
                    let (width, height, zoom) = settings::fit(&st, ctx);
                    for by in [(0.0, 0.0), (-1e4, -1e4), (1e4, 1e4)] {
                        let r = settings_desk(&st, ctx, (width, height), by);
                        let left = r.x;
                        let pad = |e| MARGIN + if e == edge { strip(ctx) } else { 0.0 };
                        assert!(left >= pad(Edge::Left) - 0.51 && r.right() <= w - pad(Edge::Right) + 0.51, "{r:?} {edge:?}");
                        assert!(r.y >= pad(Edge::Top) - 0.51 && r.bottom() <= h - pad(Edge::Bottom) + 0.51);
                        assert!(settings::nav_width(width / zoom, height / zoom) < settings::inset(width / zoom, height / zoom));
                        assert!(width / zoom >= 775.99 && height / zoom >= 509.99);
                    }
                }
            }
        }
    }

    #[test]
    fn tray_only_takes_space_for_visible_pins() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let original = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        let mut icon = smooth_platform::tray::Icon::default();
        icon.pin_key = "app:chat:1".into();
        icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        st.tray.push(icon);
        let shown = islands(&st, &sh, &mut ctx, None);
        assert!(shown.iter().any(|(i, r)| *i == Island::Tray && r.w > 0.0));
        st.tray[0].hidden = true;
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        st.tray[0].hidden = false;
        assert_eq!(islands(&st, &sh, &mut ctx, None), shown);
        for i in 2..=30 {
            let mut other = st.tray[0].clone();
            other.pin_key = format!("app:chat:{i}");
            st.cfg.bar.toggle_tray_pin(&other.pin_key);
            st.tray.push(other);
        }
        let width = bar::size(&st, &sh, ctx, Island::Tray).0;
        assert!(width > 42.0 && width <= ctx.w * 0.2);
    }

    #[test]
    fn neighbours_make_room_for_an_open_panel() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for grown in [None, Some((Island::Pill, (456.0, 700.0))), Some((Island::Status, (384.0, 500.0)))] {
                let (mut ctx, st) = screen(w, h);
                let v = islands(&st, &sh, &mut ctx, grown);
                assert!(v.iter().any(|i| i.0 == Island::Pill));
                if let Some((i, s)) = grown {
                    let r = v.iter().find(|x| x.0 == i).unwrap().1;
                    assert_eq!((r.w, r.h), s);
                }
                for (i, r) in &v {
                    assert!(r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= h, "{i:?} {r:?} on {w}x{h}");
                }
            }
        }
    }
    #[test]
    fn every_island_opens_without_pushing_the_others_out() {
        let sh = shared();
        let sizes = [(Island::Disk, (330.0, 466.0)), (Island::Memory, (340.0, 420.0)), (Island::Cpu, (340.0, 420.0)), (Island::Ai, (404.0, 480.0)), (Island::Status, (384.0, 620.0)), (Island::ScreenTime, (350.0, 480.0))];
        for centre in [Centre::Row, Centre::Apps, Centre::Pill, Centre::Status] {
            for edge in [Edge::Top, Edge::Bottom] {
                let (mut ctx, mut st) = screen(1920.0, 1080.0);
                st.cfg.bar.order = vec![Island::Disk, Island::Memory, Island::Cpu, Island::Apps, Island::Pill, Island::Ai, Island::Status, Island::ScreenTime];
                (st.cfg.bar.centre, st.cfg.bar.edge) = (centre, edge);
                let rest = islands(&st, &sh, &mut ctx, None);
                for (i, s) in sizes.into_iter().filter(|g| rest.iter().any(|r| r.0 == g.0)) {
                    let v = islands(&st, &sh, &mut ctx, Some((i, s)));
                    let total: f32 = v.iter().map(|x| x.1.w + GAP).sum::<f32>() - GAP;
                    let r = v.iter().find(|x| x.0 == i).unwrap().1;
                    assert_eq!((r.w, r.h), s);
                    // It comes out of the line the islands are on.
                    let line = rest.iter().find(|x| x.0 == i).unwrap().1;
                    assert_eq!(if edge == Edge::Top { r.y } else { r.bottom() }, if edge == Edge::Top { line.y } else { line.bottom() });
                    assert!(v.len() == rest.len() || total + 100.0 > ctx.w - MARGIN * 2.0, "{i:?} pushed somebody out at {centre:?}: {total}");
                    for w in v.windows(2) {
                        assert!(w[0].1.right() < w[1].1.x, "{i:?}: they overlap");
                    }
                    assert!(v[0].1.x >= MARGIN && v.last().unwrap().1.right() <= ctx.w - MARGIN);
                }
            }
        }
    }
    #[test]
    fn what_opens_over_an_island_stays_with_it() {
        use crate::overlay::Panel;
        use crate::state::What;
        let sh = shared();
        for centre in [Centre::Row, Centre::Apps, Centre::Pill, Centre::Status] {
            let (mut ctx, mut st) = screen(2560.0, 1440.0);
            st.cfg.bar.order = vec![Island::Disk, Island::Memory, Island::Cpu, Island::Apps, Island::Pill, Island::Ai, Island::Status];
            st.cfg.bar.centre = centre;
            // Start is open, one of the others is clicked, and Start goes.
            let before = islands(&st, &sh, &mut ctx, Some((Island::Pill, (640.0, 740.0))));
            let after = islands(&st, &sh, &mut ctx, None);
            for i in [Island::Disk, Island::Memory, Island::Cpu, Island::Ai] {
                let at = |v: &[(Island, Rect)]| v.iter().find(|x| x.0 == i).unwrap().1;
                assert_ne!(at(&before).x, at(&after).x, "{i:?} did not move, so this shows nothing");
                let mut p = Panel::new(What::Widget(i), 1, at(&before));
                p.hold(before.iter().copied().filter(|b| b.0 != Island::Pill));
                p.follow(&after);
                assert_eq!(p.from, at(&after), "{i:?}");
                // A button in the island keeps its distance from the edge of it.
                let b = at(&before);
                let mut p = Panel::new(What::Widget(i), 1, rect(b.x + 12.0, b.y + 4.0, 20.0, 20.0));
                p.hold(before.iter().copied());
                p.follow(&after);
                assert_eq!(p.from.x, at(&after).x + 12.0);
            }
            // The point of a click on nothing stays where it is.
            let mut p = Panel::new(What::Widget(Island::Disk), 1, rect(3.0, 900.0, 0.0, 0.0));
            p.hold(before.iter().copied());
            p.follow(&after);
            assert_eq!((p.on, p.from.x), (None, 3.0));
        }
    }
    #[test]
    fn the_chosen_island_is_in_the_middle() {
        let sh = shared();
        for (centre, who) in [(Centre::Apps, Island::Apps), (Centre::Pill, Island::Pill), (Centre::Status, Island::Status)] {
            let (mut ctx, mut st) = screen(2560.0, 1440.0);
            st.cfg.bar.centre = centre;
            let v = islands(&st, &sh, &mut ctx, None);
            let r = v.iter().find(|x| x.0 == who).unwrap().1;
            assert!((r.cx() - ctx.w / 2.0).abs() <= 1.0, "{who:?} {r:?}");
        }
    }
    #[test]
    fn whatever_is_taken_off_nothing_collides() {
        use crate::overlay::{grows_from, hosted_by};
        use crate::state::{Quick, What};
        use crate::views;
        let sh = shared();
        let can = [Island::Disk, Island::Memory, Island::Cpu, Island::Status, Island::Pill, Island::Ai];
        let orders = [
            [Island::Disk, Island::Memory, Island::Cpu, Island::Status, Island::Pill, Island::Apps, Island::Ai],
            [Island::Apps, Island::Pill, Island::Status, Island::Ai, Island::Cpu, Island::Memory, Island::Disk],
            [Island::Pill, Island::Disk, Island::Status, Island::Memory, Island::Cpu, Island::Ai, Island::Apps],
        ];
        let panels = [What::Start, What::Home, What::Clips, What::Update, What::Quick(Quick::Main), What::Quick(Quick::Tray), What::Weather, What::Widget(Island::Disk), What::Widget(Island::Memory), What::Widget(Island::Ai)];
        let mut seen = 0;
        for order in orders {
            for off in 0..1 << can.len() {
                for (centre, edge) in [(Centre::Row, Edge::Top), (Centre::Apps, Edge::Bottom), (Centre::Pill, Edge::Top), (Centre::Status, Edge::Top)] {
                    let (mut ctx, mut st) = screen(1920.0, 1080.0);
                    (st.cfg.bar.order, st.cfg.bar.centre, st.cfg.bar.edge) = (order.to_vec(), centre, edge);
                    can.iter().enumerate().filter(|(n, _)| off >> n & 1 == 1).for_each(|(_, i)| st.cfg.bar.show(*i, false));
                    let names = |v: &[(Island, Rect)]| v.iter().map(|x| x.0).collect::<Vec<_>>();
                    let fits = |v: &[(Island, Rect)], what: &str| {
                        assert!(v.windows(2).all(|w| (w[1].1.x - w[0].1.right() - GAP).abs() < 0.1), "{what}: {v:?}");
                        assert!(v[0].1.x >= MARGIN && v[v.len() - 1].1.right() <= 1920.0 - MARGIN + 0.1, "{what}: {v:?}");
                    };
                    let rest = islands(&st, &sh, &mut ctx, None);
                    assert_eq!(names(&rest), st.cfg.bar.shown());
                    fits(&rest, "at rest");
                    for w in &panels {
                        let size = views::size(&st, &sh, ctx, w);
                        // The glass of an island turns into it, and what is on that stays where it was.
                        assert_eq!(grows_from(&st, w), None, "{w:?} takes an island away");
                        let host = hosted_by(&st, w).unwrap();
                        assert!(st.cfg.bar.shows(host), "{w:?} lies around {host:?}, which is not there");
                        let of = |v: &[(Island, Rect)]| v.iter().find(|x| x.0 == host).unwrap().1;
                        let (open, page) = around(&st, &sh, &mut ctx, host, size).unwrap();
                        assert_eq!(names(&open), names(&rest), "{w:?} pushes somebody out or lets somebody in");
                        let (was, now, head) = (of(&rest), of(&open), head(ctx, host));
                        let full = if edge == Edge::Top { rect(page.x, page.y - head, page.w, page.h + head) } else { rect(page.x, page.y, page.w, page.h + head) };
                        assert!(now.x >= full.x && now.right() <= full.right() && (now.y, now.w, now.h) == (was.y, was.w, was.h), "{w:?}: {now:?} in {full:?}");
                        assert!(if edge == Edge::Top { now.y == full.y } else { now.bottom() == full.bottom() }, "{w:?}: {now:?} in {full:?}");
                        assert!((page.w, page.h) == (size.0.max(was.w), size.1) && full.y >= MARGIN && full.bottom() <= 1080.0 - MARGIN, "{w:?}: {page:?}");
                        fits(&open.iter().map(|(i, r)| (*i, if *i == host { full } else { *r })).collect::<Vec<_>>(), &format!("{w:?}"));
                        // The apps go to the middle of their panel. The rest does not move, unless at the edge of the screen.
                        if host == Island::Apps {
                            assert!((now.cx() - full.cx()).abs() <= 0.6, "{w:?}: {now:?} off the middle of {full:?}");
                        } else {
                            assert!(now.x == was.x || full.x <= MARGIN + 400.0 || full.right() >= 1500.0, "{w:?}: {was:?} to {now:?}");
                        }
                        // The volume, a message or a timer: nothing that is open moves.
                        let mut st = State::new(st.cfg.clone(), st.look);
                        st.volume_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
                        if !st.cfg.bar.shows(Island::Pill) {
                            assert_eq!(around(&st, &sh, &mut ctx, host, size), Some((open, page)), "{w:?}");
                            assert!(names(&islands(&st, &sh, &mut ctx, None)).contains(&Island::Pill), "it can be seen as soon as there is room");
                        }
                        seen += 1;
                    }
                }
            }
        }
        assert_eq!(seen, 3 * 64 * 4 * 10);
    }
    #[test]
    fn what_opens_grows_out_of_its_island_and_only_who_has_no_room_is_gone_meanwhile() {
        use crate::state::{Quick, What};
        use crate::views;
        let sh = shared();
        let (mut parted, mut out) = (0, 0);
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            for (w, h) in [(2560.0, 1440.0), (1920.0, 1080.0), (1536.0, 864.0), (1280.0, 720.0)] {
                for (zoom, gap) in [(1.0, 8.0), (0.6, 0.0), (1.5, 30.0), (1.25, 8.0)] {
                    let (mut ctx, mut st) = screen(w, h);
                    ctx.zoom = zoom;
                    (st.cfg.bar.edge, st.cfg.bar.scale, st.cfg.bar.gap) = (edge, zoom, gap);
                    st.tasks = (0..9).map(|i| smooth_core::tasks::Task { id: i.to_string(), pinned: true, windows: vec![] }).collect();
                    let rest = islands(&st, &sh, &mut ctx, None);
                    let near = |a: f32, b: f32| (a - b).abs() < 0.1;
                    for w in [What::Start, What::Home, What::Quick(Quick::Main), What::Quick(Quick::Sound), What::Weather, What::Widget(Island::Disk), What::Widget(Island::Memory)] {
                        let host = crate::overlay::hosted_by(&st, &w).unwrap();
                        // On a narrow screen some have no place even before.
                        if !rest.iter().any(|x| x.0 == host) {
                            continue;
                        }
                        let at = format!("{w:?} at {edge:?}, {zoom} and {gap}, {}", ctx.w);
                        let size = views::size(&st, &sh, beside(&st, ctx, host), &w);
                        let along = |r: Rect| (axes(edge, r).x, axes(edge, r).right());
                        let (open, page) = around(&st, &sh, &mut ctx, host, size).unwrap();
                        // Whoever is there is as large as before, and in the same order.
                        let mut left = rest.iter();
                        for (i, r) in &open {
                            let was = left.find(|x| x.0 == *i).unwrap_or_else(|| panic!("{at}: {i:?} came from nowhere")).1;
                            assert!(near(r.w, was.w) && near(r.h, was.h), "{at}: {i:?} has changed");
                        }
                        let (own, was) = (open.iter().find(|x| x.0 == host).unwrap().1, rest.iter().find(|x| x.0 == host).unwrap().1);
                        assert!(near(axes(edge, own).y, axes(edge, was).y), "{at}: it left its line");
                        let (a, long) = (along(page), edge.along(ctx.w, ctx.h));
                        assert!(along(own).0 >= a.0 - 0.1 && along(own).1 <= a.1 + 0.1, "{at}: {own:?} beside {page:?}");
                        assert!(a.0 >= MARGIN * zoom - 0.1 && a.1 <= long - MARGIN * zoom + 0.1, "{at}: {page:?}");
                        let deep = axes(edge, page);
                        assert!(deep.y >= -0.1 && deep.bottom() <= edge.along(ctx.h, ctx.w) + 0.1, "{at}: {page:?}");
                        // It touches the island: no neck between them.
                        let (line, head) = (axes(edge, own), head(ctx, host));
                        assert!(if edge.far() { deep.bottom() + head >= line.y } else { deep.y - head <= line.bottom() }, "{at}: {page:?} off {own:?}");
                        // And lies on nobody.
                        for (i, r) in open.iter().filter(|x| x.0 != host) {
                            assert!(along(*r).1 <= a.0 - gap * zoom + 0.1 || along(*r).0 >= a.1 + gap * zoom - 0.1, "{at}: {page:?} on {i:?} {r:?}");
                        }
                        let all: f32 = rest.iter().filter(|x| x.0 != host).map(|x| along(x.1).1 - along(x.1).0 + gap * zoom).sum();
                        if open.len() == rest.len() {
                            parted += 1;
                        } else {
                            out += 1;
                            assert!(all + a.1 - a.0 > long - 2.0 * MARGIN * zoom - 0.1, "{at}: there was room for everybody, but {open:?}");
                        }
                        // Everybody is back as soon as it closes.
                        assert_eq!(islands(&st, &sh, &mut ctx, None), rest, "{at}");
                    }
                }
            }
        }
        assert!(parted > 100 && out > 100, "{parted} {out}: both are to be seen here");
    }
    #[test]
    fn the_bar_is_as_large_as_asked_for_on_every_side() {
        let sh = shared();
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            let (mut ctx, mut st) = screen(1920.0, 1080.0);
            st.cfg.bar.edge = edge;
            st.tasks = (0..5).map(|i| smooth_core::tasks::Task { id: i.to_string(), pinned: true, windows: vec![] }).collect();
            let usual = islands(&st, &sh, &mut ctx, None);
            for zoom in [0.6, 0.8, 1.5] {
                ctx.zoom = zoom;
                for gap in [0.0, 8.0, 30.0] {
                    st.cfg.bar.gap = gap;
                    let v = islands(&st, &sh, &mut ctx, None);
                    let fits = |v: &[(Island, Rect)]| {
                        for (i, r) in v {
                            assert!(r.x >= 0.0 && r.y >= 0.0 && r.right() <= ctx.w && r.bottom() <= ctx.h, "{i:?} {r:?} at {edge:?}");
                        }
                        assert!(v.windows(2).all(|p| (axes(edge, p[1].1).x - axes(edge, p[0].1).right() - gap * zoom).abs() < 0.1), "{edge:?} {zoom} {gap}: {v:?}");
                    };
                    fits(&v);
                    for (i, r) in &v {
                        let Some((_, was)) = usual.iter().find(|x| x.0 == *i) else { continue };
                        assert!((r.w - was.w * zoom).abs() < 0.1 && (r.h - was.h * zoom).abs() < 0.1, "{i:?} at {edge:?}, {zoom}: {r:?} of {was:?}");
                    }
                    // Windows end where the bar does, and a popover stays clear of it.
                    let (from, line) = (v[0].1, strip(ctx));
                    let tip = axes(edge, popover(&st, ctx, from, (220.0, 30.0)));
                    assert!(if edge.far() { tip.bottom() <= edge.along(ctx.h, ctx.w) - line + 10.0 * zoom } else { tip.y >= line - 10.0 * zoom }, "{edge:?} {zoom}: {tip:?}");
                }
                st.cfg.bar.gap = 8.0;
            }
        }
    }
    #[test]
    fn whatever_an_island_tells_its_panel_stays_where_it_is() {
        use crate::state::What;
        use crate::views;
        use smooth_core::config::Music;
        let sh = shared();
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            for (w, h) in [(1920.0, 1080.0), (1280.0, 720.0)] {
                for music in [Music::Full, Music::Small] {
                    let (mut ctx, mut st) = screen(w, h);
                    (st.cfg.bar.edge, st.cfg.bar.music) = (edge, music);
                    let size = views::size(&st, &sh, beside(&st, ctx, Island::Pill), &What::Home);
                    let mut open = |st: &State| {
                        let _laid = st.on_panel(true);
                        let (all, page) = around(st, &sh, &mut ctx, Island::Pill, size).unwrap();
                        let own = all.iter().find(|x| x.0 == Island::Pill).unwrap().1;
                        let (dx, dy) = edge.xy(0.0, head(ctx, Island::Pill));
                        let full = rect(page.x - if edge.far() { 0.0 } else { dx }, page.y - if edge.far() { 0.0 } else { dy }, page.w + dx, page.h + dy);
                        assert!(own.x >= full.x && own.y >= full.y && own.right() <= full.right() && own.bottom() <= full.bottom(), "{edge:?}: {own:?} in {full:?}");
                        assert!(full.x >= MARGIN && full.y >= MARGIN && full.right() <= w - MARGIN && full.bottom() <= h - MARGIN, "{edge:?}: {full:?}");
                        // Nothing of the page is cut off.
                        assert!(page.w >= size.0 && page.h >= size.1, "{edge:?}: {page:?} for {size:?}");
                        // It does not reach far into the page.
                        assert!(edge.along(own.h, own.w) <= bar::PILL_H, "{edge:?}: {own:?}");
                        (axes(edge, page).y, axes(edge, page).h)
                    };
                    let calm = open(&st);
                    st.volume_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
                    assert_eq!(open(&st), calm, "{edge:?}: the volume");
                    assert!(!edge.vertical() || st.pill() == crate::state::Pill::Volume, "it waits only for as long as it is asked to");
                }
            }
        }
    }
    #[test]
    fn an_island_arrives_without_covering_its_neighbours() {
        let sh = shared();
        let all = [Island::Disk, Island::Memory, Island::Cpu, Island::Apps, Island::Pill, Island::Status, Island::Ai];
        let mut seen = 0;
        for off in 1..1u32 << all.len() {
            for centre in [Centre::Row, Centre::Apps, Centre::Status] {
                let (mut ctx, mut st) = screen(1920.0, 1080.0);
                (st.cfg.bar.order, st.cfg.bar.centre) = (all.to_vec(), centre);
                let after = islands(&st, &sh, &mut ctx, None);
                all.iter().enumerate().filter(|(n, _)| off >> n & 1 == 1).for_each(|(_, i)| st.cfg.bar.show(*i, false));
                let before = islands(&st, &sh, &mut ctx, None);
                // All on one spring: so far have they come, a little too far at the end of a swing.
                for p in [0.0, 0.05, 0.2, 0.5, 0.8, 1.0, 1.08] {
                    let on = |a: f32, b: f32| a + (b - a) * p;
                    let now: Vec<(f32, f32)> = after
                        .iter()
                        .map(|(i, r)| match before.iter().find(|b| b.0 == *i) {
                            Some((_, b)) => (on(b.x, r.x), on(b.right(), r.right())),
                            None => {
                                let from = sprout(&before, &after, *i);
                                (on(from, r.x), on(from, r.right()))
                            }
                        })
                        .collect();
                    assert!(now.windows(2).all(|w| w[1].0 - w[0].1 > -0.01), "{off:b} {centre:?} {p}: {now:?}");
                    seen += 1;
                }
            }
        }
        assert_eq!(seen, 127 * 3 * 7);
    }
    #[test]
    fn the_language_is_there_when_there_is_a_choice() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let mut width = |st: &State| islands(st, &sh, &mut ctx, None).into_iter().find(|i| i.0 == Island::Language).map(|i| i.1.w);
        assert_eq!(width(&st), None);
        st.languages = [0x0419_0419, 0x0409_0409].map(smooth_platform::lang::Language::new).to_vec();
        let first = width(&st).unwrap();
        st.language = 1;
        assert_eq!(width(&st), Some(first), "nothing moves when it changes");
        assert!((40.0..60.0).contains(&first), "{first}");
        st.languages.truncate(1);
        st.language = 0;
        assert_eq!(width(&st), None);
    }
    #[test]
    fn downloads_take_one_slot_on_every_edge_only_while_active() {
        let sh = shared();
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            let (ctx, mut st) = screen(1920.0, 1080.0);
            st.cfg.bar.edge = edge;
            let size = |st: &State| bar::size(st, &sh, ctx, Island::Status);
            let idle = size(&st);
            st.transfers.push(smooth_platform::downloads::Download {
                name: "file".into(), source: None, folder: String::new(), received: 1234, total: None,
            });
            let active = size(&st);
            assert!(edge.along(active.0, active.1) > edge.along(idle.0, idle.1));
            assert!(!bar::download_tip(&st).contains('%'));
            st.transfers.push(smooth_platform::downloads::Download {
                name: "game".into(), source: Some("Steam"), folder: String::new(), received: 1, total: Some(4),
            });
            assert_eq!(size(&st), active);
            assert!(bar::download_tip(&st).contains("25%"));
            st.cfg.bar.show_downloads = false;
            assert_eq!(size(&st), idle);
        }
    }

    #[test]
    fn resting_islands_share_one_thickness() {
        use smooth_core::config::Music;
        let sh = shared();
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            let (mut ctx, mut st) = screen(2560.0, 1440.0);
            st.cfg.bar.edge = edge;
            for music in [Music::Full, Music::Small, Music::Cover, Music::Dots] {
                st.cfg.bar.music = music;
                for zoom in [0.95, 1.0, 1.1, 1.25, 1.5] {
                    ctx.zoom = zoom;
                    let row = islands(&st, &sh, &mut ctx, None);
                    assert!(row.iter().any(|(i, _)| *i == Island::Pill));
                    for (_, r) in row {
                        assert_eq!(axes(edge, r).h, whole(bar::H * zoom), "{edge:?} {r:?}");
                    }
                }
            }
        }
    }
    #[test]
    fn small_music_opens_up_when_there_is_news() {
        use smooth_core::config::Music;
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let track = smooth_platform::media::Track { title: "A rather long title of a song".into(), artist: "Somebody".into(), cover: None, playing: true, position: 0.0, duration: 0.0, at: std::time::Instant::now(), can_next: false, can_prev: false, can_seek: false, shuffle: None, repeat: None, can_shuffle: false, can_repeat: false, sources: 1, app: String::new() };
        let clock = islands(&st, &sh, &mut ctx, None).into_iter().find(|i| i.0 == Island::Status).unwrap().1;
        for track in [None, Some(track)] {
            st.track = track;
            let mut pill = |st: &State| islands(st, &sh, &mut ctx, None).into_iter().find(|i| i.0 == Island::Pill).unwrap().1;
            st.cfg.bar.music = Music::Full;
            let full = pill(&st);
            assert_eq!((full.y, full.h), (clock.y, clock.h));
            st.cfg.bar.music = Music::Small;
            let small = pill(&st);
            assert!(full.w > 100.0 && full.h == bar::PILL_H, "{full:?}");
            assert!((small.y, small.h) == (clock.y, clock.h) && small.w > small.h && small.w < 60.0, "as tall as the others: {small:?} {clock:?}");
            st.volume_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
            let loud = pill(&st);
            assert!(loud.w > 150.0);
            st.cfg.bar.music = Music::Full;
            assert_eq!(pill(&st), loud, "what is told looks the same either way");
            st.volume_until = None;
        }
    }
    #[test]
    fn side_bars_fit_the_column_and_open_towards_the_screen() {
        let sh = shared();
        for edge in [Edge::Left, Edge::Right] {
            for (w, h) in [(1920.0, 1080.0), (800.0, 600.0), (540.0, 960.0)] {
                let (mut ctx, mut st) = screen(w, h);
                st.cfg.bar.edge = edge;
                st.cfg.bar.order = Island::ALL.to_vec();
                st.tasks = (0..40).map(|i| smooth_core::tasks::Task { id: i.to_string(), pinned: true, windows: vec![] }).collect();
                let fits = |v: &[(Island, Rect)]| {
                    assert!(v.iter().all(|(_, r)| r.x >= MARGIN && r.y >= MARGIN && r.right() <= w - MARGIN && r.bottom() <= h - MARGIN), "{v:?}");
                    assert!(v.windows(2).all(|pair| (pair[1].1.y - pair[0].1.bottom() - GAP).abs() < 0.1), "{v:?}");
                };
                let rest = islands(&st, &sh, &mut ctx, None);
                fits(&rest);
                let apps = rest.iter().find(|i| i.0 == Island::Apps).unwrap().1;
                assert_eq!((apps.w, apps.h), (bar::H, 10.0 + (ctx.apps + 2) as f32 * bar::SLOT));
                for (i, from) in &rest {
                    let open = islands(&st, &sh, &mut ctx, Some((*i, (340.0, 450.0))));
                    fits(&open);
                    let panel = open.iter().find(|p| p.0 == *i).unwrap().1;
                    assert_eq!((panel.w, panel.h), (340.0, 450.0));
                    assert!(if edge.far() { panel.right() == from.right() } else { panel.x == from.x });
                    let tip = above(&st, ctx, *from, (220.0, 30.0), 9.0);
                    assert!(if edge.far() { tip.right() < from.x } else { tip.x > from.right() });
                }
                // With so many there is no room for all: the window opens around its island, and the rest are gone.
                let (open, page) = around(&st, &sh, &mut ctx, Island::Apps, (640.0, 460.0)).unwrap();
                assert!(open.len() < rest.len() && open.iter().any(|x| x.0 == Island::Apps));
                assert!(page.x >= MARGIN && page.right() <= w - MARGIN && page.y >= MARGIN && page.bottom() <= h - MARGIN);
                let (open, page) = before(&st, &sh, &mut ctx, Island::Apps, (640.0, 460.0)).unwrap();
                assert_eq!(open, rest);
                assert!(apps.y >= page.y && apps.bottom() <= page.bottom());
                assert!(open.iter().all(|(_, r)| if edge.far() { page.right() + GAP <= r.x } else { page.x >= r.right() + GAP }));
                assert!(page.x >= MARGIN && page.right() <= w - MARGIN);
                let menu = at(&st, ctx, apps.cx(), apps.cy(), (200.0, 280.0));
                assert!(if edge.far() { menu.right() < apps.x } else { menu.x > apps.right() });
            }
        }
    }

    #[test]
    fn on_the_side_new_islands_sprout_between_their_vertical_neighbours() {
        let before = [(Island::Apps, rect(11.0, 60.0, 40.0, 52.0)), (Island::Status, rect(11.0, 120.0, 40.0, 68.0))];
        let after = [before[0], (Island::Sound, rect(11.0, 98.0, 40.0, 50.0)), before[1]];
        assert_eq!(sprout_along(&before, &after, Island::Sound, true, GAP), 116.0);
    }

    #[test]
    fn popovers_clear_the_bar_on_both_edges() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (800.0, 600.0), (540.0, 960.0)] {
            let (mut ctx, mut st) = screen(w, h);
            for edge in [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right] {
                st.cfg.bar.edge = edge;
                let row = islands(&st, &sh, &mut ctx, None);
                for (_, from) in &row {
                    for size in [(640.0, 740.0), (800.0, 478.0), (384.0, 500.0)] {
                        let r = popover(&st, ctx, *from, size);
                        assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= MARGIN && r.bottom() <= h - MARGIN, "{r:?} on {w}x{h}");
                        for (_, island) in &row {
                            match edge {
                                Edge::Bottom => assert!(r.bottom() + 10.0 <= island.y),
                                Edge::Top => assert!(r.y >= island.bottom() + 10.0),
                                Edge::Left => assert!(r.x >= island.right() + 10.0),
                                Edge::Right => assert!(r.right() + 10.0 <= island.x),
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn start_and_search_share_an_anchor() {
        let (ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.magnify = false;
        let button = rect(902.0, 1033.0, 36.0, 32.0);
        for size in [(640.0, 615.0), (800.0, 478.0)] {
            let r = popover(&st, ctx, button, size);
            assert_eq!((r.w, r.h), size);
            assert_eq!(r.cx(), button.cx());
            assert_eq!(r.bottom(), ctx.h - MARGIN - bar::PILL_H - 10.0);
        }
    }
    #[test]
    fn a_full_bar_gives_up_widgets_before_apps() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        st.cfg.bar.order = Island::ALL.to_vec();
        for w in [1920.0, 1366.0, 1080.0, 800.0] {
            let mut ctx = screen(w, 900.0).0;
            let v = islands(&st, &sh, &mut ctx, None);
            for must in [Island::Pill, Island::Status, Island::Apps] {
                assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
            }
            let (first, last) = (v[0].1, v[v.len() - 1].1);
            assert!(first.x >= MARGIN && (first.x - (w - last.right())).abs() <= 1.0, "{first:?} {last:?} on {w}");
        }
    }
    #[test]
    fn panels_and_menus_stay_on_the_screen() {
        let (ctx, st) = screen(1366.0, 768.0);
        for x in [0.0, 700.0, 1366.0] {
            let r = above(&st, ctx, rect(x, 720.0, 40.0, 40.0), (400.0, 600.0), 10.0);
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() < 720.0);
            let r = at(&st, ctx, x, 767.0, (200.0, 300.0));
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h);
        }
    }
    #[test]
    fn each_monitor_lays_out_with_its_own_edge_and_scale() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        st.cfg.bar.per_screen = true;
        let mk = |id, key: &str, edge: Edge, scale: f32| {
            let m = smooth_platform::util::Monitor { id, name: format!("D{id}"), key: key.into(), label: String::new(), x: 0, y: 0, w: 1920, h: 1080, scale: 1.0, primary: id == 1 };
            (m, edge, scale)
        };
        let specs = [
            mk(1, "K1", Edge::Top, 1.0),
            mk(2, "K2", Edge::Bottom, 1.2),
            mk(3, "K3", Edge::Left, 0.9),
            mk(4, "K4", Edge::Right, 1.3),
        ];
        for (m, edge, scale) in &specs {
            st.monitors.push(m.clone());
            st.cfg.edit_screen(&m.key, &m.name, |s| {
                s.edge = Some(*edge);
                s.scale = Some(*scale);
            });
        }
        for (m, edge, scale) in &specs {
            let mut ctx = Ctx { apps: 0, monitor: m.id, w: 1920.0, h: 1080.0, zoom: st.scale_on(m.id) };
            assert_eq!(ctx.zoom, *scale);
            let v = islands(&st, &sh, &mut ctx, None);
            let apps = v.iter().find(|i| i.0 == Island::Apps).unwrap().1;
            match edge {
                Edge::Top => assert!(apps.y < 30.0 && apps.w > apps.h, "{apps:?}"),
                Edge::Bottom => assert!(apps.bottom() > 1050.0 && apps.w > apps.h, "{apps:?}"),
                Edge::Left => assert!(apps.x < 30.0 && apps.h > apps.w, "{apps:?}"),
                Edge::Right => assert!(apps.right() > 1890.0 && apps.h > apps.w, "{apps:?}"),
            }
            let expected_thickness = (bar::H * scale).round();
            let actual_thickness = if edge.vertical() { apps.w } else { apps.h };
            assert!((actual_thickness - expected_thickness).abs() <= 1.0, "{edge:?} {scale}: {actual_thickness} vs {expected_thickness}");
        }
    }

    #[test]
    fn left_out_lists_only_enabled_islands_that_do_not_fit_on_every_edge() {
        let sh = shared();
        let mk = |w, h| smooth_platform::util::Monitor {
            id: 1,
            name: r"\\.\DISPLAY1".into(),
            key: "DISPLAY#TEST#1".into(),
            label: "Test".into(),
            x: 0,
            y: 0,
            w,
            h,
            scale: 1.0,
            primary: true,
        };
        let quiet = |i: Island| matches!(i, Island::Tray | Island::Language | Island::Discord);

        // Wide screen: every enabled island fits, so nothing is left out on any edge.
        let (_, mut wide) = screen(2560.0, 2560.0);
        wide.monitors = vec![mk(2560, 2560)];
        wide.cfg.bar.order = Island::ALL.to_vec();
        wide.tasks = (0..6).map(|i| smooth_core::tasks::Task { id: i.to_string(), pinned: true, windows: vec![] }).collect();
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            wide.cfg.bar.edge = edge;
            assert!(left_out(&wide, &sh).is_empty(), "{edge:?}: {:?}", left_out(&wide, &sh));
        }

        // Narrow screen on all four edges: left_out matches exactly the enabled non-quiet islands absent from layout::islands,
        // and disabled islands never appear in it.
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            let (w, h) = if edge.vertical() { (1280, 640) } else { (900, 720) };
            let (_, mut st) = screen(w as f32, h as f32);
            st.monitors = vec![mk(w, h)];
            st.cfg.bar.edge = edge;
            st.cfg.bar.order = Island::ALL.to_vec();
            st.cfg.bar.show(Island::Wallpaper, false);
            st.cfg.bar.show(Island::Github, false);
            st.tasks = (0..8).map(|i| smooth_core::tasks::Task { id: i.to_string(), pinned: true, windows: vec![] }).collect();

            let mut ctx = Ctx { apps: 0, monitor: 1, w: w as f32, h: h as f32, zoom: 1.0 };
            let shown = islands(&st, &sh, &mut ctx, None);
            let expected: Vec<Island> = st
                .cfg
                .bar
                .order
                .iter()
                .copied()
                .filter(|i| !quiet(*i) && st.cfg.bar.shows(*i) && !shown.iter().any(|(k, _)| k == i))
                .collect();
            let got = left_out(&st, &sh);
            assert!(!got.is_empty(), "{edge:?}: expected some islands not to fit on {w}x{h}");
            assert_eq!(got, expected, "{edge:?}");
            assert!(!got.contains(&Island::Wallpaper) && !got.contains(&Island::Github), "{edge:?}: hidden island in {got:?}");
            assert!(!got.iter().any(|i| quiet(*i)), "{edge:?}: quiet island in {got:?}");
        }
    }

    #[test]
    fn gpu_island_and_popup_fit_all_four_edges_and_scales() {
        let sh = shared();
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            for zoom in [0.8, 1.0, 1.4] {
                let (mut ctx, mut st) = screen(1920.0, 1080.0);
                ctx.zoom = zoom;
                st.cfg.bar.edge = edge;
                st.cfg.bar.scale = zoom;
                st.cfg.bar.order = vec![Island::Memory, Island::Cpu, Island::Gpu, Island::Status, Island::Pill, Island::Apps];
                st.cfg.bar.hidden.clear();
                st.gpu = Some(smooth_platform::gpu::Gpu {
                    name: "NVIDIA GeForce RTX 4070".into(),
                    load: 0.42,
                    used: 3 << 30,
                    total: 8 << 30,
                    heat: Some(68.0),
                });
                let rest = islands(&st, &sh, &mut ctx, None);
                assert!(rest.iter().any(|(i, _)| *i == Island::Gpu), "Gpu missing on {edge:?} zoom={zoom}");
                let pop = crate::views::widgets::size(&st, ctx, &crate::state::What::Widget(Island::Gpu));
                let (open, page) = around(&st, &sh, &mut ctx, Island::Gpu, pop).expect("around Gpu");
                assert!(open.iter().any(|(i, _)| *i == Island::Gpu));
                assert!(page.x >= MARGIN * zoom - 1.0 && page.y >= MARGIN * zoom - 1.0);
                assert!(page.right() <= ctx.w && page.bottom() <= ctx.h);
            }
        }
    }
}
