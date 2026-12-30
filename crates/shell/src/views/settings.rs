//! Settings. Each page is a list of rows; every change shows at once and is kept with "Save".
use super::bar::{limit, utc};
use super::welcome::mark;
use crate::state::*;
use crate::ui::*;
use smooth_core::config::*;
use smooth_core::date::minutes;
use smooth_core::i18n::{plural, tr};
use smooth_core::release::{Version, OURS};
use smooth_core::usage::seats;
use smooth_core::{rect, Rect};
use smooth_core::color::{rgb, Color};
use std::rc::Rc;
pub const W: f32 = 972.0;
pub const H: f32 = 706.0;
/// Empty space in the heading is also the drag handle.
pub const HEAD: f32 = 68.0;
const ROW_PAD: f32 = 16.0;
const ROW_RADIUS: f32 = 13.0;
const ROW_CLEAR: f32 = 4.0;

pub const EXPANDED: f32 = 252.0;
pub fn nav_width(w: f32) -> f32 {
    if w < 820.0 { 60.0 } else { 76.0 }
}
pub fn inset(w: f32) -> f32 {
    nav_width(w) + if w < 820.0 { 12.0 } else { 18.0 }
}
/// The desk's logical origin is the folded rail. Reserve space to its
/// left before opening so neither the icons nor the controls move on hover.
pub fn reach(width: f32) -> f32 {
    EXPANDED - nav_width(width)
}

pub fn fit(st: &State, ctx: Ctx) -> (f32, f32, f32) {
    let side = st.edge_on(ctx.monitor).vertical();
    let reserve = crate::layout::strip(ctx).ceil() + 2.0 * crate::layout::MARGIN;
    let available = ctx.w - if side { reserve } else { 24.0 };
    let height = ctx.h - if side { 24.0 } else { reserve.max(90.0) };
    // Only scale down below the minimum width of a compact form. Keep this
    // independent of the current open state and of the user's saved scale.
    let min = 584.0;
    let zoom = (available / (min + reach(min))).clamp(0.1, 1.0);
    let room = available / zoom;
    let wide = room - reach(W);
    let width = if wide >= 820.0 { wide.min(W) } else { room - reach(min) };
    (width * zoom, height.min(H * zoom), zoom)
}

pub fn nav_radius(st: &State, monitor: isize) -> f32 {
    21.0 * st.look_on(monitor).round
}

fn section(p: Page) -> Page {
    use Page::*;
    match p {
        Monitors => Bar,
        Icons | Details | QuickTiles => Islands,
        Themes | Colors => Look,
        Clocks => Home,
        Previous => Windows,
        Confirm | Backup => Privacy,
        _ => p,
    }
}

fn tabs(p: Page) -> &'static [(Page, &'static str)] {
    use Page::*;
    match section(p) {
        Bar => &[(Bar, "Position"), (Monitors, "Monitors")],
        Islands => &[(Islands, "Layout"), (Icons, "App icons"), (Details, "Island options"), (QuickTiles, "Quick settings")],
        Look => &[(Look, "Design"), (Themes, "My themes"), (Colors, "Colors and font")],
        Home => &[(Home, "Contents"), (Clocks, "Clock and calendar")],
        Windows => &[(Windows, "App sets"), (Previous, "Previous windows")],
        Privacy => &[(Privacy, "Privacy"), (Confirm, "Confirmations"), (Backup, "Backup")],
        _ => &[],
    }
}

fn page(p: Page) -> (char, &'static str, &'static str) {
    use Page::*;
    match section(p) {
        General => (g::SETTINGS, tr("General"), tr("Language, startup and games")),
        Bar => (g::SCREEN, tr("Bar and screens"), tr("Choose where the bar sits and when it hides.")),
        Islands => (g::APPS, tr("Islands and icons"), tr("Islands are groups of controls on the bar.")),
        Look => (g::BRUSH, tr("Appearance"), tr("Choose a design or customize your own.")),
        Motion => (g::PLAY, tr("Animations"), tr("Adjust how windows open and icons move.")),
        Home => (g::HOME, tr("Home panel"), tr("What opens when you click the music island.")),
        Search => (g::SEARCH, tr("Start and search"), tr("Choose what appears in Start and search results.")),
        Windows => (g::WINDOW, tr("Windows and sets"), tr("Open apps together or bring back previous windows.")),
        Clipboard => (g::STASH, tr("Clipboard"), tr("Find copied text, files and screenshots with Win+V.")),
        Alerts => (g::BELL, tr("Notifications"), tr("Choose which messages appear on the bar.")),
        Keys => (g::KEYBOARD, tr("Keyboard shortcuts"), tr("Choose which keys Smooth Plus handles.")),
        Feeds => (g::GLOBE, tr("Weather and services"), tr("Choose a city and connect calendars or GitHub.")),
        Ai => (g::BOLT, tr("AI limits"), tr("Choose accounts, usage details and alerts.")),
        Privacy => (g::SHIELD, tr("Data and safety"), tr("Manage your data, confirmations and backups.")),
        About => (g::INFO, tr("About"), tr("Version, credits and license")),
        _ => unreachable!("a tab always has a parent"),
    }
}

// With room for all sections there is no second scroll area. Short screens get
// a window into the same list, with wheel and keyboard-accessible arrow buttons.
pub fn visible(p: Page, h: f32, from: Option<usize>) -> (usize, usize) {
    let n = Page::MAIN.len();
    if h >= 580.0 {
        return (0, n);
    }
    let count = (((h - 118.0) / 32.0) as usize).clamp(1, n);
    let at = Page::MAIN.iter().position(|v| *v == section(p)).unwrap_or(0);
    (from.unwrap_or_else(|| at.saturating_sub(count / 2)).min(n - count), count)
}

/// One continuous wash. In the live view the moving glass supplies the corners.
pub fn nav_wash(ui: &Ui, radius: f32) {
    let base = ui.c.solid;
    let tint = hue(ui);
    let stops = [(0.0, base.mix(tint, 0.14).alpha(0.82)), (1.0, base.mix(tint, 0.055).alpha(0.84))];
    ui.p.exactly(|p| p.fill_gradient(p.area(), radius, &stops, false));
}

pub fn nav_plate(ui: &Ui, r: Rect) {
    let c = ui.c;
    relief(ui.p, r, 12.0, c.accent.alpha(if c.dark { 0.43 } else { 0.24 }), c.dark, false);
    ui.p.stroke(r, 12.0, 1.0, c.accent.alpha(0.55));
}

// Keep the full hit target. The painted row ends flush with the selected
// icon's plate even on the narrow rail and on tall screens.
pub fn nav_light(spot: Rect, rail: f32, width: f32) -> Rect {
    let pad = (rail - (rail - 20.0).min(52.0)) * 0.5;
    let h = spot.h.min(44.0);
    rect(EXPANDED - width + pad, spot.cy() - h * 0.5, (width - 2.0 * pad).max(0.0), h)
}

pub fn sidebar(ui: &mut Ui, width: f32, p: Page, snapshot: bool) {
    let c = ui.c;
    let rail = nav_width(width);
    let left = reach(width);
    let mut a = ui.p.area();
    let (first, count) = visible(p, a.h, ui.st.settings_from);
    let compact = count < Page::MAIN.len();
    a = a.inset(8.0, 12.0);
    if compact {
        for (r, icon, key, target, enabled) in [
            (a.cut_top(30.0), g::UP, "Earlier sections", first.saturating_sub(count), first > 0),
            (a.cut_bottom(30.0), g::DOWN, "More sections", (first + count).min(Page::MAIN.len() - count), first + count < Page::MAIN.len()),
        ] {
            if enabled {
                ui.p.icon(icon, rect(left, r.y, rail, r.h), 14.0, c.dim);
                ui.spot(r, tr(key), 10.0, Act::SettingsNav(target));
            }
        }
    }
    let line = a.h / count as f32;
    for &x in Page::MAIN.iter().skip(first).take(count) {
        let r = a.cut_top(line).inset(0.0, 1.0);
        let on = x == section(p);
        let (gl, name, _) = page(x);
        let icon = rect(left, r.y, rail, r.h);
        if on {
            let plate = icon.center((rail - 20.0).min(52.0), r.h.min(44.0));
            ui.out.ring = Some((plate, 12.0));
            if snapshot { nav_plate(ui, plate); }
        }
        let ink = if on { c.text } else { c.text.alpha(0.87) };
        ui.p.icon(gl, icon, if compact { 18.0 } else { 20.0 }, ink);
        ui.spot(r, name, 11.0, Act::Open(What::Settings(x))).role = Role::Radio(on);
        if x == Page::About && ui.st.update.newer().is_some() {
            ui.p.circle(EXPANDED - 17.0, r.cy() - 9.0, 3.5, c.accent);
        }
    }
}

/// Leave room for the first character even before the drawer is fully open.
pub const LABEL_MARGIN: f32 = 26.0;
pub fn nav_labels(ui: &Ui, width: f32, spots: &[Spot], alpha: f32) {
    let rail = nav_width(width);
    for spot in spots {
        let Role::Radio(on) = spot.role else { continue };
        let r = spot.r;
        let q = rect(LABEL_MARGIN, r.y, EXPANDED - rail - LABEL_MARGIN - 2.0, r.h);
        let weight = if on { 600 } else { 500 };
        let ink = ui.c.text.alpha(alpha * if on { 1.0 } else { 0.87 });
        ui.right(&spot.label, q, fitting(ui.p, &spot.label, 14.0, weight, q.w), weight, ink);
    }
}

fn hue(ui: &Ui) -> Color {
    let [one, two] = ui.st.wall;
    let main = if one.hsl().1 >= two.hsl().1 { one } else { two };
    let (h, s, _) = main.mix(ui.c.accent, 0.18).hsl();
    Color::from_hsl(h, s.clamp(0.37, 0.72), 0.64)
}

/// Only static paths and gradients, drawn along with the page header.
fn panorama(ui: &Ui, a: Rect) {
    let c = ui.c;
    let p = &ui.p;
    let tone = hue(ui);
    let (h, _, _) = tone.hsl();
    let sky = |s, l| Color::from_hsl(h, s, l);
    let (zenith, horizon, far, mid, front, moon) = if c.dark {
        (sky(0.27, 0.18), sky(0.70, 0.6), sky(0.45, 0.41), sky(0.34, 0.29), sky(0.26, 0.185), tone.mix(rgb(0xfff1d8), 0.69))
    } else {
        (sky(0.5, 0.91), sky(0.76, 0.75), sky(0.39, 0.77), sky(0.33, 0.69), sky(0.28, 0.6), Color::WHITE)
    };
    p.fill_gradient(a, 0.0, &[(0.0, zenith.alpha(0.66)), (0.17, zenith), (0.43, horizon), (0.73, mid), (1.0, front)], false);
    let glow = rect(a.x + a.w * 0.17, a.y + a.h * 0.08, a.w * 0.78, a.h * 0.68);
    p.fill_light(a, 0.0, glow, &[(0.0, moon.alpha(0.43)), (1.0, moon.alpha(0.0))]);
    let (x, y) = (a.x + 0.68 * a.w, a.y + 0.21 * a.h);
    let r = (a.h * 0.073).clamp(7.0, 15.0);
    p.fill_light(a, 0.0, rect(x - r * 3.4, y - r * 3.4, r * 6.8, r * 6.8), &[(0.0, moon.alpha(if c.dark { 0.12 } else { 0.04 })), (1.0, moon.alpha(0.0))]);
    for (u, v, size) in [(0.235, 0.09, 0.65), (0.372, 0.155, 0.8), (0.552, 0.11, 0.62), (0.598, 0.25, 0.7), (0.768, 0.09, 0.9), (0.89, 0.22, 0.66), (0.94, 0.12, 0.45)] {
        p.circle(a.x + u * a.w, a.y + v * a.h, size, moon.alpha(0.76));
    }
    p.crescent(x, y, r, moon);
    p.hills(a, &[(0.0,0.36),(0.14,0.42),(0.31,0.345),(0.49,0.43),(0.63,0.37),(0.79,0.41),(1.0,0.32)], far, front);
    p.hills(a, &[(0.0,0.46),(0.17,0.35),(0.27,0.4),(0.42,0.275),(0.68,0.47),(0.88,0.32),(1.0,0.4)], mid, front);
    p.hills(a, &[(0.0,0.44),(0.15,0.48),(0.32,0.39),(0.56,0.51),(0.875,0.29),(1.0,0.36)], mid.mix(front, 0.55), front);
    p.hills(a, &[(0.0,0.61),(0.18,0.71),(0.38,0.67),(0.64,0.73),(1.0,0.59)], front, c.solid);
    let veil = if a.h < 200.0 { 0.86 } else { 0.57 };
    p.fill_gradient(a, 0.0, &[(0.0, zenith.alpha(veil)), (0.31, zenith.alpha(veil * 0.8)), (0.65, zenith.alpha(0.0))], true);
    let base = c.solid.mix(tone, if c.dark { 0.105 } else { 0.055 });
    p.fill_gradient(a, 0.0, &[(0.32, base.alpha(0.0)), (0.82, base.alpha(if c.dark { 0.41 } else { 0.91 })), (1.0, base)], false);
}

fn tiny(ctx: Ctx) -> bool {
    ctx.h < 495.0 || ctx.w < 656.0
}

#[derive(Clone, Debug)]
struct HeaderLayout {
    close: Rect,
    minimize: Rect,
    save: Rect,
    support: Option<(Rect, bool)>,
    search: Rect,
    search_icon: bool,
    redo: Rect,
    undo: Rect,
    mark: Option<Rect>,
    title: Option<(Rect, f32)>,
}

fn header_layout(head: Rect, save_w: f32, support_w: Option<f32>, title_21_w: f32, title_min_w: f32) -> HeaderLayout {
    const BTN: f32 = 32.0;
    const FIELD_H: f32 = 37.0;
    const ARROW_GAP: f32 = 2.0;
    const MARK_W: f32 = 32.0;
    const MARK_GAP: f32 = 12.0;
    const SEARCH_MIN: f32 = 158.0;
    const SEARCH_ICON_MIN: f32 = 184.0;
    const SEARCH_MAX: f32 = 320.0;

    let tight = head.w < 600.0;
    let gap_min_save = if tight { 8.0 } else { 14.0 };
    let gap_save_sup = if tight { 6.0 } else { 8.0 };
    let gap_search = if tight { 6.0 } else { 10.0 };
    let gap_arrows = if tight { 6.0 } else { 8.0 };
    let gap_title = 8.0;
    let arrows_total = gap_arrows + BTN + ARROW_GAP + BTN;
    let title_full = (MARK_W + MARK_GAP + title_21_w.ceil() + 4.0).max(174.0);

    let mut r = head;
    let c = r.cut_right(BTN);
    let close = c.center(c.w, BTN);
    let m = r.cut_right(BTN);
    let minimize = m.center(m.w, BTN);
    r.cut_right(gap_min_save);
    let s = r.cut_right(save_w);
    let save = s.center(s.w, FIELD_H);

    // Collapse Support to a 32 px heart before squeezing the title below its minimum.
    let support = support_w.map(|full_w| {
        let need_full = gap_save_sup + full_w + gap_search + SEARCH_MIN + arrows_total + gap_title + title_min_w;
        let full = r.w >= need_full;
        r.cut_right(gap_save_sup);
        let q = r.cut_right(if full { full_w } else { BTN });
        (q.center(q.w, BTN), full)
    });

    r.cut_right(gap_search);
    let avail = (r.w - arrows_total).max(0.0);
    let show_title = avail >= SEARCH_MIN + gap_title + title_min_w;
    let search_w = if show_title {
        if avail >= SEARCH_MIN + gap_title + title_full {
            (avail - gap_title - title_full).clamp(SEARCH_MIN, SEARCH_MAX)
        } else {
            SEARCH_MIN
        }
    } else if avail > SEARCH_MIN {
        (avail - 20.0).clamp(SEARCH_MIN, 220.0)
    } else {
        avail
    };
    let f = r.cut_right(search_w);
    let search = f.center(f.w, FIELD_H);
    let search_icon = search.w >= SEARCH_ICON_MIN;
    r.cut_right(gap_arrows);
    let rd = r.cut_right(BTN);
    let redo = rd.center(rd.w, BTN);
    r.cut_right(ARROW_GAP);
    let un = r.cut_right(BTN);
    let undo = un.center(un.w, BTN);

    let (mark, title) = if show_title {
        r.cut_right(gap_title);
        let mark = if r.w >= title_full {
            let mk = r.cut_left(MARK_W).center(30.0, 30.0);
            r.cut_left(MARK_GAP);
            Some(mk)
        } else {
            None
        };
        let title_size = (21.0 * (r.w - 2.0) / title_21_w.max(1.0)).clamp(12.0, 21.0);
        (mark, Some((r, title_size)))
    } else {
        (None, None)
    };

    HeaderLayout { close, minimize, save, support, search, search_icon, redo, undo, mark, title }
}

fn header_arrow(ui: &mut Ui, r: Rect, glyph: char, label: &'static str, shortcut: &str, enabled: bool, act: Act) {
    if enabled {
        let tip = format!("{label} ({shortcut})");
        ui.icon_button(r, glyph, label, act).tip = Some(tip);
    } else {
        let pale = ui.c.dim.alpha(ui.c.dim.a * 0.45);
        ui.p.icon(glyph, r, 15.0, pale);
    }
}

fn support_button(ui: &mut Ui, r: Rect, full: bool) {
    let support = smooth_core::release::SUPPORT;
    if support.is_empty() {
        return;
    }
    let c = ui.c;
    let act = Act::Url(support.into());
    let radius = r.h / 2.0;
    if full {
        let label = tr("Support");
        ui.p.fill(r, radius, c.well);
        ui.p.stroke(r, radius, 1.0, c.line);
        let text_w = ui.p.measure(label, 13.0, 600);
        let content_w = (14.0 + 6.0 + text_w).min((r.w - 16.0).max(0.0));
        let mut row = r.center(content_w, r.h);
        ui.p.icon(g::HEART, row.cut_left(14.0), 12.5, c.accent);
        row.cut_left(6.0);
        ui.text(label, row, 13.0, 600, c.dim);
        ui.spot(r, label, radius, act).tip = Some(tr("Support the project").into());
    } else {
        ui.p.icon(g::HEART, r, 14.0, c.accent);
        ui.icon_spot(r, tr("Support the project"), radius, act);
    }
}

