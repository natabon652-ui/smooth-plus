//! Start and search are one panel: typing turns the first into the second.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

const PAD: f32 = 18.0;
const COLS: usize = 6;
const HEAD: f32 = 30.0;
const TILE: f32 = 92.0;
pub const ROWS: usize = 7;
const ROW: f32 = 50.0;
/// The card next to the results: its picture, names and button, and a line for everything else that can be done.
const CARD: f32 = 198.0;
const LINE: f32 = 34.0;

/// What is saved as pinned in Start, ignoring any temporary drag preview.
pub fn saved_pinned(st: &State) -> Vec<String> {
    match &st.cfg.bar.start_pins {
        Some(p) => p.clone(),
        None => st.pins().to_vec(),
    }
}
/// What is shown as pinned in Start: the live drag preview if dragging, or else the saved pins.
pub fn pinned(st: &State) -> Vec<String> {
    if let Some(p) = &st.pin_preview {
        return p.clone();
    }
    saved_pinned(st)
}
/// A pin that is a folder: its name and what is in it.
pub fn folder(pin: &str) -> Option<(&str, Vec<&str>)> {
    let mut parts = pin.strip_prefix("folder:")?.split('|');
    Some((parts.next()?, parts.collect()))
}
/// Whether an app is pinned, on its own or inside a folder.
pub fn is_pinned(st: &State, id: &str) -> bool {
    pinned(st).iter().any(|p| p == id || folder(p).is_some_and(|f| f.1.contains(&id)))
}
/// The pins without this app, wherever it is.
pub fn without(pins: Vec<String>, id: &str) -> Vec<String> {
    pins.into_iter()
        .filter(|p| p != id)
        .map(|p| match folder(&p) {
            Some((name, apps)) => {
                let mut v = format!("folder:{name}");
                for a in apps.into_iter().filter(|a| *a != id) {
                    v = v + "|" + a;
                }
                v
            }
            None => p,
        })
        .collect()
}
/// The names of the folders.
pub fn folders(pins: &[String]) -> Vec<&str> {
    pins.iter().filter_map(|p| folder(p)).map(|f| f.0).collect()
}
/// The folder an app is in.
pub fn folder_of<'a>(pins: &'a [String], id: &str) -> Option<&'a str> {
    pins.iter().filter_map(|p| folder(p)).find(|f| f.1.contains(&id)).map(|f| f.0)
}
/// The pins with this app at the end of a folder, and nowhere else.
pub fn put(pins: Vec<String>, id: &str, name: &str) -> Vec<String> {
    if folder_of(&pins, id) == Some(name) || !folders(&pins).contains(&name) {
        return pins;
    }
    let mut v = without(pins, id);
    if let Some(p) = v.iter_mut().find(|p| folder(p).is_some_and(|f| f.0 == name)) {
        *p = format!("{p}|{id}");
    }
    v
}
/// The pins with this app right after the folder it was in.
pub fn take_out(pins: Vec<String>, id: &str) -> Vec<String> {
    let Some(at) = pins.iter().position(|p| folder(p).is_some_and(|f| f.1.contains(&id))) else { return pins };
    let mut v = without(pins, id);
    let at = (at + 1).min(v.len());
    v.insert(at, id.into());
    v
}
/// The apps currently listed inside folder `name`.
pub fn folder_items(pins: &[String], name: &str) -> Vec<String> {
    pins.iter()
        .find_map(|p| folder(p).filter(|f| f.0 == name).map(|f| f.1.into_iter().map(str::to_string).collect()))
        .unwrap_or_default()
}
/// Reorder `id` to slot `to` inside folder `name`, keeping all other pins untouched.
pub fn move_in_folder(mut pins: Vec<String>, name: &str, id: &str, to: usize) -> Vec<String> {
    let Some(entry) = pins.iter_mut().find(|p| folder(p).is_some_and(|f| f.0 == name)) else {
        return pins;
    };
    let mut apps: Vec<String> = folder(entry).map(|f| f.1.into_iter().map(str::to_string).collect()).unwrap_or_default();
    apps.retain(|a| a != id);
    let at = to.min(apps.len());
    apps.insert(at, id.to_string());
    let mut rebuilt = format!("folder:{name}");
    for a in apps {
        rebuilt.push('|');
        rebuilt.push_str(&a);
    }
    *entry = rebuilt;
    pins
}
/// Move or insert a folder or app `id` at slot `to` on the main pinned grid.
/// If an app was inside a folder, it is removed from that folder and placed at `to`.
pub fn move_on_grid(pins: Vec<String>, id: &str, to: usize) -> Vec<String> {
    if let Some((fname, _)) = folder(id) {
        let mut v = pins;
        let Some(from) = v.iter().position(|p| p == id || folder(p).is_some_and(|f| f.0 == fname)) else {
            return v;
        };
        let item = v.remove(from);
        let at = to.min(v.len());
        v.insert(at, item);
        return v;
    }
    let mut v = without(pins, id);
    let at = to.min(v.len());
    v.insert(at, id.to_string());
    v
}

