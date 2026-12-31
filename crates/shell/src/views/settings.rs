//! Settings. Each page is a list of rows; every change shows at once and is kept with "Save".
use super::bar::{limit, utc};
use super::welcome::mark;
use crate::state::*;
use crate::skin::Rows;
use crate::ui::*;
use smooth_core::config::*;
use smooth_core::date::minutes;
use smooth_core::i18n::{plural, tr};
use smooth_core::release::{Version, OURS};
use smooth_core::usage::seats;
use smooth_core::{rect, Rect};
use smooth_core::color::{rgb, Color};
use std::rc::Rc;
pub const W: f32 = 1040.0;
pub const H: f32 = 706.0;
/// Empty space in the heading is also the drag handle.
pub const HEAD: f32 = 68.0;
const ROW_PAD: f32 = 16.0;
const ROW_RADIUS: f32 = 12.0;
const ROW_CLEAR: f32 = 6.0;
pub const LIST_BOTTOM: f32 = 12.0;

pub fn narrow(w: f32, h: f32) -> bool {
    w < 900.0 || h < 580.0
}

pub fn nav_width(w: f32, h: f32) -> f32 {
    if narrow(w, h) { 172.0 } else { 212.0 }
}

pub fn inset(w: f32, h: f32) -> f32 {
    nav_width(w, h) + if narrow(w, h) { 10.0 } else { 14.0 }
}

pub fn head_height(w: f32, h: f32) -> f32 {
    if narrow(w, h) { 52.0 } else { HEAD }
}

// no longer used since 1.3.0
#[allow(dead_code)]
pub fn reach(_width: f32) -> f32 { 0.0 }

pub fn fit(st: &State, ctx: Ctx) -> (f32, f32, f32) {
    let side = st.edge_on(ctx.monitor).vertical();
    let reserve = crate::layout::strip(ctx).ceil() + 2.0 * crate::layout::MARGIN;
    let available = ctx.w - if side { reserve } else { 24.0 };
    let height = ctx.h - if side { 24.0 } else { reserve.max(90.0) };
    let zoom = (available / 776.0).min(height / 510.0).clamp(0.1, 1.0);
    (available.min(W * zoom), height.min(H * zoom), zoom)
}

pub fn nav_radius(st: &State, monitor: isize) -> f32 {
    st.skin_for(monitor).nav_radius * st.look_on(monitor).round
}

fn section(p: Page) -> Page {
    use Page::*;
    match p {
        General | Games | Clocks | Keys => General,
        Islands | Bar | Icons | QuickTiles | Monitors | Island(_) => Islands,
        Look | Colors | Motion => Look,
        Search | Clipboard | Windows | Previous => Search,
        Alerts | Home | Timers | Notes => Alerts,
        Feeds | Ai => Feeds,
        Backup | Confirm | About => Backup,
    }
}

fn tabs(p: Page) -> &'static [(Page, &'static str)] {
    use Page::*;
    match section(p) {
        General => &[(General, "Basics"), (Games, "Games"), (Clocks, "Clock"), (Keys, "Keys")],
        Islands => &[(Islands, "Islands"), (Bar, "Position"), (Icons, "Icons"), (QuickTiles, "Quick settings"), (Monitors, "Monitors")],
        Look => &[(Look, "Design"), (Colors, "Colors and shape"), (Motion, "Animations")],
        Search => &[(Search, "Start and search"), (Clipboard, "Clipboard"), (Windows, "App sets"), (Previous, "Previous windows")],
        Alerts => &[(Alerts, "Notifications"), (Home, "Home panel"), (Timers, "Calendar and timers"), (Notes, "Notes")],
        Feeds => &[(Feeds, "Weather and connections"), (Ai, "AI limits")],
        Backup => &[(Backup, "My data"), (Confirm, "Confirmations"), (About, "About")],
        _ => unreachable!("a tab always has a parent"),
    }
}

fn page(p: Page) -> (char, &'static str, &'static str) {
    use Page::*;
    match section(p) {
        General => (g::SETTINGS, tr("General"), tr("Language, startup, games, clock and keys")),
        Islands => (g::APPS, tr("Bar and islands"), tr("What is on the bar and where it sits")),
        Look => (g::BRUSH, tr("Appearance"), tr("Design, colors, shape and animations")),
        Search => (g::WINDOW, tr("Start and windows"), tr("Start, search, clipboard and app windows")),
        Alerts => (g::BELL, tr("Notifications and home panel"), tr("Messages, home panel, alarms and notes")),
        Feeds => (g::GLOBE, tr("Services"), tr("Weather, calendars, GitHub and AI limits")),
        Backup => (g::INFO, tr("Data and about"), tr("Backup, confirmations and version")),
        _ => unreachable!("a tab always has a parent"),
    }
}

fn tab_name(p: Page) -> &'static str {
    match p {
        Page::Island(i) => card_name(i),
        _ => tr(tabs(p).iter().find(|t| t.0 == p).unwrap().1),
    }
}

pub fn visible(_p: Page, _h: f32, _from: Option<usize>) -> (usize, usize) {
    (0, Page::MAIN.len())
}

pub fn nav_plate(ui: &Ui, r: Rect) {
    if let Some(s) = &ui.skin {
        let q = s.cap(s.nav_row_radius, r.h);
        if s.nav_plate_shadow {
            draw_shadow(ui.p, r, q, s.drop_shadow());
        }
        s.draw_nav_plate(ui.p, r, q);
        return;
    }
    let c = ui.c;
    ui.p.fill(r, 12.0, c.accent.alpha(if c.dark { 0.43 } else { 0.24 }));
    ui.p.stroke(r, 12.0, 1.0, c.accent.alpha(0.55));
}

pub fn nav_light(skin: &crate::skin::Skin, spot: Rect) -> Rect {
    skin.nav_plate_rect(spot)
}

fn nav_line(h: f32, head: f32) -> f32 {
    (h - head - 20.0).min(476.0) / Page::MAIN.len() as f32
}

pub fn nav_bottom(w: f32, h: f32) -> f32 {
    let head = head_height(w, h);
    head + 10.0 + nav_line(h, head) * Page::MAIN.len() as f32
}

pub fn sidebar(ui: &mut Ui, width: f32, p: Page, snapshot: bool) {
    let skin = ui.skin.clone().unwrap_or_else(|| Rc::new(ui.st.skin_for(ui.ctx.monitor)));
    if ui.skin.is_none() {
        ui.use_skin(skin.clone());
    }
    let c = ui.c;
    let mut a = ui.p.area();
    let scene = skin.scene(width, a.h, ui.p.scale);
    let compact = narrow(width, a.h);
    let head = head_height(width, a.h);
    let line = nav_line(a.h, head);
    let mut brand = a.cut_top(head).inset(if compact { 14.0 } else { 20.0 }, 0.0);
    let size = if compact { 26.0 } else { 32.0 };
    mark(ui, brand.cut_left(size).center(size, size));
    brand.cut_left(10.0);
    ui.text(smooth_core::NAME, brand, if compact { 16.0 } else { 19.0 }, 600, c.text);
    a = a.inset(8.0, 10.0);
    for (i, x) in Page::MAIN.into_iter().enumerate() {
        let r = a.cut_top(line);
        let on = x == section(p);
        let (gl, name, _) = page(x);
        let plate = nav_light(&skin, r);
        let plate_rad = skin.cap(skin.nav_row_radius, plate.h);
        if on {
            ui.out.ring = Some((plate, plate_rad));
            if snapshot { nav_plate(ui, plate); }
        }
        let ink = skin.nav_ink(on);
        let mut label = r.inset(if compact { 7.0 } else { 10.0 }, 0.0);
        skin.nav_icon(ui.p, i, gl, label.cut_left(22.0), if compact { 17.0 } else { 19.0 }, on);
        label.cut_left(if compact { 7.0 } else { 10.0 });
        let size = if compact { 12.5 } else { 14.0 };
        let weight = if on { skin.nav_selected_weight } else { skin.nav_weight };
        let height = ui.p.height(name, size, weight, label.w).ceil();
        crate::skin::halo_text(ui.p, name, label.center(label.w, height), smooth_compose::TextStyle {
            size, weight, align: smooth_compose::Align::Left, color: ink, wrap: true,
        }, scene.and_then(|scene| scene.menu_halo(label.cy(), on)));
        ui.spot(r, name, 12.0, Act::Open(What::Settings(x))).role = Role::Radio(on);
        if x == Page::Backup && ui.st.update.newer().is_some() {
            ui.p.circle(r.right() - 9.0, r.y + 10.0, 3.5, c.accent);
        }
    }
}