pub fn draw(ui: &mut Ui, p: Page) {
    ui.sculpted = true;
    let c = ui.c;
    let mut a = ui.p.area();
    a.cut_left(inset(a.w));
    let pad = if a.w < 640.0 { 16.0 } else { 32.0 };
    let tone = hue(ui);
    let radius = super::radius_on(ui.st, ui.ctx.monitor, &What::Settings(p), a.h, 1.0);
    ui.p.exactly(|p| p.fill_gradient(a, radius, &[(0.0, tone.alpha(0.13)), (1.0, tone.alpha(0.038))], false));
    let head = a.cut_top(HEAD).inset(pad, 0.0);
    let save_w = ui.p.measure(tr("Save"), 13.0, 600).max(ui.p.measure(tr("Saved"), 13.0, 600) + 22.0) + 28.0;
    let support_w = (!smooth_core::release::SUPPORT.is_empty()).then(|| (ui.p.measure(tr("Support"), 13.0, 600) + 42.0).ceil());
    let title_21_w = ui.p.measure(smooth_core::NAME, 21.0, 600).max(1.0);
    let title_min_w = ui.p.measure(smooth_core::NAME, 12.0, 600).ceil() + 2.0;
    let lay = header_layout(head, save_w, support_w, title_21_w, title_min_w);

    ui.icon_button(lay.close, g::CLOSE, tr("Close"), Act::Close);
    ui.p.fill(lay.minimize.center(11.0, 1.5), 0.75, c.dim);
    ui.icon_spot(lay.minimize, tr("Minimize"), 16.0, Act::MinimizeSettings);
    match (ui.st.unsaved(), ui.st.saved) {
        (true, _) => ui.button(lay.save, None, tr("Save"), Kind::Primary, Act::Save),
        (_, true) => ui.button(lay.save, Some(g::CHECK), tr("Saved"), Kind::Quiet, Act::Save),
        _ => ui.button(lay.save, None, tr("Save"), Kind::Normal, Act::Save),
    };
    if let Some((r, full)) = lay.support {
        support_button(ui, r, full);
    }
    ui.field(lay.search, Field::FindSetting, tr("Find a setting"), lay.search_icon.then_some(g::SEARCH), 13.0);
    header_arrow(ui, lay.undo, g::UNDO, tr("Undo change"), "Ctrl+Z", ui.st.undo.can_undo(), Act::Undo);
    header_arrow(ui, lay.redo, g::REDO, tr("Redo change"), "Ctrl+Y", ui.st.undo.can_redo(), Act::Redo);
    if let Some(m) = lay.mark {
        mark(ui, m);
    }
    if let Some((tr_rect, title_size)) = lay.title {
        ui.text(smooth_core::NAME, tr_rect, title_size, 600, c.text);
    }
    let query = ui.st.draft(Field::FindSetting);
    if !query.is_empty() {
        let count = matches(ui.st, query).len();
        a = a.inset(12.0, 8.0);
        ui.out.body = Some((a, (count.max(1) as f32 * HIT_HEIGHT).max(a.h)));
        return;
    }
    let (_, title, sub) = page(p);
    let choices = tabs(p);
    let general = p == Page::General;
    let short = a.h < 490.0;
    let high: f32 = if general { if short { 177.0 } else { 268.0 } } else if choices.is_empty() { 106.0 } else { 144.0 };
    let high = if tiny(ui.ctx) && general { 78.0 } else { high };
    let scene = a.cut_top(high.min((a.h - 94.0).max(86.0)));
    let landscape = rect(scene.x, scene.y, scene.w, (scene.h + 36.0).min(a.bottom() - scene.y - 24.0));
    let base = c.solid.mix(tone, if c.dark { 0.105 } else { 0.055 });
    let ground = rect(scene.x, landscape.bottom() - 1.0, scene.w, a.bottom() - landscape.bottom() - radius + 1.0);
    ui.p.fill_gradient(ground, 0.0, &[(0.0, base), (1.0, base.alpha(0.0))], false);
    panorama(ui, landscape);
    ui.p.fill(rect(scene.x, scene.y, scene.w, 1.0), 0.0, c.text.alpha(0.19));
    let mut info = scene.inset(pad, 0.0);
    info.cut_top(if general && !short { 14.0 } else { 7.0 });
    let big = if general && !short { 32.0 } else { 26.0 };
    let title_box = info.cut_top(big + 9.0);
    ui.text(title, title_box, fitting(ui.p, title, big, 650, title_box.w * 0.68), 650, c.text);
    if !general && info.h >= if choices.is_empty() { 22.0 } else { 62.0 } {
        ui.text(sub, info.cut_top(22.0), fitting(ui.p, sub, 13.0, 400, info.w), 400, c.text);
    }
    if general && !tiny(ui.ctx) {
        let mut l = List::new(ui, p, info.cut_bottom(if short { 112.0 } else { 147.0 }), false);
        l.shortcuts();
    } else if !choices.is_empty() {
        let items: Vec<_> = choices.iter().map(|&(x, label)| (tr(label).into(), x == p, Act::Open(What::Settings(x)))).collect();
        let strip = info.cut_bottom(40.0);
        ui.p.fill(strip, 12.0, c.solid.alpha(0.58));
        ui.segments(strip, &items);
    }
    a = a.inset((pad - ROW_PAD).max(10.0), 0.0);
    a.cut_bottom(13.0);
    // Measure the page by laying it out without painting.
    let h = {
        let mut l = List::new(ui, p, rect(0.0, 0.0, a.w, 1e5), true);
        rows(&mut l, p);
        l.ui.out.found = l.found;
        1e5 - l.a.h
    };
    ui.out.body = Some((a, h + 12.0));
}

const HIT_HEIGHT: f32 = 58.0;

pub fn body(ui: &mut Ui, p: Page) {
    ui.sculpted = true;
    let a = ui.p.area();
    let query = ui.st.draft(Field::FindSetting);
    if !query.is_empty() {
        let hits = matches(ui.st, query);
        if hits.is_empty() {
            ui.center(tr("Nothing found"), a, 15.0, 500, ui.c.dim);
        }
        for (i, hit) in hits.iter().enumerate() {
            let r = rect(a.x, a.y + i as f32 * HIT_HEIGHT, a.w, HIT_HEIGHT).inset(2.0, 1.0);
            let mut text = r.inset(ROW_PAD, 6.0);
            ui.text(&hit.title, text.cut_top(25.0), 15.0, 600, ui.c.text);
            ui.text(&hit.path, text, 12.5, 400, ui.c.dim);
            if i == ui.st.find.selected { ui.out.ring = Some((r, ROW_RADIUS)); }
            let spot = ui.spot(r, &hit.title, ROW_RADIUS, hit.act());
            spot.detail = hit.path.clone();
            spot.glow = None;
        }
        return;
    }
    let mut list = List::new(ui, p, a, false);
    rows(&mut list, p);
    list.finish_card(None);
}

/// Miniature desktop, actual island order and a stack of colour samples.
fn preview(ui: &Ui, area: Rect, target: Page) {
    use smooth_core::color::{rgb, Color};
    let (p, c, st) = (&ui.p, ui.c, ui.st);
    let ink = Color::BLACK;
    let tulip = hue(ui).mix(c.accent, 0.32);
    let landscape = |r: Rect, hue: Color| {
        let light = hue.mix(rgb(0xffe6cc), 0.48);
        p.fill_gradient(r, 5.0, &[(0.0, light), (0.54, hue), (1.0, hue.mix(ink, 0.6))], true);
        for (x, y, tone) in [(-0.15, 0.40, 0.16), (0.33, 0.53, 0.36), (-0.22, 0.72, 0.53)] {
            let ridge = rect(r.x + x * r.w, r.y + y * r.h, r.w * 1.15, r.h * 1.5);
            p.fill_light(r, 5.0, ridge, &[(0.0, hue.mix(ink, tone)), (0.99, hue.mix(ink, tone)), (1.0, hue.alpha(0.0))]);
        }
        p.stroke(r.inset(0.5, 0.5), 5.0, 1.0, rgb(0xffffff).alpha(0.38));
    };
    let w = (area.w - 14.0).clamp(70.0, 146.0);
    match target {
        Page::Bar => {
            let r = area.center(w.min(122.0), (area.h - 10.0).min(76.0)).offset(0.0, -2.0);
            p.fill(r.inset(-3.0, -3.0), 7.0, ink.alpha(0.72));
            landscape(r, tulip);
            let edge = st.edge_on(ui.ctx.monitor);
            let a = match edge {
                Edge::Left | Edge::Right => rect(if edge == Edge::Left { r.x + 3.0 } else { r.right() - 12.0 }, r.cy() - 22.0, 9.0, 44.0),
                Edge::Top | Edge::Bottom => rect(r.cx() - 22.0, if edge == Edge::Top { r.y + 3.0 } else { r.bottom() - 12.0 }, 44.0, 9.0),
            };
            p.fill(a, 4.5, ink.alpha(0.52));
            for i in -2..=2 {
                let t = i as f32 * 7.5;
                let b = if edge.vertical() { a.center(5.0, 5.0).offset(0.0, t) } else { a.center(5.0, 5.0).offset(t, 0.0) };
                p.fill(b, 1.5, if i == 0 { tulip } else { rgb(0xfff8ef).alpha(0.91) });
            }
            p.fill(rect(r.x - 9.0, r.bottom() + 2.0, r.w + 18.0, 4.0), 2.0, rgb(0xb9b5b4));
        }
        Page::Islands => {
            let r = area.center((w + 12.0).min(area.w), 50.0);
            let shown = st.cfg.bar.shown();
            let count = shown.len().clamp(1, if w >= 130.0 { 4 } else { 3 });
            let radius = 15.0 * st.look_on(ui.ctx.monitor).round;
            p.fill(r.offset(0.0, 3.0), radius, ink.alpha(0.10));
            relief(p, r, radius, tulip.alpha(0.16), c.dark, false);
            p.stroke(r.inset(0.5, 0.5), radius, 1.0, c.text.alpha(0.26));
            let cell = (r.w - 10.0) / count as f32;
            for i in 0..count {
                let q = rect(r.x + 5.0 + cell * i as f32, r.y, cell, r.h);
                if let Some(&item) = shown.get(i * shown.len() / count) {
                    let icon = if item == Island::Pill { g::MUSIC } else { island_glyph(item) };
                    p.icon(icon, q, 18.0, c.text);
                }
            }
        }
        Page::Look => {
            let dx = (w * 0.22).min(32.0);
            for (i, hue) in [st.wall[0].mix(rgb(0x779773), 0.62), st.wall[1].mix(rgb(0x638cca), 0.68), tulip].into_iter().enumerate() {
                let k = i as f32 - 1.0;
                let compact = area.h < 86.0;
                let r = area.center((w * 0.56).min(if compact { 57.0 } else { 68.0 }), if compact { 48.0 } else { 58.0 })
                    .offset(-dx * k, if compact { 9.0 * k } else { 13.0 * k });
                p.fill(r.offset(0.0, 2.0).inset(-1.0, -1.0), 6.0, ink.alpha(0.16));
                if i == 2 { landscape(r, hue); } else {
                    p.fill_gradient(r, 6.0, &[(0.0, hue.mix(Color::WHITE, 0.24)), (1.0, hue.mix(ink, 0.42))], true);
                }
                p.stroke(r, 6.0, 1.2, Color::WHITE.alpha(0.55));
            }
        }
        _ => {}
    }
}

#[derive(Default)]
pub struct Find {
    index: std::cell::RefCell<Option<Index>>,
    pub selected: usize,
    pub reveal: std::cell::Cell<bool>,
    pub target: std::cell::Cell<Option<(Page, usize)>>,
}

struct Index {
    cfg: Config,
    russian: bool,
    // These can add or remove rows without a Config change.
    dynamic: [usize; 8],
    rows: Vec<Rc<Setting>>,
    last: String,
    results: Rc<Vec<Rc<Setting>>>,
}

pub struct Setting {
    pub page: Page,
    pub row: usize,
    pub title: String,
    pub path: String,
    entry: smooth_core::find::Entry,
}

impl Setting {
    pub fn act(&self) -> Act { Act::FindSetting(self.page, self.row) }
}

pub fn matches(st: &State, text: &str) -> Rc<Vec<Rc<Setting>>> {
    let mut cache = st.find.index.borrow_mut();
    let russian = smooth_core::i18n::russian();
    let dynamic = [
        st.accounts.len(), st.found.t3.is_some() as usize, st.monitors.len(), st.towns.len(),
        st.places.as_ref().map_or(0, Vec::len), st.before_file.is_some() as usize,
        st.notes_denied as usize, st.has_wt as usize,
    ];
    if cache.as_ref().is_none_or(|i| i.russian != russian || i.dynamic != dynamic || i.cfg != st.cfg) {
        let mut entries = Vec::new();
        for p in Page::ALL {
            let mut list = List::collect(st, p);
            rows(&mut list, p);
            entries.extend(list.entries.into_iter().map(Rc::new));
        }
        *cache = Some(Index { cfg: st.cfg.clone(), russian, dynamic, rows: entries, last: String::new(), results: Default::default() });
    }
    let index = cache.as_mut().unwrap();
    if index.last == text { return index.results.clone(); }
    let query = smooth_core::find::Query::new(text);
    let mut hits: Vec<_> = index.rows.iter()
        .filter_map(|s| Some((query.score(&s.entry)?, s.clone()))).collect();
    hits.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    text.clone_into(&mut index.last);
    index.results = Rc::new(hits.into_iter().map(|(_, s)| s).collect());
    index.results.clone()
}

// The index pass has no paint target. Like measurement it skips all drawing,
// and it also skips measuring strings and querying the screen layout.
struct Canvas<'u, 'a, 'p>(Option<&'u mut Ui<'a, 'p>>);
impl<'a, 'p> std::ops::Deref for Canvas<'_, 'a, 'p> {
    type Target = Ui<'a, 'p>;
    fn deref(&self) -> &Self::Target { self.0.as_deref().expect("drawing during index pass") }
}
impl std::ops::DerefMut for Canvas<'_, '_, '_> {
    fn deref_mut(&mut self) -> &mut Self::Target { self.0.as_deref_mut().expect("drawing during index pass") }
}

struct List<'u, 'a, 'p> {
    ui: Canvas<'u, 'a, 'p>,
    st: &'a State,
    page: Page,
    heading: String,
    entries: Vec<Setting>,
    row_number: usize,
    found: Option<Rect>,
    a: Rect,
    dry: bool,
    tail: Option<Rect>,
}

type Pick<'x> = (&'x str, bool, Change);

impl<'u, 'a, 'p> List<'u, 'a, 'p> {
    fn collect(st: &'a State, page: Page) -> Self {
        Self { ui: Canvas(None), st, page, heading: String::new(), entries: vec![], row_number: 0,
            found: None, a: rect(0.0, 0.0, 800.0, 1e5), dry: true, tail: None }
    }

    fn new(ui: &'u mut Ui<'a, 'p>, page: Page, a: Rect, dry: bool) -> Self {
        let st = ui.st;
        Self { ui: Canvas(Some(ui)), a, dry, ..Self::collect(st, page) }
    }

    fn collecting(&self) -> bool { self.ui.0.is_none() }

    fn record(&mut self, r: Rect, title: &str, sub: &str, options: &[&str]) {
        if self.collecting() {
            let group = page(self.page).1;
            let tab = tabs(self.page).iter().find(|x| x.0 == self.page).map_or("", |x| tr(x.1));
            let part = if tab.is_empty() { self.heading.as_str() } else { tab };
            let path = if part.is_empty() || part == group { group.to_owned() } else { format!("{group} › {part}") };
            let options = if title == tr("Message counts on icons") {
                &["уведомления", "сообщения", "badge", "notifications"][..]
            } else { options };
            let entry = smooth_core::find::Entry::new(title, sub, options, &[group, tab, &self.heading]);
            self.entries.push(Setting { page: self.page, row: self.row_number, title: title.into(), path, entry });
        } else if self.dry && self.st.find.target.get() == Some((self.page, self.row_number)) {
            self.found = Some(r);
        }
        self.row_number += 1;
    }

    /// Larger custom rows share an understated background with the current wallpaper.
    fn group(&self, r: Rect) {
        let c = self.ui.c;
        let tint = hue(&self.ui);
        self.ui.p.fill_gradient(r, ROW_RADIUS, &[(0.0, tint.alpha(if c.dark { 0.095 } else { 0.12 })), (1.0, c.card)], false);
        self.ui.p.stroke(r, ROW_RADIUS, 1.0, c.line);
    }
    fn section(&mut self, s: &str) {
        if self.collecting() { s.clone_into(&mut self.heading); }
        let r = self.a.cut_top(40.0).inset(ROW_PAD, 0.0);
        if !self.dry {
            let c = self.ui.c;
            let col = c.accent.mix(c.text, if c.dark { 0.50 } else { 0.32 });
            self.ui.text(s, r.offset(0.0, 2.0), 14.5, 600, col);
        }
    }

    fn shortcuts(&mut self) {
        let line = if tiny(self.ui.ctx) { self.a.cut_top(116.0) } else { self.a };
        if self.dry { return; }
        let c = self.ui.c;
        let links = [
            (Page::Bar, tr("Bar position")),
            (Page::Islands, tr("Islands")),
            (Page::Look, tr("Themes and colors")),
        ];
        for (r, (target, title)) in line.columns(3, 0.0).into_iter().zip(links) {
            let mut q = r.inset(5.0, 7.0);
            let label = q.cut_bottom(24.0);
            preview(&self.ui, q, target);
            self.ui.center(title, label, fitting(self.ui.p, title, 17.0, 600, label.w), 600, c.text);
            self.ui.spot(r.inset(3.0, 3.0), title, ROW_RADIUS, Act::Open(What::Settings(target)));
        }
    }

    fn finish_card(&mut self, next: Option<Rect>) {
        if let (Some(r), Some(q)) = (self.tail.take(), next) {
            if (q.y - r.bottom()).abs() < 0.25 {
                let line = rect(r.x + ROW_PAD, r.bottom().round() - 1.0, r.w - ROW_PAD * 2.0, 1.0);
                self.ui.p.fill(line, 0.0, self.ui.c.text.alpha(0.16));
            }
        }
    }

    fn surface(&mut self, r: Rect) {
        self.finish_card(Some(r));
        self.tail = Some(r);
    }

    fn row(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        self.card(title, sub, ctl).map(|r| r.inset(ROW_PAD, 0.0))
    }
    fn card(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        if self.collecting() { self.record(Rect::default(), title, sub, &[]); return None; }
        let w = (self.a.w - 2.0 * ROW_PAD - ctl - 14.0).max(1.0);
        let title_h = if self.ui.p.measure(title, 16.0, 600) > w {
            self.ui.p.height(title, 16.0, 600, w).ceil().max(23.0)
        } else { 23.0 };
        let sub_h = if sub.is_empty() { 0.0 } else if self.ui.p.measure(sub, 12.5, 400) > w {
            self.ui.p.height(sub, 12.5, 400, w).ceil().max(18.0) + 3.0
        } else { 21.0 };
        let h = title_h + sub_h;
        let r = self.a.cut_top((h + 18.0).max(55.0));
        self.record(r, title, sub, &[]);
        if self.dry { return None; }
        let c = self.ui.c;
        self.surface(r);
        let x = r.x + ROW_PAD;
        let y = r.cy() - h / 2.0;
        let text = rect(x, y, w, h);
        self.ui.p.clip(text);
        self.ui.p.text(title, rect(x, y, w, title_h), smooth_compose::TextStyle {
            size: 16.0, weight: 600, align: smooth_compose::Align::Left, color: c.text, wrap: title_h > 23.0,
        });
        if sub_h > 0.0 {
            self.ui.p.text(sub, rect(x, y + title_h + 3.0, w, sub_h - 3.0), smooth_compose::TextStyle {
                size: 12.5, weight: 400, align: smooth_compose::Align::Left, color: c.dim, wrap: sub_h > 21.0,
            });
        }
        self.ui.p.unclip();
        Some(r)
    }