/// What dragging `id` to body-local coordinates `(bx, by)` over a grid of width `body_w` means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PinDrop {
    /// Reorder/insert at slot index `usize` on the active grid (main pins or open folder).
    Slot(usize),
    /// Drop an app into the folder named `String` (pointer is over the centre of that folder).
    IntoFolder(String),
}

/// Resolve a pointer position inside Start's scrolled body into either a reorder slot (so neighbours
/// glide aside and leave room between them) or a drop into a folder's centre.
pub fn grid_drop(items: &[String], id: &str, open_folder: Option<&str>, body_w: f32, bx: f32, by: f32) -> Option<PinDrop> {
    let rows = items.len().div_ceil(COLS).max(1);
    let bottom = HEAD + rows as f32 * TILE;
    if body_w <= 0.0 || bx < 0.0 || bx >= body_w || by < HEAD || by >= bottom {
        return None;
    }
    let cell_w = body_w / COLS as f32;
    let col = ((bx / cell_w).floor() as usize).min(COLS - 1);
    let row = ((by - HEAD) / TILE).floor() as usize;
    let idx = row * COLS + col;
    let frac_x = ((bx - col as f32 * cell_w) / cell_w).clamp(0.0, 1.0);

    let dragging_folder = folder(id).map(|f| f.0);
    let cur_pos = items.iter().position(|p| {
        p == id || dragging_folder.is_some_and(|fname| folder(p).is_some_and(|f| f.0 == fname))
    });
    let max_slot = if cur_pos.is_some() { items.len().saturating_sub(1) } else { items.len() };

    if open_folder.is_some() || dragging_folder.is_some() {
        return Some(PinDrop::Slot(idx.min(max_slot)));
    }
    // Dragging an app on the main pinned grid: centre of a folder drops into it, edges slide it aside to place between.
    if let Some(pin) = items.get(idx) {
        if let Some((fname, _)) = folder(pin) {
            if (0.22..=0.78).contains(&frac_x) {
                return Some(PinDrop::IntoFolder(fname.to_string()));
            }
            let target = if frac_x < 0.22 {
                match cur_pos {
                    Some(cur) if cur < idx => idx.saturating_sub(1),
                    _ => idx,
                }
            } else {
                match cur_pos {
                    Some(cur) if cur < idx => idx,
                    _ => (idx + 1).min(max_slot),
                }
            };
            return Some(PinDrop::Slot(target.min(max_slot)));
        }
    }
    Some(PinDrop::Slot(idx.min(max_slot)))
}