// no longer used since 1.3.0
#[allow(dead_code)]
/// Leave room for the first character even before the drawer is fully open.
pub const LABEL_MARGIN: f32 = 26.0;
#[allow(dead_code)] // no longer used since 1.3.0
pub fn nav_labels(ui: &Ui, width: f32, spots: &[Spot], alpha: f32) {
    let rail = nav_width(width, H);
    for spot in spots {
        let Role::Radio(on) = spot.role else { continue };
        let r = spot.r;
        let q = rect(LABEL_MARGIN, r.y, 252.0 - rail - LABEL_MARGIN - 2.0, r.h);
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
}

fn header_layout(head: Rect, save_w: f32, support_w: Option<f32>) -> HeaderLayout {
    const BTN: f32 = 32.0;
    const FIELD_H: f32 = 37.0;
    const ARROW_GAP: f32 = 2.0;
    const SEARCH_ICON_MIN: f32 = 184.0;
    let tight = head.h < HEAD;
    let gap_min_save = if tight { 8.0 } else { 14.0 };
    let gap_save_sup = if tight { 6.0 } else { 8.0 };
    let gap_search = if tight { 6.0 } else { 10.0 };
    let gap_arrows = if tight { 6.0 } else { 8.0 };
    let mut r = head;
    let c = r.cut_right(BTN);
    let close = c.center(c.w, BTN);
    let m = r.cut_right(BTN);
    let minimize = m.center(m.w, BTN);
    r.cut_right(gap_min_save);
    let s = r.cut_right(save_w);
    let save = s.center(s.w, FIELD_H);

    let support = support_w.map(|full_w| {
        let full = !tight;
        r.cut_right(gap_save_sup);
        let q = r.cut_right(if full { full_w } else { BTN });
        (q.center(q.w, BTN), full)
    });

    r.cut_right(gap_search);
    let undo = r.cut_left(BTN).center(BTN, BTN);
    r.cut_left(ARROW_GAP);
    let redo = r.cut_left(BTN).center(BTN, BTN);
    r.cut_left(gap_arrows);
    let search = r.center(r.w, FIELD_H);
    let search_icon = search.w >= SEARCH_ICON_MIN;
    HeaderLayout { close, minimize, save, support, search, search_icon, redo, undo }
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
        if ui.skin.as_ref().is_none_or(|s| s.support_has_bg) {
            ui.p.fill(r, radius, c.well);
            ui.p.stroke(r, radius, 1.0, c.line);
        }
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
    fixed(ui, p);
    if let Some(scene) = ui.out.heading {
        heading(ui, p, scene);
    }
}

pub fn fixed(ui: &mut Ui, p: Page) {
    let skin = Rc::new(ui.st.skin_for(ui.ctx.monitor));
    ui.use_skin(skin.clone());
    let c = ui.c;
    let mut a = ui.p.area();
    let compact = narrow(a.w, a.h);
    let top = head_height(a.w, a.h);
    a.cut_left(inset(a.w, a.h));
    let pad = if compact { 18.0 } else { 32.0 };
    let head = a.cut_top(top).inset(pad, 0.0);
    let save_w = ui.p.measure(tr("Save"), 13.0, 600).max(ui.p.measure(tr("Saved"), 13.0, 600) + 22.0) + 28.0;
    let support_w = (!smooth_core::release::SUPPORT.is_empty()).then(|| (ui.p.measure(tr("Support"), 13.0, 600) + 42.0).ceil());
    let lay = header_layout(head, save_w, support_w);

    skin.window_controls(ui.p, lay.close, lay.minimize);
    ui.icon_spot(lay.close, tr("Close"), 16.0, Act::Close);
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
    let query = ui.st.draft(Field::FindSetting);
    if !query.is_empty() {
        let count = matches(ui.st, query).len();
        a = a.inset(12.0, 8.0);
        ui.out.body = Some((a, (count.max(1) as f32 * HIT_HEIGHT).max(a.h)));
        return;
    }
    let high = match (p, compact) {
        (Page::Island(_), true) => 56.0,
        (Page::Island(_), false) => 92.0,
        (_, true) => 102.0,
        _ => 142.0,
    };
    let scene = a.cut_top(high);
    if skin.header_line {
        ui.p.fill(rect(scene.x, scene.y, scene.w, 1.0), 0.0, c.text.alpha(0.19));
    }
    ui.out.heading = Some(scene.inset(pad, 0.0));
    a = a.inset(pad, 0.0);
    a.cut_bottom(13.0);
    // Measure the page by laying it out without painting.
    let h = {
        let mut l = List::new(ui, p, rect(0.0, 0.0, a.w, 1e5), true);
        rows(&mut l, p);
        l.flush_card();
        l.ui.out.found = l.found;
        l.ui.out.cards = l.cards;
        l.ui.out.folds = l.folds;
        1e5 - l.a.h
    };
    ui.out.body = Some((a, h + LIST_BOTTOM));
}

pub fn heading(ui: &mut Ui, p: Page, mut info: Rect) {
    let skin = Rc::new(ui.st.skin_for(ui.ctx.monitor));
    ui.use_skin(skin.clone());
    let c = ui.c;
    let compact = matches!(info.h, 56.0 | 102.0);
    let big = if compact { 20.0 } else { 26.0 };
    if let Page::Island(i) = p {
        let back = info.cut_left(ui.p.measure(tr("Islands"), 13.0, 600) + 52.0);
        ui.button(back.center(back.w, 34.0), Some(g::BACK), tr("Islands"), Kind::Normal, Act::Open(What::Settings(Page::Islands)));
        info.cut_left(16.0);
        ui.p.icon(island_glyph(i), info.cut_left(36.0), big, c.text);
        info.cut_left(8.0);
        if !compact { info.cut_top(14.0); }
        let name = card_name(i);
        let title = info.cut_top(if compact { 56.0 } else { 36.0 });
        ui.st.settings_view.titles.draw(ui.p, &skin, name, title, big);
        if !compact {
            skin.subtitle(ui.p, island_description(i), info.cut_top(22.0));
        }
    } else {
        let (_, title, sub) = page(p);
        info.cut_top(if compact { 8.0 } else { 12.0 });
        ui.st.settings_view.titles.draw(ui.p, &skin, title, info.cut_top(big + 9.0), big);
        if !compact { skin.subtitle(ui.p, sub, info.cut_top(22.0)); }
        let items: Vec<_> = tabs(p).iter().map(|&(x, label)| (tr(label).into(), x == p, Act::Open(What::Settings(x)))).collect();
        info.cut_bottom(if compact { 11.0 } else { 16.0 });
        let strip = info.cut_bottom(if compact { 36.0 } else { 40.0 });
        if skin.tabs_back_plate {
            ui.p.fill(strip, 12.0, c.solid.alpha(0.58));
        }
        ui.page_tabs(strip, &items);
        tag_part(ui, if compact { "settings-tabs-small" } else { "settings-tabs" });
    }
}

const HIT_HEIGHT: f32 = 58.0;

pub fn body(ui: &mut Ui, p: Page) {
    let skin = Rc::new(ui.st.skin_for(ui.ctx.monitor));
    ui.use_skin(skin.clone());
    let a = ui.p.area();
    let card_rad = skin.rad(skin.card_radius);
    let query = ui.st.draft(Field::FindSetting);
    if !query.is_empty() {
        let hits = matches(ui.st, query);
        if hits.is_empty() {
            skin.scene_text(ui.p, tr("Nothing found"), a, Ui::style(15.0, 500, ui.c.dim, smooth_compose::Align::Center));
            return;
        }
        let group_r = rect(a.x, a.y, a.w, hits.len() as f32 * HIT_HEIGHT);
        if skin.rows != Rows::Tiles { ui.p.fill(group_r, card_rad, skin.card_fill); }
        if let Some(stroke) = skin.card_stroke {
            ui.p.stroke(group_r, card_rad, 1.0, stroke);
        }
        for (i, hit) in hits.iter().enumerate() {
            let row = rect(a.x, a.y + i as f32 * HIT_HEIGHT, a.w, HIT_HEIGHT);
            let r = row.inset(2.0, 1.0);
            if skin.rows == Rows::Tiles {
                skin.row_tile(ui.p, row);
            } else if i > 0 {
                let line = rect(a.x + ROW_PAD, a.y + i as f32 * HIT_HEIGHT - 1.0, a.w - ROW_PAD * 2.0, 1.0);
                ui.p.fill(line, 0.0, skin.line);
            }
            let mut text = r.inset(ROW_PAD, 6.0);
            ui.text(&hit.title, text.cut_top(25.0), 15.0, 600, ui.c.text);
            ui.text(&hit.path, text, 12.5, 400, ui.c.dim);
            if i == ui.st.find.selected { ui.out.ring = Some((r, card_rad)); }
            let spot = ui.spot(r, &hit.title, card_rad, hit.act());
            spot.detail = hit.path.clone();
            spot.glow = None;
        }
        return;
    }
    let cards = {
        let mut measure = List::new(ui, p, a, true);
        rows(&mut measure, p);
        measure.flush_card();
        measure.cards
    };
    // The list needs them to carry the lower end of a card when a row in it closes.
    ui.out.cards.clone_from(&cards);
    let skip = ui.st.settings_view.skip_card.get();
    for card in cards {
        if skip.is_some_and(|y| (card.y - y).abs() < 0.25) {
            continue;
        }
        ui.p.fill(card, card_rad, skin.card_fill);
        if let Some(stroke) = skin.card_stroke {
            ui.p.stroke(card, card_rad, 1.0, stroke);
        }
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
            let card_col = ui.skin.as_ref().map_or_else(|| tulip.alpha(0.16), |s| s.card_fill);
            p.fill(r, radius, card_col);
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

/// Navigation belongs to this window, never to the saved settings or undo history.
#[derive(Default)]
pub struct SettingsView {
    pub own_colour: Option<crate::colour::Hsv>,
    pub colour_frame: bool,
    titles: crate::skin::Titles,
    previews: crate::skin::Previews,
    folds: std::cell::RefCell<Vec<(Page, &'static str)>>,
    pub cards_scroll: f32,
    pub restore_cards: std::cell::Cell<bool>,
    pub reveal_fold: std::cell::Cell<Option<(Page, &'static str)>>,
    pub fold_revealed: std::cell::Cell<bool>,
    pub(crate) skip_card: std::cell::Cell<Option<f32>>,
}

impl SettingsView {
    pub(crate) fn without_card<R>(&self, card_y: Option<f32>, f: impl FnOnce() -> R) -> R {
        struct Guard<'a>(&'a std::cell::Cell<Option<f32>>, Option<f32>);
        impl Drop for Guard<'_> {
            fn drop(&mut self) {
                self.0.set(self.1);
            }
        }
        let prev = self.skip_card.replace(card_y);
        let _guard = Guard(&self.skip_card, prev);
        f()
    }
    pub fn expanded(&self, page: Page, key: &'static str) -> bool {
        self.folds.borrow().contains(&(page, key))
    }

    pub fn toggle(&self, page: Page, key: &'static str) {
        let mut folds = self.folds.borrow_mut();
        if let Some(i) = folds.iter().position(|&id| id == (page, key)) {
            folds.swap_remove(i);
        } else {
            folds.push((page, key));
        }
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
    fold: Option<&'static str>,
    pub title: String,
    pub path: String,
    entry: smooth_core::find::Entry,
}

impl Setting {
    pub fn act(&self) -> Act { Act::FindSetting(self.page, self.row) }
}

impl Find {
    fn inside(&self, page: Page, key: &'static str) -> bool {
        let Some((p, row)) = self.target.get() else { return false };
        p == page && self.index.borrow().as_ref().is_some_and(|index| {
            index.rows.iter().any(|e| e.page == p && e.row == row && e.fold == Some(key))
        })
    }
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
    fold_key: Option<&'static str>,
    entries: Vec<Setting>,
    link_row: bool,
    row_number: usize,
    found: Option<Rect>,
    a: Rect,
    dry: bool,
    compact: bool,
    tail: Option<Rect>,
    card_x: f32,
    card_w: f32,
    card_tail: Option<Rect>,
    cards: Vec<Rect>,
    folds: Vec<(&'static str, f32, f32)>,
}

type Pick<'x> = (&'x str, bool, Change);

impl<'u, 'a, 'p> List<'u, 'a, 'p> {
    fn collect(st: &'a State, page: Page) -> Self {
        Self {
            ui: Canvas(None),
            st,
            page,
            heading: String::new(),
            entries: vec![],
            row_number: 0,
            link_row: false,
            compact: false,
            fold_key: None,
            found: None,
            a: rect(0.0, 0.0, 800.0, 1e5),
            dry: true,
            tail: None,
            card_x: 0.0,
            card_w: 800.0,
            card_tail: None,
            cards: vec![],
            folds: vec![],
        }
    }

    fn new(ui: &'u mut Ui<'a, 'p>, page: Page, a: Rect, dry: bool) -> Self {
        let st = ui.st;
        let (w, h, z) = fit(st, ui.ctx);
        Self { ui: Canvas(Some(ui)), a, dry, compact: narrow(w / z, h / z), card_x: a.x, card_w: a.w, ..Self::collect(st, page) }
    }

    fn skin(&self) -> Option<&crate::skin::Skin> {
        self.ui.0.as_deref().and_then(|u| u.skin.as_deref())
    }

    fn card_radius(&self) -> f32 {
        self.skin().map_or(ROW_RADIUS, |s| s.rad(s.card_radius))
    }

    fn row_radius(&self) -> f32 {
        self.skin().map_or(ROW_RADIUS, |s| s.row_hover_radius)
    }

    fn row_hover(&self, r: Rect) -> Rect {
        r.inset(ROW_CLEAR, ROW_CLEAR)
    }

    fn flush_card(&mut self) {
        if let Some(c) = self.card_tail.take() {
            self.cards.push(c);
        }
    }

    fn track_card(&mut self, r: Rect) {
        // A tiled row belongs to its strip. The moving seam can carry the
        // entire tile, with its own corners, along with the row and its controls.
        if self.skin().is_some_and(|s| s.rows != Rows::Grouped) { return; }
        if self.fold_key.is_some() {
            self.flush_card();
            return;
        }
        let row = rect(self.card_x, r.y, self.card_w, r.h);
        match self.card_tail {
            Some(ref mut prev) if (row.y - prev.bottom()).abs() < 0.25 => {
                prev.h = row.bottom() - prev.y;
            }
            _ => {
                self.flush_card();
                self.card_tail = Some(row);
            }
        }
    }

    fn collecting(&self) -> bool { self.ui.0.is_none() }

    fn record(&mut self, r: Rect, title: &str, sub: &str, options: &[&str]) {
        if self.link_row { return; }
        if self.collecting() {
            let group = page(self.page).1;
            let tab = tab_name(self.page);
            let path = format!("{group} › {tab}");
            let options = if title == tr("Message counts on icons") {
                &["уведомления", "сообщения", "badge", "notifications"][..]
            } else if title == tr("Own clipboard (Win+V)") {
                &["Remember what I copy", "Запоминать скопированное"][..]
            } else if title == tr("Open windows apart from the bar") {
                &["Open separate pop-ups", "Открывать окна отдельно", "More", "всплывающие",
                  "Open panels without moving the icons on the bar", "Открывать окна, не сдвигая значки на панели"][..]
            } else { options };
            let entry = smooth_core::find::Entry::new(title, sub, options, &[group, tab, &self.heading]);
            self.entries.push(Setting { page: self.page, row: self.row_number, fold: self.fold_key, title: title.into(), path, entry });
        } else if self.dry && self.st.find.target.get() == Some((self.page, self.row_number)) {
            self.found = Some(r);
        }
        self.row_number += 1;
    }

    /// Larger custom rows share an understated background with the current wallpaper.
    fn group(&self, r: Rect) {
        let rad = self.card_radius();
        if let Some(s) = self.skin() {
            if s.rows == Rows::Tiles {
                s.row_tile(self.ui.p, r);
            } else {
                self.ui.p.fill(r, rad, s.card_fill);
            }
            if let Some(stroke) = s.card_stroke {
                self.ui.p.stroke(r, rad, 1.0, stroke);
            }
        } else {
            let c = self.ui.c;
            self.ui.p.fill(r, rad, c.card);
            self.ui.p.stroke(r, rad, 1.0, c.line);
        }
    }
    fn section(&mut self, s: &str) {
        self.finish_card(None);
        self.flush_card();
        if self.collecting() { s.clone_into(&mut self.heading); }
        let r = self.a.cut_top(40.0).inset(ROW_PAD, 0.0);
        if !self.dry {
            let r = r.offset(0.0, 2.0);
            let p = &*self.ui.p;
            let align = smooth_compose::Align::Left;
            if let Some(skin) = self.skin() {
                if self.mono_labels() {
                    p.shared().with_monospace(|| {
                        let size = fitting(p, s, 14.5, 400, r.w);
                        p.text(s, r, Ui::style(size, 400, skin.section, align));
                    });
                } else {
                    skin.section_text(p, s, r, Ui::style(14.5, skin.section_weight, skin.section, align), self.narrow());
                }
            } else {
                self.ui.text(s, r, 14.5, 600, self.ui.c.dim);
            }
        }
    }

    fn mono_labels(&self) -> bool {
        self.st.cfg.look.font.is_empty() && self.skin().is_some_and(|s| s.kind == SettingsSkin::Dots)
    }

    fn slider_value(&self, says: &str, r: Rect) {
        let p = &*self.ui.p;
        if self.mono_labels() {
            p.shared().with_monospace(|| {
                let size = fitting(p, says, 12.5, 400, r.w);
                self.ui.right(says, r, size, 400, self.ui.c.text);
            });
        } else {
            self.ui.right(says, r, 12.5, 400, self.ui.c.text);
        }
    }

    fn narrow(&self) -> bool { self.compact }

    // Mark both ends even when the child is absent. The common suffix is
    // then exactly the part of the list carried by the moving lower edge.
    fn boundary(&mut self, id: u8) {
        if self.dry && !self.collecting() {
            self.ui.out.sections.push((id, self.a.y));
        }
    }

    fn child(&mut self, rows: impl FnOnce(&mut Self)) {
        let x = self.a.x;
        let w = self.a.w;
        self.a.cut_left(18.0);
        rows(self);
        self.a.x = x;
        self.a.w = w;
    }

    fn fold(&mut self, key: &'static str, title: &str, note: &str, rows: impl FnOnce(&mut Self)) {
        self.finish_card(None);
        self.flush_card();
        self.a.cut_top(12.0);
        let header = self.a.cut_top(62.0);
        let prev_key = self.fold_key.replace(key);
        // This fold contains prose only. Give it one destination for both paragraphs.
        if key == "online" {
            self.record(header, title, note, &[]);
        }
        if self.collecting() {
            title.clone_into(&mut self.heading);
            rows(self);
            self.fold_key = prev_key;
            return;
        }
        let view = &self.st.settings_view;
        // The fold is the last group on its page. Only reveal it for a hit
        // inside that group, before measuring the scroll range.
        if !view.expanded(self.page, key) && self.dry
            && self.st.find.inside(self.page, key)
        {
            view.toggle(self.page, key);
        }
        let open = view.expanded(self.page, key);
        self.boundary(3);
        if !self.dry {
            let c = self.ui.c;
            let card_rad = self.card_radius();
            let (fill, stroke, div) = if let Some(s) = self.skin() {
                (s.fold_fill.unwrap_or(s.card_fill), s.fold_stroke.or(s.card_stroke), s.line)
            } else {
                (c.card, Some(c.line), c.line)
            };
            // The final group is one plate, even when ordinary rows are separate tiles.
            let mut background = header;
            if open { background.h += (self.a.h - LIST_BOTTOM).max(0.0); }
            if let Some(s) = self.skin().filter(|s| s.rows == Rows::Tiles) {
                s.row_tile(self.ui.p, background);
            } else {
                self.ui.p.fill(background, card_rad, fill);
                if let Some(st_col) = stroke {
                    self.ui.p.stroke(background, card_rad, 1.0, st_col);
                }
            }
            if open {
                let top_line = rect(header.x + ROW_PAD, header.bottom().round(), header.w - ROW_PAD * 2.0, 1.0);
                self.ui.p.fill(top_line, 0.0, div);
            }
            let mut r = header.inset(ROW_PAD, 0.0);
            self.ui.out.fold_arrow = Some((r.cut_right(24.0).center(24.0, 24.0), open));
            self.ui.text(title, r.cut_top(35.0), if self.narrow() { 14.5 } else { 16.0 }, 600, c.text);
            self.ui.text(note, r.cut_top(18.0), 12.5, 400, c.dim);
            let rad = self.row_radius();
            let hover = self.row_hover(header);
            let spot = self.ui.spot(header, title, rad, Act::FoldSetting(self.page, key));
            spot.glow_rect = Some(hover);
            let state = if open { tr("Expanded") } else { tr("Collapsed") };
            spot.detail = format!("{state}, {note}");
        }
        if open {
            rows(self);
            self.finish_card(None);
            // Keeps the last note out of the rim that travels with the fold.
            self.a.cut_top(4.0);
        }
        self.boundary(4);
        if self.dry && open {
            self.folds.push((key, header.y, self.a.y));
        }
        self.fold_key = prev_key;
    }

    fn link(&mut self, title: &str, target: Page) {
        let path = format!("{} → {}", page(target).1, tab_name(target));
        self.link_row = true;
        self.button(title, &path, tr("Open"), Act::Open(What::Settings(target)));
        self.link_row = false;
    }

    fn plain_slider(&mut self, title: &str, sub: &str, value: f32, slide: Slide) {
        let span = if self.narrow() { 150.0 } else { 212.0 };
        if let Some(q) = self.row(title, sub, span) {
            self.ui.slider(rect(q.right() - span, q.cy() - 14.0, span, 28.0), value, title, slide);
        }
    }

    // no longer used since 1.3.0
    #[allow(dead_code)]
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
                let line = rect(self.card_x + ROW_PAD, r.bottom().round() - 1.0, self.card_w - ROW_PAD * 2.0, 1.0);
                let col = self.skin().map_or_else(|| self.ui.c.text.alpha(0.16), |s| s.line);
                self.ui.p.fill(line, 0.0, col);
            }
        }
    }

    fn surface(&mut self, r: Rect) {
        if let Some(s) = self.skin().filter(|s| s.rows == Rows::Tiles && self.fold_key.is_none()) {
            s.row_tile(self.ui.p, rect(self.card_x, r.y, self.card_w, r.h));
            return;
        }
        self.finish_card(Some(r));
        self.tail = Some(r);
    }

    fn row(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        self.card(title, sub, ctl).map(|r| r.inset(ROW_PAD, 0.0))
    }
    fn card(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        if self.collecting() { self.record(Rect::default(), title, sub, &[]); return None; }
        let size = if self.narrow() { 14.5 } else { 16.0 };
        let w = (self.a.w - 2.0 * ROW_PAD - ctl - 14.0).max(1.0);
        let wrap_title = self.ui.p.measure(title, size, 600) > w;
        let title_h = if wrap_title {
            self.ui.p.height(title, size, 600, w).ceil().max(23.0)
        } else { 23.0 };
        let wrap_sub = !sub.is_empty() && self.ui.p.measure(sub, 12.5, 400) > w;
        let sub_h = if sub.is_empty() { 0.0 } else if wrap_sub {
            self.ui.p.height(sub, 12.5, 400, w).ceil().max(18.0) + 3.0
        } else { 21.0 };
        let h = title_h + sub_h;
        let r = self.a.cut_top((h + 18.0).max(58.0));
        self.record(r, title, sub, &[]);
        if !self.collecting() && self.dry {
            self.track_card(r);
        }
        if self.dry { return None; }
        let c = self.ui.c;
        self.surface(r);
        let x = r.x + ROW_PAD;
        let y = r.cy() - h / 2.0;
        let text = rect(x, y, w, h);
        self.ui.p.clip(text);
        self.ui.p.text(title, rect(x, y, w, title_h), smooth_compose::TextStyle {
            size, weight: 600, align: smooth_compose::Align::Left, color: c.text, wrap: wrap_title,
        });
        if sub_h > 0.0 {
            self.ui.p.text(sub, rect(x, y + title_h + 3.0, w, sub_h - 3.0), smooth_compose::TextStyle {
                size: 12.5, weight: 400, align: smooth_compose::Align::Left, color: c.dim, wrap: wrap_sub,
            });
        }
        self.ui.p.unclip();
        Some(r)
    }

    // Long choices (e.g. search engines) use the whole row on smaller screens.
    fn choice_area(&mut self, title: &str, sub: &str, wanted: f32, height: f32) -> Option<Rect> {
        let size = if self.narrow() { 14.5 } else { 16.0 };
        let inner = self.a.w - 2.0 * ROW_PAD;
        if wanted + self.ui.p.measure(title, size, 600).max(144.0) + 20.0 <= inner {
            return self.row(title, sub, wanted).map(|q| rect(q.right() - wanted, q.cy() - height / 2.0, wanted, height));
        }
        let sub_h = if sub.is_empty() { 0.0 } else { self.ui.p.height(sub, 12.5, 400, inner).ceil() + 4.0 };
        let r = self.a.cut_top(63.0 + sub_h + height);
        self.record(r, title, sub, &[]);
        if !self.collecting() && self.dry {
            self.track_card(r);
        }
        if self.dry { return None; }
        let c = self.ui.c;
        self.surface(r);
        let mut q = r.inset(ROW_PAD, 10.0);
        self.ui.text(title, q.cut_top(23.0), size, 600, c.text);
        if sub_h > 0.0 { self.ui.para(sub, q.cut_top(sub_h), 12.5, c.dim); }
        Some(q.cut_bottom(height))
    }
    fn toggle(&mut self, title: &str, sub: &str, on: bool, default: bool, f: fn(&mut Config)) {
        self.switch(title, sub, on, default, Act::Set(Rc::new(f)));
    }
    fn switch(&mut self, title: &str, sub: &str, on: bool, default: bool, act: Act) {
        if let Some(r) = self.card(title, sub, 62.0) {
            let rad = self.row_radius();
            let hover = self.row_hover(r);
            let spot = self.ui.toggle(r, ROW_PAD, rad, on, title, act);
            spot.glow_rect = Some(hover);
            mark_switch(&mut self.ui, default);
        }
    }
    fn stuck_toggle(&mut self, title: &str, sub: &str, on: bool) {
        let Some(r) = self.card(title, sub, 62.0) else { return };
        let (w, h) = self.skin().map_or((42.0, 24.0), |s| s.switch_size());
        let t = rect(r.right() - ROW_PAD - w, r.cy() - h / 2.0, w, h);
        let mut c = self.ui.c;
        for color in [&mut c.track, &mut c.accent, &mut c.on_accent, &mut c.dim] {
            *color = color.alpha(color.a * 0.45);
        }
        let dim_skin = self.skin().map(|orig| {
            let mut s = orig.clone();
            s.switch_off = s.switch_off.alpha(s.switch_off.a * 0.45);
            s.switch_on = s.switch_on.alpha(s.switch_on.a * 0.45);
            s.switch_thumb = s.switch_thumb.alpha(0.55);
            s.switch_thumb_on = s.switch_thumb_on.map(|c| c.alpha(0.55));
            s.shadow = false;
            Rc::new(s)
        });
        if let Some(s) = &dim_skin {
            s.switch_base(self.ui.p, t, false);
        } else {
            self.ui.p.fill(t, h / 2.0, c.track);
        }
        let part = Part { skin: dim_skin, key: title.into(), r: t, is: Is::Switch(on) };
        draw_part(self.ui.p, &c, &part);
    }
    // no longer used since 1.3.0
    #[allow(dead_code)]
    fn language(&mut self, title: &str, sub: &str, items: &[Pick]) {
        if self.collecting() || self.st.language_choices {
            self.pick(title, sub, items);
        } else {
            let w = (self.a.w - 2.0 * ROW_PAD) * 0.54;
            if let Some(q) = self.row(title, sub, w) {
                let mut area = rect(q.right() - w, q.cy() - 19.0, w, 38.0);
                let label = items.iter().find(|i| i.1).map_or("", |i| i.0);
                let (fill, rad) = self.skin().map_or((self.ui.c.well, 9.0), |s| (s.field_fill, s.cap(s.field_radius, area.h)));
                self.ui.spot(area, title, rad, Act::LanguageChoices).detail = label.to_string();
                let c = self.ui.c;
                self.ui.p.fill(area, rad, fill);
                self.ui.p.icon(g::DOWN, area.cut_right(42.0), 13.0, c.text);
                area.cut_left(16.0);
                self.ui.text(label, area, 15.0, 500, c.text);
            }
        }
    }
    fn pick(&mut self, title: &str, sub: &str, items: &[Pick]) {
        if self.collecting() { self.record(Rect::default(), title, sub, &items.iter().map(|i| i.0).collect::<Vec<_>>()); return; }
        let w = items.iter().map(|i| self.ui.p.measure(i.0, 12.5, 600)).fold(0.0, f32::max) + 26.0;
        let Some(r) = self.choice_area(title, sub, w * items.len() as f32, 36.0) else { return };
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
        let Some(r) = self.choice_area(title, sub, w * names.len() as f32, 36.0) else { return };
        if let Some(s) = self.skin().filter(|s| s.rows != Rows::Grouped) {
            s.draw_stuck_tabs(self.ui.p, r, names, on);
            return;
        }
        let c = self.ui.c;
        let pale = |c: smooth_core::color::Color| c.alpha(c.a * 0.45);
        let (well_col, plate_col, well_r, plate_r) = if let Some(s) = self.skin() {
            let ch = cell(r, names.len(), on).h;
            (pale(s.tab_well), pale(s.tab_plate), s.cap(s.tab_radius, r.h), s.cap(s.tab_radius, ch))
        } else {
            (pale(c.well), pale(c.raised), 12.0, 9.5)
        };
        self.ui.p.fill(r, well_r, well_col);
        self.ui.p.fill(cell(r, names.len(), on), plate_r, plate_col);
        for (n, name) in names.iter().enumerate() {
            self.ui.center(name, cell(r, names.len(), n), 12.5, if n == on { 600 } else { 400 }, pale(c.dim));
        }
    }
    /// A slider that says how much it is.
    fn slide(&mut self, title: &str, sub: &str, value: f32, says: &str, s: Slide) {
        let span = if self.narrow() { 150.0 } else { 212.0 };
        let Some(q) = self.row(title, sub, span + 66.0) else { return };
        self.ui.slider(rect(q.right() - span - 66.0, q.cy() - 14.0, span, 28.0), value, title, s);
        if let Some(spot) = self.ui.out.spots.last_mut() {
            if matches!(spot.act, Act::Slide(Slide::GameHold)) {
                spot.alt = Act::Set(Rc::new(|c| c.games.hold = Games::DEFAULT_HOLD));
            }
        }
        self.slider_value(says, rect(q.right() - 58.0, q.y, 58.0, q.h));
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
        self.finish_card(None);
        self.flush_card();
        if self.collecting() && self.fold_key == Some("online") {
            if let Some(e) = self.entries.last_mut() { e.entry.include(s); }
        }
        if self.collecting() { return; }
        let w = self.a.w - 2.0 * ROW_PAD;
        let h = self.ui.p.shared().measure(s, 12.5, 400, Some(w)).1;
        let r = self.a.cut_top(h + 12.0);
        if !self.dry {
            let r = rect(r.x + ROW_PAD, r.y + 4.0, w, h);
            if let Some(skin) = self.skin().filter(|s| s.body_halo().is_some()) {
                skin.scene_text(self.ui.p, s, rect(r.x, r.y, r.w, h + 1.0), smooth_compose::TextStyle {
                    size: 12.5, weight: 400, align: smooth_compose::Align::Left, color: self.ui.c.dim, wrap: true,
                });
            } else {
                self.ui.para(s, r, 12.5, self.ui.c.dim);
            }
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
        Island::Pill => tr("Music island"),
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
    let columns = if l.narrow() { 4 } else { 5 };
    const HIGH: f32 = 88.0;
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
    l.group(r);
    let skin = l.skin().cloned();
    let c = l.ui.c;
    let ui = &mut *l.ui;
    let a = r.inset(8.0, 8.0);
    let cell = (a.w + CHIP_GAP) / columns as f32;
    for (n, &tile) in tiles.iter().enumerate() {
        let (glyph, name, sub) = quick_tile_meta(tile);
        let on = ui.st.cfg.bar.has_quick_tile(tile);
        let q = rect(a.x + (n % columns) as f32 * cell, a.y + (n / columns) as f32 * (HIGH + CHIP_GAP), cell - CHIP_GAP, HIGH);
        let tint = c.accent;
        let (back, border) = if let Some(s) = &skin {
            (if on { tint.alpha(if c.dark { 0.16 } else { 0.12 }) } else { s.tab_well }, if on { tint.alpha(0.32) } else { s.line })
        } else {
            (if on { tint.alpha(0.15) } else { c.well }, if on { tint.alpha(0.23) } else { c.line })
        };
        ui.p.fill(q, 13.0, back);
        ui.p.stroke(q, 13.0, 1.0, border);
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
        Island::Pill => g::MUSIC,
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
    let compact = l.narrow();
    let r = l.a.cut_top(if compact { 68.0 } else { 86.0 }).inset(0.0, 4.0);
    l.record(r, tr("Order on the bar"), "", &[]);
    if l.dry {
        return;
    }
    l.group(r);
    let a = r.inset(8.0, 8.0);
    let place = |at: f32| rect(a.x + at * cell, a.y, cell - CHIP_GAP, a.h);
    let short = |i: Island| match i {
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
    // The label travels with the icon. Use the same minimum as draw_sprite's fitting().
    // In the narrow window all of them or none: there most would be missing.
    let fits = |p: &smooth_compose::Painter, i: Island| p.measure(short(i), 9.5, 600) + 5.0 <= cell - CHIP_GAP;
    let named = !compact || list.iter().all(|&i| fits(l.ui.p, i));
    for (n, i) in list.iter().copied().enumerate() {
        let (r, key) = (place(n as f32), chip_key(i));
        let name = if named && fits(l.ui.p, i) { short(i) } else { "" };
        l.ui.out.sprites.push(Sprite { key: key.clone(), r, draw: Drawn::Chip(island_glyph(i), name.into(), false), magnify: false });
        let s = l.ui.spot(r, island_name(i), 12.0, Act::None);
        s.tip = Some(island_name(i).into());
        // It answers the pointer itself, by rising and giving way.
        (s.glow, s.pic, s.drag) = (None, Some(key.clone()), Some(key));
    }
}

/// Fixed card order, independent of visibility or drag order.
const CARDS: [Island; 18] = [
    Island::Apps, Island::Status, Island::Pill, Island::Language, Island::Sound, Island::Discord,
    Island::Memory, Island::Cpu, Island::Gpu, Island::Disk, Island::Network, Island::Ai,
    Island::Github, Island::ScreenTime, Island::Wallpaper, Island::Desktop, Island::Folder, Island::Notes,
];

fn card_name(i: Island) -> &'static str {
    match i {
        Island::Apps => tr("Start and apps"),
        Island::Pill | Island::Language | Island::Desktop => chip_name(i),
        _ => island_name(i),
    }
}

fn island_description(i: Island) -> &'static str {
    match i {
        Island::Status => tr("Time, network, sound and battery"),
        Island::Pill => tr("The song, plus notifications, volume and timers"),
        Island::Discord => tr("Call time, microphone and sound"),
        Island::Memory => tr("How much memory is used"),
        Island::Gpu => tr("Load and temperature"),
        Island::Disk => tr("Free space or activity"),
        Island::Folder => tr("A folder one click away"),
        Island::Ai => tr("What is left of Claude and Codex"),
        Island::Github => tr("Your activity over the last days"),
        Island::Notes => tr("Recent notes at hand"),
        _ => "",
    }
}

fn card_page(i: Island) -> Option<Page> {
    if i == Island::Apps { return Some(Page::Icons); }
    Page::ALL.contains(&Page::Island(i)).then_some(Page::Island(i))
}

fn island_on(bar: &Bar, i: Island) -> bool {
    bar.shows(i) || (i == Island::Discord && bar.discord == DiscordPlace::Preview)
}

fn toggle_island(i: Island, on: bool) -> Act {
    Act::Set(Rc::new(move |c| {
        if i == Island::Discord { c.bar.discord = DiscordPlace::Island; }
        c.bar.show(i, !on);
    }))
}

fn switches(l: &mut List, out: &[Island]) {
    let columns = if l.narrow() { 4 } else { 6 };
    const HIGH: f32 = 98.0;
    const GAP: f32 = 7.0;
    let all = CARDS;
    let lines = all.len().div_ceil(columns) as f32;
    let r = l.a.cut_top(lines * (HIGH + GAP) - GAP + 16.0 + 6.0).inset(0.0, 3.0);
    for (i, &island) in all.iter().enumerate() {
        let width = (r.w - 16.0 + GAP) / columns as f32;
        let q = rect(r.x + 8.0 + (i % columns) as f32 * width, r.y + 8.0 + (i / columns) as f32 * (HIGH + GAP), width - GAP, HIGH);
        let title = if island == Island::Apps { card_name(island) } else { island_name(island) };
        l.record(q, title, "", &[card_name(island)]);
    }
    if l.dry {
        return;
    }
    l.group(r);
    let skin = l.skin().cloned();
    let c = l.ui.c;
    let ui = &mut *l.ui;
    let a = r.inset(8.0, 8.0);
    let cell = (a.w + GAP) / columns as f32;
    for (n, i) in all.into_iter().enumerate() {
        let on = island_on(&ui.st.cfg.bar, i);
        let q = rect(a.x + (n % columns) as f32 * cell, a.y + (n / columns) as f32 * (HIGH + GAP), cell - GAP, HIGH);
        let name = card_name(i);
        let tint = c.accent;
        let (back, border) = if let Some(s) = &skin {
            (if on { tint.alpha(if c.dark { 0.16 } else { 0.12 }) } else { s.tab_well }, if on { tint.alpha(0.32) } else { s.line })
        } else {
            (if on { tint.alpha(0.15) } else { c.well }, if on { tint.alpha(0.23) } else { c.line })
        };
        ui.p.fill(q, 14.0, back);
        ui.p.stroke(q, 14.0, 1.0, border);
        let ink = if on { c.text } else { c.faint };
        // Three lines where there are two otherwise, so that nothing moves when it comes and goes.
        let tight = on && out.contains(&i);
        let up = if tight { 4.0 } else { 0.0 };
        ui.p.icon(island_glyph(i), rect(q.x, q.y + 9.0 - up, q.w, 20.0), 18.0, if on { tint } else { c.faint });
        if tight {
            let says = tr("No room");
            ui.center(says, rect(q.x + 3.0, q.y + 43.0, q.w - 6.0, 14.0), fitting(ui.p, says, 10.5, 600, q.w - 6.0), 600, c.warn);
        }
        let label = rect(q.x + 3.0, q.y + 33.0 - 1.5 * up, q.w - 6.0, 18.0);
        if !tight && ui.p.measure(name, 12.0, 600) > label.w {
            ui.p.text(name, rect(label.x, q.y + 29.0, label.w, 36.0), smooth_compose::TextStyle {
                size: 12.0, weight: 600, align: smooth_compose::Align::Center, color: ink, wrap: true,
            });
        } else {
            ui.center(name, label, fitting(ui.p, name, 12.0, 600, label.w), 600, ink);
        }
        let page = card_page(i);
        if let Some(target) = page {
            let gear = rect(q.right() - 27.0, q.y + 7.0, 20.0, 20.0);
            ui.p.icon(g::SETTINGS, gear, 13.0, c.dim);
            let spot = ui.spot(q, name, 14.0, Act::Open(What::Settings(target)));
            spot.detail = tr("Set up").into();
            if i == Island::Discord { spot.tip = Some(tr("Appears only during a call").into()); }
        } else {
            let spot = ui.spot(q, name, 14.0, toggle_island(i, on));
            spot.detail = if on { tr("Hide from the bar") } else { tr("Show on the bar") }.into();
        }
        let knob = rect(q.cx() - 21.0, q.bottom() - 32.0, 42.0, 23.0);
        if i == Island::Apps {
            ui.center(tr("Always"), rect(q.x, knob.y, q.w, knob.h), 12.0, 600, c.dim);
            continue;
        }
        ui.knob(knob, on, name);
        // Reading order is card, then switch. Hit testing runs in reverse.
        let spot = ui.spot(knob, name, knob.h * 0.5, toggle_island(i, on));
        spot.role = Role::Toggle(on);
        spot.detail = tr("Show on the bar").into();
        mark_switch(ui, island_on(&defaults().bar, i));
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
    let st = ui.st;
    let pal = st.palette_of(&Look { design: d, ..look.clone() });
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

/// Miniature window drawn purely from `Skin` data for the settings-window look picker.
fn skin_sample(ui: &Ui, r: Rect, kind: SettingsSkin) {
    if !ui.p.sees(r) { return; }
    let st = ui.st;
    let look = st.look_on(ui.ctx.monitor);
    let dark = st.dark_for(&look);
    let s = st.settings_skin(&look, kind, look.shadow);

    let rad = s.cap(10.0, r.h);
    let wall0 = st.wall[0].mix(if dark { rgb(0x1b2432) } else { rgb(0xbfd4ea) }, 0.35);
    let wall1 = st.wall[1].mix(if dark { rgb(0x2a3b4e) } else { rgb(0xdde8f5) }, 0.35);
    ui.p.fill_gradient(r, rad, &[(0.0, wall0), (1.0, wall1)], true);

    let mut win = r.inset(7.0, 6.0);
    let side_w = (win.w * 0.30).round();
    let side = win.cut_left(side_w);
    win.cut_left(3.0);
    let pane_r = s.cap(if s.rows == Rows::Grouped { 8.0 } else { s.window_radius / 2.5 }, side.h);

    // Sidebar pane
    let scene = st.settings_view.previews.draw(ui.p, &s, side, win, pane_r);
    if !scene { ui.p.fill(side, pane_r, s.sidebar.tint.0); }
    ui.p.stroke(side, pane_r, 0.75, s.sidebar.rim);
    let mut s_in = side.inset(4.0, 5.0);
    let _ = s_in.cut_top(4.0);
    let nav_h = ((s_in.h - 4.0) / 3.0).clamp(8.0, 12.0);
    for idx in 0..3 {
        let nr = s_in.cut_top(nav_h);
        if idx == 0 {
            let nr_rad = s.cap(4.0, nr.h);
            s.draw_nav_plate(ui.p, nr, nr_rad);
        }
        s.sample_icon(ui.p, nr, idx);
        let bar = rect(nr.x + 9.0, nr.cy() - 1.5, (nr.w - 12.0).max(4.0), 3.0);
        ui.p.fill(bar, 1.5, if idx == 0 { s.nav_selected } else { s.sidebar.dim });
        s_in.cut_top(2.0);
    }

    // Main pane
    if !scene { ui.p.fill(win, pane_r, s.window.tint.0); }
    ui.p.stroke(win, pane_r, 0.75, s.window.rim);
    s.sample_header(ui.p, win, &st.settings_view.titles);
    let mut m_in = win.inset(5.0, 5.0);
    m_in.cut_top(if scene || s.dotted_title || s.rows != Rows::Grouped { 12.0 } else { 5.0 });
    if scene { m_in.cut_bottom(6.0); }
    let card = m_in;
    let c_rad = s.cap(5.0, card.h);
    if s.rows != Rows::Tiles { ui.p.fill(card, c_rad, s.card_fill); }
    if let Some(stroke) = s.card_stroke {
        ui.p.stroke(card, c_rad, 0.75, stroke);
    }

    // Two rows inside the mini card: switch row + divider + slider row
    let mut c_in = card.inset(5.0, 4.0);
    let row_h = ((c_in.h - 2.0) * 0.5).max(8.0);
    let r1 = c_in.cut_top(row_h);
    let div_y = c_in.y + 0.5;
    c_in.cut_top(2.0);
    let r2 = c_in.cut_top(row_h);
    if s.rows == Rows::Tiles {
        for row in [r1, r2] {
            s.row_tile(ui.p, rect(card.x, row.y, card.w, row.h + 2.0));
        }
    }
    ui.p.fill(rect(r1.x, r1.cy() - 1.5, (r1.w * 0.44).max(8.0), 3.0), 1.5, s.window.text.alpha(0.78));
    let sw = rect(r1.right() - 16.0, r1.cy() - 4.0, 16.0, 8.0);
    s.sample_switch(ui.p, sw);

    if s.rows != Rows::Tiles {
        ui.p.fill(rect(card.x + 4.0, div_y, card.w - 8.0, 0.75), 0.0, s.line);
    }
    ui.p.fill(rect(r2.x, r2.cy() - 1.5, (r2.w * 0.34).max(8.0), 3.0), 1.5, s.window.text.alpha(0.78));
    let sl = rect(r2.right() - 26.0, r2.cy() - 1.2, 26.0, 2.4);
    s.sample_slider(ui.p, sl);
}

fn skins(l: &mut List) {
    let cols = if l.narrow() { 2 } else { 3 };
    let img_h = if l.narrow() { 68.0 } else { 76.0 };
    const LABEL_H: f32 = 24.0;
    const GAP: f32 = 12.0;
    let rows_n = SettingsSkin::ALL.len().div_ceil(cols);
    let cell_h = img_h + LABEL_H;
    let total_h = 24.0 + rows_n as f32 * cell_h + (rows_n - 1) as f32 * GAP;
    let r = l.a.cut_top(total_h + 6.0).inset(0.0, 3.0);
    if l.collecting() {
        let options: Vec<_> = SettingsSkin::ALL.iter().map(|s| tr(s.label())).collect();
        l.record(r, tr("Settings window look"), "", &options);
        return;
    }
    l.record(r, tr("Settings window look"), "", &[]);
    if l.dry {
        return;
    }
    let (c, now) = (l.ui.c, l.st.cfg.look.settings_skin);
    l.group(r);
    let grid = r.inset(ROW_PAD, 12.0);
    for (row_idx, chunk) in SettingsSkin::ALL.chunks(cols).enumerate() {
        let row = rect(grid.x, grid.y + row_idx as f32 * (cell_h + GAP), grid.w, cell_h);
        let cols_r = row.columns(cols, GAP);
        for (i, &kind) in chunk.iter().enumerate() {
            let b = cols_r[i];
            let chosen = kind == now;
            let pic = rect(b.x, b.y, b.w, img_h);
            skin_sample(&l.ui, pic, kind);
            if chosen {
                l.ui.p.stroke(pic.inset(-1.5, -1.5), 11.5, 2.0, c.accent);
            }
            let name = tr(kind.label());
            let lbl = rect(b.x, b.y + img_h + 4.0, b.w, LABEL_H - 4.0);
            let w = if chosen { 650 } else { 500 };
            l.ui.center(name, lbl, fitting(l.ui.p, name, 12.5, w, lbl.w), w, if chosen { c.text } else { c.dim });
            let spot = l.ui.spot(b, name, 10.0, Act::Set(Rc::new(move |cfg| cfg.look.settings_skin = kind)));
            spot.role = Role::Radio(chosen);
        }
    }
}

fn designs(l: &mut List) {
    const LINE: f32 = 34.0;
    const IMAGE: f32 = 78.0;
    let coloured = l.st.cfg.look.colour_glass;
    let describe = |d| match d {
        Design::Chameleon if coloured => tr("The glass shifts between the accent and a nearby shade"),
        _ => design(d).1,
    };
    let r = l.a.cut_top(156.0 + IMAGE * 2.0).inset(0.0, 3.0);
    for (n, group) in Design::ALL.chunks(4).enumerate() {
        let y = r.y + 54.0 + n as f32 * (IMAGE + LINE + 10.0);
        let row = rect(r.x, y, r.w, IMAGE + LINE).inset(ROW_PAD, 0.0);
        for (i, &d) in group.iter().enumerate() {
            l.record(cell(row, group.len(), i), design(d).0, describe(d), &[]);
        }
    }
    if l.dry {
        return;
    }
    let (c, now) = (l.ui.c, l.st.cfg.look.design);
    l.group(r);
    let q = r.inset(ROW_PAD, 0.0);
    l.ui.text(design(now).0, rect(q.x, q.y + 9.0, q.w, 21.0), 15.0, 600, c.text);
    l.ui.text(describe(now), rect(q.x, q.y + 30.0, q.w, 18.0), 12.5, 400, c.dim);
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
            s.detail = describe(d).into();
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
        let mut row = rect(r.x + ROW_PAD, r.y + 11.0, r.w - ROW_PAD * 2.0, 38.0);
        let title = tr("Save current theme");
        let save = row.cut_right(l.ui.p.measure(title, 13.0, 600) + 32.0);
        row.cut_right(10.0);
        l.ui.field(row, Field::ThemeName, tr("Theme name"), None, 13.0);
        let ready = !name.is_empty() && message.is_empty();
        l.ui.button(save.center(save.w, 34.0), None, title, if ready { Kind::Primary } else { Kind::Normal }, Act::SaveTheme);
        if !message.is_empty() {
            let r = rect(row.x + 5.0, row.bottom() + 3.0, row.w, 20.0);
            let style = Ui::style(12.0, 500, c.text, smooth_compose::Align::Left);
            crate::skin::halo_text(l.ui.p, message, r, style, l.skin().and_then(|s| s.body_halo()));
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

fn muted_label() -> &'static str {
    // The global "Muted" refers to audio.
    if smooth_core::i18n::russian() { tr("Muted notifications") } else { tr("Muted") }
}

fn rows(l: &mut List, p: Page) {
    let st = l.st;
    let cfg = &st.cfg;
    match p {
        Page::General => {
            l.pick(tr("Language"), tr("Automatic uses the Windows language."), picks!(cfg.general.language, general.language; tr("Automatic") => Lang::Auto, "English" => Lang::En, "Русский" => Lang::Ru));
            l.field(tr("What to call you"), tr("Used in your greeting on the home panel."), Field::Name, st.user.split(' ').next().unwrap_or(""));
            l.switch(tr("Start with Windows"), tr("Open the bar when you sign in."), st.autostart, false, Act::Autostart(!st.autostart));
            l.toggle(tr("Replace the taskbar"), tr("Hide the Windows taskbar while Smooth Plus is running."), cfg.general.replace_taskbar, defaults().general.replace_taskbar, |c| c.general.replace_taskbar ^= true);
            l.note(tr("Changes appear immediately. When you close the settings, the bar asks whether to keep them."));
        }
        Page::Games => {
            l.toggle(tr("Step aside for games"), tr("In full-screen games, hide the bar and let Windows handle shortcuts."), cfg.games.step_aside, defaults().games.step_aside, |c| c.games.step_aside ^= true);
            l.pick(
                tr("In full-screen games"),
                tr("Hold the pointer at the bar's edge to bring it out without disturbing the game."),
                picks!(cfg.games.fullscreen, games.fullscreen; tr("Stay hidden") => FullscreenBar::AsNow, tr("Hold the pointer at the edge") => FullscreenBar::HoldEdge),
            );
            l.boundary(1);
            if let Some((value, label)) = hold_slider(&cfg.games) {
                l.child(|l| l.slide(tr("How long to hold"), "", value, &label, Slide::GameHold));
            }
            l.boundary(2);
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
        }
        Page::Bar => {
            l.pick(tr("Place on the screen"), "", picks!(cfg.bar.edge, bar.edge;
                tr("Bottom") => Edge::Bottom, tr("Top") => Edge::Top, tr("Left") => Edge::Left, tr("Right") => Edge::Right));
            l.toggle(
                tr("Open windows apart from the bar"),
                tr("Windows appear next to the bar. When off, they slide out of the islands and can push the neighbours aside"),
                cfg.bar.floating_panels, defaults().bar.floating_panels, |c| c.bar.floating_panels ^= true,
            );
            let (from, to) = Bar::SCALE;
            l.slide(tr("Size of the bar"), tr("Windows have their own size: Appearance → Colors and shape"), (cfg.bar.scale - from) / (to - from), &hundredths(cfg.bar.scale), Slide::Scale);
            let (from, to) = Bar::GAP;
            l.slide(tr("Space between the islands"), "", (cfg.bar.gap - from) / (to - from), &format!("{} px", cfg.bar.gap as u32), Slide::Gap);
            l.section(tr("Window behavior"));
            l.pick(
                tr("Automatically hide the bar"),
                tr("Touch the edge of the screen to bring it back"),
                picks!(cfg.bar.hide, bar.hide; tr("Never") => Hide::Never, tr("When a window is near") => Hide::Covered, tr("Always") => Hide::Always),
            );
            l.boundary(1);
            match cfg.bar.hide {
                Hide::Never => l.child(|l| l.toggle(tr("Keep windows clear of the bar"), tr("Maximized windows stop at the edge of the bar."), cfg.bar.reserve_space, defaults().bar.reserve_space, |c| c.bar.reserve_space ^= true)),
                Hide::Covered => l.note(tr("The bar hides when a window reaches it. Notifications, codes and volume can still appear.")),
                Hide::Always => l.note(tr("Notifications, codes and volume can still appear.")),
            }
            if cfg.bar.hide != Hide::Never && cfg.general.replace_taskbar && st.taskbar_gap {
                l.button(
                    tr("The hidden Windows taskbar still holds an empty strip."),
                    tr("In the Windows settings, open Taskbar behaviors and set its position to Bottom."),
                    tr("Open Windows settings"),
                    Act::Url("ms-settings:taskbar".into()),
                );
            }
            l.boundary(2);
        }
        Page::Monitors => {
            l.section(tr("Multiple displays"));
            l.toggle(tr("Show the bar on all monitors"), "", cfg.bar.all_screens, defaults().bar.all_screens, |c| c.bar.all_screens ^= true);
            l.boundary(1);
            if cfg.bar.all_screens {
                l.child(|l| {
                    l.pick(
                        tr("Which apps to show"),
                        tr("Choose which windows appear on each monitor."),
                        picks!(cfg.bar.apps_on, bar.apps_on; tr("All") => AppsOn::Everywhere, tr("All on main") => AppsOn::MainAndOwn, tr("Only its own") => AppsOn::Own),
                    );
                });
            }
            l.boundary(2);
            each_screen(l);
        }
        Page::Islands => {
            l.section(tr("Order on the bar"));
            l.note(tr("Drag to reorder."));
            order(l);
            l.section(tr("What to show"));
            l.note(tr("Click a card with a gear to open its settings."));
            let out = if l.collecting() { vec![] } else { crate::layout::left_out(l.st, l.ui.p.shared()) };
            switches(l, &out);
            if !out.is_empty() {
                l.note(tr("Not all islands fit on the screen. Lower the size of the bar or the gap between islands, or take another one off."));
            }
            if cfg.bar.shows(Island::Language) && st.languages.len() < 2 {
                l.note(tr("The language appears on the bar when Windows has two keyboard languages or more."));
            }
            l.button(tr("Tray icons"), tr("Which icons are always visible"), tr("Choose"), Act::Open(What::Quick(Quick::Tray)));
            l.fold("more", tr("More"), tr("What sits in the middle of the screen"), |l| {
                // Only what is there can be in the middle.
                let middle = [(tr("Whole bar"), Centre::Row, None), (tr("Apps"), Centre::Apps, None), (tr("Music"), Centre::Pill, Some(Island::Pill)), (tr("Clock"), Centre::Status, Some(Island::Status))];
                let middle: Vec<Pick> = middle
                    .into_iter()
                    .filter(|m| m.2.is_none_or(|i| cfg.bar.shows(i)))
                    .map(|(name, to, _)| (name, cfg.bar.centred() == to, Rc::new(move |c: &mut Config| c.bar.centre = to) as Change))
                    .collect();
                l.pick(tr("In the middle of the screen"), "", &middle);
            });
        }
        Page::Icons => {
            let (size, range) = (cfg.bar.icon_size, Bar::ICON_SIZE_MAX - Bar::ICON_SIZE_MIN);
            l.slide(tr("App icon size"), "", (size - Bar::ICON_SIZE_MIN) / range, &format!("{} px", size as u32), Slide::IconSize);
            l.toggle(tr("One style for all icons"), tr("Every icon on the bar gets the same rounded shape"), cfg.bar.one_shape, defaults().bar.one_shape, |c| c.bar.one_shape ^= true);
            l.toggle(tr("Message counts on icons"), tr("A red circle with a number like in Discord, or a small dot"), cfg.bar.counts, defaults().bar.counts, |c| c.bar.counts ^= true);
            l.toggle(tr("Copy and download progress on icons"), tr("A thin bar at the bottom of the icon"), cfg.bar.marks, defaults().bar.marks, |c| c.bar.marks ^= true);
            l.toggle(tr("Show names while pointing"), "", cfg.bar.labels, defaults().bar.labels, |c| c.bar.labels ^= true);
            l.toggle(tr("Show the whole window when pointing at its picture"), "", cfg.bar.peek, defaults().bar.peek, |c| c.bar.peek ^= true);
            if !cfg.bar.hidden_apps.is_empty() { l.section(tr("Hidden apps")); }
            for id in &cfg.bar.hidden_apps {
                let k = id.clone();
                l.button(&st.app_name(id), tr("Hidden from the bar"), tr("Show again"), Act::Set(Rc::new(move |c| c.bar.hidden_apps.retain(|x| *x != k))));
            }
            l.fold("more", tr("More"), tr("Icons in lists and Start, middle mouse button"), |l| {
                l.toggle(tr("Match icon shapes in lists"), tr("In the lists of sound, memory and processor"), cfg.bar.one_shape_lists, defaults().bar.one_shape_lists, |c| c.bar.one_shape_lists ^= true);
                l.toggle(tr("Match icon shapes in Start"), tr("In pinned apps, folders, all apps and search"), cfg.bar.one_shape_start, defaults().bar.one_shape_start, |c| c.bar.one_shape_start ^= true);
                l.toggle(tr("Middle-click to close an app"), tr("Closes all its windows instead of opening a new one"), cfg.bar.middle_click_closes, defaults().bar.middle_click_closes, |c| c.bar.middle_click_closes ^= true);
            });
        }
        Page::Island(i) => {
            let on = island_on(&cfg.bar, i);
            l.switch(tr("Show on the bar"), "", on, island_on(&defaults().bar, i), toggle_island(i, on));
            match i {
                Island::Status => {
                    l.toggle(tr("Show downloads"), tr("A ring while something downloads"), cfg.bar.show_downloads, defaults().bar.show_downloads, |c| c.bar.show_downloads ^= true);
                    l.link(tr("Time format and second clock"), Page::Clocks);
                    if !cfg.bar.shows(Island::Status) && cfg.general.win_key {
                        l.note(tr("Without the clock, quick settings still open with Win + A."));
                    }
                }
                Island::Pill => {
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
                    l.toggle(tr("Scroll long song titles"), "", cfg.look.marquee, defaults().look.marquee, |c| c.look.marquee ^= true);
                    l.toggle(tr("Colour from the album cover"), tr("For the bars that move with the music"), cfg.look.album_colour, defaults().look.album_colour, |c| c.look.album_colour ^= true);
                    if !cfg.bar.shows(Island::Pill) {
                        l.note(tr("Even with music hidden, the bar can still show notifications, codes, volume and timers."));
                    }
                }
                Island::Discord => {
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
                }
                Island::Memory => {
                    l.pick(
                        tr("Memory per app"),
                        tr("Show RAM usage or all memory allocated to each app."),
                        picks!(cfg.bar.memory, bar.memory; tr("Main memory") => MemoryShows::Ram, tr("All of it") => MemoryShows::All),
                    );
                }
                Island::Gpu => {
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
                Island::Disk => {
                    l.pick(tr("Disk information"), "", picks!(cfg.bar.disk, bar.disk; tr("Free space") => DiskShows::Free, tr("Activity") => DiskShows::Activity));
                }
                Island::Folder => {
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
                Island::Ai => {
                    l.pick(
                        tr("Limit display"),
                        tr("A click always shows everything"),
                        picks!(cfg.ai.detail, ai.detail; tr("Only rings") => Detail::Rings, tr("Numbers") => Detail::Numbers, tr("Names too") => Detail::Names),
                    );
                    l.pick(tr("Numbers and rings show"), "", picks!(cfg.ai.count, ai.count; tr("What is left") => Count::Left, tr("What is used") => Count::Used));
                    l.pick(tr("Time period"), "", picks!(cfg.ai.number, ai.number; tr("The most used") => Number::Fullest, tr("Session") => Number::Session, tr("Week") => Number::Week));
                    l.link(tr("Accounts and warnings"), Page::Ai);
                }
                Island::Github => {
                    l.link(tr("GitHub user name"), Page::Feeds);
                }
                Island::Notes => {
                    l.link(tr("Text size and notebook"), Page::Notes);
                }
                _ => unreachable!("only configurable islands have pages"),
            }
        }
        Page::QuickTiles => {
            l.section(tr("Order in quick settings"));
            l.note(tr("Drag to reorder."));
            quick_order(l);
            l.section(tr("Buttons"));
            quick_switches(l, QuickTile::DEFAULT);
            l.section(tr("More buttons"));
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
            if cfg.look.design.dark(false) {
                l.stuck(tr("Theme"), tr("This design is always dark"), &[tr("Dark"), tr("Light"), tr("Like Windows")], 0);
            } else {
                l.pick(tr("Theme"), "", picks!(cfg.look.theme, look.theme; tr("Dark") => Theme::Dark, tr("Light") => Theme::Light, tr("Like Windows") => Theme::Auto));
            }
            l.section(tr("Settings window look"));
            skins(l);
            l.section(tr("Choose a design"));
            designs(l);
            l.section(tr("My themes"));
            my_themes(l);
        }
        Page::Colors => {
            accent(l);
            l.boundary(5);
            if !l.collecting() && !cfg.look.accent_locked() {
                if let Some(hsv) = st.settings_view.own_colour {
                    // The editor shares the search destination and row number of Accent.
                    l.link_row = true;
                    l.child(|l| colour_editor(l, hsv));
                    l.link_row = false;
                }
            }
            l.boundary(6);
            l.toggle(
                tr("Tint themes with the selected colour"),
                tr("The colour tints the glass of the bar and windows in every design"),
                cfg.look.colour_glass, defaults().look.colour_glass, |c| c.look.colour_glass ^= true,
            );
            l.pick(
                tr("Background"),
                tr("Blurring open windows uses more resources than blurring the wallpaper."),
                picks!(cfg.look.glass, look.glass; tr("Live") => Glass::Live, tr("Wallpaper") => Glass::Wallpaper, tr("Solid") => Glass::Solid),
            );
            l.pick(tr("Window and text size"), "", picks!(cfg.general.size, general.size; tr("Small") => Size::Small, tr("Normal") => Size::Normal, tr("Large") => Size::Large, tr("Larger") => Size::Larger));
            l.slide(tr("Roundness"), tr("Of the corners of the bar and of all windows"), cfg.look.round, &hundredths(cfg.look.round), Slide::Round);
            l.toggle(tr("Shadow"), tr("Under the islands and panels"), cfg.look.shadow, defaults().look.shadow, |c| c.look.shadow ^= true);
            l.boundary(1);
            if cfg.look.shadow {
                l.child(|l| l.plain_slider(tr("Softness of the shadow"), tr("From hard and dark to soft and light"), cfg.look.shadow_soft, Slide::Shadow));
            }
            l.boundary(2);
            l.fold("more", tr("More"), tr("Tint of the glass, own font"), |l| {
                l.plain_slider(tr("Tint"), tr("How strongly the glass is coloured"), (cfg.look.tint - 0.3) / 0.65, Slide::Tint);
                l.field(tr("Typeface"), tr("Name of an installed font; empty for the system one"), Field::Font, "Segoe UI");
            });
        }
        Page::Motion => {
            if !st.look.animations {
                l.note(tr("Animation effects are switched off in Windows, so everything appears at once here too."));
            }
            // The ready ones are places on the sliders below them. The nearest is lit: one that is lit only exactly
            // there would flash as the slider passes it.
            let (bounce, pace) = (cfg.look.bounce(), cfg.look.pace());
            let style = [(tr("Springy"), MotionStyle::Springy), (tr("Calm"), MotionStyle::Calm)].map(|(name, to)| -> Pick {
                (name, to == MotionStyle::near(bounce), Rc::new(move |c: &mut Config| (c.look.style, c.look.bounce) = (to, None)))
            });
            l.pick(tr("Animation style"), "", &style);
            let speed = [(tr("Slow"), MotionSpeed::Relaxed), (tr("Regular"), MotionSpeed::Normal), (tr("Fast"), MotionSpeed::Snappy)].map(|(name, to)| -> Pick {
                (name, to == MotionSpeed::near(pace), Rc::new(move |c: &mut Config| (c.look.speed, c.look.pace) = (to, None)))
            });
            l.pick(tr("Speed preset"), "", &speed);
            l.pick(
                tr("When an icon is clicked"),
                tr("And while a program is starting"),
                picks!(cfg.bar.press, bar.press; tr("No animation") => Press::Still, tr("It hops") => Press::Hop, tr("It grows") => Press::Grow),
            );
            l.toggle(tr("Enlarge icons on hover"), "", cfg.bar.magnify, defaults().bar.magnify, |c| c.bar.magnify ^= true);
            l.fold("more", tr("More"), tr("Exact bounce and speed"), |l| {
                let (from, to) = Look::BOUNCE;
                l.slide(tr("Bounce"), tr("Lower values make the movement calmer."), (bounce - from) / (to - from), &hundredths(bounce), Slide::Bounce);
                let (from, to) = Look::PACE;
                l.slide(tr("Animation speed"), tr("100% is the regular speed."), (pace / from).ln() / (to / from).ln(), &hundredths(pace), Slide::Pace);
            });
        }
        Page::Home => {
            l.section(tr("Show on the home panel"));
            l.toggle(tr("Music"), "", cfg.home.media, defaults().home.media, |c| c.home.media ^= true);
            l.toggle(tr("Timer and focus"), tr("Timer, stopwatch and alarms"), cfg.home.timer, defaults().home.timer, |c| c.home.timer ^= true);
            l.toggle(tr("Stash"), tr("Show the clipboard tab here."), cfg.home.stash, defaults().home.stash, |c| c.home.stash ^= true);
            l.toggle(tr("To do"), "", cfg.home.todo, defaults().home.todo, |c| c.home.todo ^= true);
            l.toggle(tr("Notifications"), "", cfg.home.notifications, defaults().home.notifications, |c| c.home.notifications ^= true);
            l.toggle(tr("Calendar"), "", cfg.home.calendar, defaults().home.calendar, |c| c.home.calendar ^= true);
        }
        Page::Timers => {
            l.section(tr("Calendar"));
            l.pick(tr("Event reminders"), tr("Minutes before the event. All-day events at 9:00."), picks!(cfg.home.event_reminder, home.event_reminder;
                tr("None") => -1, tr("At start") => 0, "5" => 5, "10" => 10, "15" => 15, "30" => 30, tr("1 hr") => 60));
            l.toggle(tr("Week starts on Monday"), "", cfg.general.week_starts_monday, defaults().general.week_starts_monday, |c| c.general.week_starts_monday ^= true);
            l.link(tr("Calendars from the internet"), Page::Feeds);
            l.section(tr("Timers"));
            l.pick(tr("Focus length in minutes"), "", picks!(cfg.home.focus_minutes, home.focus_minutes; "15" => 15, "25" => 25, "45" => 45, "60" => 60, "90" => 90));
            l.pick(tr("Snooze an alarm for"), "", picks!(cfg.home.alarm_snooze, home.alarm_snooze; tr("5 min") => 5, tr("10 min") => 10, tr("15 min") => 15));
            l.note(tr("Alarms only ring while the PC is awake and the bar is running. They will not ring if the computer is turned off or asleep."));
        }
        Page::Notes => {
            l.pick(tr("Text size"), "", picks!(cfg.home.note_size, home.note_size; "S" => 14, "M" => 16, "L" => 19));
            let books = &st.notebook.books;
            let name = books.iter().find(|b| b.id == cfg.home.note_book).or(books.first());
            l.button(tr("Notebook for new notes"), name.map_or("", |b| &b.name), tr("Choose…"), Act::Open(What::Menu(Menu::DefaultBook(0))));
            l.button(tr("Notes"), tr("Stored only on this PC"), tr("Open notes"), Act::Open(What::Notes));
        }
        Page::Clocks => {
            l.pick(tr("Time format"), "", picks!(cfg.general.clock, general.clock; tr("Automatic") => Clock::Auto, tr("24 h") => Clock::H24, tr("12 h") => Clock::H12));
            l.toggle(tr("Second clock"), tr("Show the local time of another city next to yours."),
                cfg.general.clocks == Clocks::Two, defaults().general.clocks == Clocks::Two, |c| {
                    c.general.clocks = if c.general.clocks == Clocks::Two { Clocks::One } else { Clocks::Two };
                });
            l.boundary(1);
            if cfg.general.clocks == Clocks::Two {
                l.child(|l| {
                    match &cfg.general.elsewhere {
                        Some(t) => l.button(&format!("{}: {}", tr("City"), t.name), if t.region == t.name { "" } else { &t.region }, tr("Another place"), Act::Set(Rc::new(|c| c.general.elsewhere = None))),
                        None => {
                            l.field(tr("City"), tr("The place is searched for at Open-Meteo"), Field::Elsewhere, tr("Country or town"));
                            for t in st.places.iter().flatten().take(6) {
                                l.button(&t.name, if t.region == t.name { "" } else { &t.region }, tr("Choose"), Act::Elsewhere(t.clone()));
                            }
                            if st.places.as_ref().is_some_and(|v| v.is_empty()) {
                                l.note(tr("Nothing was found. If the country has several time zones, type a town."));
                            }
                        }
                    }
                });
            }
            l.boundary(2);
        }
        Page::Search => {
            l.section(tr("Start"));
            l.toggle(tr("Show all apps"), tr("The full list under the pinned apps. When off, any app can still be found by search."), cfg.search.all_apps, defaults().search.all_apps, |c| c.search.all_apps ^= true);
            l.toggle(tr("Show recently added apps"), tr("Apps installed in the last 7 days"), cfg.search.added, defaults().search.added, |c| c.search.added ^= true);
            l.toggle(tr("Show recent files"), "", cfg.search.recent, defaults().search.recent, |c| c.search.recent ^= true);
            l.section(tr("Search"));
            l.pick(
                tr("Web search"),
                "",
                picks!(cfg.search.engine, search.engine; "Google" => Engine::Google, "DuckDuckGo" => Engine::DuckDuckGo, "Bing" => Engine::Bing, "Brave" => Engine::Brave),
            );
            l.toggle(tr("Find files"), tr("Uses the index Windows already keeps"), cfg.search.files, defaults().search.files, |c| c.search.files ^= true);
            l.toggle(
                tr("Remember search choices"),
                tr("Rank previous choices higher and show recent searches, including web searches, in Start. History stays on this PC."),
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
            l.note(tr("Try 12 + 8, timer 10 or a search starting with yt, gh, wiki or maps."));
            let shown = StartMenuItem::ALL.into_iter().filter(|&item| cfg.search.shows_start_menu(item)).count();
            l.fold("start", tr("Start right-click menu"), &tr("{} of 17 shown").replace("{}", &shown.to_string()), |l| {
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
            });
        }
        Page::Alerts => {
            if st.notes_denied {
                l.button(tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"), tr("Open settings"), Act::Url("ms-settings:privacy-notifications".into()));
            }
            l.toggle(tr("Do not disturb"), tr("New ones wait quietly in the home panel"), cfg.alerts.do_not_disturb, defaults().alerts.do_not_disturb, |c| c.alerts.do_not_disturb ^= true);
            l.toggle(tr("Show on the music island"), "", cfg.alerts.in_pill, defaults().alerts.in_pill, |c| c.alerts.in_pill ^= true);
            l.toggle(tr("Show a screenshot preview"), tr("Drag a new screenshot from the music island to another app."), cfg.alerts.shots, defaults().alerts.shots, |c| c.alerts.shots ^= true);
            l.pick(tr("Time on screen"), "", picks!(cfg.alerts.seconds, alerts.seconds; tr("4 s") => 4, tr("6 s") => 6, tr("10 s") => 10, tr("20 s") => 20));
            l.toggle(tr("Reply from the island"), "", cfg.alerts.reply, defaults().alerts.reply, |c| c.alerts.reply ^= true);
            l.toggle(tr("Offer login codes"), tr("A code from a message is one click from the clipboard"), cfg.alerts.codes, defaults().alerts.codes, |c| c.alerts.codes ^= true);
            l.toggle(tr("Dot for new notifications"), "", cfg.alerts.dot, defaults().alerts.dot, |c| c.alerts.dot ^= true);
            if !cfg.alerts.muted.is_empty() { l.section(muted_label()); }
            for id in &cfg.alerts.muted {
                let k = id.clone();
                l.button(&st.app_name(id), muted_label(), tr("Unmute"), Act::Set(Rc::new(move |c| c.alerts.muted.retain(|x| *x != k))));
            }
            l.fold("more", tr("More"), tr("Windows' own notifications, T3 Code"), |l| {
                l.button(tr("Windows shows its own banners too"), tr("You can switch them off there"), tr("Open settings"), Act::Url("ms-settings:notifications".into()));
                l.pick(
                    tr("T3 Code agents"),
                    if st.found.t3.is_some() { tr("Click the notification to open the conversation.") } else { tr("T3 Code is not on this computer") },
                    picks!(cfg.alerts.agents, alerts.agents; tr("Off") => Agents::Off, tr("When needed") => Agents::Needed, tr("Also when done") => Agents::All),
                );
            });
        }
        Page::Clipboard => {
            l.section(tr("Clipboard history"));
            l.toggle(
                tr("Own clipboard (Win+V)"),
                tr("When off, Win+V opens the regular Windows clipboard. Passwords from password managers are not saved"),
                cfg.feeds.clipboard,
                defaults().feeds.clipboard,
                |c| c.feeds.clipboard ^= true,
            );
            l.toggle(
                "Win+V",
                if cfg.feeds.clipboard { tr("What you copied, with pictures and a search") } else { tr("Turn on “Own clipboard (Win+V)” above.") },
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
            l.toggle(
                tr("Recognize text in screenshots"),
                if cfg.feeds.clipboard { tr("Search in Win+V. Windows reads screenshots offline on this PC.") } else { tr("Requires “Own clipboard (Win+V)”") },
                cfg.feeds.screenshot_ocr,
                defaults().feeds.screenshot_ocr,
                |c| c.feeds.screenshot_ocr ^= true,
            );
            l.note(tr("Only screenshots in your history are scanned. Switching this off stops scanning and text search."));
        }
        Page::Keys => {
            l.toggle(tr("Windows key"), tr("Start and all Win shortcuts"), cfg.general.win_key, defaults().general.win_key, |c| c.general.win_key ^= true);
            l.toggle("Alt+Tab", tr("Live window switcher; type to filter, Del closes"), cfg.general.alt_tab, defaults().general.alt_tab, |c| c.general.alt_tab ^= true);
            l.toggle(tr("Volume keys"), tr("Show volume changes on the music island."), cfg.general.media_keys, defaults().general.media_keys, |c| c.general.media_keys ^= true);
            l.link("Win+V", Page::Clipboard);
            l.note(tr("While a window that runs as administrator is in front, Windows keeps these keys to itself."));
            l.fold("keys", tr("All shortcuts"), tr("13 shortcuts and the keys of your sets"), |l| {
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
                    if l.collecting() {
                        l.record(Rect::default(), t, "", &[k, &k.replace(' ', "")]);
                    } else if let Some(q) = l.row(t, "", 190.0) {
                        let w = l.ui.p.measure(k, 12.5, 600) + 20.0;
                        let r = rect(q.right() - w, q.cy() - 13.0, w, 26.0);
                        let (fill, line) = l.skin().map_or((l.ui.c.track, l.ui.c.line), |s| (s.tab_well, s.line));
                        let kr = l.skin().map_or(8.0, |s| s.cap(9.0, r.h));
                        l.ui.p.fill(r, kr, fill);
                        l.ui.p.stroke(r, kr, 0.8, line);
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
                        if l.collecting() {
                            l.record(Rect::default(), &title, "", &[&k, &k.replace(' ', "")]);
                        } else if let Some(q) = l.row(&title, "", 200.0) {
                            let w = l.ui.p.measure(&k, 12.5, 600) + 20.0;
                            let r = rect(q.right() - w, q.cy() - 13.0, w, 26.0);
                            let (fill, line) = l.skin().map_or((l.ui.c.track, l.ui.c.line), |s| (s.tab_well, s.line));
                            let kr = l.skin().map_or(8.0, |s| s.cap(9.0, r.h));
                            l.ui.p.fill(r, kr, fill);
                            l.ui.p.stroke(r, kr, 0.8, line);
                            l.ui.center(&k, r, 12.5, 600, l.ui.c.dim);
                        }
                    }
                }
            });
        }
        Page::Windows => {
            app_sets(l);
        }
        Page::Previous => {
            previous_windows(l);
        }
        Page::Ai => {
            l.section(tr("Usage sources"));
            let claude = if l.collecting() { "" } else if crate::jobs::claude_exe().is_some() { tr("Asked every 5 minutes through Claude Code") } else { tr("Claude Code was not found on this computer") };
            l.row("Claude", claude, 0.0);
            l.toggle("Codex", tr("Asked through Codex itself"), cfg.ai.codex, defaults().ai.codex, |c| c.ai.codex ^= true);
            match st.found.t3 {
                Some(n) => {
                    let sub = format!("{} {}", tr("Found:"), plural(n as u64, "account with limits", "accounts with limits", ["аккаунт с лимитами", "аккаунта с лимитами", "аккаунтов с лимитами"]));
                    l.toggle("T3 Code", &sub, cfg.ai.t3, defaults().ai.t3, |c| c.ai.t3 ^= true)
                }
                None => {}
            }
            l.toggle(tr("Tell me about my limits"), tr("When one is nearly used up, and when it is back"), cfg.ai.warn, defaults().ai.warn, |c| c.ai.warn ^= true);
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
            l.link(tr("How the limits island looks"), Page::Island(Island::Ai));
            l.fold("more", tr("More"), tr("Your own sources of limits"), |l| {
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
            });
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
            l.section(tr("What stays here"));
            l.note(tr("Notes, clipboard history and screen time stay on this PC. Screenshot text is recognized offline. No account or tracking."));
            let open = if l.collecting() { Act::None } else { Act::Url(smooth_platform::util::data_dir().to_string_lossy().into_owned()) };
            l.button(tr("Your data"), "", tr("Open folder"), open);
            l.fold("online", tr("What goes online"), tr("Weather, calendars, GitHub, AI limits"), |l| {
                l.note(if OURS {
                    tr("GitHub is asked for new versions, unless you switch that off. The rest only if you switch it on: weather (Open-Meteo), calendars at the addresses you add, public contributions from GitHub. Web searches open in your browser.")
                } else {
                    tr("Only what you switch on: weather (Open-Meteo), calendars at the addresses you add, public contributions from GitHub. Web searches open in your browser.")
                });
                l.note(tr("If Claude Code or Codex is on this computer, it is asked about your limits every 5 minutes. It asks its own service; this program never signs in anywhere."));
            });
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

const ACCENT_NAMES: [&str; 3] = ["From wallpaper", "As in Windows", "Custom colour"];
const ACCENT_LABEL_SIZE: f32 = 12.5;
const ACCENT_DOT: f32 = 26.0;
const ACCENT_GAP: f32 = 5.0;
const ACCENT_LABEL_GAP: f32 = 8.0;

fn accent(l: &mut List) {
    let st = l.st;
    let look = &st.cfg.look;
    // What is chosen here stays chosen for the other designs.
    let locked = look.accent_locked();
    let title = tr("Accent");
    let about = if locked {
        tr("This design takes it from the wallpaper")
    } else {
        tr("“From wallpaper” adapts the accent to the wallpaper")
    };
    if l.collecting() {
        let [wallpaper, windows, custom] = ACCENT_NAMES;
        l.record(Rect::default(), title, about, &[wallpaper, windows, custom, "Colour code", "Hue", "Saturation",
            "Brightness", "Pick from screen", "палитра", "палитру", "palette"]);
        return;
    }

    let names = ACCENT_NAMES.map(tr);
    let pitch = ACCENT_DOT + ACCENT_GAP;
    let widths = names.map(|name| {
        let p = &*l.ui.p;
        let text = p.measure(name, ACCENT_LABEL_SIZE, 400).max(p.measure(name, ACCENT_LABEL_SIZE, 600));
        text.ceil() + pitch + ACCENT_LABEL_GAP + 4.0
    });
    let editor_open = st.settings_view.own_colour.is_some();
    let presets = &Look::ACCENTS[2..];
    let special_width = widths.iter().sum::<f32>();
    let width = special_width + presets.len() as f32 * pitch;
    let wrap = width > l.a.w - ROW_PAD * 2.0;
    let line = 36.0;
    let Some(mut q) = l.choice_area(title, about, width, if wrap { line * 2.0 } else { line }) else { return };
    let mut special = if wrap { q.cut_top(line) } else { q.cut_left(special_width) };
    let named = [Some(""), Some("windows"), None].into_iter().zip(names).zip(widths)
        .map(|((hex, name), width)| (hex, Some(name), special.cut_left(width)));
    let colours = presets.iter().map(|&hex| (Some(hex), None, q.cut_left(pitch)));

    let cur = Color::parse(&look.accent).map(|c| c.hex());
    let cur = cur.as_deref().unwrap_or(&look.accent);
    let c = l.ui.c;
    let alpha = if locked { 0.25 } else { 1.0 };
    for (hex, name, cell) in named.chain(colours) {
        let r = cell.inset(ACCENT_GAP / 2.0, (line - ACCENT_DOT) / 2.0);
        let mut label = r;
        let dot = label.cut_left(ACCENT_DOT);
        let colour = match hex {
            Some("windows") => st.look.accent.map(|c| smooth_core::color::readable(rgb(c))).unwrap_or(st.accent),
            Some(hex) => Color::parse(hex).unwrap_or(st.accent),
            None => st.own_colour(),
        };
        // While the palette is open the ring stays on it, even over a colour equal to a preset.
        let selected = !locked && hex.map_or_else(|| editor_open || look.custom_accent().is_some(), |hex| !editor_open && hex == cur);
        l.ui.p.exactly(|p| {
            if hex.is_none() {
                for i in 0..36 {
                    let t = i as f32 / 36.0;
                    p.arc(dot.cx(), dot.cy(), 8.8, 3.2, t, t + 1.0 / 36.0, Color::from_hsl(t * 360.0, 1.0, 0.57).alpha(alpha));
                }
                p.circle(dot.cx(), dot.cy(), 7.0, colour.alpha(alpha));
            } else {
                p.circle(dot.cx(), dot.cy(), 10.0, colour.alpha(alpha));
                p.stroke(dot.center(20.0, 20.0), 10.0, 0.8, c.line);
            }
        });
        if selected {
            l.ui.p.ring(dot.cx(), dot.cy(), 12.6, 1.8, 1.0, c.text, c.text);
        }
        if let Some(name) = name {
            label.cut_left(ACCENT_LABEL_GAP);
            let (weight, ink) = if selected { (600, c.text) } else { (400, c.dim.alpha(alpha)) };
            l.ui.text(name, label, ACCENT_LABEL_SIZE, weight, ink);
        }
        if locked {
            continue;
        }
        let act = match hex {
            None => Act::OwnColour,
            Some(v) if editor_open => Act::CloseColour(v),
            Some(v) => Act::Set(Rc::new(move |c| c.look.use_preset(v))),
        };
        let spot = l.ui.spot(r, name.or(hex).unwrap(), ACCENT_DOT / 2.0, act);
        spot.role = Role::Radio(selected);
        if let Some(name) = name {
            spot.tip = Some(name.into());
            spot.glow_rect = Some(dot);
        }
        if hex.is_none() {
            let state = if editor_open { tr("Expanded") } else { tr("Collapsed") };
            spot.detail = format!("{}, {state}", colour.hex());
        }
    }
}

pub(crate) fn colour_values(hsv: crate::colour::Hsv) -> (String, String) {
    let values = format!("{} {}, {} {}", tr("Saturation"), hundredths(hsv.saturation), tr("Brightness"), hundredths(hsv.value));
    (values, format!("{}°", (hsv.hue * 360.0).round() as u32))
}

fn colour_editor(l: &mut List, hsv: crate::colour::Hsv) {
    use crate::colour::Channel;
    let label = tr("Pick from screen");
    let code = tr("Colour code");
    let column = (l.ui.p.measure(label, 13.0, 600).ceil() + 46.0)
        .max(l.ui.p.measure(code, 14.0, 600).ceil()).max(if l.narrow() { 176.0 } else { 200.0 });
    // Keep room for the enlarged handles at both ends, including the corners.
    let width = (l.a.w - 40.0).min(548.0);
    let stacked = width < column + 28.0 + 220.0;
    let height = if l.narrow() { 191.0 } else { 229.0 };
    let total = height + if stacked { 206.0 } else { 0.0 };
    let row = l.a.cut_top(total + 38.0);
    if l.dry {
        l.track_card(row);
        // Keep both rows of accent choices in sight when the palette unfolds.
        l.folds.push(("own-colour", (row.y - 82.0).max(0.0), row.bottom()));
        return;
    }
    l.surface(row);
    let mut left = row.center(width, total);
    let mut right = if stacked {
        let panel = left.cut_bottom(184.0);
        left.cut_bottom(22.0);
        panel
    } else {
        let panel = left.cut_right(column);
        left.cut_right(28.0);
        panel
    };
    // The hue control has a taller hit target around the 14 DIP strip.
    let band = left.cut_bottom(39.0);
    let hue = rect(band.x, band.bottom() - 23.0, band.w, 32.0);
    let (values, degrees) = colour_values(hsv);
    l.ui.level(left, hsv.saturation, false, ' ', &values, tr("Saturation and brightness"), Slide::Colour(Channel::Field));
    l.ui.level(hue, hsv.hue, false, ' ', &degrees, tr("Hue"), Slide::Colour(Channel::Hue));

    let button = right.cut_bottom(38.0);
    right.cut_bottom(12.0);
    let edit = right.cut_bottom(38.0);
    right.cut_bottom(5.0);
    let caption = right.cut_bottom(21.0);
    right.cut_bottom(12.0);
    let c = l.ui.c;
    let radius = l.ui.p.shared().corner(right.w, right.h, 14.0);
    l.ui.out.parts.push(Part { skin: None, key: "colour-swatch".into(), r: right,
        is: Is::Swatch { colour: hsv.colour(), radius, rim: c.text.alpha(0.25) } });
    l.ui.text(code, caption, 14.0, 600, c.text);
    l.ui.field(edit, Field::ColourCode, "#rrggbb", None, 14.0);
    // Some skins have a field of the same colour as the card under it.
    if let Some(s) = l.skin().filter(|s| s.rows != Rows::Tiles) {
        l.ui.p.stroke(edit, s.cap(s.field_radius, edit.h), 1.0, c.text.alpha(0.18));
    }
    if let Some(spot) = l.ui.out.spots.last_mut() {
        spot.label = code.into();
    }
    l.ui.button(button, Some(g::PICKER), label, Kind::Normal, Act::PickAccent);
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
        l.slider_value(&hundredths(eff_scale), rect(q.right() - 54.0, q.y, 54.0, q.h));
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
        let mut row = rect(r.x + ROW_PAD, r.y + 11.0, r.w - ROW_PAD * 2.0, 38.0);
        let from_open_label = tr("From open");
        let from_open = row.cut_right(l.ui.p.measure(from_open_label, 13.0, 600) + 28.0);
        row.cut_right(8.0);
        let create_label = tr("Create");
        let create = row.cut_right(l.ui.p.measure(create_label, 13.0, 600) + 28.0);
        row.cut_right(10.0);
        l.ui.field(row, Field::SetName, tr("Set name, e.g. Games or Work"), None, 13.0);
        let ready = !typed.is_empty() && name_err.is_empty();
        l.ui.button(create.center(create.w, 34.0), None, create_label, if ready { Kind::Primary } else { Kind::Normal }, Act::CreateSet(false));
        l.ui.button(from_open.center(from_open.w, 34.0), None, from_open_label, Kind::Normal, Act::CreateSet(true)).tip =
            Some(tr("Create a set from currently open windows and their places").into());
        if !name_err.is_empty() {
            let r = rect(row.x + 5.0, row.bottom() + 3.0, row.w, 20.0);
            let style = Ui::style(12.0, 500, c.text, smooth_compose::Align::Left);
            crate::skin::halo_text(l.ui.p, name_err, r, style, l.skin().and_then(|s| s.body_halo()));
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
            let (fill, line) = l.skin().map_or((c.track, c.line), |s| (s.tab_well, s.line));
            let kr = l.skin().map_or(8.0, |s| s.cap(9.0, tr_r.h));
            l.ui.p.fill(tr_r, kr, fill);
            l.ui.p.stroke(tr_r, kr, 0.8, line);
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
            l.ui.field(search_r.inset(ROW_PAD, 5.0), Field::SetAppFilter, tr("Search apps…"), Some(g::SEARCH), 13.0);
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

    fn rich_settings() -> State {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = State::new(Default::default(), look);
        st.has_wt = true;
        st.notes_denied = true;
        st.before_file = Some(Default::default());
        st.found.t3 = Some(1);
        st.accounts.push(smooth_core::usage::Plan {
            id: "demo".into(), name: "Demo account".into(), maker: "Demo".into(),
            windows: vec![], seen: 0, spare: 0,
        });
        let cfg = &mut st.cfg;
        cfg.games.fullscreen = FullscreenBar::HoldEdge;
        cfg.general.clocks = Clocks::Two;
        cfg.look.shadow = true;
        cfg.bar.all_screens = true;
        cfg.bar.per_screen = true;
        cfg.bar.hide = Hide::Never;
        cfg.bar.hidden_apps.push("HiddenApp".into());
        cfg.alerts.muted.push("MutedApp".into());
        cfg.ai.sources.push("https://limits.example/demo".into());
        cfg.feeds.calendars.push("https://calendar.example/demo".into());
        cfg.bar.quick_tiles.pop();
        cfg.search.toggle_start_menu(StartMenuItem::ALL[0]);
        for &i in Island::ALL { cfg.bar.show(i, true); }
        cfg.save_theme("Demo theme");
        cfg.screens.insert("demo".into(), ScreenCfg { scale: Some(1.1), ..Default::default() });
        cfg.sets.insert("Demo set".into(), AppSet { hotkey: "Ctrl+Alt+J".into(), apps: vec![] });
        st
    }

    // Collected from the pre-1.3.0 pages using rich_settings. Keys disambiguate
    // repeated names, including two "Discord call" controls on the same old page.
    fn baseline() -> impl Iterator<Item = (Page, String, &'static str)> {
        include_str!("settings_baseline.txt").lines().filter_map(|line| {
            let (old, rest) = line.split_once('|').unwrap();
            let (name, key) = rest.split_once('|').unwrap();
            let target = match (old, key) {
                ("Keys", _) if name == "Win+V" => return None, // link to Clipboard
                ("Ai", "bar.hidden") => return None, // Show this island
                ("General", "general.helper" | "games.step_aside" | "games.fullscreen" | "games.hold") => Page::Games,
                ("Home", "home.event_reminder" | "home.alarm_snooze" | "home.focus_minutes")
                | ("Clocks", "general.week_starts_monday") => Page::Timers,
                ("Home", "home.note_size" | "home.note_book" | "-") => Page::Notes,
                ("Privacy", _) => Page::Backup,
                ("Themes", _) => Page::Look,
                ("Islands", "bar.discord") => Page::Island(Island::Discord),
                ("Ai", "ai.count" | "ai.number" | "ai.detail") => Page::Island(Island::Ai),
                ("Details", "bar.show_downloads") => Page::Island(Island::Status),
                ("Details", "bar.disk") => Page::Island(Island::Disk),
                ("Details", "bar.gpu") => Page::Island(Island::Gpu),
                ("Details", "bar.memory") => Page::Island(Island::Memory),
                ("Details", "bar.folder" | "bar.folder_sort") => Page::Island(Island::Folder),
                ("Details", _) | ("Motion", "look.marquee") => Page::Island(Island::Pill),
                _ => Page::ALL.into_iter().find(|p| format!("{p:?}") == old).expect(line),
            };
            let title = match name {
                "Pill" => "Music island".into(),
                "Second time zone" => "Second clock".into(),
                "Second clock" => "City".into(), // field below the switch
                "Duration in minutes" => "Focus length in minutes".into(),
                "Snooze" => "Snooze an alarm for".into(),
                "Agents" => "T3 Code agents".into(),
                _ if name.starts_with("Version ") => format!("Version {}", Version::own()),
                _ => name.to_owned(),
            };
            Some((target, title, key))
        })
    }

    #[test]
    fn settings_inventory() {
        smooth_core::i18n::set_russian_here(Some(false));
        let st = rich_settings();
        let mut expected: Vec<_> = baseline().collect();
        expected.push((Page::Islands, "Start and apps".into(), "-"));
        expected.push((Page::Colors, "Tint themes with the selected colour".into(), "look.colour_glass"));
        expected.push((Page::Backup, "What goes online".into(), "-"));
        for p in Page::ALL {
            if let Page::Island(_) = p { expected.push((p, "Show on the bar".into(), "bar.hidden")); }
            let mut list = List::collect(&st, p);
            rows(&mut list, p);
            for e in list.entries {
                let pos = expected.iter().position(|(page, name, _)| *page == p && *name == e.title)
                    .unwrap_or_else(|| panic!("unexpected or duplicate row on {p:?}: {}", e.title));
                expected.swap_remove(pos);
            }
        }
        assert!(expected.is_empty(), "missing settings: {expected:?}");
        smooth_core::i18n::set_russian_here(None);
    }

    #[test]
    fn accent_labels_and_editor_fit_compact_and_regular_settings() {
        use windows::Win32::System::WinRT::*;
        let _queue = unsafe {
            let _ = RoInitialize(RO_INIT_SINGLETHREADED);
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            }).unwrap()
        };
        let gfx = smooth_compose::Gfx::new().unwrap();
        let mut st = rich_settings();
        for ru in [false, true] {
            smooth_core::i18n::set_russian_here(Some(ru));
            let names = if ru { ["Из обоев", "Как в Windows", "Свой цвет"] } else { ["From wallpaper", "As in Windows", "Custom colour"] };
            let mut saw_wrap = false;
            let mut saw_single_line = false;
            for (screen_w, screen_h) in [(800.0, 600.0), (1920.0, 1080.0)] {
                let cases = [Theme::Light, Theme::Dark].into_iter().flat_map(|theme| SettingsSkin::ALL.map(|skin| (skin, theme)));
                for (i, (skin, theme)) in cases.enumerate() {
                    st.cfg.look.settings_skin = skin;
                    st.cfg.look.theme = theme;
                    st.cfg.bar.edge = [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right][i % 4];
                    let (size, dpi) = [(Size::Normal, 1.0), (Size::Small, 1.25), (Size::Large, 1.5), (Size::Larger, 2.0)][i % 4];
                    st.cfg.general.size = size;
                    let scale = dpi * size.factor();
                    let ctx = Ctx { apps: 0, monitor: 0, w: screen_w / scale, h: screen_h / scale, zoom: 1.0 };
                    let (w, h, zoom) = fit(&st, ctx);
                    st.cfg.look.use_colour(rgb(0x123456));
                    st.show_colour(crate::colour::Hsv::default().from_colour(rgb(0x123456)));
                    gfx.offscreen((w / zoom).round() as u32, (h / zoom).round() as u32, 1.0, |p| {
                        let mut ui = Ui::new(p, &st, ctx);
                        fixed(&mut ui, Page::Colors);
                        let width = ui.out.body.unwrap().0.w;
                        let (_, _, end) = *ui.out.folds.iter().find(|f| f.0 == "own-colour").unwrap();
                        let mut body = Ui::new(p, &st, ctx);
                        body.use_skin(Rc::new(st.skin_for(0)));
                        let mut list = List::new(&mut body, Page::Colors, rect(0.0, 0.0, width, 1e5), false);
                        rows(&mut list, Page::Colors);
                        let spots = &body.out.spots;
                        let dots = &spots[..11];
                        for (i, spot) in dots.iter().enumerate() {
                            assert_eq!(spot.role, Role::Radio(i == 2));
                            assert!(spot.r.x >= ROW_PAD && spot.r.right() <= width - ROW_PAD);
                            assert!(spot.r.bottom() <= spots[11].r.y);
                        }
                        for pair in dots.windows(2) {
                            let (a, b) = (pair[0].r, pair[1].r);
                            assert!(a.bottom() <= b.y || (a.y == b.y && a.right() <= b.x));
                        }
                        assert_eq!(dots[0].r.y, dots[2].r.y);
                        assert_eq!(dots[3].r.y, dots[10].r.y);
                        saw_wrap |= dots[0].r.y < dots[3].r.y;
                        saw_single_line |= dots[0].r.y == dots[3].r.y;
                        for (dot, name) in dots.iter().zip(names) {
                            assert_eq!(dot.label, name);
                            assert_eq!(dot.tip.as_deref(), Some(name));
                            let label_x = dot.hover_rect().right() + ACCENT_LABEL_GAP;
                            assert!(label_x + body.p.measure(name, ACCENT_LABEL_SIZE, 600) < dot.r.right());
                            let hit = spots.iter().rfind(|s| s.r.contains(label_x + 2.0, dot.r.cy())).unwrap();
                            assert_eq!(hit.label, name);
                        }
                        assert!(matches!(dots[0].act, Act::CloseColour("")));
                        assert!(matches!(dots[1].act, Act::CloseColour("windows")));
                        assert!(matches!(dots[2].act, Act::OwnColour));
                        use crate::colour::Channel;
                        assert_eq!(spots.iter().filter(|s| matches!(s.act, Act::Slide(Slide::Colour(_))) && !s.label.is_empty()).count(), 2);
                        let (field, hue, edit, pick) = (&spots[11], &spots[12], &spots[13], &spots[14]);
                        assert!(matches!(field.act, Act::Slide(Slide::Colour(Channel::Field))));
                        assert!(matches!(hue.act, Act::Slide(Slide::Colour(Channel::Hue))));
                        assert_eq!((field.role, hue.role), (Role::ColourField, Role::Slider));
                        assert!(matches!(edit.act, Act::Field(Field::ColourCode)));
                        assert!(matches!(pick.act, Act::PickAccent));
                        assert_eq!(field.label, if ru { "Насыщенность и яркость" } else { "Saturation and brightness" });
                        assert_eq!(hue.label, tr("Hue"));
                        assert_eq!(field.detail.matches('%').count(), 2);
                        assert!(hue.detail.ends_with('°'));
                        assert_eq!(edit.label, tr("Colour code"));
                        assert_eq!(body.out.parts.iter().filter(|p| matches!(p.is, Is::Colour { .. })).count(), 2);
                        assert!(dots.iter().all(|d| d.r.bottom() + 17.0 <= field.r.y));
                        assert!(field.r.w >= 220.0 && field.r.h >= 152.0);
                        assert_eq!((field.r.x, field.r.w), (hue.r.x, hue.r.w));
                        assert!(field.r.bottom() + 30.0 <= hue.r.cy());
                        assert!(field.r.right() + 18.0 <= edit.r.x || hue.r.bottom() <= edit.r.y);
                        assert_eq!((edit.r.x, edit.r.w), (pick.r.x, pick.r.w));
                        assert!(edit.r.bottom() < pick.r.y);
                        assert!(body.p.measure(&pick.label, 13.0, 600) + 34.0 <= pick.r.w);
                        assert!(body.p.measure("#123456", 14.0, 400) + 28.0 <= edit.r.w);
                        assert!(hue.r.cy() + 17.0 <= end && pick.r.bottom() <= end && end <= spots[15].r.y);
                        for (i, a) in spots[11..15].iter().enumerate() {
                            assert!(a.r.x >= ROW_PAD && a.r.right() <= width - ROW_PAD);
                            for b in &spots[12 + i..15] {
                                assert!(a.r.right() <= b.r.x || b.r.right() <= a.r.x || a.r.bottom() <= b.r.y || b.r.bottom() <= a.r.y);
                            }
                        }
                        assert!(spots.iter().any(|s| matches!(s.act, Act::PickAccent) && s.label == tr("Pick from screen")));
                    }).unwrap();
                }
            }
            assert!(saw_wrap && saw_single_line);

            st.settings_view.own_colour = None;
            let ctx = Ctx { apps: 0, monitor: 0, w: 800.0, h: 600.0, zoom: 1.0 };
            gfx.offscreen(480, 200, 1.0, |p| {
                let area = p.area();
                let mut ui = Ui::new(p, &st, ctx);
                accent(&mut List::new(&mut ui, Page::Colors, area, false));
                let spots = &ui.out.spots;
                for (dot, preset) in spots.iter().zip(["", "windows"]) {
                    let x = dot.hover_rect().right() + ACCENT_LABEL_GAP + 2.0;
                    let hit = spots.iter().rfind(|s| s.r.contains(x, dot.r.cy())).unwrap();
                    let Act::Set(apply) = &hit.act else { panic!("expected accent selection"); };
                    let mut cfg = st.cfg.clone();
                    apply(&mut cfg);
                    assert_eq!(cfg.look.accent, preset);
                }
            }).unwrap();
        }
        smooth_core::i18n::set_russian_here(None);
    }

    #[test]
    fn accent_options_search_target_accent_in_both_languages() {
        let st = rich_settings();
        for ru in [false, true] {
            smooth_core::i18n::set_russian_here(Some(ru));
            for query in ["из обоев", "как в Windows", "свой цвет", "код цвета", "палитра", "палитру", "palette",
                          "насыщенность", "оттенок", "взять с экрана", "brightness",
                          "from wallpaper", "as in Windows", "custom colour", "colour code"] {
                assert!(matches(&st, query).iter().any(|e| e.page == Page::Colors && e.title == tr("Accent") && e.row == 0));
            }
        }
        smooth_core::i18n::set_russian_here(None);
    }

    #[test]
    fn glass_colour_is_searchable_below_accent_in_both_languages() {
        let st = rich_settings();
        for ru in [false, true] {
            smooth_core::i18n::set_russian_here(Some(ru));
            let title = if ru { "Красить темы выбранным цветом" } else { "Tint themes with the selected colour" };
            for query in ["Красить темы", "selected colour", "стекло панели", "glass of the bar"] {
                assert!(matches(&st, query).iter().any(|e| e.page == Page::Colors && e.title == title && e.row == 1));
            }
        }
        smooth_core::i18n::set_russian_here(None);
    }

    #[test]
    fn nearby_window_option_is_searchable_in_both_languages() {
        let st = rich_settings();
        for russian in [false, true] {
            smooth_core::i18n::set_russian_here(Some(russian));
            let hits = matches(&st, tr("When a window is near"));
            assert!(hits.iter().any(|e| e.page == Page::Bar && e.title == tr("Automatically hide the bar")));
        }
        smooth_core::i18n::set_russian_here(None);
    }

    #[test]
    fn floating_windows_follow_bar_position_and_keep_the_old_search_terms() {
        let st = rich_settings();
        for ru in [false, true] {
            smooth_core::i18n::set_russian_here(Some(ru));
            let title = if ru { "Открывать окна отдельно от панели" } else { "Open windows apart from the bar" };
            let mut list = List::collect(&st, Page::Bar);
            rows(&mut list, Page::Bar);
            assert_eq!(list.entries[0].title, tr("Place on the screen"));
            assert_eq!(list.entries[1].title, title);
            assert!(list.entries.iter().all(|e| e.fold.is_none()));
            for query in [title, "Open separate pop-ups", "Открывать окна отдельно", "дополнительно", "More",
                "выезжают", "всплывающие", "pop-ups", "without moving the icons", "не сдвигая значки"] {
                assert!(matches(&st, query).iter().any(|e| e.page == Page::Bar && e.title == title && e.row == 1),
                    "ru={ru} query={query:?}");
            }
        }
        smooth_core::i18n::set_russian_here(None);
    }

    #[test]
    fn taskbar_gap_hint_depends_on_the_hidden_bar_settings() {
        let mut st = rich_settings();
        let title = tr("The hidden Windows taskbar still holds an empty strip.");
        for &hide in Hide::ALL {
            for gap in [false, true] {
                for replace in [false, true] {
                    st.cfg.bar.hide = hide;
                    st.cfg.general.replace_taskbar = replace;
                    st.taskbar_gap = gap;
                    let mut list = List::collect(&st, Page::Bar);
                    rows(&mut list, Page::Bar);
                    assert_eq!(list.entries.iter().any(|e| e.title == title),
                        hide != Hide::Never && gap && replace);
                }
            }
        }
    }

    #[test]
    fn discord_preview_is_on_and_the_switch_restores_a_separate_island() {
        let mut cfg = Config::default();
        cfg.bar.show(Island::Discord, true);
        cfg.bar.discord = DiscordPlace::Preview;
        let order = cfg.bar.order.clone();
        for on in [true, false] {
            assert_eq!(island_on(&cfg.bar, Island::Discord), on);
            let Act::Set(change) = toggle_island(Island::Discord, on) else { panic!("expected toggle") };
            change(&mut cfg);
            assert!(cfg.bar.discord == DiscordPlace::Island);
            assert_eq!(cfg.bar.shows(Island::Discord), !on);
            assert_eq!(cfg.bar.order, order);
        }
    }

    #[test]
    fn settings_controls_keep_their_config_keys() {
        use smooth_core::backup;
        use windows::Win32::System::WinRT::*;
        let (_q, gfx) = unsafe {
            let _ = RoInitialize(RO_INIT_SINGLETHREADED);
            let q = CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            }).unwrap();
            (q, smooth_compose::Gfx::new().unwrap())
        };
        let round_trip = |cfg: &Config| {
            let text = backup::write(cfg, &Default::default()).unwrap();
            assert_eq!(Config::parse(&text), *cfg);
        };
        let old = Config::parse("[general]\nname = 'Ada'\n[bar]\nmarks = false\n[look]\nshadow = true");
        assert_eq!(old.general.name, "Ada");
        assert!(!old.bar.marks && !old.bar.counts && old.look.shadow);
        round_trip(&old);

        let mut st = rich_settings();
        st.desktop_dir = "D:\\Desktop".into();
        st.cfg.repair();
        round_trip(&st.cfg);
        let before = serde_json::to_value(&st.cfg).unwrap();
        let ctx = Ctx { apps: 4, monitor: 0, w: 1280.0, h: 800.0, zoom: 1.0 };
        let keys: Vec<_> = baseline().collect();
        gfx.offscreen(8, 8, 1.0, |p| {
            for page in Page::ALL {
                // Exercise each fold from its closed state before checking
                // the bindings of every control inside it.
                let mut closed = Ui::new(p, &st, ctx);
                let mut list = List::new(&mut closed, page, rect(0.0, 0.0, 750.0, 1e5), false);
                rows(&mut list, page);
                let height = list.a.y;
                let fold = closed.out.spots.iter().find_map(|s| match s.act {
                    Act::FoldSetting(target, key) => {
                        assert_eq!(target, page);
                        assert_eq!(s.r.w, 750.0);
                        assert!(!st.settings_view.expanded(page, key));
                        st.settings_view.toggle(page, key);
                        Some(key)
                    }
                    _ => None,
                });
                assert_eq!(fold, match page {
                    Page::Keys => Some("keys"),
                    Page::Search => Some("start"),
                    Page::Backup => Some("online"),
                    Page::Islands | Page::Icons | Page::Colors | Page::Motion | Page::Alerts | Page::Ai => Some("more"),
                    _ => None,
                });
                let mut ui = Ui::new(p, &st, ctx);
                ui.use_skin(Rc::new(st.skin_for(0)));
                let mut list = List::new(&mut ui, page, rect(0.0, 0.0, 750.0, 1e5), false);
                rows(&mut list, page);
                if fold.is_some() { assert!(list.a.y > height, "{page:?}"); }
                if page == Page::Islands {
                    for (i, label) in [(Island::Cpu, "CPU"), (Island::Memory, "RAM")] {
                        let key = chip_key(i);
                        let chip = ui.out.sprites.iter().find(|s| s.key == key).unwrap();
                        assert_eq!(chip.r.h, 62.0);
                        assert!(matches!(&chip.draw, Drawn::Chip(_, name, false) if name == tr(label)));
                        assert!(ui.out.spots.iter().any(|s| s.drag.as_ref() == Some(&key) && s.r == chip.r));
                    }
                    for i in CARDS {
                        let targets: Vec<_> = ui.out.spots.iter().filter(|s| s.label == card_name(i)
                            && matches!(s.act, Act::Open(What::Settings(_)) | Act::Set(_))
                            && (s.r.h == 98.0 || (s.r.w, s.r.h) == (42.0, 23.0))).collect();
                        assert_eq!(targets.len(), if i == Island::Apps { 1 } else { 2 }, "{i:?}");
                        assert_eq!(targets[0].r.h, 98.0);
                        if i != Island::Apps {
                            assert!(matches!(targets[1].role, Role::Toggle(_)));
                            assert!(matches!(targets[1].act, Act::Set(_)));
                        }
                        let opens: Vec<_> = ui.out.spots.iter().filter(|s| s.label == card_name(i)).filter_map(|s| {
                            if let Act::Open(What::Settings(p)) = s.act { Some(p) } else { None }
                        }).collect();
                        assert_eq!(opens, card_page(i).into_iter().collect::<Vec<_>>(), "{i:?}");
                    }
                }
                let mut pending: std::collections::BTreeSet<_> = keys.iter()
                    .filter(|(target, _, key)| *target == page && *key != "-" && !(page == Page::Keys && *key == "sets"))
                    .flat_map(|(_, _, key)| key.split('+')).collect();
                if let Page::Island(_) = page { pending.insert("bar.hidden"); }
                for spot in &ui.out.spots {
                    // Run actual change closures on isolated copies. For delegated
                    // controls verify the dispatch target without calling Windows.
                    let binding = match &spot.act {
                        Act::Set(change) => {
                            let mut cfg = st.cfg.clone();
                            change(&mut cfg);
                            if cfg != st.cfg {
                                round_trip(&cfg);
                                let after = serde_json::to_value(&cfg).unwrap();
                                pending.retain(|key| {
                                    let path = format!("/{}", key.replace('.', "/").replace("screens/", "screens/demo/"));
                                    before.pointer(&path) == after.pointer(&path)
                                });
                            }
                            continue;
                        }
                        Act::Field(Field::Name) => "general.name",
                        Act::Field(Field::Font) => "look.font",
                        Act::Field(Field::Elsewhere) => "general.elsewhere",
                        Act::Field(Field::Town) => "weather.town",
                        Act::Field(Field::Github) => "feeds.github",
                        Act::Helper(_) => "general.helper",
                        Act::Slide(Slide::GameHold) => "games.hold",
                        Act::Slide(Slide::Scale) => "bar.scale",
                        Act::Slide(Slide::ScreenScale(..)) => "screens.scale",
                        Act::Slide(Slide::Gap) => "bar.gap",
                        Act::Slide(Slide::IconSize) => "bar.icon_size",
                        Act::Slide(Slide::Bounce) => "look.bounce",
                        Act::Slide(Slide::Pace) => "look.pace",
                        Act::Slide(Slide::Round) => "look.round",
                        Act::Slide(Slide::Shadow) => "look.shadow_soft",
                        Act::Slide(Slide::Tint) => "look.tint",
                        Act::Open(What::Quick(Quick::Tray)) => "bar.tray_pins",
                        Act::Open(What::Menu(Menu::DefaultBook(_))) => "home.note_book",
                        Act::SaveTheme => "themes",
                        Act::CreateSet(_) => "sets",
                        Act::None if spot.drag.is_some() => "bar.order",
                        _ => continue,
                    };
                    pending.remove(binding);
                }
                assert!(pending.is_empty(), "{page:?} missing controls for {pending:?}");
            }
            for russian in [false, true] {
                smooth_core::i18n::set_russian_here(Some(russian));
                let mut ui = Ui::new(p, &st, ctx);
                ui.use_skin(Rc::new(st.skin_for(0)));
                let mut list = List::new(&mut ui, Page::Bar, rect(0.0, 0.0, 558.0, 1e5), false);
                rows(&mut list, Page::Bar);
                let label = tr("When a window is near");
                let option = ui.out.spots.iter().find(|s| s.label == label).unwrap();
                assert!(ui.p.measure(label, 13.0, 600) + 10.0 <= option.r.w);
            }
            smooth_core::i18n::set_russian_here(None);
        }).unwrap();
    }

    #[test]
    fn nav_feedback_stays_inside_row_at_every_width() {
        let skin = crate::skin::of(SettingsSkin::Frosted, true, rgb(0x0a84ff), [rgb(0x111111), rgb(0x222222)], 0.62, true, 1.0, true);
        for w in 776..=1040 {
            for h in [510.0, 579.0, 580.0, H] {
                let w = w as f32;
                let rail = nav_width(w, h);
                let top = head_height(w, h);
                let hit = rect(8.0, top + 10.0, rail - 16.0, nav_line(h, top));
                let row = nav_light(&skin, hit);
                assert!(row.x >= hit.x && row.right() <= hit.right());
                assert!(row.y >= hit.y && row.bottom() <= hit.bottom());
                assert!(row.right() < inset(w, h));
            }
        }
    }

    #[test]
    fn cards_never_change_row_positions() {
        use windows::Win32::System::WinRT::*;
        let (_q, gfx) = unsafe {
            let _ = RoInitialize(RO_INIT_SINGLETHREADED);
            let q = CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            }).unwrap();
            (q, smooth_compose::Gfx::new().unwrap())
        };
        let st = rich_settings();
        let ctx = Ctx { apps: 4, monitor: 0, w: W, h: H, zoom: 1.0 };
        let skin = Rc::new(st.skin_for(0));
        gfx.offscreen(W as u32, H as u32, 1.0, |p| {
            let area = rect(0.0, 0.0, 620.0, 1e5);
            for page in [Page::General, Page::Islands, Page::Look, Page::Colors] {
                let mut ui = Ui::new(p, &st, ctx);
                ui.use_skin(skin.clone());
                let mut measure = List::new(&mut ui, page, area, true);
                rows(&mut measure, page);
                measure.flush_card();
                let dry_end = measure.a.y;
                let cards = measure.cards;

                let mut ui2 = Ui::new(p, &st, ctx);
                ui2.use_skin(skin.clone());
                let mut live = List::new(&mut ui2, page, area, false);
                rows(&mut live, page);
                live.finish_card(None);
                assert!((live.a.y - dry_end).abs() < 0.01, "{page:?} row flow shifted");
                assert!(!cards.is_empty(), "{page:?} should produce section cards");
                for card in cards {
                    assert!(card.x >= area.x - 0.01 && card.right() <= area.right() + 0.01);
                    assert!(card.h >= 55.0);
                }
            }
        }).unwrap();
    }

    #[test]
    fn nav_and_window_fit_without_moving_the_list() {
        for (w, h, rail, gap) in [(776.0, 510.0, 172.0, 10.0), (899.0, H, 172.0, 10.0),
            (W, 579.0, 172.0, 10.0), (900.0, 580.0, 212.0, 14.0), (W, H, 212.0, 14.0)] {
            assert_eq!(nav_width(w, h), rail);
            assert_eq!(inset(w, h), rail + gap);
            assert!(w - inset(w, h) >= 594.0);
        }
    }

    #[test]
    fn tabs_take_at_most_two_clicks_and_islands_three() {
        assert_eq!(Page::MAIN.len(), 7);
        assert_eq!(Page::ALL.len(), 35);
        assert_eq!(card_page(Island::Apps), Some(Page::Icons));
        for p in Page::ALL {
            let parent = section(p);
            assert!(Page::MAIN.contains(&parent));
            let parts = tabs(p);
            assert_eq!(parts[0].0, parent);
            assert_eq!(Page::ALL.iter().filter(|&&v| v == p).count(), 1);
            if let Page::Island(i) = p {
                assert_eq!(parent, Page::Islands);
                assert!(CARDS.contains(&i));
                assert_eq!(card_page(i), Some(p));
                assert!(!island_description(i).is_empty());
            } else {
                assert_eq!(parts.iter().filter(|(x, _)| *x == p).count(), 1, "{p:?}");
            }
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
    fn sidebar_shows_every_section_even_on_short_screens() {
        for h in [510.0, 530.0, 579.0, 580.0, H] {
            let top = head_height(W, h);
            let total = nav_line(h, top) * Page::MAIN.len() as f32;
            assert!(total <= 476.01 && total + top + 20.0 <= h + 0.01);
            for p in Page::ALL {
                assert_eq!(visible(p, h, Some(99)), (0, 7));
            }
        }
    }

    #[test]
    fn search_indexes_closed_folds_and_hidden_islands_but_not_links() {
        let mut st = rich_settings();
        for island in CARDS { st.cfg.bar.show(island, false); }
        let before = st.cfg.clone();
        for ru in [false, true] {
            smooth_core::i18n::set_russian_here(Some(ru));
            for (p, key, label) in [
                (Page::Search, "start", "Event Viewer"),
                (Page::Keys, "keys", "Volume mixer"),
                (Page::Islands, "more", "In the middle of the screen"),
                (Page::Icons, "more", "Middle-click to close an app"),
                (Page::Colors, "more", "Typeface"),
                (Page::Motion, "more", "Animation speed"),
                (Page::Alerts, "more", "T3 Code agents"),
                (Page::Ai, "more", "Add a source"),
                (Page::Backup, "online", "What goes online"),
            ] {
                let hits = matches(&st, tr(label));
                let hit = hits.iter().find(|e| e.page == p && e.title == tr(label)).expect(label);
                assert_eq!(hit.fold, Some(key));
                assert!(!st.settings_view.expanded(p, key));
                st.find.target.set(Some((p, hit.row)));
                assert!(st.find.inside(p, key));
                st.find.target.set(None);
            }
            assert!(matches(&st, "Open-Meteo").iter().any(|e| e.fold == Some("online")));
            assert!(matches(&st, "Ctrl+Esc").iter().any(|e| e.page == Page::Keys && e.fold == Some("keys")));
            let hits = matches(&st, "Music display");
            let hit = hits.iter().find(|e| e.page == Page::Island(Island::Pill)).unwrap();
            assert_eq!(hit.path, if ru { "Панель и островки › Музыка" } else { "Bar and islands › Music" });
            let index = st.find.index.borrow();
            let all = &index.as_ref().unwrap().rows;
            for p in Page::ALL {
                let rows: Vec<_> = all.iter().filter(|e| e.page == p).collect();
                assert!(!rows.is_empty());
                assert!(rows.iter().all(|e| e.path == format!("{} › {}", page(p).1, tab_name(p))));
                if matches!(p, Page::Island(_)) { assert_eq!(rows[0].title, tr("Show on the bar")); }
            }
            for label in ["Time format and second clock", "Accounts and warnings", "GitHub user name",
                "Text size and notebook", "How the limits island looks", "Calendars from the internet"] {
                assert!(!all.iter().any(|e| e.title == tr(label)), "{label}");
            }
            assert_eq!(all.iter().filter(|e| e.title == "Win+V").count(), 1);
        }
        assert_eq!(st.cfg, before);
        smooth_core::i18n::set_russian_here(None);
    }

    #[test]
    fn island_cards_and_switches_hit_separate_targets() {
        use crate::surface::{Cx, Surface};
        use smooth_compose::{glass::Shade, parts::Lens, GlassStyle};
        use windows::Win32::System::WinRT::*;
        let (_q, gfx) = unsafe {
            let _ = RoInitialize(RO_INIT_SINGLETHREADED);
            let q = CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            }).unwrap();
            (q, smooth_compose::Gfx::new().unwrap())
        };
        let mut st = rich_settings();
        st.cfg.bar.discord = DiscordPlace::Preview;
        let lens = Lens::new(&gfx).unwrap();
        let style = GlassStyle::new(&gfx, smooth_compose::Backdrop::Solid, 1.0, Shade { on: false, strength: 1.0, soft: 0.5 }).unwrap();
        let ctx = Ctx { apps: 4, monitor: st.monitor, w: 1280.0, h: 800.0, zoom: 1.0 };
        let r = rect(0.0, 0.0, W, H);
        let cx = Cx { gfx: &gfx, st: &st, motion: Default::default(), ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
        let what = What::Settings(Page::Islands);
        let mut desk = Surface::new(&cx, &style, (ctx.w, ctx.h), &what, r, (0.5, 0.5), 0.0).unwrap();
        let area = desk.page.out.body.unwrap().0;
        let total = desk.page.out.body.unwrap().1;
        // Expand scroll height check cleanly by scrolling to each card before hit testing.
        for i in CARDS {
            let spots = |d: &Surface| -> Vec<Spot> {
                d.page.order().into_iter().filter_map(|p| d.page.spot(p).cloned())
                    .filter(|s| s.label == card_name(i) && (s.r.h == 98.0 || (s.r.w, s.r.h) == (42.0, 23.0))).collect()
            };
            let pair = spots(&desk);
            let card_r = pair[0].r;
            let scroll = (card_r.cy() - area.h * 0.5).clamp(0.0, (total - area.h).max(0.0));
            desk.page.scroll_to(&cx, &what, scroll).unwrap();
            let card_on_page = card_r.offset(area.x, area.y - desk.page.scrolled());
            let body_hit = desk.page.hit(card_on_page.cx(), card_on_page.y + 18.0).unwrap();
            let body_spot = desk.page.spot(body_hit).unwrap();
            if i == Island::Apps {
                assert_eq!(pair.len(), 1);
                assert!(matches!(body_spot.act, Act::Open(What::Settings(Page::Icons))));
                continue;
            }
            assert_eq!(pair.len(), 2, "{i:?}");
            let knob_r = pair[1].r;
            let knob_on_page = knob_r.offset(area.x, area.y - desk.page.scrolled());
            let knob_hit = desk.page.hit(knob_on_page.cx(), knob_on_page.cy()).unwrap();
            let knob_spot = desk.page.spot(knob_hit).unwrap();
            assert_ne!(body_hit, knob_hit, "{i:?}");
            assert!(matches!(knob_spot.role, Role::Toggle(_)), "{i:?}");
            let Act::Set(toggle) = &knob_spot.act else { panic!("{i:?} switch must only toggle") };
            let mut cfg = st.cfg.clone();
            toggle(&mut cfg);
            assert_ne!(island_on(&cfg.bar, i), island_on(&st.cfg.bar, i), "{i:?}");
            match card_page(i) {
                Some(target) => {
                    assert!(matches!(body_spot.act, Act::Open(What::Settings(p)) if p == target), "{i:?}");
                    let gear_hit = desk.page.hit(card_on_page.right() - 17.0, card_on_page.y + 17.0).unwrap();
                    assert_eq!(gear_hit, body_hit, "{i:?}");
                }
                None => {
                    let Act::Set(card_toggle) = &body_spot.act else { panic!("{i:?} card without gear must toggle") };
                    let mut cfg2 = st.cfg.clone();
                    card_toggle(&mut cfg2);
                    assert_ne!(island_on(&cfg2.bar, i), island_on(&st.cfg.bar, i), "{i:?}");
                }
            }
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
                if let Some(key) = e.fold {
                    if st.settings_view.expanded(e.page, key) { st.settings_view.toggle(e.page, key); }
                }
                st.find.target.set(Some((e.page, e.row)));
                let mut list = List::new(&mut ui, e.page, rect(0.0, 0.0, 492.0, 1e5), true);
                rows(&mut list, e.page);
                let r = list.found.expect(&e.title);
                if let Some(key) = e.fold { assert!(st.settings_view.expanded(e.page, key)); }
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

        let closed = collect(&st);
        assert!(closed.iter().any(|s| matches!(s.act, Act::FoldSetting(Page::Search, "start"))));
        assert!(!closed.iter().any(|s| s.label == super::super::menu::system_item_label(StartMenuItem::ALL[0], true)));
        st.settings_view.toggle(Page::Search, "start");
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

            let mut saw_full_support = false;
            let mut saw_icon_support = false;
            for sup in [Some(sup_full_w), None] {
                for (total_w, h) in (776..=1040).flat_map(|w| [510.0, 579.0, 580.0, H].map(move |h| (w as f32, h))) {
                    let content_w = total_w - inset(total_w, h);
                    let pad = if narrow(total_w, h) { 18.0 } else { 32.0 };
                    let head = rect(inset(total_w, h) + pad, 0.0, content_w - 2.0 * pad, head_height(total_w, h));
                    assert!(head.x > nav_width(total_w, h));
                    let lay = header_layout(head, save_w, sup);

                    // Collect ordered items from left to right.
                    let mut items: Vec<(&str, Rect)> = vec![];
                    items.push(("undo", lay.undo));
                    items.push(("redo", lay.redo));
                    items.push(("search", lay.search));
                    if let Some((s, full)) = lay.support {
                        if full {
                            saw_full_support = true;
                            assert!(s.w > 32.0);
                            assert!(!narrow(total_w, h));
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
                    assert!(lay.search.w >= 158.0 - 0.01, "search below minimum at {total_w} ru={ru}: {}", lay.search.w);
                }
            }
            assert!(saw_full_support && saw_icon_support, "expected both full and compact Support states for ru={ru}");

            for (w, h) in [(776.0, 510.0), (W, 579.0), (900.0, 580.0), (W, H)] {
                let st = rich_settings();
                let ctx = Ctx { apps: 4, monitor: 0, w: w + 24.0, h: h + 90.0, zoom: 1.0 };
                gfx.offscreen(w as u32, h as u32, 1.0, |p| {
                    let rail = nav_width(w, h);
                    p.inner(rect(0.0, 0.0, rail, h), |p| {
                        let mut ui = Ui::new(p, &st, ctx);
                        sidebar(&mut ui, w, Page::Island(Island::Pill), true);
                        assert_eq!(ui.out.spots.len(), 7);
                        for (spot, target) in ui.out.spots.iter().zip(Page::MAIN) {
                            assert!(matches!(spot.act, Act::Open(What::Settings(x)) if x == target));
                            assert!(spot.r.right() <= rail && spot.r.y >= head_height(w, h) && spot.r.bottom() <= h);
                            assert_eq!(spot.role, Role::Radio(target == Page::Islands));
                        }
                    });
                    for section in Page::MAIN {
                        let mut ui = Ui::new(p, &st, ctx);
                        draw(&mut ui, section);
                        assert!(ui.out.spots.iter().all(|s| s.r.x >= inset(w, h) && s.r.right() <= w));
                        for &(tab, _) in tabs(section) {
                            assert!(ui.out.spots.iter().any(|s| matches!(s.act, Act::Open(What::Settings(t)) if t == tab)));
                        }
                    }
                }).unwrap();
            }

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

    #[test]
    fn skins_switcher_exposes_one_searchable_row_and_nine_radio_cards() {
        use windows::Win32::System::WinRT::*;
        let (_q, gfx) = unsafe {
            let _ = RoInitialize(RO_INIT_SINGLETHREADED);
            let q = CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            }).unwrap();
            (q, smooth_compose::Gfx::new().unwrap())
        };
        for ru in [false, true] {
            smooth_core::i18n::set_russian_here(Some(ru));
            let all = rich_settings();
            let mut index = List::collect(&all, Page::Look);
            rows(&mut index, Page::Look);
            let list = index.entries;
            let matches: Vec<_> = list.iter().filter(|s| s.page == Page::Look && s.title == tr("Settings window look")).collect();
            assert_eq!(matches.len(), 1);
            for k in SettingsSkin::ALL {
                assert!(super::matches(&all, tr(k.label())).iter().any(|s| s.title == tr("Settings window look")), "{k:?}");
            }

            let st = rich_settings();
            let ctx = Ctx { apps: 4, monitor: 0, w: W, h: H, zoom: 1.0 };
            gfx.offscreen(W as u32, H as u32, 1.0, |p| {
                let mut ui_dry = Ui::new(p, &st, ctx);
                {
                    let mut dry = List::new(&mut ui_dry, Page::Look, rect(0.0, 0.0, 620.0, 1e5), true);
                    rows(&mut dry, Page::Look);
                }
                assert!(ui_dry.out.spots.is_empty(), "dry pass must emit no spots");

                let mut ui_live = Ui::new(p, &st, ctx);
                {
                    let mut live = List::new(&mut ui_live, Page::Look, rect(0.0, 0.0, 620.0, 1e5), false);
                    rows(&mut live, Page::Look);
                }
                let spots = ui_live.out.spots;
                for kind in SettingsSkin::ALL {
                    let s = spots.iter().find(|s| s.label == tr(kind.label())).expect("skin radio card spot");
                    assert_eq!(s.role, Role::Radio(kind == st.cfg.look.settings_skin));
                    assert!(s.glow.is_some());
                    let mut c = Config::default();
                    if let Act::Set(f) = &s.act { f(&mut c); } else { panic!("expected Act::Set"); }
                    assert_eq!(c.look.settings_skin, kind);
                }
            }).unwrap();
        }
        smooth_core::i18n::set_russian_here(None);
    }

    #[test]
    fn row_hover_frames_keep_clear_of_card_edges_dividers_and_controls_in_all_skins() {
        use crate::surface::{px, Cx, Surface};
        use smooth_compose::{glass::Shade, parts::Lens, Backdrop, GlassStyle};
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
        let lens = Lens::new(&gfx).unwrap();
        let mut st = rich_settings();
        st.cfg.bar.hide = Hide::Never;
        st.settings_view.toggle(Page::Search, "start");

        for kind in SettingsSkin::ALL {
            for dark in [false, true] {
                st.cfg.look.theme = if dark { Theme::Dark } else { Theme::Light };
                st.cfg.look.settings_skin = kind;
                let skin = Rc::new(st.skin_for(0));
                let style = GlassStyle::new(&gfx, Backdrop::Solid, 1.0, Shade { on: false, strength: 1.0, soft: 0.5 }).unwrap();
                for (scale, (win_w, win_h)) in [(1.0, (W, H)), (1.5, (776.0, 510.0)), (2.0, (W, H))] {
                    let ctx = Ctx { apps: 4, monitor: 0, w: win_w + 40.0, h: win_h + 100.0, zoom: 1.0 };
                    let cx = Cx { gfx: &gfx, st: &st, motion: Default::default(), ctx, scale, base: scale, lens: &lens, changing_theme: false, pal: None };
                    for page in [Page::Search, Page::Bar, Page::Clipboard, Page::Confirm] {
                        let what = What::Settings(page);
                        let mut surf = Surface::new(&cx, &style, (ctx.w * scale, ctx.h * scale), &what, rect(0.0, 0.0, win_w, win_h), (0.5, 0.5), 0.0).unwrap();
                        let (body_area, _) = surf.page.out.body.unwrap();
                        if page == Page::Bar {
                            let switch = surf.page.order().into_iter().find(|&place| {
                                surf.page.spot(place).is_some_and(|s| s.label == tr("Open windows apart from the bar"))
                            }).unwrap();
                            let r = surf.page.place(switch).unwrap();
                            assert!(r.y >= body_area.y && r.bottom() <= body_area.bottom(), "{kind:?} {scale}");
                        }
                        let mut prev_spot: Option<Spot> = None;
                        let mut checked = 0usize;
                        for place in surf.page.order() {
                            let Some(spot) = surf.page.spot(place).cloned() else { continue };
                            if !matches!(place, crate::surface::Place::Body(_))
                                || (!matches!(spot.role, Role::Toggle(_)) && !matches!(spot.act, Act::FoldSetting(..)))
                            {
                                continue;
                            }
                            let hr = spot.hover_rect();
                            assert!(spot.r.w >= body_area.w - 18.1, "{kind:?} {page:?} clickable width shrank: {}", spot.r.w);
                            assert!((hr.x - (spot.r.x + ROW_CLEAR)).abs() < 0.01);
                            assert!((hr.y - (spot.r.y + ROW_CLEAR)).abs() < 0.01);
                            assert!((spot.r.right() - hr.right() - ROW_CLEAR).abs() < 0.01);
                            assert!((spot.r.bottom() - hr.bottom() - ROW_CLEAR).abs() < 0.01);
                            assert_eq!(spot.glow, Some(skin.row_hover_radius), "{kind:?} {page:?}");
                            // Default-setting dot (bottom = cy + 21.9) and wrapped text (9px padding) stay inside hover rect.
                            if matches!(spot.role, Role::Toggle(_)) {
                                assert!(spot.r.cy() + 21.9 < hr.bottom(), "{kind:?} {page:?} dot touches hover bottom");
                            }
                            // In Tiles (Windows) look, hover stays strictly inside the row_tile (inset 2 px vertically).
                            if skin.rows == Rows::Tiles {
                                let tile = spot.r.inset(0.0, 2.0);
                                assert!(hr.y >= tile.y + 3.9 && hr.bottom() <= tile.bottom() - 3.9);
                            }
                            // Adjacent rows leave comfortable room across dividers and share one gliding hover plate.
                            if let Some(prev) = prev_spot.as_ref().filter(|p| (spot.r.y - p.r.bottom()).abs() < 0.25) {
                                let prev_hr = prev.hover_rect();
                                assert!(hr.y - prev_hr.bottom() >= ROW_CLEAR * 2.0 - 0.01);
                                assert!(prev.r.bottom() - 1.0 - prev_hr.bottom() >= ROW_CLEAR - 1.01);
                            }
                            let mut page_r = surf.page.place(place).unwrap();
                            if page_r.y < body_area.y || page_r.bottom() > body_area.bottom() {
                                surf.page.scroll_to(&cx, &what, (spot.r.cy() - body_area.h * 0.5).max(0.0)).unwrap();
                                page_r = surf.page.place(place).unwrap();
                            }
                            if page_r.y >= body_area.y && page_r.bottom() <= body_area.bottom() {
                                assert_eq!(surf.page.hit(page_r.cx(), page_r.cy()), Some(place));
                                // Clicking right at the card's outer edges within the row still hits the row.
                                assert_eq!(surf.page.hit(page_r.x + 1.0, page_r.y + 1.0), Some(place));
                                assert_eq!(surf.page.hit(page_r.right() - 1.0, page_r.bottom() - 1.0), Some(place));
                                surf.page.hover(&cx, Some(place)).unwrap();
                                assert_eq!(surf.page.body_hover_rect(), Some(px(hr, scale)));
                                checked += 1;
                            }
                            prev_spot = Some(spot);
                        }
                        assert!(checked >= 2, "{kind:?} {page:?} expected visible hoverable rows");
                    }
                }
            }
        }
    }

    #[test]
    fn own_clipboard_renames_switch_wraps_in_narrow_window_and_matches_old_search_words() {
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
        for ru in [false, true] {
            smooth_core::i18n::set_russian_here(Some(ru));
            let mut st = rich_settings();
            let expected_title = if ru { "Свой буфер обмена (Win+V)" } else { "Own clipboard (Win+V)" };
            for query in ["Remember what I copy", "Запоминать скопированное", "Own clipboard", "Свой буфер обмена", "Win+V"] {
                let hits = super::matches(&st, query);
                assert!(
                    hits.iter().any(|e| e.page == Page::Clipboard && e.title == tr("Own clipboard (Win+V)")),
                    "ru={ru} query={query:?} missed Own clipboard"
                );
            }
            for enabled in [true, false] {
                st.cfg.feeds.clipboard = enabled;
                for kind in SettingsSkin::ALL {
                    st.cfg.look.settings_skin = kind;
                    let skin = Rc::new(st.skin_for(0));
                    for (w, h) in [(776.0, 510.0), (W, H)] {
                        let ctx = Ctx { apps: 4, monitor: 0, w: w + 40.0, h: h + 100.0, zoom: 1.0 };
                        let body_w = w - inset(w, h) - 2.0 * if narrow(w, h) { 18.0 } else { 32.0 };
                        gfx.offscreen(w as u32, h as u32, 1.0, |p| {
                            let mut ui = Ui::new(p, &st, ctx);
                            ui.use_skin(skin.clone());
                            let mut list = List::new(&mut ui, Page::Clipboard, rect(0.0, 0.0, body_w, 1e5), false);
                            rows(&mut list, Page::Clipboard);
                            let expected_sub = if ru {
                                "Если выключить, Win+V откроет обычный буфер Windows. Пароли из менеджеров паролей не сохраняются"
                            } else {
                                "When off, Win+V opens the regular Windows clipboard. Passwords from password managers are not saved"
                            };
                            assert_eq!(tr("Own clipboard (Win+V)"), expected_title);
                            assert_eq!(
                                tr("When off, Win+V opens the regular Windows clipboard. Passwords from password managers are not saved"),
                                expected_sub
                            );
                            let spot = list.ui.out.spots.iter().find(|s| s.label == expected_title).unwrap();
                            let text_w = body_w - 2.0 * ROW_PAD - 62.0 - 14.0;
                            let line_w = list.ui.p.measure(expected_sub, 12.5, 400);
                            if narrow(w, h) {
                                assert!(line_w > text_w, "expected wrapped subtitle at narrow body_w={body_w}");
                            }
                            if line_w > text_w {
                                let wrapped_h = list.ui.p.height(expected_sub, 12.5, 400, text_w).ceil();
                                assert!(spot.r.h >= wrapped_h + 23.0 + 3.0 + 18.0 - 0.1, "ru={ru} {kind:?} body_w={body_w} spot.h={} wrapped={wrapped_h}", spot.r.h);
                            } else {
                                assert!(spot.r.h >= 62.0 - 0.1);
                            }
                            assert!(!spot.label.contains("Remember") && !spot.label.contains("Запоминать"));
                        }).unwrap();
                    }
                }
            }
            for old in ["Remember what I copy", "Запоминать скопированное"] {
                for key in ["Own clipboard (Win+V)", "Requires “Own clipboard (Win+V)”", "Turn on “Own clipboard (Win+V)” under Clipboard", "Turn on “Own clipboard (Win+V)” above."] {
                    assert!(tr(key).contains(expected_title), "{key} does not name the switch");
                    assert!(!tr(key).contains(old), "{key} still mentions {old}");
                }
            }
        }
        smooth_core::i18n::set_russian_here(None);
    }
}