    // Long choices (e.g. search engines) use the whole row on smaller screens.
    fn choice_area(&mut self, title: &str, sub: &str, wanted: f32) -> Option<Rect> {
        let inner = self.a.w - 2.0 * ROW_PAD;
        if wanted + self.ui.p.measure(title, 16.0, 600).max(144.0) + 20.0 <= inner {
            return self.row(title, sub, wanted).map(|q| rect(q.right() - wanted, q.cy() - 18.0, wanted, 36.0));
        }
        let sub_h = if sub.is_empty() { 0.0 } else { self.ui.p.height(sub, 12.5, 400, inner).ceil() + 4.0 };
        let r = self.a.cut_top(99.0 + sub_h);
        self.record(r, title, sub, &[]);
        if self.dry { return None; }
        let c = self.ui.c;
        self.surface(r);
        let mut q = r.inset(ROW_PAD, 10.0);
        self.ui.text(title, q.cut_top(23.0), 16.0, 600, c.text);
        if sub_h > 0.0 { self.ui.para(sub, q.cut_top(sub_h), 12.5, c.dim); }
        Some(q.cut_bottom(36.0))
    }
    fn toggle(&mut self, title: &str, sub: &str, on: bool, default: bool, f: fn(&mut Config)) {
        self.switch(title, sub, on, default, Act::Set(Rc::new(f)));
    }
    fn switch(&mut self, title: &str, sub: &str, on: bool, default: bool, act: Act) {
        if let Some(r) = self.card(title, sub, 62.0) {
            // The light under the pointer keeps clear of the lines between rows.
            self.ui.toggle(r.inset(0.0, ROW_CLEAR), ROW_PAD, ROW_RADIUS, on, title, act);
            mark_switch(&mut self.ui, default);
        }
    }
    fn stuck_toggle(&mut self, title: &str, sub: &str, on: bool) {
        let Some(r) = self.card(title, sub, 62.0) else { return };
        let (w, h) = if self.ui.sculpted { (60.0, 31.0) } else { (42.0, 24.0) };
        let t = rect(r.right() - ROW_PAD - w, r.cy() - h / 2.0, w, h);
        let mut c = self.ui.c;
        for color in [&mut c.track, &mut c.accent, &mut c.on_accent, &mut c.dim] {
            *color = color.alpha(color.a * 0.45);
        }
        self.ui.p.fill(t, h / 2.0, c.track);
        let part = Part { sculpted: false, key: title.into(), r: t, is: Is::Switch(on) };
        draw_part(self.ui.p, &c, &part);
    }
    fn language(&mut self, title: &str, sub: &str, items: &[Pick]) {
        if self.collecting() || self.st.language_choices {
            self.pick(title, sub, items);
        } else {
            let w = (self.a.w - 2.0 * ROW_PAD) * 0.54;
            if let Some(q) = self.row(title, sub, w) {
                let mut area = rect(q.right() - w, q.cy() - 19.0, w, 38.0);
                let label = items.iter().find(|i| i.1).map_or("", |i| i.0);
                self.ui.spot(area, title, 9.0, Act::LanguageChoices).detail = label.to_string();
                let c = self.ui.c;
                relief(self.ui.p, area, 9.0, c.well, c.dark, true);
                self.ui.p.icon(g::DOWN, area.cut_right(42.0), 13.0, c.text);
                area.cut_left(16.0);
                self.ui.text(label, area, 15.0, 500, c.text);
            }
        }
    }
    fn pick(&mut self, title: &str, sub: &str, items: &[Pick]) {
        if self.collecting() { self.record(Rect::default(), title, sub, &items.iter().map(|i| i.0).collect::<Vec<_>>()); return; }
        let w = items.iter().map(|i| self.ui.p.measure(i.0, 12.5, 600)).fold(0.0, f32::max) + 26.0;
        let Some(r) = self.choice_area(title, sub, w * items.len() as f32) else { return };
        let v: Vec<_> = items.iter().map(|(l, on, f)| (l.to_string(), *on, Act::Set(f.clone()))).collect();
        let from = self.ui.out.spots.len();
        self.ui.segments(r, &v);
        // Whoever cannot see the row hears which one it is.
        self.ui.out.spots[from..].iter_mut().for_each(|s| s.detail = title.into());
    }
    /// The same where there is nothing to choose just now: pale, and it does not answer.
    fn stuck(&mut self, title: &str, sub: &str, names: &[&str], on: usize) {
        if self.collecting() { self.record(Rect::default(), title, sub, names); return; }
        let w = names.iter().map(|n| self.ui.p.measure(n, 12.5, 600)).fold(0.0, f32::max) + 26.0;
        let Some(r) = self.choice_area(title, sub, w * names.len() as f32) else { return };
        let c = self.ui.c;
        let pale = |c: smooth_core::color::Color| c.alpha(c.a * 0.45);
        self.ui.p.fill(r, 12.0, pale(c.well));
        self.ui.p.fill(cell(r, names.len(), on), 9.5, pale(c.raised));
        for (n, name) in names.iter().enumerate() {
            self.ui.center(name, cell(r, names.len(), n), 12.5, if n == on { 600 } else { 400 }, pale(c.dim));
        }
    }
    /// A slider that says how much it is.
    fn slide(&mut self, title: &str, sub: &str, value: f32, says: &str, s: Slide) {
        let span = (self.a.w * 0.26).clamp(124.0, 212.0);
        let Some(q) = self.row(title, sub, span + 66.0) else { return };
        self.ui.slider(rect(q.right() - span - 66.0, q.cy() - 14.0, span, 28.0), value, title, s);
        if let Some(spot) = self.ui.out.spots.last_mut() {
            if matches!(spot.act, Act::Slide(Slide::GameHold)) {
                spot.alt = Act::Set(Rc::new(|c| c.games.hold = Games::DEFAULT_HOLD));
            }
        }
        let color = self.ui.c.text;
        self.ui.right(says, rect(q.right() - 58.0, q.y, 58.0, q.h), 12.5, 400, color);
    }
    fn button(&mut self, title: &str, sub: &str, label: &str, act: Act) {
        if self.collecting() { self.record(Rect::default(), title, sub, &[label]); return; }
        let w = self.ui.p.measure(label, 13.0, 600) + 32.0;
        if let Some(q) = self.row(title, sub, w) {
            self.ui.button(rect(q.right() - w, q.cy() - 16.0, w, 32.0), None, label, Kind::Normal, act).detail =
                [title, sub].iter().filter(|s| !s.is_empty()).map(|s| s.to_string()).collect::<Vec<_>>().join(", ");
        }
    }
    fn field(&mut self, title: &str, sub: &str, f: Field, hint: &str) {
        let w = (self.a.w - 2.0 * ROW_PAD) * if f == Field::Name { 0.54 } else { 0.44 };
        if let Some(q) = self.row(title, sub, w) {
            self.ui.field(rect(q.right() - w, q.cy() - 19.0, w, 38.0), f, hint, None, 14.0);
            if let Some(s) = self.ui.out.spots.last_mut() {
                s.detail = title.into();
            }
        }
    }
    fn note(&mut self, s: &str) {
        if self.collecting() { return; }
        let w = self.a.w - 2.0 * ROW_PAD;
        let h = self.ui.p.shared().measure(s, 12.5, 400, Some(w)).1;
        let r = self.a.cut_top(h + 12.0);
        if !self.dry {
            self.ui.para(s, rect(r.x + ROW_PAD, r.y + 4.0, w, h), 12.5, self.ui.c.dim);
        }
    }
}

macro_rules! picks {
    ($cur:expr, $a:ident . $b:ident; $($label:expr => $val:expr),+ $(,)?) => {
        &[$(($label, $cur == $val, Rc::new(|c: &mut Config| c.$a.$b = $val) as Change)),+]
    };
}

fn hold_label(seconds: f32, russian: bool) -> String {
    if russian { format!("{seconds:.1} с").replace('.', ",") } else { format!("{seconds:.1} s") }
}

fn hold_slider(games: &Games) -> Option<(f32, String)> {
    let (from, to) = Games::HOLD;
    (games.fullscreen == FullscreenBar::HoldEdge).then(|| {
        ((games.hold - from) / (to - from), hold_label(games.hold, smooth_core::i18n::russian()))
    })
}

#[test]
fn game_hold_row_follows_mode_and_language() {
    let mut games = Games::default();
    assert!(hold_slider(&games).is_none());
    games.fullscreen = FullscreenBar::HoldEdge;
    assert!(hold_slider(&games).is_some());
    assert_eq!(hold_label(games.hold, true), "0,3 с");
    assert_eq!(hold_label(games.hold, false), "0.3 s");
    assert_eq!(hold_label(2.0, true), "2,0 с");
}

fn hundredths(v: f32) -> String {
    format!("{}%", (v * 100.0).round() as u32)
}

fn defaults() -> &'static Config {
    static INITIAL: std::sync::OnceLock<Config> = std::sync::OnceLock::new();
    INITIAL.get_or_init(Config::default)
}

fn mark_switch(ui: &mut Ui, default: bool) {
    let r = ui.out.parts.last().unwrap().r;
    let x = if default { r.right() - r.h * 0.5 } else { r.x + r.h * 0.5 };
    ui.p.circle(x, r.bottom() + 4.5, 1.9, ui.c.text.alpha(0.68));
    let state = if default { tr("On") } else { tr("Off") };
    ui.out.spots.last_mut().unwrap().tip = Some(format!("{} — {}", tr("Default setting"), state));
}

/// Same units, ranges and logarithmic speed scale as the settings controls.
pub fn slider_default(s: &Slide, bar_scale: f32) -> Option<(f32, String)> {
    let d = defaults();
    let fraction = |x: f32, (a, b): (f32, f32)| (x - a) / (b - a);
    let (at, label) = match s {
        Slide::Scale => (fraction(d.bar.scale, Bar::SCALE), hundredths(d.bar.scale)),
        Slide::ScreenScale(..) => (fraction(bar_scale, Bar::SCALE), hundredths(bar_scale)),
        Slide::GameHold => (fraction(d.games.hold, Games::HOLD), hold_label(d.games.hold, smooth_core::i18n::russian())),
        Slide::Gap => (fraction(d.bar.gap, Bar::GAP), format!("{} px", d.bar.gap)),
        Slide::IconSize => (fraction(d.bar.icon_size, (Bar::ICON_SIZE_MIN, Bar::ICON_SIZE_MAX)), format!("{} px", d.bar.icon_size)),
        Slide::Round => (d.look.round, hundredths(d.look.round)),
        Slide::Tint => ((d.look.tint - 0.3) / 0.65, hundredths(d.look.tint)),
        Slide::Shadow => (d.look.shadow_soft, hundredths(d.look.shadow_soft)),
        Slide::Bounce => (fraction(d.look.bounce(), Look::BOUNCE), hundredths(d.look.bounce())),
        Slide::Pace => {
            let (a, b) = Look::PACE;
            ((d.look.pace() / a).ln() / (b / a).ln(), hundredths(d.look.pace()))
        }
        _ => return None,
    };
    let title = if matches!(s, Slide::ScreenScale(..)) { tr("Like all screens") } else { tr("Default setting") };
    Some((at.clamp(0.0, 1.0), format!("{title} — {label}")))
}

#[test]
fn marks_follow_factory_values_and_monitor_inheritance() {
    let d = Config::default();
    let at = |s| slider_default(&s, 1.25).unwrap().0;
    let linear = |(a, b): (f32, f32), s| a + (b - a) * at(s);
    let near = |x: f32, y: f32| assert!((x - y).abs() < 0.0001);
    near(linear(Bar::SCALE, Slide::Scale), d.bar.scale);
    near(linear(Bar::SCALE, Slide::ScreenScale(String::new(), String::new())), 1.25);
    near(linear(Games::HOLD, Slide::GameHold), d.games.hold);
    near(linear(Bar::GAP, Slide::Gap), d.bar.gap);
    near(linear((Bar::ICON_SIZE_MIN, Bar::ICON_SIZE_MAX), Slide::IconSize), d.bar.icon_size);
    near(linear(Look::BOUNCE, Slide::Bounce), d.look.bounce());
    let (lo, hi) = Look::PACE;
    near(lo * (hi / lo).powf(at(Slide::Pace)), d.look.pace());
    near(at(Slide::Round), d.look.round);
    near(at(Slide::Shadow), d.look.shadow_soft);
    near(0.3 + 0.65 * at(Slide::Tint), d.look.tint);
    assert!(slider_default(&Slide::Volume, 1.0).is_none());
}

pub fn island_name(i: Island) -> &'static str {
    match i {
        Island::Status => tr("Clock and status"),
        Island::Tray => tr("Tray icons"),
        Island::Pill => tr("Pill"),
        Island::Apps => tr("Apps"),
        Island::Memory => tr("Memory"),
        Island::Cpu => tr("Processor"),
        Island::Gpu => tr("Graphics card"),
        Island::Disk => tr("Disks"),
        Island::Network => tr("Network"),
        Island::Ai => tr("AI limits"),
        Island::Github => "GitHub",
        Island::ScreenTime => tr("Screen time"),
        Island::Wallpaper => tr("Wallpaper"),
        Island::Language => tr("Keyboard language"),
        Island::Sound => tr("Sound"),
        Island::Discord => tr("Discord call"),
        Island::Desktop => tr("Show desktop"),
        Island::Notes => tr("Notes"),
        Island::Folder => tr("Folder"),
    }
}

pub const CHIP_GAP: f32 = 6.0;
pub const TILE_COLS: usize = 4;
pub const TILE_GAP: f32 = 8.0;
pub const TILE_HIGH: f32 = 66.0;
pub fn chip_key(i: Island) -> String {
    format!("island:{i:?}")
}
pub fn quick_tile_key(t: QuickTile) -> String {
    format!("qtile:{t:?}")
}
fn quick_tile_meta(tile: QuickTile) -> (char, &'static str, &'static str) {
    match tile {
        QuickTile::Quiet => (g::BELL, tr("Quiet"), tr("Turn off notifications temporarily")),
        QuickTile::Focus => (g::FOCUS, tr("Focus"), tr("Start a focus timer session")),
        QuickTile::Theme => (g::BRUSH, tr("Dark / Light"), tr("Switch between dark and light theme")),
        QuickTile::Screenshot => (g::PICTURE, tr("Screenshot"), tr("Take a screenshot with Windows Snipping Tool")),
        QuickTile::ColorPicker => (g::PICKER, tr("Colour picker"), tr("Pick a colour from anywhere on screen")),
        QuickTile::NightLight => (g::NIGHT, tr("Night light"), tr("Open Windows Night light settings")),
        QuickTile::Cast => (g::CAST, tr("Cast"), tr("Connect to a wireless display")),
        QuickTile::Accessibility => (g::ACCESS, tr("Accessibility"), tr("Open Windows accessibility settings")),
        QuickTile::Notes => (g::NOTE, tr("Notes"), tr("Open notes")),
        QuickTile::Clipboard => (g::STASH, tr("Clipboard"), tr("Open clipboard history and emoji (Win+V)")),
        QuickTile::Desktop => (g::SCREEN, tr("Desktop"), tr("Minimise or restore all windows")),
        QuickTile::Lock => (g::LOCK, tr("Lock"), tr("Lock your Windows session")),
        QuickTile::Sleep => (g::MOON, tr("Sleep"), tr("Put the computer to sleep")),
        QuickTile::TaskManager => (g::SPEED, tr("Task Manager"), tr("Open Windows Task Manager")),
        QuickTile::Display => (g::SUN, tr("Display"), tr("Open Windows display settings")),
        QuickTile::Airplane => (g::GLOBE, tr("Airplane mode"), tr("Open Windows airplane mode settings")),
        QuickTile::BarLock => (g::PIN, tr("Lock the bar"), tr("Prevent islands from being dragged on the bar")),
        QuickTile::Calculator => (g::CALC, tr("Calculator"), tr("Open Windows Calculator")),
        QuickTile::Settings => (g::SETTINGS, tr("Settings"), tr("Open Windows settings")),
        QuickTile::BarSettings => (g::SLIDERS, tr("Bar settings"), tr("Open Smooth Plus settings")),
    }
}
/// Interactive 4-column mini-grid of enabled quick settings buttons, draggable like bar islands.
fn quick_order(l: &mut List) {
    let list = l.st.cfg.bar.quick_tiles.clone();
    let rows = list.len().div_ceil(TILE_COLS).max(1) as f32;
    let h = rows * (TILE_HIGH + TILE_GAP) - TILE_GAP + 16.0 + 6.0;
    let r = l.a.cut_top(h).inset(0.0, 3.0);
    l.record(r, tr("Order in quick settings"), "", &[]);
    if l.dry {
        return;
    }
    l.group(r);
    let a = r.inset(8.0, 8.0);
    if list.is_empty() {
        l.ui.center(tr("No buttons enabled. Turn on any tile below."), a, 12.5, 400, l.ui.c.dim);
        return;
    }
    let cell_w = (a.w + TILE_GAP) / TILE_COLS as f32;
    let cell_h = TILE_HIGH + TILE_GAP;
    for (n, tile) in list.into_iter().enumerate() {
        let (glyph, name, sub) = quick_tile_meta(tile);
        let q = rect(a.x + (n % TILE_COLS) as f32 * cell_w, a.y + (n / TILE_COLS) as f32 * cell_h, cell_w - TILE_GAP, TILE_HIGH);
        let key = quick_tile_key(tile);
        l.ui.out.sprites.push(Sprite { key: key.clone(), r: q, draw: Drawn::Chip(glyph, name.into(), false), magnify: false });
        let s = l.ui.spot(q, name, 12.0, Act::None);
        s.tip = Some(format!("{name} · {sub}"));
        (s.glow, s.pic, s.drag) = (None, Some(key.clone()), Some(key));
    }
}
/// Card grid of quick settings toggles, matching the island switches layout.
fn quick_switches(l: &mut List, tiles: &[QuickTile]) {
    let columns = ((l.a.w - 16.0) / 118.0).floor().clamp(3.0, 4.0) as usize;
    const HIGH: f32 = 92.0;
    let lines = tiles.len().div_ceil(columns) as f32;
    let r = l.a.cut_top(lines * (HIGH + CHIP_GAP) - CHIP_GAP + 16.0 + 6.0).inset(0.0, 3.0);
    for (i, &tile) in tiles.iter().enumerate() {
        let (_, name, sub) = quick_tile_meta(tile);
        let width = (r.w - 16.0 + CHIP_GAP) / columns as f32;
        let q = rect(r.x + 8.0 + (i % columns) as f32 * width, r.y + 8.0 + (i / columns) as f32 * (HIGH + CHIP_GAP), width - CHIP_GAP, HIGH);
        l.record(q, name, sub, &[]);
    }
    if l.dry {
        return;
    }
    let c = l.ui.c;
    let ui = &mut *l.ui;
    ui.p.fill(r, ROW_RADIUS, c.well.alpha(0.035));
    let a = r.inset(8.0, 8.0);
    let cell = (a.w + CHIP_GAP) / columns as f32;
    for (n, &tile) in tiles.iter().enumerate() {
        let (glyph, name, sub) = quick_tile_meta(tile);
        let on = ui.st.cfg.bar.has_quick_tile(tile);
        let q = rect(a.x + (n % columns) as f32 * cell, a.y + (n / columns) as f32 * (HIGH + CHIP_GAP), cell - CHIP_GAP, HIGH);
        let tint = c.accent.mix(c.text, 0.28);
        ui.p.fill_gradient(q, 13.0, &[(0.0, tint.alpha(if on { 0.15 } else { 0.04 })), (1.0, c.card)], false);
        ui.p.stroke(q, 13.0, 1.0, if on { tint.alpha(0.23) } else { c.line });
        let ink = if on { c.text } else { c.faint };
        ui.p.icon(glyph, rect(q.x, q.y + 9.0, q.w, 20.0), 18.0, if on { tint } else { c.faint });
        ui.center(name, rect(q.x + 3.0, q.y + 33.0, q.w - 6.0, 18.0), fitting(ui.p, name, 12.0, 600, q.w - 6.0), 600, ink);
        ui.knob(rect(q.cx() - 21.0, q.bottom() - 32.0, 42.0, 23.0), on, name);
        let s = ui.spot(q, name, 13.0, Act::Set(Rc::new(move |c| c.bar.toggle_quick_tile(tile))));
        s.role = Role::Toggle(on);
        s.detail = sub.into();
        mark_switch(ui, defaults().bar.has_quick_tile(tile));
    }
}
fn island_glyph(i: Island) -> char {
    match i {
        Island::Status => g::CLOCK,
        Island::Tray => g::UP,
        Island::Pill => g::PLAY,
        Island::Apps => g::APPS,
        Island::Memory => g::MEMORY,
        Island::Cpu => g::CPU,
        Island::Gpu => g::GPU,
        Island::Disk => g::DISK,
        Island::Network => g::NETWORK,
        Island::Ai => g::BOLT,
        Island::Github => g::CODE,
        Island::ScreenTime => g::SCREEN,
        Island::Wallpaper => g::PICTURE,
        Island::Language => g::KEYBOARD,
        Island::Sound => g::VOLUME[3],
        Island::Discord => g::HEADPHONES,
        Island::Desktop => g::SCREEN,
        Island::Notes => g::NOTE,
        Island::Folder => g::FOLDER,
    }
}
fn chip_name(i: Island) -> &'static str {
    match i {
        Island::Status => tr("Clock"),
        Island::Pill => tr("Music"),
        Island::Ai => tr("AI"),
        Island::Tray => tr("Tray"),
        Island::Language => tr("Language"),
        Island::Desktop => tr("Desktop"),
        Island::Discord => tr("Discord"),
        i => island_name(i),
    }
}
/// The bar in small: its islands side by side, to be dragged where they should be.
fn order(l: &mut List) {
    let list = l.st.cfg.bar.shown();
    let cell = (l.a.w - 16.0 + CHIP_GAP) / list.len().max(1) as f32;
    let icons_only = cell - CHIP_GAP < 44.0;
    let r = l.a.cut_top(if icons_only { 62.0 } else { 84.0 }).inset(0.0, 3.0);
    l.record(r, tr("Order on the bar"), "", &[]);
    if l.dry {
        return;
    }
    l.group(r);
    let a = r.inset(8.0, 8.0);
    let place = |at: f32| rect(a.x + at * cell, a.y, cell - CHIP_GAP, a.h);
    for (n, i) in list.iter().copied().enumerate() {
        let (r, key) = (place(n as f32), chip_key(i));
        let name = match i {
            _ if icons_only => "",
            Island::Cpu => tr("CPU"),
            Island::Gpu => tr("GPU"),
            Island::Apps => tr("Start"),
            Island::Desktop => tr("Desk"),
            Island::ScreenTime => tr("Time"),
            Island::Memory => tr("RAM"),
            Island::Language => tr("Lang."),
            Island::Wallpaper => tr("Image"),
            i => chip_name(i),
        };
        l.ui.out.sprites.push(Sprite { key: key.clone(), r, draw: Drawn::Chip(island_glyph(i), name.into(), false), magnify: false });
        let s = l.ui.spot(r, island_name(i), 12.0, Act::None);
        s.tip = Some(island_name(i).into());
        // It answers the pointer itself, by rising and giving way.
        (s.glow, s.pic, s.drag) = (None, Some(key.clone()), Some(key));
    }
}