/// The folder that is open in Start, if it is still there.
fn opened(st: &State) -> Option<(String, Vec<String>)> {
    let want = st.folder.as_deref()?;
    pinned(st).iter().find_map(|p| folder(p).filter(|f| f.0 == want).map(|f| (f.0.to_string(), f.1.iter().map(|a| a.to_string()).collect())))
}
/// The apps listed below the pins.
fn listed(st: &State) -> &[smooth_platform::apps::App] {
    if st.cfg.search.all_apps {
        &st.apps
    } else {
        &[]
    }
}
/// The newest installed apps, without the uninstallers that come along with them.
fn added(st: &State) -> Vec<String> {
    if !st.cfg.search.added {
        return vec![];
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    st.added
        .iter()
        .filter(|a| now.saturating_sub(a.1) < smooth_core::newapps::FRESH && st.apps.iter().any(|x| x.id == a.0))
        .filter(|a| {
            let name = st.app_name(&a.0).to_lowercase();
            !["uninstall", "удалить", "деинсталл"].iter().any(|w| name.contains(w))
        })
        .map(|a| a.0.clone())
        .take(6)
        .collect()
}
/// The height of their part of the list.
fn added_height(st: &State) -> f32 {
    match added(st).len() {
        0 => 0.0,
        n => 34.0 + n.div_ceil(2) as f32 * 48.0,
    }
}
const LETTER: f32 = 32.0;
const LINE_APP: f32 = 40.0;
/// The listed apps by name, under their first letters; what is not a letter goes under "#".
fn lettered(st: &State) -> Vec<(char, Vec<(String, String)>)> {
    let mut v: Vec<(String, String)> = listed(st).iter().map(|a| (st.app_name(&a.id), a.id.clone())).collect();
    v.sort_by_cached_key(|a| (a.0.chars().next().is_some_and(char::is_alphabetic), a.0.to_lowercase()));
    let mut out: Vec<(char, Vec<(String, String)>)> = vec![];
    for (name, id) in v {
        let first = name.chars().next().filter(|c| c.is_alphabetic()).and_then(|c| c.to_uppercase().next()).unwrap_or('#');
        match out.last_mut() {
            Some(g) if g.0 == first => g.1.push((name, id)),
            _ => out.push((first, vec![(name, id)])),
        }
    }
    out
}
/// How far down the body the apps under this letter begin.
pub fn letter_at(st: &State, letter: char) -> f32 {
    let mut y = 30.0 + pinned(st).len().div_ceil(COLS).max(1) as f32 * TILE + added_height(st) + 34.0;
    if recent(st) > 0 {
        y += 34.0 + recent(st).div_ceil(2) as f32 * 48.0;
    }
    for (l, apps) in lettered(st) {
        if l == letter {
            break;
        }
        y += LETTER + apps.len() as f32 * LINE_APP;
    }
    // A little air above, where the list fades out.
    y - 20.0
}
/// All the letters to choose from; those without apps are faint.
fn letters(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let have: Vec<char> = lettered(st).iter().map(|g| g.0).collect();
    let mut all: Vec<char> = std::iter::once('#').chain('A'..='Z').chain('\u{410}'..='\u{42f}').collect();
    let others: Vec<char> = have.iter().copied().filter(|l| !all.contains(l)).collect();
    all.extend(others);
    let mut head = a.cut_top(30.0).inset(6.0, 0.0);
    let back = head.cut_left(34.0);
    ui.center("\u{2190}", back, 17.0, 600, c.text);
    ui.spot(back, tr("Close"), 10.0, Act::Letters(false));
    ui.text(tr("All apps"), head, 14.0, 600, c.text);
    a.cut_top(8.0);
    let h = (a.h / all.len().div_ceil(8) as f32).min(44.0);
    for row in all.chunks(8) {
        for (l, r) in row.iter().zip(a.cut_top(h).columns(8, 4.0)) {
            let q = r.inset(2.0, 2.0);
            let on = have.contains(l);
            if on {
                ui.p.fill(q, 8.0, c.track);
                ui.spot(q, &l.to_string(), 8.0, Act::Letter(*l));
            }
            ui.center(&l.to_string(), q, 14.0, 600, if on { c.text } else { c.faint });
        }
    }
}
fn searching(st: &State) -> bool {
    !st.draft(Field::Search).trim().is_empty()
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    if searching(st) {
        let list = (st.results.len().min(ROWS) as f32 * ROW).max(CARD + 3.0 * LINE);
        // Enough for any of them, so that it stays as it is while going through the list.
        let list = st.results.iter().take(ROWS).map(|h| CARD + h.more.len() as f32 * LINE).fold(list, f32::max);
        return (800.0f32.min(ctx.w - 24.0), PAD + 48.0 + 12.0 + list + 12.0 + 20.0 + PAD);
    }
    let pins = pinned(st).len().div_ceil(COLS).clamp(1, 3) as f32;
    let recent = if st.cfg.search.recent { st.recent.len().min(6).div_ceil(2) as f32 } else { 0.0 };
    // Pins, recent files and the beginning of all apps, so that it is clear there is more below.
    let apps = if listed(st).is_empty() { 0.0 } else { 34.0 + 2.4 * TILE };
    let list = 30.0 + pins * TILE + added_height(st) + if recent > 0.0 { 34.0 + recent * 48.0 } else { 0.0 } + apps;
    (640.0, (PAD + 48.0 + 12.0 + list + 10.0 + 40.0 + PAD).min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let top = a.cut_top(48.0);
    ui.field(top, Field::Search, tr("Search apps, files and the web"), Some(g::SEARCH), 15.0);
    a.cut_top(12.0);
    if searching(st) {
        return results(ui, a);
    }
    let mut foot = a.cut_bottom(40.0);
    a.cut_bottom(10.0);
    if let Some((_, apps)) = opened(st) {
        ui.out.body = Some((a, 30.0 + apps.len().div_ceil(COLS).max(1) as f32 * TILE));
    }
    let list = 30.0
        + pinned(st).len().div_ceil(COLS).max(1) as f32 * TILE
        + added_height(st)
        + if recent(st) > 0 { 34.0 + recent(st).div_ceil(2) as f32 * 48.0 } else { 0.0 }
        + if listed(st).is_empty() { 0.0 } else { 34.0 + lettered(st).len() as f32 * LETTER + listed(st).len() as f32 * LINE_APP };
    if opened(st).is_none() {
        // The letters fit without scrolling.
        ui.out.body = Some((a, if st.letters { a.h } else { list }));
    }

    let me = foot.cut_left(260.0);
    let pic = rect(me.x, me.cy() - 15.0, 30.0, 30.0);
    ui.p.fill(pic, 15.0, c.accent);
    let name = if st.user.is_empty() { &st.cfg.general.name } else { &st.user };
    let initial: String = name.chars().next().unwrap_or('S').to_uppercase().collect();
    ui.center(&initial, pic, 13.5, 600, c.on_accent);
    ui.text(name, rect(pic.right() + 10.0, me.y, me.w - 40.0, me.h), 13.0, 600, c.text);
    ui.spot(me.inset(-4.0, 1.0), tr("Account settings"), 16.0, Act::Url("ms-settings:yourinfo".into()));
    for (gl, l, act) in [
        // Behind a menu, so that no single click turns the computer off.
        (g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power))),
        (g::LOCK, tr("Lock"), st.session_act(Session::Lock)),
        (g::SETTINGS, tr("Windows settings"), Act::Url("ms-settings:".into())),
    ] {
        let b = foot.cut_right(40.0);
        ui.icon_button(b.center(36.0, 36.0), gl, l, act).tip = Some(l.into());
    }
}
fn recent(st: &State) -> usize {
    if st.cfg.search.recent {
        st.recent.len().min(6)
    } else {
        0
    }
}

/// The size of an app on the pointer.
pub const LIFTED: (f32, f32) = (60.0, 60.0);
pub fn lifted(ui: &mut Ui) {
    let Some(id) = ui.st.lifted.as_deref() else { return };
    if let Some((_, apps)) = folder(id) {
        folder_picture(ui, ui.p.area().center(48.0, 48.0), &apps);
        return;
    }
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    ui.start_app(key, ui.p.area().center(40.0, 40.0));
}

fn tile(ui: &mut Ui, r: Rect, id: &str) {
    let name = ui.st.app_name(id);
    let q = r.inset(4.0, 3.0);
    let s = ui.spot(q, &name, 16.0, Act::Launch(id.into()));
    s.alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    s.drag = Some(id.into());
    let lifted = ui.st.lifted.as_deref() == Some(id);
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    let icon = if lifted { None } else { ui.st.start_icon(key) };
    ui.out.sprites.push(Sprite {
        key: format!("start-pin:{id}"),
        r,
        draw: Drawn::PinTile { icon, name, lifted },
        magnify: false,
    });
}

/// A folder among the pins: the first four of its apps in a square, and its name.
fn folder_tile(ui: &mut Ui, r: Rect, pin: &str, name: &str, apps: &[&str]) {
    let q = r.inset(4.0, 3.0);
    ui.spot(q, name, 16.0, Act::Folder(Some(name.into()))).drag = Some(pin.into());
    let lifted = ui.st.lifted.as_deref().is_some_and(|l| l == pin || folder(l).is_some_and(|f| f.0 == name));
    let icons = if lifted {
        vec![]
    } else {
        apps.iter()
            .take(4)
            .map(|id| {
                let key = ui.st.cfg.bar.icons.get(*id).map_or(*id, |s| s.as_str());
                (ui.st.start_icon(key), ui.st.app_name(id))
            })
            .collect()
    };
    ui.out.sprites.push(Sprite {
        key: format!("start-folder:{name}"),
        r,
        draw: Drawn::FolderTile { name: name.into(), icons, lifted },
        magnify: false,
    });
}