/// All islands that can be taken off, each with its switch under it. They keep their places here whether
/// they are on the bar or not; those that are off are pale.
/// `out`: those that are on but have no room.
fn switches(l: &mut List, out: &[Island]) {
    let columns = ((l.a.w - 16.0) / 108.0).floor().clamp(3.0, 5.0) as usize;
    const HIGH: f32 = 92.0;
    let all: Vec<Island> = Island::ALL.iter().copied().filter(|i| !matches!(i, Island::Tray | Island::Apps)).collect();
    let lines = all.len().div_ceil(columns) as f32;
    let r = l.a.cut_top(lines * (HIGH + CHIP_GAP) - CHIP_GAP + 16.0 + 6.0).inset(0.0, 3.0);
    for (i, &island) in all.iter().enumerate() {
        let width = (r.w - 16.0 + CHIP_GAP) / columns as f32;
        let q = rect(r.x + 8.0 + (i % columns) as f32 * width, r.y + 8.0 + (i / columns) as f32 * (HIGH + CHIP_GAP), width - CHIP_GAP, HIGH);
        l.record(q, island_name(island), "", &[]);
    }
    if l.dry {
        return;
    }
    let c = l.ui.c;
    let ui = &mut *l.ui;
    ui.p.fill(r, ROW_RADIUS, c.well.alpha(0.035));
    let a = r.inset(8.0, 8.0);
    let cell = (a.w + CHIP_GAP) / columns as f32;
    for (n, i) in all.into_iter().enumerate() {
        let on = ui.st.cfg.bar.shows(i);
        let q = rect(a.x + (n % columns) as f32 * cell, a.y + (n / columns) as f32 * (HIGH + CHIP_GAP), cell - CHIP_GAP, HIGH);
        let name = match i {
            Island::Pill | Island::Language | Island::Desktop => chip_name(i),
            i => island_name(i),
        };
        let tint = c.accent.mix(c.text, 0.28);
        ui.p.fill_gradient(q, 13.0, &[(0.0, tint.alpha(if on { 0.15 } else { 0.04 })), (1.0, c.card)], false);
        ui.p.stroke(q, 13.0, 1.0, if on { tint.alpha(0.23) } else { c.line });
        let ink = if on { c.text } else { c.faint };
        // Three lines where there are two otherwise, so that nothing moves when it comes and goes.
        let tight = on && out.contains(&i);
        let up = if tight { 4.0 } else { 0.0 };
        ui.p.icon(island_glyph(i), rect(q.x, q.y + 9.0 - up, q.w, 20.0), 18.0, if on { tint } else { c.faint });
        if tight {
            let says = tr("No room");
            ui.center(says, rect(q.x + 3.0, q.y + 43.0, q.w - 6.0, 14.0), fitting(ui.p, says, 10.5, 600, q.w - 6.0), 600, c.warn);
        }
        ui.center(name, rect(q.x + 3.0, q.y + 33.0 - 1.5 * up, q.w - 6.0, 18.0), fitting(ui.p, name, 12.0, 600, q.w - 6.0), 600, ink);
        ui.knob(rect(q.cx() - 21.0, q.bottom() - 32.0, 42.0, 23.0), on, name);
        ui.spot(q, name, 13.0, Act::Set(Rc::new(move |c| c.bar.show(i, !on)))).role = Role::Toggle(on);
        mark_switch(ui, defaults().bar.shows(i));
        if i == Island::Discord {
            // It is not on the bar most of the time, and people wonder why.
            ui.out.spots.last_mut().unwrap().tip = Some(tr("Appears only during a call").into());
        }
    }
}

/// A design and what there is to know about it.
fn design(d: Design) -> (&'static str, &'static str) {
    match d {
        Design::Standard => (tr("Standard"), tr("The glass as it has always been")),
        Design::Liquid => (tr("Liquid glass"), tr("Clear, with light along its thick edges")),
        Design::Silver => (tr("Silver"), tr("Polished metal, light or dark like the theme")),
        Design::Obsidian => (tr("Obsidian"), tr("Deep black glass, dark in every theme")),
        Design::Aurora => (tr("Northern lights"), tr("Colours drift slowly; they rest while something is full screen")),
        Design::Matte => (tr("Matte"), tr("Calm and plain, without highlights")),
        Design::Chameleon => (tr("Chameleon"), tr("The glass and the accent take the colours of the wallpaper")),
    }
}
/// They do not fit into one row. Only one of the two has the plate.
/// Draw a small working sample using the same finish as the compositor.
fn sample(ui: &Ui, r: Rect, look: &Look, d: Design) {
    use smooth_core::color::{readable, rgb, Color, Palette};
    let st = ui.st;
    let dark = match look.theme {
        Theme::Dark => true,
        Theme::Light => false,
        Theme::Auto => st.look.dark,
    };
    let accent = match look.accent.as_str() {
        "windows" => st.look.accent.map(|c| readable(rgb(c))),
        c => Color::parse(c),
    }.filter(|_| d != Design::Chameleon).unwrap_or(st.accent);
    let pal = Palette::of(d, dark, accent, st.wall, look.tint);
    let p = &ui.p;
    let edge = st.edge_on(ui.ctx.monitor);
    let moon = rgb(0xffc28e).mix(st.wall[1], 0.3);
    let sky = rgb(0x465899).mix(st.wall[0], 0.38);
    p.fill_gradient(r, 10.0, &[(0.0, sky), (0.62, rgb(0x9b78ab)), (1.0, moon)], true);
    let glow = rect(r.cx() - r.w * 0.22, r.y - r.h * 0.6, r.w, r.h * 1.65);
    p.fill_light(r, 10.0, glow, &smooth_compose::pane::fall(rgb(0xffecd4).alpha(0.55)));
    let a = match edge {
        Edge::Left | Edge::Right => rect(if edge == Edge::Left { r.x + 10.0 } else { r.right() - 46.0 }, r.y + 7.0, 36.0, r.h - 14.0),
        Edge::Top | Edge::Bottom => rect(r.x + 8.0, if edge == Edge::Top { r.y + 10.0 } else { r.bottom() - 46.0 }, r.w - 16.0, 36.0),
    };
    let radius = 18.0 * look.round;
    if look.shadow {
        p.exactly(|p| p.fill(a.offset(0.0, 3.0), radius, Color::BLACK.alpha(0.22)));
    }
    if look.glass == Glass::Solid || !st.look.transparency {
        p.exactly(|p| p.fill(a, radius, pal.solid));
    }
    smooth_compose::pane::draw(p, &pal, a, radius);
    if edge.vertical() {
        p.icon(g::WIFI[4], rect(a.x, a.y + 5.0, a.w, 18.0), 14.0, pal.text);
        ui.center("16", rect(a.x, a.cy() - 7.0, a.w, 16.0), 12.5, 600, pal.text);
        ui.center("29", rect(a.x, a.cy() + 6.0, a.w, 16.0), 12.5, 600, pal.text);
    } else {
        let mut b = a.inset(9.0, 0.0);
        let note = b.cut_left(22.0).center(21.0, 21.0);
        p.fill(note, 7.0, pal.accent);
        p.icon(g::MUSIC, note, 12.0, pal.on_accent);
        if b.w > 66.0 {
            p.icon(g::WIFI[4], b.cut_right(20.0), 13.0, pal.text);
        }
        ui.center("16:29", b, 13.0, 600, pal.text);
    }
}

fn designs(l: &mut List) {
    const LINE: f32 = 34.0;
    const IMAGE: f32 = 78.0;
    let r = l.a.cut_top(156.0 + IMAGE * 2.0).inset(0.0, 3.0);
    for (n, group) in Design::ALL.chunks(4).enumerate() {
        let y = r.y + 54.0 + n as f32 * (IMAGE + LINE + 10.0);
        let row = rect(r.x, y, r.w, IMAGE + LINE).inset(ROW_PAD, 0.0);
        for (i, &d) in group.iter().enumerate() {
            let (name, sub) = design(d);
            l.record(cell(row, group.len(), i), name, sub, &[]);
        }
    }
    if l.dry {
        return;
    }
    let (c, now) = (l.ui.c, l.st.cfg.look.design);
    l.group(r);
    let q = r.inset(ROW_PAD, 0.0);
    l.ui.text(design(now).0, rect(q.x, q.y + 9.0, q.w, 21.0), 15.0, 600, c.text);
    l.ui.text(design(now).1, rect(q.x, q.y + 30.0, q.w, 18.0), 12.5, 400, c.dim);
    for (n, some) in Design::ALL.chunks(4).enumerate() {
        let items: Vec<_> = some.iter().map(|d| (*d, Rc::new(move |c: &mut Config| c.look.design = *d) as Change)).map(|(d, f)| (design(d).0.to_string(), d == now, Act::Set(f))).collect();
        let from = l.ui.out.spots.len();
        let y = q.y + 54.0 + n as f32 * (IMAGE + LINE + 10.0);
        let labels = rect(q.x, y + IMAGE, q.w, LINE);
        l.ui.segments(labels, &items);
        for (i, &d) in some.iter().enumerate() {
            let b = cell(labels, items.len(), i);
            let image = rect(b.x + 1.0, y, b.w - 2.0, IMAGE - 5.0);
            sample(&mut l.ui, image, &l.st.cfg.look, d);
            if now == d {
                l.ui.p.stroke(image.inset(-1.5, -1.5), 11.5, 2.0, c.accent);
            }
            let s = &mut l.ui.out.spots[from + i];
            s.detail = design(d).1.into();
            s.r = rect(b.x, y, b.w, b.bottom() - y);
        }
    }
}

fn my_themes(l: &mut List) {
    let st = l.st;
    let cfg = &st.cfg;
    let name = st.draft(Field::ThemeName).trim();
    let message = if name.chars().any(char::is_control) {
        tr("Use a single line for the name")
    } else if !name.is_empty() && cfg.has_theme(name) {
        tr("This name is taken. Choose another.")
    } else {
        ""
    };
    let r = l.a.cut_top(66.0 + if message.is_empty() { 0.0 } else { 23.0 }).inset(0.0, 3.0);
    l.record(r, tr("Save current theme"), tr("Theme name"), &[]);
    if !l.dry {
        let c = l.ui.c;
        l.group(r);
        let mut row = rect(r.x + ROW_PAD, r.y + 13.0, r.w - ROW_PAD * 2.0, 34.0);
        let title = tr("Save current theme");
        let save = row.cut_right(l.ui.p.measure(title, 13.0, 600) + 32.0);
        row.cut_right(10.0);
        l.ui.field(row, Field::ThemeName, tr("Theme name"), None, 13.0);
        let ready = !name.is_empty() && message.is_empty();
        l.ui.button(save, None, title, if ready { Kind::Primary } else { Kind::Normal }, Act::SaveTheme);
        if !message.is_empty() {
            l.ui.text(message, rect(row.x + 5.0, row.bottom() + 3.0, row.w, 20.0), 12.0, 500, c.text);
        }
    }
    let current = SavedTheme::from_look(&cfg.look);
    let all: Vec<_> = cfg.themes.iter().collect();
    let selected = all.iter().position(|(_, saved)| **saved == current);
    for (n, group) in all.chunks(3).enumerate() {
        let row = l.a.cut_top(128.0).inset(0.0, 3.0);
        for (i, (name, _)) in group.iter().enumerate() {
            l.record(cell(row.inset(ROW_PAD, 0.0), 3, i), name, "", &[]);
        }
        if l.dry {
            continue;
        }
        let q = row.inset(ROW_PAD, 0.0);
        let width = q.w * group.len() as f32 / 3.0;
        let labels = rect(q.x, row.y + 80.0, width, 34.0);
        l.group(rect(row.x, row.y, width + 2.0 * ROW_PAD, row.h));
        let items: Vec<_> = group.iter().enumerate().map(|(i, &(name, theme))| {
            let theme = theme.clone();
            let set: Change = Rc::new(move |cfg: &mut Config| theme.apply(&mut cfg.look));
            let label = if name.chars().count() > 19 { format!("{}…", name.chars().take(18).collect::<String>()) } else { name.clone() };
            (label, selected == Some(n * 3 + i), Act::Set(set))
        }).collect();
        let from = l.ui.out.spots.len();
        l.ui.segments(labels, &items);
        if let Some(part) = l.ui.out.parts.last_mut() {
            part.key = format!("theme-row-{n}");
        }
        for (i, &(name, saved)) in group.iter().enumerate() {
            let b = cell(labels, items.len(), i);
            let image = rect(b.x + 1.0, row.y + 8.0, b.w - 2.0, 67.0);
            let mut look = cfg.look.clone();
            saved.apply(&mut look);
            if l.ui.p.sees(image) {
                sample(&mut l.ui, image, &look, saved.design);
            }
            let spot = &mut l.ui.out.spots[from + i];
            spot.r = rect(b.x, image.y, b.w, b.bottom() - image.y);
            spot.label = name.clone();
            spot.detail = design(saved.design).0.into();
            spot.tip = Some(format!("{} · {}", name, design(saved.design).0));
            let ask = if cfg.confirm.theme {
                Act::Open(What::Menu(Menu::Theme(name.clone())))
            } else {
                let gone = name.clone();
                Act::Set(Rc::new(move |c| c.drop_theme(&gone)))
            };
            spot.alt = ask.clone();
            // In the corner that the little bar leaves free.
            let edge = st.edge_on(l.ui.ctx.monitor);
            let x = if edge == Edge::Right { image.x + 4.0 } else { image.right() - 24.0 };
            let y = if edge == Edge::Top { image.bottom() - 24.0 } else { image.y + 4.0 };
            let cross = rect(x, y, 20.0, 20.0);
            l.ui.p.fill(cross, 10.0, smooth_core::color::Color::BLACK.alpha(0.45));
            l.ui.p.icon(g::CLOSE, cross, 9.0, smooth_core::color::Color::WHITE);
            l.ui.spot(cross, &format!("{} {}", tr("Delete"), name), 10.0, ask).tip = Some(tr("Delete").into());
        }
    }
}

fn rows(l: &mut List, p: Page) {
    let st = l.st;
    let cfg = &st.cfg;
    match p {
        Page::General => {
            if !l.collecting() && tiny(l.ui.ctx) { l.shortcuts(); }
            l.language(tr("Language"), tr("Automatic uses the Windows language."), picks!(cfg.general.language, general.language; tr("Automatic") => Lang::Auto, "English" => Lang::En, "Русский" => Lang::Ru));
            l.field(tr("What to call you"), tr("Used in your greeting on the home panel."), Field::Name, st.user.split(' ').next().unwrap_or(""));
            l.switch(tr("Start with Windows"), tr("Open the bar when you sign in."), st.autostart, false, Act::Autostart(!st.autostart));
            let title = tr("Keys in games run as administrator");
            if st.trial {
                l.stuck_toggle(title, tr("Available when the bar is fully on."), false);
            } else if st.elevated || st.rights == smooth_platform::helper::Rights::Raised {
                l.stuck_toggle(title, tr("The bar already has these rights."), true);
            } else if st.rights == smooth_platform::helper::Rights::Whole {
                l.stuck_toggle(title, tr("This account has no administrator rights."), false);
            } else {
                let sub = if st.helper == crate::helper::Status::Failed {
                    tr("Could not turn this on. In such games Win and Alt+Tab open what Windows has.")
                } else {
                    tr("So that Win and Alt+Tab open the bar in games run as administrator too. Windows asks for permission once.")
                };
                l.switch(title, sub, cfg.general.helper, defaults().general.helper, Act::Helper(!cfg.general.helper));
            }
            l.toggle(tr("Replace the taskbar"), tr("Hide the Windows taskbar while Smooth Plus is running."), cfg.general.replace_taskbar, defaults().general.replace_taskbar, |c| c.general.replace_taskbar ^= true);
            l.toggle(tr("Step aside for games"), tr("In full-screen games, hide the bar and let Windows handle shortcuts."), cfg.games.step_aside, defaults().games.step_aside, |c| c.games.step_aside ^= true);
            l.pick(
                tr("In full-screen games"),
                tr("Hold the pointer at the bar's edge to bring it out without disturbing the game."),
                picks!(cfg.games.fullscreen, games.fullscreen; tr("Stay hidden") => FullscreenBar::AsNow, tr("Hold the pointer at the edge") => FullscreenBar::HoldEdge),
            );
            if let Some((value, label)) = hold_slider(&cfg.games) {
                l.slide(tr("How long to hold"), "", value, &label, Slide::GameHold);
            }
            l.note(tr("Changes appear immediately. When you close the settings, the bar asks whether to keep them."));
        }
        Page::Bar => {
            l.section(tr("Position and size"));
            l.pick(tr("Place on the screen"), "", picks!(cfg.bar.edge, bar.edge;
                tr("Bottom") => Edge::Bottom, tr("Top") => Edge::Top, tr("Left") => Edge::Left, tr("Right") => Edge::Right));
            let (from, to) = Bar::SCALE;
            l.slide(tr("Size of the bar"), tr("For window size, see Appearance → Colors and font."), (cfg.bar.scale - from) / (to - from), &hundredths(cfg.bar.scale), Slide::Scale);
            let (from, to) = Bar::GAP;
            l.slide(tr("Space between the islands"), "", (cfg.bar.gap - from) / (to - from), &format!("{} px", cfg.bar.gap as u32), Slide::Gap);
            l.section(tr("Window behavior"));
            l.pick(
                tr("Automatically hide the bar"),
                tr("Touch the edge of the screen to bring it back"),
                picks!(cfg.bar.hide, bar.hide; tr("Never") => Hide::Never, tr("When in the way") => Hide::Covered, tr("Always") => Hide::Always),
            );
            match cfg.bar.hide {
                Hide::Never => l.toggle(tr("Keep windows clear of the bar"), tr("Maximized windows stop at the edge of the bar."), cfg.bar.reserve_space, defaults().bar.reserve_space, |c| c.bar.reserve_space ^= true),
                Hide::Covered => l.note(tr("The bar hides when a window reaches it. Notifications, codes and volume can still appear.")),
                Hide::Always => l.note(tr("Notifications, codes and volume can still appear.")),
            }
            l.toggle(tr("Open separate pop-ups"), tr("Open panels without moving the icons on the bar"), cfg.bar.floating_panels, defaults().bar.floating_panels, |c| c.bar.floating_panels ^= true);
        }
        Page::Monitors => {
            l.section(tr("Multiple displays"));
            l.toggle(tr("Show the bar on all monitors"), "", cfg.bar.all_screens, defaults().bar.all_screens, |c| c.bar.all_screens ^= true);
            if cfg.bar.all_screens {
                l.pick(
                    tr("Which apps to show"),
                    tr("Choose which windows appear on each monitor."),
                    picks!(cfg.bar.apps_on, bar.apps_on; tr("All") => AppsOn::Everywhere, tr("All on main") => AppsOn::MainAndOwn, tr("Only its own") => AppsOn::Own),
                );
            }
            each_screen(l);
        }
        Page::Islands => {
            l.section(tr("Order on the bar"));
            // Only what is there can be in the middle.
            let middle = [(tr("Whole bar"), Centre::Row, None), (tr("Apps"), Centre::Apps, None), (tr("Music"), Centre::Pill, Some(Island::Pill)), (tr("Clock"), Centre::Status, Some(Island::Status))];
            let middle: Vec<Pick> = middle
                .into_iter()
                .filter(|m| m.2.is_none_or(|i| cfg.bar.shows(i)))
                .map(|(name, to, _)| (name, cfg.bar.centred() == to, Rc::new(move |c: &mut Config| c.bar.centre = to) as Change))
                .collect();
            l.pick(tr("In the middle of the screen"), "", &middle);
            l.note(tr("Drag to reorder. Start and app icons always stay on the bar."));
            order(l);
            l.section(tr("What to show"));
            let out = if l.collecting() { vec![] } else { crate::layout::left_out(l.st, l.ui.p.shared()) };
            switches(l, &out);
            if !out.is_empty() {
                l.note(tr("Not all islands fit on the screen. Lower the size of the bar or the gap between islands, or take another one off."));
            }
            let at = |to: DiscordPlace, on: bool| Rc::new(move |c: &mut Config| {
                c.bar.discord = DiscordPlace::Island;
                c.bar.show(Island::Discord, on);
                c.bar.discord = to;
            }) as Change;
            let above = cfg.bar.discord == DiscordPlace::Preview;
            let island = cfg.bar.shows(Island::Discord);
            l.pick(tr("Discord call"), "", &[
                (tr("Own island"), island, at(DiscordPlace::Island, true)),
                (tr("Over its icon"), above, at(DiscordPlace::Preview, true)),
                (tr("Hidden"), !island && !above, at(DiscordPlace::Island, false)),
            ]);
            l.note(if above {
                tr("Point at the Discord icon during a call: microphone and sound are under the picture of its window.")
            } else {
                tr("Discord appears only during a call, when the bar replaces the Windows taskbar.")
            });
            if !cfg.bar.shows(Island::Pill) {
                l.note(tr("Even with music hidden, the bar can still show notifications, codes, volume and timers."));
            }
            if !cfg.bar.shows(Island::Status) && cfg.general.win_key {
                l.note(tr("Without the clock, quick settings still open with Win + A."));
            }
            if cfg.bar.shows(Island::Language) && st.languages.len() < 2 {
                l.note(tr("The language appears on the bar when Windows has two keyboard languages or more."));
            }
            l.button(tr("Tray icons"), "", tr("Choose"), Act::Open(What::Quick(Quick::Tray)));
        }
        Page::Icons => {
            l.section(tr("App icons"));
            let (size, range) = (cfg.bar.icon_size, Bar::ICON_SIZE_MAX - Bar::ICON_SIZE_MIN);
            l.slide(tr("App icon size"), "", (size - Bar::ICON_SIZE_MIN) / range, &format!("{} px", size as u32), Slide::IconSize);
            l.toggle(tr("One style for all icons"), tr("Every icon on the bar gets the same rounded shape"), cfg.bar.one_shape, defaults().bar.one_shape, |c| c.bar.one_shape ^= true);
            l.toggle(tr("Match icon shapes in lists"), tr("In the lists of sound, memory and processor"), cfg.bar.one_shape_lists, defaults().bar.one_shape_lists, |c| c.bar.one_shape_lists ^= true);
            l.toggle(tr("Match icon shapes in Start"), tr("In pinned apps, folders, all apps and search"), cfg.bar.one_shape_start, defaults().bar.one_shape_start, |c| c.bar.one_shape_start ^= true);
            l.section(tr("Using the mouse"));
            l.toggle(tr("Show names while pointing"), "", cfg.bar.labels, defaults().bar.labels, |c| c.bar.labels ^= true);
            l.toggle(tr("Show the whole window when pointing at its picture"), "", cfg.bar.peek, defaults().bar.peek, |c| c.bar.peek ^= true);
            l.toggle(tr("Message counts on icons"), tr("A red circle with a number like in Discord, or a small dot"), cfg.bar.counts, defaults().bar.counts, |c| c.bar.counts ^= true);
            l.toggle(tr("Copy and download progress on icons"), tr("A thin bar at the bottom of the icon"), cfg.bar.marks, defaults().bar.marks, |c| c.bar.marks ^= true);
            l.toggle(tr("Middle-click to close an app"), tr("Closes all its windows instead of opening a new one"), cfg.bar.middle_click_closes, defaults().bar.middle_click_closes, |c| c.bar.middle_click_closes ^= true);
            if !cfg.bar.hidden_apps.is_empty() { l.section(tr("Hidden apps")); }
            for id in &cfg.bar.hidden_apps {
                let k = id.clone();
                l.button(&st.app_name(id), tr("Hidden from the bar"), tr("Show again"), Act::Set(Rc::new(move |c| c.bar.hidden_apps.retain(|x| *x != k))));
            }
        }
        Page::Details => {
            if cfg.bar.shows(Island::Status) {
                l.section(tr("Clock and status"));
                l.toggle(tr("Show downloads"), "", cfg.bar.show_downloads, defaults().bar.show_downloads, |c| c.bar.show_downloads ^= true);
            }
            l.section(tr("Music"));
            if cfg.bar.shows(Island::Pill) {
                l.pick(
                    tr("Music display"),
                    tr("Choose how the current song appears."),
                    picks!(cfg.bar.music, bar.music; tr("Cover and title") => Music::Full, tr("Only the cover") => Music::Cover, tr("Only an icon") => Music::Small, tr("Dots only") => Music::Dots),
                );
                let label = if cfg.bar.music == Music::Small { tr("Icon spins like a record") } else { tr("Cover spins like a record") };
                if cfg.bar.music == Music::Dots {
                    l.stuck_toggle(label, "", cfg.bar.music_record);
                } else {
                    l.toggle(label, "", cfg.bar.music_record, defaults().bar.music_record, |c| c.bar.music_record ^= true);
                }
                l.toggle(tr("Island takes the colour of the album"), "", cfg.bar.music_glass, defaults().bar.music_glass, |c| c.bar.music_glass ^= true);
            }
            l.toggle(tr("Colour from the album cover"), "", cfg.look.album_colour, defaults().look.album_colour, |c| c.look.album_colour ^= true);
            if cfg.bar.shows(Island::Disk) || cfg.bar.shows(Island::Memory) { l.section(tr("Disks and memory")); }
            if cfg.bar.shows(Island::Disk) {
                l.pick(tr("Disk information"), "", picks!(cfg.bar.disk, bar.disk; tr("Free space") => DiskShows::Free, tr("Activity") => DiskShows::Activity));
            }
            if cfg.bar.shows(Island::Memory) {
                l.pick(
                    tr("Memory per app"),
                    tr("Show RAM usage or all memory allocated to each app."),
                    picks!(cfg.bar.memory, bar.memory; tr("Main memory") => MemoryShows::Ram, tr("All of it") => MemoryShows::All),
                );
            }
            if cfg.bar.shows(Island::Gpu) {
                l.section(tr("Graphics card"));
                l.pick(
                    tr("On the graphics card island"),
                    tr("If temperature is unavailable, only load is shown."),
                    picks!(
                        cfg.bar.gpu, bar.gpu;
                        tr("Load") => GpuShows::Load,
                        tr("Temperature") => GpuShows::Heat,
                        tr("Both") => GpuShows::Both
                    ),
                );
            }
            if cfg.bar.shows(Island::Folder) { l.section(tr("Folder on the bar")); }
            if cfg.bar.shows(Island::Folder) {
                let cur_path = st.bar_folder_root();
                let cur_name = st.bar_folder_name();
                l.button(&format!("{}: {cur_name}", tr("Folder on the bar")), &cur_path, tr("Choose…"), Act::ChooseFolder);
                let norm = |s: &str| s.trim().trim_end_matches(['\\', '/']).to_lowercase();
                let cur_norm = norm(&cur_path);
                let mut quick: Vec<(&str, String)> = vec![(tr("Downloads"), String::new())];
                if !st.desktop_dir.is_empty() {
                    quick.push((tr("Desktop"), st.desktop_dir.clone()));
                }
                if !st.documents_dir.is_empty() {
                    quick.push((tr("Documents"), st.documents_dir.clone()));
                }
                let picks: Vec<Pick> = quick
                    .into_iter()
                    .map(|(label, path)| {
                        let on = if path.is_empty() {
                            cfg.bar.folder.is_empty() || (!st.downloads.is_empty() && cur_norm == norm(&st.downloads))
                        } else {
                            cur_norm == norm(&path)
                        };
                        let val = path.clone();
                        (label, on, Rc::new(move |c: &mut Config| c.bar.folder = val.clone()) as Change)
                    })
                    .collect();
                l.pick(tr("Quick folders"), "", &picks);
                l.pick(
                    tr("Sort files"),
                    "",
                    picks!(cfg.bar.folder_sort, bar.folder_sort; tr("Newest first") => FolderSort::Newest, tr("By name") => FolderSort::Name),
                );
            }
            l.note(tr("To configure a hidden island, turn it on in Layout."));
        }
        Page::QuickTiles => {
            l.section(tr("Order in quick settings"));
            l.note(tr("Drag to reorder. Toggle buttons below to show or hide them."));
            quick_order(l);
            l.section(tr("Standard tiles"));
            quick_switches(l, QuickTile::DEFAULT);
            l.section(tr("Extra actions"));
            quick_switches(l, QuickTile::EXTRA);
            if cfg.bar.quick_tiles != QuickTile::DEFAULT {
                l.button(
                    tr("Reset tiles"),
                    tr("Restore the default quick settings buttons"),
                    tr("Reset"),
                    Act::Set(Rc::new(|c| c.bar.quick_tiles = QuickTile::DEFAULT.to_vec())),
                );
            }
            l.section(tr("Devices"));
            l.toggle(
                tr("Battery of devices"),
                tr("Show in quick settings and warn at 15% or below"),
                cfg.bar.device_battery,
                defaults().bar.device_battery,
                |c| c.bar.device_battery ^= true,
            );
        }
        Page::Look => {
            l.section(tr("Choose a design"));
            designs(l);
            if cfg.look.design.dark(false) {
                l.stuck(tr("Theme"), tr("This design is always dark"), &[tr("Dark"), tr("Light"), tr("Like Windows")], 0);
            } else {
                l.pick(tr("Theme"), "", picks!(cfg.look.theme, look.theme; tr("Dark") => Theme::Dark, tr("Light") => Theme::Light, tr("Like Windows") => Theme::Auto));
            }
            l.note(tr("Change the background, font and window size under Colors and font."));
        }
        Page::Themes => {
            l.section(tr("My themes"));
            my_themes(l);
        }
        Page::Colors => {
            l.section(tr("Background and color"));
            l.pick(
                tr("Background"),
                tr("Blurring open windows uses more resources than blurring the wallpaper."),
                picks!(cfg.look.glass, look.glass; tr("Live") => Glass::Live, tr("Wallpaper") => Glass::Wallpaper, tr("Solid") => Glass::Solid),
            );
            if let Some(q) = l.row(tr("Tint"), tr("How strongly the glass is coloured"), 230.0) {
                let r = rect(q.right() - 220.0, q.cy() - 15.0, 220.0, 30.0);
                l.ui.slider(r, (cfg.look.tint - 0.3) / 0.65, tr("Tint"), Slide::Tint);
            }
            accent(l);
            l.section(tr("Corners and shadow"));
            l.slide(tr("Roundness"), tr("Of the corners of the bar and of all windows"), cfg.look.round, &hundredths(cfg.look.round), Slide::Round);
            l.toggle(tr("Shadow"), tr("Under the islands and panels"), cfg.look.shadow, defaults().look.shadow, |c| c.look.shadow ^= true);
            if cfg.look.shadow {
                if let Some(q) = l.row(tr("Softness of the shadow"), tr("From hard and dark to soft and light"), 230.0) {
                    let r = rect(q.right() - 220.0, q.cy() - 15.0, 220.0, 30.0);
                    l.ui.slider(r, cfg.look.shadow_soft, tr("Softness of the shadow"), Slide::Shadow);
                }
            }
            l.section(tr("Windows and text"));
            l.pick(tr("Window and text size"), "", picks!(cfg.general.size, general.size; tr("Small") => Size::Small, tr("Normal") => Size::Normal, tr("Large") => Size::Large, tr("Larger") => Size::Larger));
            l.field(tr("Typeface"), tr("Name of an installed font; empty for the system one"), Field::Font, "Segoe UI");
        }
        Page::Motion => {
            if !st.look.animations {
                l.note(tr("Animation effects are switched off in Windows, so everything appears at once here too."));
            }
            l.section(tr("Window animations"));
            // The ready ones are places on the sliders below them. The nearest is lit: one that is lit only exactly
            // there would flash as the slider passes it.
            let (bounce, pace) = (cfg.look.bounce(), cfg.look.pace());
            let style = [(tr("Springy"), MotionStyle::Springy), (tr("Calm"), MotionStyle::Calm)].map(|(name, to)| -> Pick {
                (name, to == MotionStyle::near(bounce), Rc::new(move |c: &mut Config| (c.look.style, c.look.bounce) = (to, None)))
            });
            l.pick(tr("Animation style"), "", &style);
            let (from, to) = Look::BOUNCE;
            l.slide(tr("Bounce"), tr("Lower values make the movement calmer."), (bounce - from) / (to - from), &hundredths(bounce), Slide::Bounce);
            let speed = [(tr("Slow"), MotionSpeed::Relaxed), (tr("Regular"), MotionSpeed::Normal), (tr("Fast"), MotionSpeed::Snappy)].map(|(name, to)| -> Pick {
                (name, to == MotionSpeed::near(pace), Rc::new(move |c: &mut Config| (c.look.speed, c.look.pace) = (to, None)))
            });
            l.pick(tr("Speed preset"), "", &speed);
            let (from, to) = Look::PACE;
            l.slide(tr("Animation speed"), tr("100% is the regular speed."), (pace / from).ln() / (to / from).ln(), &hundredths(pace), Slide::Pace);
            l.section(tr("Icons and song titles"));
            l.pick(
                tr("When an icon is clicked"),
                tr("And while a program is starting"),
                picks!(cfg.bar.press, bar.press; tr("No animation") => Press::Still, tr("It hops") => Press::Hop, tr("It grows") => Press::Grow),
            );
            l.toggle(tr("Enlarge icons on hover"), "", cfg.bar.magnify, defaults().bar.magnify, |c| c.bar.magnify ^= true);
            l.toggle(tr("Scroll long song titles"), "", cfg.look.marquee, defaults().look.marquee, |c| c.look.marquee ^= true);
        }
        Page::Home => {
            l.section(tr("Show on the home panel"));
            l.toggle(tr("Music"), "", cfg.home.media, defaults().home.media, |c| c.home.media ^= true);
            l.toggle(tr("Timer and focus"), tr("Timer, stopwatch and alarms"), cfg.home.timer, defaults().home.timer, |c| c.home.timer ^= true);
            l.toggle(tr("Stash"), tr("Show the clipboard tab here."), cfg.home.stash, defaults().home.stash, |c| c.home.stash ^= true);
            l.toggle(tr("To do"), "", cfg.home.todo, defaults().home.todo, |c| c.home.todo ^= true);
            l.toggle(tr("Notifications"), "", cfg.home.notifications, defaults().home.notifications, |c| c.home.notifications ^= true);
            l.toggle(tr("Calendar"), "", cfg.home.calendar, defaults().home.calendar, |c| c.home.calendar ^= true);
            l.pick(tr("Event reminders"), tr("Minutes before the event. All-day events at 9:00."), picks!(cfg.home.event_reminder, home.event_reminder;
                tr("No reminders") => -1, tr("At start") => 0, "5" => 5, "10" => 10, "15" => 15, "30" => 30, tr("1 hr") => 60));
            l.section(tr("Focus"));
            l.pick(tr("Duration in minutes"), "", picks!(cfg.home.focus_minutes, home.focus_minutes; "15" => 15, "25" => 25, "45" => 45, "60" => 60, "90" => 90));
            l.section(tr("Alarms"));
            l.pick(tr("Snooze"), "", picks!(cfg.home.alarm_snooze, home.alarm_snooze; tr("5 min") => 5, tr("10 min") => 10, tr("15 min") => 15));
            l.note(tr("Alarms only ring while the PC is awake and the bar is running. They will not ring if the computer is turned off or asleep."));
            l.section(tr("Notes"));
            l.pick(tr("Text size"), "", picks!(cfg.home.note_size, home.note_size; "S" => 14, "M" => 16, "L" => 19));
            let books = &st.notebook.books;
            let name = books.iter().find(|b| b.id == cfg.home.note_book).or(books.first());
            l.button(tr("Notebook for new notes"), name.map_or("", |b| &b.name), tr("Choose…"), Act::Open(What::Menu(Menu::DefaultBook(0))));
            l.button(tr("Notes"), tr("Stored only on this PC"), tr("Open notes"), Act::Open(What::Notes));
        }
        Page::Clocks => {
            l.section(tr("Time format and second clock"));
            l.pick(tr("Time format"), "", picks!(cfg.general.clock, general.clock; tr("Automatic") => Clock::Auto, tr("24 h") => Clock::H24, tr("12 h") => Clock::H12));
            l.pick(
                tr("Second time zone"),
                tr("Show the local time of another city next to yours."),
                picks!(cfg.general.clocks, general.clocks; tr("Off") => Clocks::One, tr("On") => Clocks::Two),
            );
            if cfg.general.clocks == Clocks::Two {
                match &cfg.general.elsewhere {
                    Some(t) => l.button(&format!("{}: {}", tr("Second clock"), t.name), if t.region == t.name { "" } else { &t.region }, tr("Another place"), Act::Set(Rc::new(|c| c.general.elsewhere = None))),
                    None => {
                        l.field(tr("Second clock"), tr("The place is searched for at Open-Meteo"), Field::Elsewhere, tr("Country or town"));
                        for t in st.places.iter().flatten().take(6) {
                            l.button(&t.name, if t.region == t.name { "" } else { &t.region }, tr("Choose"), Act::Elsewhere(t.clone()));
                        }
                        if st.places.as_ref().is_some_and(|v| v.is_empty()) {
                            l.note(tr("Nothing was found. If the country has several time zones, type a town."));
                        }
                    }
                }
            }
            l.section(tr("Calendar"));
            l.toggle(tr("Week starts on Monday"), "", cfg.general.week_starts_monday, defaults().general.week_starts_monday, |c| c.general.week_starts_monday ^= true);
        }
        Page::Search => {
            l.section(tr("Start"));
            l.toggle(tr("Show recent files"), "", cfg.search.recent, defaults().search.recent, |c| c.search.recent ^= true);
            l.toggle(tr("Show recently added apps"), tr("Apps installed in the last 7 days"), cfg.search.added, defaults().search.added, |c| c.search.added ^= true);
            l.toggle(tr("Show all apps"), tr("The full list under the pinned apps. When off, any app can still be found by search."), cfg.search.all_apps, defaults().search.all_apps, |c| c.search.all_apps ^= true);
            l.section(tr("Search"));
            l.pick(
                tr("Web search"),
                "",
                picks!(cfg.search.engine, search.engine; "Google" => Engine::Google, "DuckDuckGo" => Engine::DuckDuckGo, "Bing" => Engine::Bing, "Brave" => Engine::Brave),
            );
            l.toggle(tr("Find files"), tr("Uses the index Windows already keeps"), cfg.search.files, defaults().search.files, |c| c.search.files ^= true);
            l.toggle(
                tr("Remember search choices"),
                tr("Show previous choices higher in results. History stays on this PC."),
                cfg.search.remember,
                defaults().search.remember,
                |c| c.search.remember ^= true,
            );
            let n = st.search_history.remembered_targets();
            if n > 0 {
                let count = plural(n as u64, "item", "items", ["пункт", "пункта", "пунктов"]);
                l.button(tr("Search history"), &format!("{} {count}", tr("Stored only on this PC:")), tr("Clear history"), Act::ClearSearchHistory);
            } else {
                l.row(tr("Search history"), tr("Nothing remembered yet"), 0.0);
            }
            l.section(tr("Start right-click menu"));
            l.note(tr("Choose which Windows items appear when right-clicking Start. Smooth Plus settings and refresh always stay."));
            for item in StartMenuItem::ALL {
                let label = super::menu::system_item_label(item, st.has_wt);
                let on = cfg.search.shows_start_menu(item);
                l.switch(label, "", on, true, Act::Set(Rc::new(move |c| c.search.toggle_start_menu(item))));
            }
            if cfg.search.has_hidden_start_menu() {
                l.button(
                    tr("Restore all items"),
                    tr("Show all 17 Windows items again"),
                    tr("Reset all"),
                    Act::Set(Rc::new(|c| c.search.reset_start_menu())),
                );
            }
            l.section(tr("Good to know"));
            l.note(tr("Try 12 + 8, timer 10 or a search starting with yt, gh, wiki or maps."));
        }
        Page::Alerts => {
            l.section(tr("Notifications"));
            l.toggle(tr("Do not disturb"), tr("New ones wait quietly in the home panel"), cfg.alerts.do_not_disturb, defaults().alerts.do_not_disturb, |c| c.alerts.do_not_disturb ^= true);
            l.toggle(tr("Show on the music island"), "", cfg.alerts.in_pill, defaults().alerts.in_pill, |c| c.alerts.in_pill ^= true);
            l.toggle(tr("Dot for new notifications"), "", cfg.alerts.dot, defaults().alerts.dot, |c| c.alerts.dot ^= true);
            l.toggle(tr("Reply from the island"), "", cfg.alerts.reply, defaults().alerts.reply, |c| c.alerts.reply ^= true);
            l.pick(tr("Time on screen"), "", picks!(cfg.alerts.seconds, alerts.seconds; tr("4 s") => 4, tr("6 s") => 6, tr("10 s") => 10, tr("20 s") => 20));
            l.toggle(tr("Offer login codes"), tr("A code from a message is one click from the clipboard"), cfg.alerts.codes, defaults().alerts.codes, |c| c.alerts.codes ^= true);
            l.section("T3 Code");
            l.pick(
                tr("Agents"),
                if st.found.t3.is_some() { tr("Click the notification to open the conversation.") } else { tr("T3 Code is not on this computer") },
                picks!(cfg.alerts.agents, alerts.agents; tr("Off") => Agents::Off, tr("When needed") => Agents::Needed, tr("Also when done") => Agents::All),
            );
            l.section(tr("From other programs"));
            for id in &cfg.alerts.muted {
                let k = id.clone();
                l.button(&st.app_name(id), tr("Muted"), tr("Unmute"), Act::Set(Rc::new(move |c| c.alerts.muted.retain(|x| *x != k))));
            }
            if st.notes_denied {
                l.button(tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"), tr("Open settings"), Act::Url("ms-settings:privacy-notifications".into()));
            }
            l.button(tr("Windows shows its own banners too"), tr("You can switch them off there"), tr("Open settings"), Act::Url("ms-settings:notifications".into()));
        }
        Page::Clipboard => {
            l.section(tr("Clipboard history"));
            l.toggle(tr("Remember what I copy"), tr("Passwords from password managers are always skipped"), cfg.feeds.clipboard, defaults().feeds.clipboard, |c| c.feeds.clipboard ^= true);
            l.toggle(
                "Win+V",
                if cfg.feeds.clipboard { tr("What you copied, with pictures and a search") } else { tr("Turn on clipboard history above.") },
                cfg.general.clips_key,
                defaults().general.clips_key,
                |c| c.general.clips_key ^= true,
            );
            l.toggle(
                tr("Skip keys and tokens"),
                tr("Passwords, keys and tokens stay only on the Windows clipboard"),
                cfg.feeds.skip_secrets,
                defaults().feeds.skip_secrets,
                |c| c.feeds.skip_secrets ^= true,
            );
            l.note(tr("History is encrypted and opens only under your Windows account. Pictures are stored as ordinary files."));
            l.section(tr("Screenshots"));
            l.toggle(tr("Show a screenshot preview"), tr("Drag a new screenshot from the music island to another app."), cfg.alerts.shots, defaults().alerts.shots, |c| c.alerts.shots ^= true);
            l.toggle(
                tr("Recognize text in screenshots"),
                if cfg.feeds.clipboard { tr("Search in Win+V. Windows reads screenshots offline on this PC.") } else { tr("Requires “Remember what I copy”") },
                cfg.feeds.screenshot_ocr,
                defaults().feeds.screenshot_ocr,
                |c| c.feeds.screenshot_ocr ^= true,
            );
            l.note(tr("Only screenshots in your history are scanned. Switching this off stops scanning and text search."));
        }
        Page::Keys => {
            l.section(tr("Shortcuts handled by Smooth Plus"));
            l.toggle(tr("Windows key"), tr("Start, Win+1–9, Win+A, Win+B, Win+N, Win+Alt+N, Win+S, Win+Ctrl+V, Ctrl+Esc"), cfg.general.win_key, defaults().general.win_key, |c| c.general.win_key ^= true);
            l.toggle("Alt+Tab", tr("Live window switcher; type to filter, Del closes"), cfg.general.alt_tab, defaults().general.alt_tab, |c| c.general.alt_tab ^= true);
            l.toggle(tr("Volume keys"), tr("Show volume changes on the music island."), cfg.general.media_keys, defaults().general.media_keys, |c| c.general.media_keys ^= true);
            l.button("Win+V", tr("Manage clipboard history and screenshot search"), tr("Clipboard"), Act::Open(What::Settings(Page::Clipboard)));
            l.section(tr("All shortcuts"));
            for (k, t) in [
                ("Win", tr("Start and search")),
                ("Ctrl + Esc", tr("Start")),
                ("Win + 1…9", tr("Open or switch to an app on the bar")),
                ("Win + Shift + 1…9", tr("New window of that app")),
                ("Win + A", tr("Quick settings")),
                ("Win + B", tr("Apps in the background")),
                ("Win + N", tr("Notifications")),
                ("Win + Alt + N", tr("New note")),
                ("Win + Ctrl + V", tr("Volume mixer")),
                ("Win + V", tr("What you copied")),
                ("Alt + Tab", tr("Switch windows")),
                ("Ctrl + ↵", tr("Open a result as administrator")),
                ("Esc", tr("Close")),
            ] {
                if let Some(q) = l.row(t, "", 190.0) {
                    let w = l.ui.p.measure(k, 12.5, 600) + 20.0;
                    let r = rect(q.right() - w, q.cy() - 13.0, w, 26.0);
                    relief(l.ui.p, r, 8.0, l.ui.c.track, l.ui.c.dark, false);
                    l.ui.center(k, r, 12.5, 600, l.ui.c.dim);
                }
            }
            let bound_sets: Vec<(String, String)> = cfg
                .sets
                .iter()
                .filter_map(|(name, s)| Some((s.hotkey()?.label(), name.clone())))
                .collect();
            if !bound_sets.is_empty() {
                l.section(tr("App sets"));
                for (k, name) in bound_sets {
                    let title = format!("{}: {name}", tr("App set"));
                    if let Some(q) = l.row(&title, "", 200.0) {
                        let w = l.ui.p.measure(&k, 12.5, 600) + 20.0;
                        let r = rect(q.right() - w, q.cy() - 13.0, w, 26.0);
                        relief(l.ui.p, r, 8.0, l.ui.c.track, l.ui.c.dark, false);
                        l.ui.center(&k, r, 12.5, 600, l.ui.c.dim);
                    }
                }
            }
            l.note(tr("While a window that runs as administrator is in front, Windows keeps these keys to itself."));
        }
        Page::Windows => {
            app_sets(l);
        }
        Page::Previous => {
            previous_windows(l);
        }
        Page::Ai => {
            l.section(tr("Usage sources"));
            match st.found.t3 {
                Some(n) => {
                    let sub = format!("{} {}", tr("Found:"), plural(n as u64, "account with limits", "accounts with limits", ["аккаунт с лимитами", "аккаунта с лимитами", "аккаунтов с лимитами"]));
                    l.toggle("T3 Code", &sub, cfg.ai.t3, defaults().ai.t3, |c| c.ai.t3 ^= true)
                }
                None => {}
            }
            let claude = if l.collecting() { "" } else if crate::jobs::claude_exe().is_some() { tr("Asked every 5 minutes through Claude Code") } else { tr("Claude Code was not found on this computer") };
            l.row("Claude", claude, 0.0);
            l.toggle("Codex", tr("Asked through Codex itself"), cfg.ai.codex, defaults().ai.codex, |c| c.ai.codex ^= true);
            for (i, s) in cfg.ai.sources.iter().enumerate() {
                let name = if s.starts_with("https://") { short_url(s) } else { smooth_platform::util::file_stem(s) };
                let sub = match st.found.own.get(i) {
                    Some(0) => tr("No limits in there").to_string(),
                    Some(n) => plural(*n as u64, "account with limits", "accounts with limits", ["аккаунт с лимитами", "аккаунта с лимитами", "аккаунтов с лимитами"]),
                    None => String::new(),
                };
                let gone = s.clone();
                l.button(&name, &sub, tr("Remove"), Act::Set(Rc::new(move |c| c.ai.sources.retain(|x| *x != gone))));
            }
            l.field(tr("Add a source"), tr("A JSON file or an https:// address"), Field::Limits, "C:\\…\\limits.json");
            l.button(tr("Example of such a file"), tr("Any program or script can write one"), tr("Copy"), Act::Copy(EXAMPLE.into()));
            if !st.accounts.is_empty() {
                l.section(tr("Accounts"));
                for (p, seat) in st.accounts.iter().zip(seats(&cfg.ai, &st.accounts)) {
                    let used = p.main(cfg.ai.number, utc(st)).map_or(String::new(), |w| limit(&cfg.ai, w.used));
                    let sub = if p.maker == p.name { used } else { format!("{}, {used}", p.maker) };
                    let to = |s: Seat| -> Change {
                        let id = p.id.clone();
                        Rc::new(move |c: &mut Config| {
                            c.ai.accounts.insert(id.clone(), s);
                        })
                    };
                    l.pick(&p.name, &sub, &[(tr("On the bar"), Seat::Bar), (tr("In the panel"), Seat::Panel), (tr("Hidden"), Seat::Hidden)].map(|(n, s)| (n, seat == s, to(s))));
                }
            }
            l.section(tr("On the bar"));
            l.pick(
                tr("Limit display"),
                tr("A click always shows everything"),
                picks!(cfg.ai.detail, ai.detail; tr("Only rings") => Detail::Rings, tr("Numbers") => Detail::Numbers, tr("Names too") => Detail::Names),
            );
            l.pick(tr("Numbers and rings show"), "", picks!(cfg.ai.count, ai.count; tr("What is left") => Count::Left, tr("What is used") => Count::Used));
            l.pick(tr("Time period"), "", picks!(cfg.ai.number, ai.number; tr("The most used") => Number::Fullest, tr("Session") => Number::Session, tr("Week") => Number::Week));
            let on = cfg.bar.shows(Island::Ai);
            l.switch(tr("Show this island"), "", on, defaults().bar.shows(Island::Ai), Act::Set(Rc::new(move |c| c.bar.show(Island::Ai, !on))));
            l.section(tr("Notifications"));
            l.toggle(tr("Tell me about my limits"), tr("When one is nearly used up, and when it is back"), cfg.ai.warn, defaults().ai.warn, |c| c.ai.warn ^= true);
        }
        Page::Feeds => {
            l.section(tr("Weather"));
            match &cfg.weather.town {
                Some(t) => l.button(&t.name, &t.region, tr("Remove"), Act::Set(Rc::new(|c| c.weather.town = None))),
                None => {
                    l.field(tr("Town"), tr("Weather comes from Open-Meteo once you choose one"), Field::Town, tr("Search for a town"));
                    for t in st.towns.iter().take(6) {
                        l.button(&t.name, &t.region, tr("Choose"), Act::Town(t.clone()));
                    }
                }
            }
            l.pick(tr("Units"), "", picks!(cfg.weather.units, weather.units; "°C" => Units::Celsius, "°F" => Units::Fahrenheit));
            l.section(tr("Calendars"));
            for (i, u) in cfg.feeds.calendars.iter().enumerate() {
                l.button(
                    &short_url(u),
                    tr("Refreshes every half hour"),
                    tr("Remove"),
                    Act::Set(Rc::new(move |c| {
                        if i < c.feeds.calendars.len() {
                            c.feeds.calendars.remove(i);
                        }
                    })),
                );
            }
            l.field(tr("Add a calendar"), tr("Private .ics address from Google, Outlook or Apple"), Field::Calendar, "https://…");
            l.section(tr("Accounts"));
            l.field("GitHub", tr("Shows public contributions of this user"), Field::Github, tr("User name"));
        }
        Page::Privacy => {
            l.section(tr("What stays here"));
            l.note(tr("Notes, clipboard history and screen time stay on this PC. Screenshot text is recognized offline. No account or tracking."));
            let open = if l.collecting() { Act::None } else { Act::Url(smooth_platform::util::data_dir().to_string_lossy().into_owned()) };
            l.button(tr("Your data"), "", tr("Open folder"), open);
            l.section(tr("What goes online"));
            l.note(if OURS {
                tr("GitHub is asked for new versions, unless you switch that off. The rest only if you switch it on: weather (Open-Meteo), calendars at the addresses you add, public contributions from GitHub. Web searches open in your browser.")
            } else {
                tr("Only what you switch on: weather (Open-Meteo), calendars at the addresses you add, public contributions from GitHub. Web searches open in your browser.")
            });
            l.note(tr("If Claude Code or Codex is on this computer, it is asked about your limits every 5 minutes. It asks its own service; this program never signs in anywhere."));
        }
        Page::Confirm => {
            l.note(tr("Enable a switch to ask for confirmation before that action."));
            l.section(tr("Power and sign-in"));
            l.toggle(tr("Lock"), "", cfg.confirm.lock, defaults().confirm.lock, |c| c.confirm.lock ^= true);
            l.toggle(tr("Sleep"), "", cfg.confirm.sleep, defaults().confirm.sleep, |c| c.confirm.sleep ^= true);
            l.toggle(tr("Sign out"), "", cfg.confirm.sign_out, defaults().confirm.sign_out, |c| c.confirm.sign_out ^= true);
            l.toggle(tr("Restart"), "", cfg.confirm.restart, defaults().confirm.restart, |c| c.confirm.restart ^= true);
            l.toggle(tr("Shut down"), "", cfg.confirm.shut_down, defaults().confirm.shut_down, |c| c.confirm.shut_down ^= true);
            l.section(tr("Windows and the bar"));
            l.toggle(tr("Restart Explorer"), "", cfg.confirm.explorer, defaults().confirm.explorer, |c| c.confirm.explorer ^= true);
            l.toggle(tr("Quit the bar"), "", cfg.confirm.quit, defaults().confirm.quit, |c| c.confirm.quit ^= true);
            l.toggle(tr("Restore previous windows"), "", cfg.confirm.restore, defaults().confirm.restore, |c| c.confirm.restore ^= true);
            l.section(tr("Removing items"));
            l.toggle(tr("Uninstall apps"), "", cfg.confirm.uninstall, defaults().confirm.uninstall, |c| c.confirm.uninstall ^= true);
            l.toggle(tr("Delete custom themes"), "", cfg.confirm.theme, defaults().confirm.theme, |c| c.confirm.theme ^= true);
            l.toggle(tr("Delete app sets"), "", cfg.confirm.set, defaults().confirm.set, |c| c.confirm.set ^= true);
            l.toggle(tr("Clear clipboard"), "", cfg.confirm.stash_clear, defaults().confirm.stash_clear, |c| c.confirm.stash_clear ^= true);
            l.toggle(tr("Delete notebooks"), "", cfg.confirm.delete_book, defaults().confirm.delete_book, |c| c.confirm.delete_book ^= true);
            l.toggle(tr("Permanently delete notes"), "", cfg.confirm.erase_note, defaults().confirm.erase_note, |c| c.confirm.erase_note ^= true);
            l.toggle(tr("Empty the notes bin"), "", cfg.confirm.empty_bin, defaults().confirm.empty_bin, |c| c.confirm.empty_bin ^= true);
            l.toggle(tr("Clear notifications"), "", cfg.confirm.notes_clear, defaults().confirm.notes_clear, |c| c.confirm.notes_clear ^= true);
        }
        Page::Backup => {
            l.section(tr("Backup and restore"));
            l.button(tr("Create a backup"), tr("Includes notes. Choose the folder and file name."), tr("Save…"), Act::SaveFile);
            l.button(tr("Load from a file"), tr("The bar becomes what it was when the file was saved"), tr("Choose a file…"), Act::LoadFile);
            if st.before_file.is_some() {
                l.button(tr("Go back to what it was before loading"), "", tr("Bring back"), Act::BeforeFile);
            }
            if !st.filed.is_empty() {
                l.note(&st.filed);
            }
            l.note(tr("Includes settings, themes, pins, app sets, tasks, events, notes and screen time. Clipboard contents and search history stay on this PC."));
        }
        Page::About => {
            l.section(smooth_core::NAME);
            let u = &st.update;
            let title = format!("{} {}", tr("Version"), Version::own());
            let last = || u.looked.map_or(String::new(), |t| format!("{} {}", tr("looked at"), st.clock(minutes(t))));
            match (&u.stage, u.newer()) {
                _ if !OURS => drop(l.row(&title, "", 0.0)),
                (Stage::Fetching(_) | Stage::Ready, _) => drop(l.row(&title, tr("Fetching the new version"), 0.0)),
                (_, Some(r)) => l.button(&title, &tr("Smooth Plus {} is here").replace("{}", &r.version.to_string()), tr("See what is new"), Act::Open(What::Update)),
                (Stage::Looking, _) => drop(l.row(&title, tr("Looking for a new version…"), 0.0)),
                (Stage::Failed(e), _) => l.button(&title, e, tr("Look again"), Act::LookForUpdate),
                (Stage::Rest, None) if u.looked.is_some() => l.button(&title, &format!("{} · {}", tr("This is the newest version"), last()), tr("Look again"), Act::LookForUpdate),
                (Stage::Rest, None) => l.button(&title, "", tr("Look for a new one"), Act::LookForUpdate),
            }
            if OURS {
                l.toggle(tr("Look for new versions"), tr("Asks GitHub a few times a day; nothing is installed by itself"), cfg.general.updates, defaults().general.updates, |c| c.general.updates ^= true);
            }
            let support = smooth_core::release::SUPPORT;
            if !support.is_empty() {
                l.button(tr("Support the project"), tr("Opens a page in the browser. Smooth Plus stays free."), tr("Support"), Act::Url(support.into()));
            }
            l.note(tr("Free software under the GPL 3.0 licence. An independent project, not connected with Microsoft."));
            l.note(tr("Made from Smooth by fursonek: github.com/fursonek/smooth"));
            let quit = if cfg.confirm.quit { Act::Open(What::Menu(Menu::Quit)) } else { Act::Quit };
            l.button(tr("Quit"), tr("The Windows taskbar comes back at once"), tr("Quit"), quit);
        }
    }
}

/// Limits from anywhere, in the format of `usage::own`.
const EXAMPLE: &str = r#"{"name": "Budget", "windows": [{"label": "Tokens", "used": 40, "of": 200, "resets_at": "2027-02-01", "minutes": 43200}]}"#;

fn accent(l: &mut List) {
    let st = l.st;
    let cur = st.cfg.look.accent.clone();
    // What is chosen here stays chosen for the other designs.
    let locked = st.cfg.look.design == Design::Chameleon;
    let about = if locked { tr("This design takes it from the wallpaper") } else { tr("Automatic follows the wallpaper") };
    let Some(q) = l.row(tr("Accent"), about, 321.0) else { return };
    let c = l.ui.c;
    let choices = ["", "windows", "#7aa2f7", "#a78bfa", "#f472b6", "#fb7185", "#fb923c", "#facc15", "#4ade80", "#2dd4bf"];
    let mut x = q.right();
    for hex in choices.iter().rev() {
        let r = rect(x - 28.0, q.cy() - 13.0, 26.0, 26.0);
        x -= 31.0;
        let letter = match *hex {
            "" => "A",
            "windows" => "W",
            _ => "",
        };
        let own = st.look.accent.filter(|_| *hex == "windows").map(|c| smooth_core::color::readable(smooth_core::color::rgb(c)));
        let col = own.or(smooth_core::color::Color::parse(hex)).unwrap_or(st.accent);
        let fill = if locked { col.alpha(0.25) } else { col };
        l.ui.p.exactly(|p| relief(p, r.center(20.0, 20.0), 10.0, fill, c.dark, false));
        if !letter.is_empty() {
            l.ui.center(letter, r, 11.0, 600, smooth_core::color::rgb(0x101014));
        }
        if locked {
            continue;
        }
        if *hex == cur {
            l.ui.p.ring(r.cx(), r.cy(), 12.6, 1.8, 1.0, c.text, c.text);
        }
        let v = hex.to_string();
        let name = match *hex {
            "" => tr("Automatic"),
            "windows" => tr("As in Windows"),
            _ => hex,
        };
        l.ui.spot(r, name, 13.0, Act::Set(Rc::new(move |c| c.look.accent = v.clone()))).role = Role::Radio(*hex == cur);
    }
}

fn short_url(u: &str) -> String {
    let host = u.split("//").nth(1).unwrap_or(u).split('/').next().unwrap_or(u);
    format!("{host}/…")
}

struct ScreenEntry {
    key: String,
    tab: String,
    full: String,
    sub: String,
    save_name: String,
}

fn truncate_name(s: &str, max: usize) -> String {
    if s.chars().count() > max {
        format!("{}…", s.chars().take(max.saturating_sub(1)).collect::<String>())
    } else {
        s.to_owned()
    }
}

fn screen_entries(st: &State) -> Vec<ScreenEntry> {
    let mut out = vec![];
    let mut seen = std::collections::HashSet::new();
    let mut counts = std::collections::HashMap::<String, usize>::new();
    for m in &st.monitors {
        let base = m.label.trim().to_owned();
        if !base.is_empty() {
            *counts.entry(base).or_default() += 1;
        }
    }
    let mut index = std::collections::HashMap::<String, usize>::new();
    for (n, m) in st.monitors.iter().enumerate() {
        seen.insert(m.key.clone());
        let base = m.label.trim();
        let full = if base.is_empty() {
            format!("{} {}", tr("Screen"), n + 1)
        } else if counts.get(base).copied().unwrap_or(0) > 1 {
            let k = index.entry(base.to_owned()).or_default();
            *k += 1;
            format!("{base} ({k})")
        } else {
            base.to_owned()
        };
        let tab = truncate_name(&full, 18);
        let res = format!("{}×{}", m.w, m.h);
        let sub = if m.primary { format!("{} · {res}", tr("Main screen")) } else { res };
        out.push(ScreenEntry { key: m.key.clone(), tab, full: full.clone(), sub, save_name: if base.is_empty() { full } else { base.to_owned() } });
    }
    for (key, sc) in &st.cfg.screens {
        if seen.contains(key) {
            continue;
        }
        let full = if sc.name.trim().is_empty() { tr("Disconnected").to_owned() } else { sc.name.clone() };
        let tab = truncate_name(&full, 18);
        out.push(ScreenEntry {
            key: key.clone(),
            tab,
            full: full.clone(),
            sub: tr("Disconnected — settings are kept").into(),
            save_name: sc.name.clone(),
        });
    }
    out
}

fn tag_part(ui: &mut Ui, key: &str) {
    if let Some(p) = ui.out.parts.last_mut() {
        p.key = key.to_owned();
    }
}

fn each_screen(l: &mut List) {
    let st = l.st;
    let entries = screen_entries(st);
    if entries.is_empty() {
        return;
    }
    let cfg = &st.cfg;
    let per_screen = cfg.bar.per_screen;
    l.section(tr("Each screen"));
    l.pick(
        tr("Screen settings"),
        if per_screen { tr("Own place, theme and size") } else { tr("One setting for all screens") },
        picks!(per_screen, bar.per_screen; tr("Same everywhere") => false, tr("For each screen") => true),
    );
    if !l.dry {
        tag_part(&mut l.ui, "screen-mode");
    }

    if !per_screen {
        if cfg.screens.is_empty() {
            l.note(tr("Choose “For each screen” to set a different position, theme or scale. Settings survive reconnection."));
        } else {
            l.note(tr("Saved settings of individual screens stay safe when you switch back."));
        }
        return;
    }

    let selected = st.edit_screen.as_deref().and_then(|k| entries.iter().position(|e| e.key == k)).unwrap_or(0);
    let tabs: Vec<(String, bool, Act)> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| (e.tab.clone(), selected == i, Act::EditScreen(Some(e.key.clone()))))
        .collect();
    let rows = tabs.len().div_ceil(3);
    let r = l.a.cut_top(rows as f32 * 40.0 + 18.0).inset(0.0, 3.0);
    if !l.dry {
        l.group(r);
        let q = r.inset(ROW_PAD, 0.0);
        for (n, chunk) in tabs.chunks(3).enumerate() {
            let y = r.y + 11.0 + n as f32 * 40.0;
            let bar = rect(q.x, y, q.w, 34.0);
            l.ui.segments(bar, chunk);
            tag_part(&mut l.ui, &format!("screen-pick-{n}"));
        }
    }

    if !cfg.bar.all_screens && st.monitors.len() > 1 {
        l.note(tr("Turn on “Show the bar on all monitors” to use additional screens."));
    }

    // Keep identical row heights across all monitors so switching tabs never re-layouts the page.
    let entry = &entries[selected];
    let sc = cfg.screen(&entry.key);
    let key = entry.key.clone();
    let save_name = entry.save_name.clone();
    if sc.is_some() {
        let k = key.clone();
        l.button(&entry.full, &entry.sub, tr("Reset screen"), Act::Set(Rc::new(move |c| c.reset_screen(&k))));
    } else {
        l.row(&entry.full, &entry.sub, 0.0);
    }

    // Place on this screen.
    let cur_edge = sc.and_then(|s| s.edge);
    let edge_items: Vec<Pick> = [
        (tr("Like all"), None),
        (tr("Bottom"), Some(Edge::Bottom)),
        (tr("Top"), Some(Edge::Top)),
        (tr("Left"), Some(Edge::Left)),
        (tr("Right"), Some(Edge::Right)),
    ]
    .into_iter()
    .map(|(label, val)| {
        let (k, n) = (key.clone(), save_name.clone());
        (label, cur_edge == val, Rc::new(move |c: &mut Config| c.edit_screen(&k, &n, |s| s.edge = val)) as Change)
    })
    .collect();
    l.pick(
        tr("Place on the screen"),
        if cur_edge.is_some() { tr("Own setting for this screen") } else { tr("Follows the setting for all screens") },
        &edge_items,
    );
    if !l.dry {
        tag_part(&mut l.ui, "screen-edge");
    }

    // Bar scale on this screen (inline reset button keeps height constant between monitors).
    let eff_scale = cfg.scale_for(&key);
    let own_scale = sc.and_then(|s| s.scale).is_some();
    let (from, to) = Bar::SCALE;
    let sub = if own_scale { tr("Custom scale for this screen") } else { tr("Follows the common bar size") };
    if let Some(q) = l.row(tr("Size of the bar"), sub, 240.0) {
        if own_scale {
            let (k, n) = (key.clone(), save_name.clone());
            let reset = l.ui.icon_button(
                rect(q.right() - 230.0, q.cy() - 15.0, 30.0, 30.0),
                g::RESTART,
                tr("Reset bar size"),
                Act::Set(Rc::new(move |c| c.edit_screen(&k, &n, |s| s.scale = None))),
            );
            reset.tip = Some(tr("Like all screens").into());
        }
        l.ui.slider(rect(q.right() - 192.0, q.cy() - 14.0, 132.0, 28.0), (eff_scale - from) / (to - from), tr("Size of the bar"), Slide::ScreenScale(key.clone(), save_name.clone()));
        tag_part(&mut l.ui, "screen-scale");
        let color = l.ui.c.text;
        l.ui.right(&hundredths(eff_scale), rect(q.right() - 54.0, q.y, 54.0, q.h), 12.5, 400, color);
    }

    // Design and saved custom themes for this screen.
    screen_design(l, &key, &save_name);

    // Light / Dark / Auto theme for this screen.
    let eff_look = cfg.look_for(&key);
    let cur_theme = sc.and_then(|s| s.theme);
    if eff_look.design.dark(false) {
        l.stuck(tr("Theme"), tr("This design is always dark"), &[tr("Like all"), tr("Dark"), tr("Light"), tr("Auto")], 1);
    } else {
        let theme_items: Vec<Pick> = [
            (tr("Like all"), None),
            (tr("Dark"), Some(Theme::Dark)),
            (tr("Light"), Some(Theme::Light)),
            (tr("Auto"), Some(Theme::Auto)),
        ]
        .into_iter()
        .map(|(label, val)| {
            let (k, n) = (key.clone(), save_name.clone());
            (label, cur_theme == val, Rc::new(move |c: &mut Config| c.edit_screen(&k, &n, |s| s.theme = val)) as Change)
        })
        .collect();
        l.pick(
            tr("Theme"),
            if cur_theme.is_some() { tr("Own setting for this screen") } else { tr("Follows the setting for all screens") },
            &theme_items,
        );
        if !l.dry {
            tag_part(&mut l.ui, "screen-theme");
        }
    }
}