fn folder_picture(ui: &mut Ui, back: Rect, apps: &[&str]) {
    ui.p.fill(back, 12.0, ui.c.track);
    if apps.is_empty() {
        ui.p.icon(g::FOLDER, back, 24.0, ui.c.dim);
    }
    for (n, id) in apps.iter().take(4).enumerate() {
        let key = ui.st.cfg.bar.icons.get(*id).map_or(*id, |s| s.as_str());
        ui.start_app(key, rect(back.x + 6.0 + (n % 2) as f32 * 19.0, back.y + 6.0 + (n / 2) as f32 * 19.0, 17.0, 17.0));
    }
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    if st.letters {
        return letters(ui, a);
    }
    if let Some((name, apps)) = opened(st) {
        let mut head = a.cut_top(30.0).inset(6.0, 0.0);
        let whole = head;
        let back = head.cut_left(34.0);
        // An app that is let go on this line leaves the folder.
        let out = st.lifted.is_some();
        if out {
            ui.p.fill(whole, 10.0, c.track);
        }
        ui.center("\u{2190}", back, 17.0, 600, c.text);
        ui.spot(if out { whole } else { back }, &name, 10.0, Act::Folder(None));
        ui.text(if out { tr("Hold here to go back or drop to ungroup") } else { &name }, head, 14.0, 600, if out { c.accent } else { c.text });
        for row in apps.chunks(COLS) {
            for (id, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
                tile(ui, r, id);
            }
        }
        return;
    }
    let saved = saved_pinned(st);
    let pins = pinned(st);
    let header = a.cut_top(30.0).inset(6.0, 0.0);
    if st.lifted.as_deref().is_some_and(|id| folder_of(&saved, id).is_some()) {
        let hint = tr("Drop here to ungroup or on another folder to move");
        ui.text(hint, header, 13.0, 600, c.accent);
        ui.spot(header, hint, 10.0, Act::Folder(None));
    } else {
        ui.text(tr("Pinned"), header, 13.0, 600, c.dim);
    }
    if pins.is_empty() {
        ui.text(tr("Right-click an app to pin it here"), a.cut_top(TILE).inset(6.0, 0.0), 13.0, 400, c.faint);
    }
    for row in pins.chunks(COLS) {
        for (id, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
            match folder(id) {
                Some((name, apps)) => folder_tile(ui, r, id, name, &apps),
                None => tile(ui, r, id),
            }
        }
    }
    let new = added(st);
    if !new.is_empty() {
        ui.text(tr("Recently added"), a.cut_top(34.0).inset(6.0, 0.0), 13.0, 600, c.dim);
        for row in new.chunks(2) {
            for (id, mut r) in row.iter().zip(a.cut_top(48.0).columns(2, 6.0)) {
                r = r.inset(2.0, 2.0);
                let name = st.app_name(id);
                let s = ui.spot(r, &name, 12.0, Act::Launch(id.clone()));
                s.alt = Act::Open(What::Menu(Menu::StartApp(id.clone())));
                s.drag = Some(id.clone());
                r.cut_left(8.0);
                let key = st.cfg.bar.icons.get(id).map_or(id.as_str(), |s| s.as_str());
                ui.start_app(key, r.cut_left(28.0).center(26.0, 26.0));
                r.cut_left(10.0);
                ui.text(&name, r, 12.5, 400, c.text);
            }
        }
    }
    if recent(st) > 0 {
        ui.text(tr("Recent"), a.cut_top(34.0).inset(6.0, 0.0), 13.0, 600, c.dim);
        for row in st.recent[..recent(st)].chunks(2) {
            for ((name, path), mut r) in row.iter().zip(a.cut_top(48.0).columns(2, 6.0)) {
                r = r.inset(2.0, 2.0);
                ui.spot(r, name, 12.0, Act::Url(path.clone())).alt = Act::Open(What::Menu(Menu::File(path.clone())));
                r.cut_left(8.0);
                ui.picture(&IconRef::File(path.clone()), r.cut_left(28.0).center(26.0, 26.0));
                r.cut_left(10.0);
                ui.text(name, r, 12.5, 400, c.text);
            }
        }
    }
    // The list takes a moment after the start.
    if !listed(st).is_empty() {
        ui.text(tr("All apps"), a.cut_top(34.0).inset(6.0, 0.0), 13.0, 600, c.dim);
    }
    for (letter, apps) in lettered(st) {
        let head = a.cut_top(LETTER);
        ui.spot(rect(head.x + 4.0, head.y + 2.0, 40.0, head.h - 4.0), &letter.to_string(), 8.0, Act::Letters(true));
        ui.text(&letter.to_string(), head.inset(16.0, 0.0), 13.0, 600, c.dim);
        for (name, id) in apps {
            let q = a.cut_top(LINE_APP).inset(2.0, 1.0);
            let s = ui.spot(q, &name, 10.0, Act::Launch(id.clone()));
            s.alt = Act::Open(What::Menu(Menu::StartApp(id.clone())));
            s.drag = Some(id.clone());
            let mut r = q.inset(12.0, 0.0);
            let key = ui.st.cfg.bar.icons.get(&id).map_or(id.as_str(), |s| s.as_str());
            ui.start_app(key, r.cut_left(28.0).center(24.0, 24.0));
            r.cut_left(14.0);
            ui.text(&name, r, 13.0, 400, ui.c.text);
        }
    }
}