fn screen_design(l: &mut List, key: &str, save_name: &str) {
    let st = l.st;
    let cfg = &st.cfg;
    let sc = cfg.screen(key);
    let cur_preset = sc.and_then(|s| s.preset.as_deref());
    let cur_design = if cur_preset.is_some() { None } else { sc.and_then(|s| s.design) };
    let presets: Vec<String> = cfg.themes.keys().cloned().collect();
    let preset_rows = presets.len().div_ceil(3);
    let extra = if preset_rows > 0 { 24.0 + preset_rows as f32 * 40.0 } else { 0.0 };
    let r = l.a.cut_top(142.0 + extra).inset(0.0, 3.0);
    if l.collecting() {
        let options: Vec<_> = Design::ALL.iter().map(|&d| design(d).0).chain(presets.iter().map(String::as_str)).collect();
        l.record(r, tr("Design"), "", &options);
    } else {
        l.record(r, tr("Design"), "", &[]);
    }
    if l.dry {
        return;
    }
    let c = l.ui.c;
    l.group(r);
    let q = r.inset(ROW_PAD, 0.0);
    let about = match (cur_preset, cur_design) {
        (Some(name), _) => format!("{} · {name}", tr("My themes")),
        (None, Some(d)) => design(d).0.to_owned(),
        (None, None) => tr("Follows the setting for all screens").to_owned(),
    };
    l.ui.text(tr("Design"), rect(q.x, q.y + 9.0, q.w, 20.0), 13.5, 400, c.text);
    l.ui.text(&about, rect(q.x, q.y + 29.0, q.w, 18.0), 12.0, 400, c.faint);

    let mut choices: Vec<(String, bool, Act)> = Vec::with_capacity(8);
    {
        let (k, n) = (key.to_owned(), save_name.to_owned());
        choices.push((
            tr("Like all").into(),
            cur_preset.is_none() && cur_design.is_none(),
            Act::Set(Rc::new(move |c| c.edit_screen(&k, &n, |s| (s.preset, s.design) = (None, None)))),
        ));
    }
    for d in Design::ALL {
        let (k, n) = (key.to_owned(), save_name.to_owned());
        choices.push((
            design(d).0.into(),
            cur_design == Some(d),
            Act::Set(Rc::new(move |c| c.edit_screen(&k, &n, |s| (s.preset, s.design) = (None, Some(d))))),
        ));
    }
    for (row_idx, chunk) in choices.chunks(4).enumerate() {
        let bar = rect(q.x, q.y + 54.0 + row_idx as f32 * 40.0, q.w, 34.0);
        l.ui.segments(bar, chunk);
        if let Some(part) = l.ui.out.parts.last_mut() {
            part.key = format!("screen-design-{row_idx}");
        }
    }
    if !presets.is_empty() {
        let top = q.y + 138.0;
        l.ui.text(tr("My themes"), rect(q.x + 2.0, top, q.w, 18.0), 12.0, 600, c.dim);
        for (row_idx, chunk) in presets.chunks(3).enumerate() {
            let items: Vec<(String, bool, Act)> = chunk
                .iter()
                .map(|name| {
                    let (k, n, preset) = (key.to_owned(), save_name.to_owned(), name.clone());
                    (
                        truncate_name(name, 18),
                        cur_preset == Some(name.as_str()),
                        Act::Set(Rc::new(move |c| c.edit_screen(&k, &n, |s| {
                            s.preset = Some(preset.clone());
                            s.design = None;
                            s.theme = None;
                        }))),
                    )
                })
                .collect();
            let bar = rect(q.x, top + 22.0 + row_idx as f32 * 40.0, q.w, 34.0);
            l.ui.segments(bar, &items);
            if let Some(part) = l.ui.out.parts.last_mut() {
                part.key = format!("screen-preset-{row_idx}");
            }
        }
    }
}