// The card's Open button has the same action, but keeps its own hover.
pub fn result_row(act: &Act, role: Role) -> Option<usize> {
    match (act, role) {
        (Act::Result(i), Role::Radio(_)) => Some(*i),
        _ => None,
    }
}

#[test]
fn only_search_rows_share_the_selection_highlight() {
    let act = Act::Result(2);
    assert_eq!(result_row(&act, Role::Radio(false)), Some(2));
    assert_eq!(result_row(&act, Role::Radio(true)), Some(2));
    assert_eq!(result_row(&act, Role::Button), None);
    assert_eq!(result_row(&Act::None, Role::Radio(false)), None);
}

fn results(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut foot = a.cut_bottom(20.0);
    for (key, what) in [("Enter", tr("Open")), ("Ctrl + Enter", tr("As administrator")), ("↑ ↓", tr("Choose")), ("Esc", tr("Close"))] {
        let w = ui.p.measure(key, 11.0, 600) + 12.0;
        let k = foot.cut_left(w);
        ui.p.fill(k, 6.0, c.track);
        ui.center(key, k, 11.0, 600, c.dim);
        foot.cut_left(7.0);
        let w = ui.p.measure(what, 11.5, 400) + 18.0;
        ui.text(what, foot.cut_left(w), 11.5, 400, c.faint);
    }
    a.cut_bottom(12.0);
    let mut side = a.cut_right(a.w * 0.4);
    a.cut_right(14.0);
    if st.results.is_empty() {
        ui.empty(a, g::SEARCH, tr("Nothing found"), st.draft(Field::Search));
        return;
    }
    for (i, h) in st.results.iter().take(ROWS).enumerate() {
        let r = a.cut_top(ROW);
        let q = r.inset(0.0, 1.5);
        if i == st.selected {
            ui.out.ring = Some((q, 13.0));
        }
        let s = ui.spot(q, &format!("{}. {}", h.title, h.kind), 13.0, Act::Result(i));
        s.role = Role::Radio(i == st.selected);
        s.alt = match (&h.act, &h.icon) {
            (Act::Launch(id), _) => Act::Open(What::Menu(Menu::StartApp(id.clone()))),
            (_, IconRef::File(p)) => Act::Open(What::Menu(Menu::File(p.clone()))),
            _ => Act::None,
        };
        let mut r = q.inset(10.0, 0.0);
        match &h.icon {
            IconRef::App(k) => ui.start_app(k, r.cut_left(30.0).center(28.0, 28.0)),
            i => ui.picture(i, r.cut_left(30.0).center(28.0, 28.0)),
        }
        r.cut_left(12.0);
        let w = ui.p.measure(h.kind, 11.5, 400) + 4.0;
        ui.right(h.kind, r.cut_right(w), 11.5, 400, c.faint);
        r.cut_right(8.0);
        if h.sub.is_empty() {
            ui.text(&h.title, r, 13.5, 600, c.text);
        } else {
            ui.text(&h.title, rect(r.x, r.y + 5.0, r.w, 20.0), 13.5, 600, c.text);
            ui.text(&h.sub, rect(r.x, r.y + 24.0, r.w, 17.0), 11.5, 400, c.dim);
        }
    }
    let Some(h) = st.results.get(st.selected) else { return };
    ui.card(side);
    side = side.inset(14.0, 16.0);
    let file = matches!(h.icon, IconRef::File(_));
    let pic = side.cut_top(if file { 76.0 } else { 62.0 });
    match &h.icon {
        IconRef::File(p) => ui.picture(&IconRef::File(format!("preview:{p}")), pic.center(110.0, 72.0)),
        IconRef::App(k) => ui.start_app(k, pic.center(58.0, 58.0)),
        i => ui.picture(i, pic.center(58.0, 58.0)),
    }
    side.cut_top(10.0);
    ui.center(&h.title, side.cut_top(24.0), 16.0, 600, c.text);
    ui.center(if h.sub.is_empty() { h.kind } else { &h.sub }, side.cut_top(20.0), 12.0, 400, c.dim);
    side.cut_top(12.0);
    ui.button(side.cut_top(36.0), None, tr("Open"), Kind::Primary, Act::Result(st.selected));
    for (gl, l, act) in &h.more {
        if side.h < LINE {
            break;
        }
        side.cut_top(2.0);
        let mut r = side.cut_top(32.0);
        let bad = *gl == g::DELETE;
        ui.spot(r, l, 10.0, act.clone());
        r.cut_left(10.0);
        ui.p.icon(*gl, r.cut_left(18.0), 14.0, if bad { c.bad } else { c.dim });
        r.cut_left(10.0);
        ui.text(l, r, 13.0, 400, if bad { c.bad } else { c.text });
    }
}