fn app_sets(l: &mut List) {
    let st = l.st;
    let cfg = &st.cfg;
    l.section(tr("App sets"));

    // Create new set (empty or captured from currently open windows).
    let typed = st.draft(Field::SetName).trim();
    let name_err = if typed.chars().any(char::is_control) {
        tr("Use a single line for the name")
    } else if !typed.is_empty() && cfg.has_set(typed) {
        tr("This name is taken. Choose another.")
    } else {
        ""
    };
    let r = l.a.cut_top(66.0 + if name_err.is_empty() { 0.0 } else { 23.0 }).inset(0.0, 3.0);
    l.record(r, tr("App sets"), tr("Create a set from currently open windows and their places"), &[]);
    if !l.dry {
        let c = l.ui.c;
        l.group(r);
        let mut row = rect(r.x + ROW_PAD, r.y + 13.0, r.w - ROW_PAD * 2.0, 34.0);
        let from_open_label = tr("From open");
        let from_open = row.cut_right(l.ui.p.measure(from_open_label, 13.0, 600) + 28.0);
        row.cut_right(8.0);
        let create_label = tr("Create");
        let create = row.cut_right(l.ui.p.measure(create_label, 13.0, 600) + 28.0);
        row.cut_right(10.0);
        l.ui.field(row, Field::SetName, tr("Set name, e.g. Games or Work"), None, 13.0);
        let ready = !typed.is_empty() && name_err.is_empty();
        l.ui.button(create, None, create_label, if ready { Kind::Primary } else { Kind::Normal }, Act::CreateSet(false));
        l.ui.button(from_open, None, from_open_label, Kind::Normal, Act::CreateSet(true)).tip =
            Some(tr("Create a set from currently open windows and their places").into());
        if !name_err.is_empty() {
            l.ui.text(name_err, rect(row.x + 5.0, row.bottom() + 3.0, row.w, 20.0), 12.0, 500, c.text);
        }
    }

    if !st.set_note.is_empty() {
        l.note(&st.set_note);
    }

    let names: Vec<String> = cfg.sets.keys().cloned().collect();
    if names.is_empty() {
        l.note(tr("Create a set like “Work” and add apps, or save the windows already open. Launch them together with a shortcut."));
        return;
    }

    let selected_idx = st.edit_set.as_deref().and_then(|k| names.iter().position(|n| n == k)).unwrap_or(0);
    let set_name = names[selected_idx].clone();
    let set = &cfg.sets[&set_name];

    // Set selector tabs (3 per row, smooth sliding segments).
    let tabs: Vec<(String, bool, Act)> = names
        .iter()
        .enumerate()
        .map(|(i, n)| (truncate_name(n, 18), selected_idx == i, Act::EditSet(Some(n.clone()))))
        .collect();
    let tab_rows = tabs.len().div_ceil(3);
    let sel_r = l.a.cut_top(tab_rows as f32 * 40.0 + 18.0).inset(0.0, 3.0);
    if !l.dry {
        l.group(sel_r);
        let q = sel_r.inset(ROW_PAD, 0.0);
        for (row_i, chunk) in tabs.chunks(3).enumerate() {
            let bar = rect(q.x, sel_r.y + 11.0 + row_i as f32 * 40.0, q.w, 34.0);
            l.ui.segments(bar, chunk);
            tag_part(&mut l.ui, &format!("sets-pick-{row_i}"));
        }
    }

    // Selected set summary + Open / Save places / Delete actions.
    let apps_count = if set.apps.is_empty() {
        tr("No apps yet").to_owned()
    } else {
        plural(set.apps.len() as u64, "app", "apps", ["программа", "программы", "программ"])
    };
    let sub = match set.hotkey() {
        Some(hk) => format!("{apps_count} · {}", hk.label()),
        None => apps_count,
    };
    let head_r = l.a.cut_top(66.0).inset(0.0, 3.0);
    if !l.dry {
        let c = l.ui.c;
        l.group(head_r);
        let mut q = head_r.inset(ROW_PAD, 0.0);
        let del = q.cut_right(32.0).center(32.0, 32.0);
        let del_act = if cfg.confirm.set {
            Act::Open(What::Menu(Menu::Set(set_name.clone())))
        } else {
            let gone = set_name.clone();
            Act::Set(Rc::new(move |c| c.drop_set(&gone)))
        };
        l.ui.icon_button(del, g::DELETE, tr("Delete"), del_act).tip = Some(tr("Delete").into());
        q.cut_right(8.0);
        let cap_label = tr("Save places");
        let cap_w = l.ui.p.measure(cap_label, 13.0, 600) + 26.0;
        let cap = q.cut_right(cap_w).center(cap_w, 32.0);
        l.ui.button(cap, None, cap_label, Kind::Normal, Act::CaptureSet(set_name.clone())).tip =
            Some(tr("Remember current positions of open windows").into());
        q.cut_right(8.0);
        let open_label = tr("Open");
        let open_w = l.ui.p.measure(open_label, 13.0, 600) + 28.0;
        let open = q.cut_right(open_w).center(open_w, 32.0);
        l.ui.button(open, None, open_label, if set.apps.is_empty() { Kind::Normal } else { Kind::Primary }, Act::RunSet(set_name.clone()));
        q.cut_right(10.0);
        l.ui.text(&set_name, rect(q.x, q.y + 10.0, q.w, 20.0), 14.0, 600, c.text);
        l.ui.text(&sub, rect(q.x, q.y + 31.0, q.w, 18.0), 12.0, 400, c.faint);
    }

    // Hotkey row.
    let recording = st.recording_set.as_deref() == Some(set_name.as_str());
    let hk = set.hotkey();
    let hk_sub = if recording {
        tr("Press a key combination… Esc to cancel, Backspace to clear")
    } else if hk.is_some() {
        tr("Press anywhere to open and place this set")
    } else {
        tr("Not set")
    };
    let btn_label = if recording {
        tr("Cancel").to_owned()
    } else {
        hk.map_or_else(|| tr("Set shortcut…").to_owned(), |h| h.label())
    };
    let btn_w = if l.collecting() { 0.0 } else { l.ui.p.measure(&btn_label, 13.0, 600) + 30.0 };
    let clear_extra = if !recording && hk.is_some() { 38.0 } else { 0.0 };
    if let Some(q) = l.row(tr("Shortcut"), hk_sub, btn_w + clear_extra) {
        let mut right_edge = q.right();
        if !recording && hk.is_some() {
            let clr = rect(right_edge - 30.0, q.cy() - 15.0, 30.0, 30.0);
            l.ui.icon_button(clr, g::CLOSE, tr("Remove shortcut"), Act::ClearHotkey(set_name.clone())).tip = Some(tr("Remove shortcut").into());
            right_edge -= 38.0;
        }
        let act = if recording { Act::RecordHotkey(None) } else { Act::RecordHotkey(Some(set_name.clone())) };
        l.ui.button(rect(right_edge - btn_w, q.cy() - 16.0, btn_w, 32.0), None, &btn_label, if recording { Kind::Primary } else { Kind::Normal }, act);
    }

    // Apps in this set and their window placements.
    l.section(tr("Apps in this set"));
    let screens = screen_entries(st);
    let show_monitors = screens.len() > 1;
    if set.apps.is_empty() {
        l.note(tr("Add programs below or click “Save places” while they are open."));
    }
    for (idx, entry) in set.apps.iter().enumerate() {
        let need_mon = show_monitors || !entry.place.screen.is_empty();
        let card_h = if need_mon { 142.0 } else { 102.0 };
        let r = l.a.cut_top(card_h).inset(0.0, 3.0);
        if l.dry {
            continue;
        }
        let c = l.ui.c;
        l.group(r);
        let q = r.inset(ROW_PAD, 0.0);
        let mut top = rect(q.x, r.y + 10.0, q.w, 30.0);
        let icon_r = top.cut_left(26.0).center(24.0, 24.0);
        l.ui.listed(&entry.id, icon_r);
        top.cut_left(10.0);
        let rm = top.cut_right(28.0).center(28.0, 28.0);
        l.ui.icon_button(rm, g::CLOSE, tr("Remove"), Act::RemoveSetApp(set_name.clone(), entry.id.clone())).tip = Some(tr("Remove").into());
        top.cut_right(8.0);
        let open_now = st.wins.iter().any(|w| st.owner.get(&w.hwnd).is_some_and(|o| o.eq_ignore_ascii_case(&entry.id)));
        let app_title = st.app_name(&entry.id);
        if open_now {
            let tag = tr("Open now");
            let tw = l.ui.p.measure(tag, 11.5, 500) + 14.0;
            let tr_r = top.cut_right(tw).center(tw, 22.0);
            relief(l.ui.p, tr_r, 8.0, c.track, c.dark, false);
            l.ui.center(tag, tr_r, 11.5, 500, c.dim);
            top.cut_right(8.0);
        }
        l.ui.text(&app_title, top, 13.5, 600, c.text);

        // Placement choices via smooth Ui::segments.
        let cur_snap = entry.place.snap;
        let has_custom = entry.place.box_.is_some();
        let mut snaps: Vec<(String, bool, Act)> = Vec::with_capacity(5);
        for (label, val) in [
            (tr("As usual"), Snap::Auto),
            (tr("Full screen"), Snap::Full),
            (tr("Left half"), Snap::Left),
            (tr("Right half"), Snap::Right),
        ] {
            let (sn, aid) = (set_name.clone(), entry.id.clone());
            snaps.push((
                label.into(),
                cur_snap == val,
                Act::Set(Rc::new(move |cfg| cfg.edit_set_app(&sn, &aid, |p| p.snap = val))),
            ));
        }
        if has_custom {
            let (sn, aid) = (set_name.clone(), entry.id.clone());
            snaps.push((
                tr("Saved place").into(),
                cur_snap == Snap::Custom,
                Act::Set(Rc::new(move |cfg| cfg.edit_set_app(&sn, &aid, |p| p.snap = Snap::Custom))),
            ));
        }
        let snap_bar = rect(q.x, r.y + 48.0, q.w, 34.0);
        l.ui.segments(snap_bar, &snaps);
        tag_part(&mut l.ui, &format!("set-snap-{idx}"));

        // Optional monitor selector when multiple monitors exist (or a specific monitor was saved).
        if need_mon {
            let cur_screen = entry.place.screen.as_str();
            let mut mon_items: Vec<(String, bool, Act)> = Vec::with_capacity(screens.len() + 2);
            {
                let (sn, aid) = (set_name.clone(), entry.id.clone());
                mon_items.push((
                    tr("Main screen").into(),
                    cur_screen.is_empty(),
                    Act::Set(Rc::new(move |cfg| {
                        cfg.edit_set_app(&sn, &aid, |p| {
                            p.screen.clear();
                            p.screen_name.clear();
                        })
                    })),
                ));
            }
            let mut found_cur = cur_screen.is_empty();
            for sc in screens.iter().take(3) {
                if sc.key == cur_screen {
                    found_cur = true;
                }
                let (sn, aid, mk, mn) = (set_name.clone(), entry.id.clone(), sc.key.clone(), sc.save_name.clone());
                mon_items.push((
                    truncate_name(&sc.full, 16),
                    cur_screen == sc.key,
                    Act::Set(Rc::new(move |cfg| {
                        cfg.edit_set_app(&sn, &aid, |p| {
                            p.screen = mk.clone();
                            p.screen_name = mn.clone();
                        })
                    })),
                ));
            }
            if !found_cur {
                let label = if entry.place.screen_name.is_empty() { tr("Disconnected").into() } else { truncate_name(&entry.place.screen_name, 16) };
                mon_items.push((label, true, Act::None));
            }
            let mon_bar = rect(q.x, r.y + 90.0, q.w, 32.0);
            l.ui.segments(mon_bar, &mon_items);
            tag_part(&mut l.ui, &format!("set-mon-{idx}"));
        }
    }

    // Add app button + expandable searchable picker.
    l.button(
        tr("Add an app"),
        tr("Choose from open or installed apps"),
        if st.pick_set_app { tr("Done") } else { tr("Add…") },
        Act::ToggleSetAppPicker(!st.pick_set_app),
    );
    if st.pick_set_app {
        let search_r = l.a.cut_top(54.0).inset(0.0, 3.0);
        if !l.dry {
            l.group(search_r);
            l.ui.field(search_r.inset(ROW_PAD, 7.0), Field::SetAppFilter, tr("Search apps…"), Some(g::SEARCH), 13.0);
        }
        let q_text = st.draft(Field::SetAppFilter).trim();
        let existing: std::collections::HashSet<String> = set.apps.iter().map(|a| a.id.to_lowercase()).collect();
        let open_ids: std::collections::HashSet<String> = st.owner.values().map(|id| id.to_lowercase()).collect();
        let pin_ids: std::collections::HashSet<String> = st.pins().iter().map(|id| id.to_lowercase()).collect();

        // Collect unique candidate apps: open apps first, then pinned, then all installed apps.
        let mut cands: Vec<(String, String, bool, i32)> = vec![];
        let mut seen = existing;
        let mut consider = |id: String, name: String| {
            let low = id.to_lowercase();
            if id.is_empty() || !seen.insert(low.clone()) {
                return;
            }
            let is_open = open_ids.contains(&low);
            let is_pin = pin_ids.contains(&low);
            let score = if q_text.is_empty() {
                (is_open as i32) * 200 + (is_pin as i32) * 100
            } else {
                let Some(s) = smooth_core::search::score(q_text, &name) else { return };
                s + (is_open as i32) * 30 + (is_pin as i32) * 15
            };
            cands.push((id, name, is_open, score));
        };
        for w in &st.wins {
            if let Some(id) = st.owner.get(&w.hwnd) {
                consider(id.clone(), st.app_name(id));
            }
        }
        for a in &st.apps {
            consider(a.id.clone(), a.name.clone());
        }
        cands.sort_by(|a, b| b.3.cmp(&a.3).then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase())));

        if cands.is_empty() {
            l.note(tr("Nothing found"));
        } else {
            for (id, name, is_open, _) in cands.into_iter().take(12) {
                let row_r = l.a.cut_top(50.0).inset(0.0, 2.5);
                if l.dry {
                    continue;
                }
                let c = l.ui.c;
                l.group(row_r);
                let mut q = row_r.inset(ROW_PAD, 0.0);
                l.ui.listed(&id, q.cut_left(26.0).center(24.0, 24.0));
                q.cut_left(10.0);
                let add_label = tr("Add");
                let add_w = l.ui.p.measure(add_label, 12.5, 600) + 26.0;
                let add_r = q.cut_right(add_w).center(add_w, 30.0);
                l.ui.button(add_r, None, add_label, Kind::Normal, Act::AddSetApp(set_name.clone(), id));
                q.cut_right(10.0);
                if is_open {
                    l.ui.text(&name, rect(q.x, q.y + 6.0, q.w, 19.0), 13.0, 500, c.text);
                    l.ui.text(tr("Open now"), rect(q.x, q.y + 24.0, q.w, 16.0), 11.5, 400, c.faint);
                } else {
                    l.ui.text(&name, q, 13.0, 400, c.text);
                }
            }
        }
    }
}

fn previous_windows(l: &mut List) {
    let st = l.st;
    let cfg = &st.cfg;
    l.section(tr("Previous windows"));
    l.toggle(
        tr("Remember open windows before restart"),
        tr("Nothing opens on its own — only when you click Restore"),
        cfg.general.remember_windows,
        defaults().general.remember_windows,
        |c| c.general.remember_windows ^= true,
    );

    let Some(prev) = &st.history.previous else {
        let current_n = st.history.current.as_ref().map_or(0, |s| s.windows.len());
        if current_n > 0 && cfg.general.remember_windows {
            let count = plural(current_n as u64, "window", "windows", ["окно", "окна", "окон"]);
            l.note(&format!("{} {count}. {}", tr("Remembered for the next restart:"), tr("After restarting Windows, you can restore them here or from the bar menu. Nothing opens by itself.")));
        } else {
            l.note(tr("After the next Windows restart, your previous windows will appear here. Nothing opens on its own — they only open when you ask."));
        }
        return;
    };

    let count = plural(prev.windows.len() as u64, "window", "windows", ["окно", "окна", "окон"]);
    let when = super::menu::session_when(st, prev.at);
    let head_r = l.a.cut_top(66.0).inset(0.0, 3.0);
    if !l.dry {
        let c = l.ui.c;
        l.group(head_r);
        let mut q = head_r.inset(ROW_PAD, 0.0);
        let clr = q.cut_right(32.0).center(32.0, 32.0);
        l.ui.icon_button(clr, g::CLOSE, tr("Clear list"), Act::ClearSession).tip = Some(tr("Clear list").into());
        q.cut_right(8.0);
        let label = tr("Restore all");
        let w = l.ui.p.measure(label, 13.0, 600) + 48.0;
        let btn = q.cut_right(w).center(w, 32.0);
        l.ui.button(btn, Some(g::RESTART), label, Kind::Primary, Act::RestoreSession);
        q.cut_right(10.0);
        l.ui.text(&format!("{when} · {count}"), rect(q.x, q.y + 10.0, q.w, 20.0), 13.5, 600, c.text);
        l.ui.text(tr("Already open apps will not be started a second time"), rect(q.x, q.y + 31.0, q.w, 18.0), 12.0, 400, c.faint);
    }

    for (idx, win) in prev.windows.iter().enumerate() {
        let row_r = l.a.cut_top(58.0).inset(0.0, 2.5);
        if l.dry {
            continue;
        }
        let c = l.ui.c;
        l.group(row_r);
        let mut q = row_r.inset(ROW_PAD, 0.0);
        l.ui.listed(&win.id, q.cut_left(26.0).center(24.0, 24.0));
        q.cut_left(10.0);
        let rm = q.cut_right(28.0).center(28.0, 28.0);
        l.ui.icon_button(rm, g::CLOSE, tr("Remove from list"), Act::DropSessionWindow(idx)).tip = Some(tr("Remove from list").into());
        q.cut_right(6.0);
        let open_label = tr("Open");
        let open_w = l.ui.p.measure(open_label, 12.5, 600) + 24.0;
        let open_r = q.cut_right(open_w).center(open_w, 30.0);
        l.ui.button(open_r, None, open_label, Kind::Normal, Act::RestoreWindow(idx));
        q.cut_right(10.0);

        let app_name = st.app_name(&win.id);
        let mut meta = vec![];
        if !win.title.is_empty() && !win.title.eq_ignore_ascii_case(&app_name) {
            meta.push(win.title.as_str());
        }
        if !win.place.screen_name.is_empty() && st.monitors.len() > 1 {
            meta.push(win.place.screen_name.as_str());
        }
        let sub = meta.join(" · ");
        if sub.is_empty() {
            l.ui.text(&app_name, q, 13.5, 500, c.text);
        } else {
            l.ui.text(&app_name, rect(q.x, q.y + 8.0, q.w, 19.0), 13.5, 500, c.text);
            l.ui.text(&sub, rect(q.x, q.y + 28.0, q.w, 17.0), 11.5, 400, c.faint);
        }
    }
    l.note(tr("The bar never opens anything on its own after a restart — windows return only when you click Restore."));
}

#[cfg(test)]
mod navigation_tests {
    use super::*;

    #[test]
    fn nav_feedback_stays_inside_row_at_every_width() {
        for rail in [60.0, 76.0] {
            for h in [30.0, 39.5, 48.0] {
                let hit = rect(8.0, 71.25, EXPANDED - 16.0, h);
                let icon = rect(EXPANDED - rail, hit.y, rail, h);
                let plate = icon.center((rail - 20.0).min(52.0), h.min(44.0));
                for step in 0..=64 {
                    let width = rail + (EXPANDED - rail) * step as f32 / 64.0;
                    let row = nav_light(hit, rail, width);
                    assert!(row.x >= EXPANDED - width + hit.x && row.right() <= hit.right());
                    assert_eq!((row.right(), row.y, row.h), (plate.right(), plate.y, plate.h));
                    if step == 0 { assert_eq!(row, plate); }
                }
            }
        }
    }

    #[test]
    fn nav_and_window_fit_without_moving_the_list() {
        for width in [456.0, 610.0, 776.0, 820.0, W] {
            assert!(nav_width(width) < inset(width));
            assert!(inset(width) < EXPANDED && EXPANDED < width);
            assert!(width - inset(width) > 360.0);
        }
    }

    #[test]
    fn every_settings_page_is_reachable_in_one_or_two_clicks() {
        for p in Page::ALL {
            let parent = section(p);
            assert!(Page::MAIN.contains(&parent));
            let parts = tabs(p);
            assert!(parts.is_empty() && parent == p || parts.iter().filter(|(x, _)| *x == p).count() == 1, "{p:?}");
            for &(target, key) in parts {
                assert_eq!(section(target), parent);
                assert!(smooth_core::i18n::known(key), "missing translation for {key}");
            }
            for h in [300.0, 390.0, 489.0, 579.0, 580.0, H] {
                let (from, count) = visible(p, h, None);
                assert!(Page::MAIN[from..from + count].contains(&parent));
                let (end, _) = visible(p, h, Some(usize::MAX));
                assert_eq!(end + count, Page::MAIN.len());
            }
        }
        for &p in &Page::MAIN {
            assert_eq!(section(p), p);
            assert_eq!(Page::MAIN.iter().filter(|&&x| x == p).count(), 1);
        }
        for key in [
            "In full-screen games",
            "Stay hidden",
            "Hold the pointer at the edge",
            "How long to hold",
            "Hold the pointer at the bar's edge to bring it out without disturbing the game.",
            "No room",
            "Not all islands fit on the screen. Lower the size of the bar or the gap between islands, or take another one off.",
            "Restore the default quick settings buttons",
            "Graphics card",
            "GPU",
            "On the graphics card island",
            "Load",
            "Temperature",
            "Both",
            "If temperature is unavailable, only load is shown.",
            "No graphics card",
            "Windows reports no graphics card",
        ] {
            assert!(smooth_core::i18n::known(key), "missing translation for {key}");
        }
    }

    #[test]
    fn sidebar_can_reach_both_ends_on_short_screens() {
        let n = Page::MAIN.len();
        for height in [300.0, 450.0, 530.0, H] {
            let mut first = 0;
            let mut seen = [false; Page::MAIN.len()];
            loop {
                let (from, count) = visible(Page::General, height, Some(first));
                seen[from..from + count].fill(true);
                if from + count == n { break; }
                first += count;
            }
            assert!(seen.iter().all(|v| *v));
        }
    }

    #[test]
    fn settings_hits_land_on_real_rows() {
        use windows::Win32::System::WinRT::*;
        let (_q, gfx) = unsafe {
            let _ = RoInitialize(RO_INIT_SINGLETHREADED);
            let q = CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })
            .unwrap();
            (q, smooth_compose::Gfx::new().unwrap())
        };
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = State::new(Default::default(), look);
        st.cfg.look.shadow = true;
        for (q, p, title) in [
            ("тень", Page::Colors, "Shadow"), ("shadow", Page::Colors, "Shadow"),
            ("масштаб", Page::Bar, "Size of the bar"), ("автозапуск", Page::General, "Start with Windows"),
        ] {
            let hits = matches(&st, q);
            assert_eq!((hits[0].page, hits[0].title.as_str()), (p, tr(title)), "{q}");
        }
        assert!(matches(&st, "ыыы").is_empty());
        let index = st.find.index.borrow();
        let all = &index.as_ref().unwrap().rows;
        let ctx = Ctx { apps: 4, monitor: 0, w: 800.0, h: 600.0, zoom: 1.0 };
        gfx.offscreen(8, 8, 1.0, |p| {
            let mut ui = Ui::new(p, &st, ctx);
            for page in Page::ALL {
                assert!(all.iter().any(|e| e.page == page), "{page:?}");
            }
            for e in all {
                assert!(Page::ALL.contains(&e.page));
                st.find.target.set(Some((e.page, e.row)));
                let mut list = List::new(&mut ui, e.page, rect(0.0, 0.0, 492.0, 1e5), true);
                rows(&mut list, e.page);
                let r = list.found.expect(&e.title);
                assert!(r.h > 0.0 && r.y >= 0.0 && r.bottom() <= list.a.y + 1.0, "{}", e.title);
            }
        }).unwrap();
    }

    #[test]
    fn search_settings_lists_all_start_menu_toggles_and_shows_reset_only_when_hidden() {
        use windows::Win32::System::WinRT::*;
        let (_q, gfx) = unsafe {
            let _ = RoInitialize(RO_INIT_SINGLETHREADED);
            let q = CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })
            .unwrap();
            (q, smooth_compose::Gfx::new().unwrap())
        };
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = State::new(Default::default(), look);
        st.has_wt = true;
        let ctx = Ctx { apps: 4, monitor: 0, w: 1280.0, h: 800.0, zoom: 1.0 };
        let collect = |st: &State| -> Vec<Spot> {
            let mut spots = vec![];
            let _ = gfx.offscreen(760, 2200, 1.0, |p| {
                let mut ui = Ui::new(p, st, ctx);
                body(&mut ui, Page::Search);
                spots = ui.out.spots;
            });
            spots
        };

        let all_on = collect(&st);
        for item in StartMenuItem::ALL {
            let label = super::super::menu::system_item_label(item, true);
            assert!(all_on.iter().any(|s| s.label == label && matches!(s.role, Role::Toggle(true))), "missing {label}");
        }
        assert!(!all_on.iter().any(|s| s.label == tr("Reset all")), "reset button must be hidden by default");

        st.cfg.search.set_start_menu(StartMenuItem::EventViewer, false);
        let with_hidden = collect(&st);
        let reset = with_hidden.iter().find(|s| s.label == tr("Reset all")).expect("reset button visible when hidden");
        if let Act::Set(f) = &reset.act {
            f(&mut st.cfg);
        } else {
            panic!("expected Act::Set on Reset all button");
        }
        assert!(!st.cfg.search.has_hidden_start_menu());
    }

    #[test]
    fn header_controls_never_overlap_across_widths_and_languages() {
        use windows::Win32::System::WinRT::*;
        let (_q, gfx) = unsafe {
            let _ = RoInitialize(RO_INIT_SINGLETHREADED);
            let q = CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })
            .unwrap();
            (q, smooth_compose::Gfx::new().unwrap())
        };
        for key in ["Undo change", "Redo change", "Support", "Support the project"] {
            assert!(smooth_core::i18n::known(key), "missing translation for {key}");
        }
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };

        // Pure layout check across a wide sweep of window widths, both languages, with and without Support.
        for ru in [false, true] {
            smooth_core::i18n::set_russian_here(Some(ru));
            let save_w = gfx.shared.measure(tr("Save"), 13.0, 600, None).0
                .max(gfx.shared.measure(tr("Saved"), 13.0, 600, None).0 + 22.0) + 28.0;
            let sup_full_w = (gfx.shared.measure(tr("Support"), 13.0, 600, None).0 + 42.0).ceil();
            let title_21_w = gfx.shared.measure(smooth_core::NAME, 21.0, 600, None).0.max(1.0);
            let title_min_w = gfx.shared.measure(smooth_core::NAME, 12.0, 600, None).0.ceil() + 2.0;

            let mut saw_full_support = false;
            let mut saw_icon_support = false;
            for sup in [Some(sup_full_w), None] {
                for total_w in [456.0_f32, 520.0, 584.0, 637.0, 700.0, 754.0, 808.0, 820.0, 900.0, W] {
                    let content_w = total_w - inset(total_w);
                    let pad = if content_w < 640.0 { 16.0 } else { 32.0 };
                    let head = rect(inset(total_w) + pad, 0.0, content_w - 2.0 * pad, HEAD);
                    let lay = header_layout(head, save_w, sup, title_21_w, title_min_w);

                    // Collect ordered items from left to right.
                    let mut items: Vec<(&str, Rect)> = vec![];
                    if let Some(m) = lay.mark {
                        items.push(("mark", m));
                    }
                    if let Some((t, size)) = lay.title {
                        assert!(size >= 12.0 && size <= 21.0);
                        assert!(t.w >= title_min_w - 0.1, "title squeezed below minimum at width {total_w} ru={ru}");
                        items.push(("title", t));
                    }
                    items.push(("undo", lay.undo));
                    items.push(("redo", lay.redo));
                    items.push(("search", lay.search));
                    if let Some((s, full)) = lay.support {
                        if full {
                            saw_full_support = true;
                            assert!(s.w > 32.0);
                            // Support only stays full when title fits at least its minimum.
                            assert!(lay.title.is_some(), "full Support must collapse before title disappears at {total_w}");
                        } else {
                            saw_icon_support = true;
                            assert!((s.w - 32.0).abs() < 0.01);
                        }
                        assert!((s.h - 32.0).abs() < 0.01);
                        items.push(("support", s));
                    }
                    items.push(("save", lay.save));
                    items.push(("minimize", lay.minimize));
                    items.push(("close", lay.close));

                    // Every rect stays strictly inside `head`, and neighbours never overlap.
                    for (name, r) in &items {
                        assert!(r.x >= head.x - 0.01 && r.right() <= head.right() + 0.01, "{name} left head at {total_w} ru={ru}: {r:?} vs {head:?}");
                        assert!(r.y >= head.y - 0.01 && r.bottom() <= head.bottom() + 0.01, "{name} vertical bounds at {total_w} ru={ru}");
                        assert!(r.w >= 0.0 && r.h > 0.0);
                    }
                    for pair in items.windows(2) {
                        assert!(pair[0].1.right() <= pair[1].1.x + 0.01, "{} overlaps {} at {total_w} ru={ru}: {:?} vs {:?}",
                            pair[0].0, pair[1].0, pair[0].1, pair[1].1);
                    }
                    // Equal 32 px height on icon-style header buttons.
                    assert!((lay.close.h - 32.0).abs() < 0.01);
                    assert!((lay.minimize.h - 32.0).abs() < 0.01);
                    assert!((lay.undo.h - 32.0).abs() < 0.01);
                    assert!((lay.redo.h - 32.0).abs() < 0.01);
                    // At 800x600 and larger, search keeps at least its 158 px minimum.
                    if total_w >= 584.0 {
                        assert!(lay.search.w >= 158.0 - 0.01, "search below minimum at {total_w} ru={ru}: {}", lay.search.w);
                    }
                }
            }
            assert!(saw_full_support && saw_icon_support, "expected both full and compact Support states for ru={ru}");

            // Paint check: unavailable arrows have no spots; available arrows have Act::Undo / Act::Redo and shortcuts.
            let mut st = State::new(Default::default(), look);
            let ctx = Ctx { apps: 4, monitor: 0, w: 1280.0, h: 720.0, zoom: 1.0 };
            let mut spots_empty = vec![];
            gfx.offscreen(W as u32, H as u32, 1.0, |p| {
                let mut ui = Ui::new(p, &st, ctx);
                draw(&mut ui, Page::General);
                spots_empty = ui.out.spots;
            }).unwrap();
            assert!(!spots_empty.iter().any(|s| matches!(s.act, Act::Undo | Act::Redo)));
            if !smooth_core::release::SUPPORT.is_empty() {
                assert!(spots_empty.iter().any(|s| matches!(&s.act, Act::Url(u) if u == smooth_core::release::SUPPORT)));
            }

            let mut before = st.cfg.clone();
            before.look.shadow = !before.look.shadow;
            st.undo.record(Page::General, None, before, st.cfg.clone(), std::time::Instant::now());
            let mut spots_undo = vec![];
            gfx.offscreen(W as u32, H as u32, 1.0, |p| {
                let mut ui = Ui::new(p, &st, ctx);
                draw(&mut ui, Page::General);
                spots_undo = ui.out.spots;
            }).unwrap();
            let u = spots_undo.iter().find(|s| matches!(s.act, Act::Undo)).expect("undo spot when available");
            assert!(u.tip.as_deref().is_some_and(|t| t.contains("Ctrl+Z")));
            assert!(!spots_undo.iter().any(|s| matches!(s.act, Act::Redo)));

            // Header remains intact while a search query is typed.
            st.drafts.insert(Field::FindSetting, smooth_core::edit::TextBox::new(if ru { "тень" } else { "shadow" }));
            let mut spots_search = vec![];
            gfx.offscreen(W as u32, H as u32, 1.0, |p| {
                let mut ui = Ui::new(p, &st, ctx);
                draw(&mut ui, Page::General);
                spots_search = ui.out.spots;
            }).unwrap();
            assert!(spots_search.iter().any(|s| matches!(s.act, Act::Undo)));
            if !smooth_core::release::SUPPORT.is_empty() {
                assert!(spots_search.iter().any(|s| matches!(&s.act, Act::Url(u) if u == smooth_core::release::SUPPORT)));
            }
        }
        smooth_core::i18n::set_russian_here(None);
    }
}