#[test]
fn an_app_goes_into_a_folder_and_comes_out_again() {
    let v = |p: &[&str]| p.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let pins = v(&["folder:Games|a|b", "c", "folder:Empty", "d"]);
    assert_eq!(folders(&pins), ["Games", "Empty"]);
    assert_eq!((folder_of(&pins, "b"), folder_of(&pins, "c")), (Some("Games"), None));
    // From the pins, from another folder, and one that was not pinned at all.
    assert_eq!(put(pins.clone(), "c", "Games"), v(&["folder:Games|a|b|c", "folder:Empty", "d"]));
    assert_eq!(put(pins.clone(), "a", "Empty"), v(&["folder:Games|b", "c", "folder:Empty|a", "d"]));
    assert_eq!(put(pins.clone(), "new", "Empty"), v(&["folder:Games|a|b", "c", "folder:Empty|new", "d"]));
    let two = v(&["folder:Games|a", "folder:Tools|c"]);
    assert_eq!(put(two, "a", "Tools"), v(&["folder:Games", "folder:Tools|c|a"]));
    // Nothing gets lost when it is there already or the folder is gone.
    assert_eq!(put(pins.clone(), "a", "Games"), pins);
    assert_eq!(put(pins.clone(), "c", "Gone"), pins);
    assert_eq!(take_out(pins.clone(), "a"), v(&["folder:Games|b", "a", "c", "folder:Empty", "d"]));
    assert_eq!(take_out(pins.clone(), "c"), pins);
}

#[cfg(test)]
pub fn folder_move(pins: &[String], id: &str, target: &str) -> Option<(usize, usize)> {
    if id == target || !id.starts_with("folder:") { return None; }
    Some((pins.iter().position(|p| p == id)?, pins.iter().position(|p| p == target)?))
}

#[test]
fn folders_reorder_as_whole_pins() {
    let a = "folder:Games|a|b";
    let b = "folder:Work";
    let pins = [a, "c", b].map(String::from);
    assert_eq!(folder_move(&pins, a, b), Some((0, 2)));
    assert_eq!(folder_move(&pins, b, "c"), Some((2, 1)));
    assert_eq!(folder_move(&pins, a, "a"), None);
    assert_eq!(folder_move(&pins, a, a), None);
    assert_eq!(folder_move(&pins, "c", b), None);
}

#[test]
fn start_apps_and_folders_slide_aside_to_insert_between() {
    let v = |p: &[&str]| p.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    // Reorder inside an open folder (e.g. dragging Raft between Borderless and tequila).
    let pins = v(&["folder:Games|a|b|c|d", "x"]);
    assert_eq!(move_in_folder(pins.clone(), "Games", "d", 1), v(&["folder:Games|a|d|b|c", "x"]));
    assert_eq!(move_in_folder(pins.clone(), "Games", "a", 2), v(&["folder:Games|b|c|a|d", "x"]));

    // Reorder folders and apps on the main grid, including pulling an app out of a folder into a slot.
    let grid = v(&["folder:Games|a|b", "folder:Work|w", "c"]);
    assert_eq!(move_on_grid(grid.clone(), "folder:Games|a|b", 1), v(&["folder:Work|w", "folder:Games|a|b", "c"]));
    assert_eq!(move_on_grid(grid.clone(), "c", 1), v(&["folder:Games|a|b", "c", "folder:Work|w"]));
    assert_eq!(move_on_grid(grid.clone(), "a", 1), v(&["folder:Games|b", "a", "folder:Work|w", "c"]));

    // Geometry: centre of a folder drops into it, left/right edges slide it aside so an app lands between folders.
    let w = 600.0; // 6 columns of 100.0
    assert_eq!(grid_drop(&grid, "c", None, w, 150.0, 50.0), Some(PinDrop::IntoFolder("Work".into())));
    assert_eq!(grid_drop(&grid, "c", None, w, 110.0, 50.0), Some(PinDrop::Slot(1)));
    assert_eq!(grid_drop(&grid, "c", None, w, 190.0, 50.0), Some(PinDrop::Slot(2)));
    // Once `c` has moved into slot 1, staying at x=110 keeps slot 1 without oscillating.
    let shifted = move_on_grid(grid.clone(), "c", 1);
    assert_eq!(grid_drop(&shifted, "c", None, w, 110.0, 50.0), Some(PinDrop::Slot(1)));
    // Dragging a folder never drops into another folder — it always slides neighbours aside.
    assert_eq!(grid_drop(&grid, "folder:Games|a|b", None, w, 150.0, 50.0), Some(PinDrop::Slot(1)));
    // Inside an open folder, any tile position is a reorder slot.
    let inside = v(&["a", "b", "c", "d"]);
    assert_eq!(grid_drop(&inside, "d", Some("Games"), w, 150.0, 50.0), Some(PinDrop::Slot(1)));
    // Above the grid (header row) returns None so the back/ungroup header takes precedence.
    assert_eq!(grid_drop(&inside, "d", Some("Games"), w, 150.0, 15.0), None);
}

#[cfg(test)]
#[test]
fn each_part_of_start_goes_away_with_its_own_switch() {
    use windows::Win32::System::WinRT::*;
    let _ = unsafe { RoInitialize(RO_INIT_SINGLETHREADED) };
    let _queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })
    };
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: true, accent: None };
    let mut st = State::new(Default::default(), look);
    st.apps = vec![smooth_platform::apps::App { id: "new".into(), name: "New".into(), ..Default::default() }];
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    st.added = vec![("new".into(), now)];
    st.recent = vec![("a.txt".into(), "C:\\a.txt".into())];
    let parts = |st: &State| (added(st).len(), added_height(st) > 0.0, recent(st), listed(st).len());
    assert_eq!(parts(&st), (1, true, 1, 1));
    st.cfg.search.added = false;
    assert_eq!(parts(&st), (0, false, 1, 1));
    st.cfg.search.recent = false;
    assert_eq!(parts(&st), (0, false, 0, 1));
    st.cfg.search.added = true;
    st.cfg.search.all_apps = false;
    assert_eq!(parts(&st), (1, true, 0, 0));
}
