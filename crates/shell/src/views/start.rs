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
/// Whether an app is pinned in a specific pin list, on its own or inside a folder.
pub fn is_pinned_in(pins: &[String], id: &str) -> bool {
    pins.iter().any(|p| p == id || folder(p).is_some_and(|f| f.1.contains(&id)))
}
/// Whether an app is pinned, on its own or inside a folder.
pub fn is_pinned(st: &State, id: &str) -> bool {
    is_pinned_in(&pinned(st), id)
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
/// A header or menu release has no chosen cell. Leave the other pins where they are.
pub fn take_out(pins: Vec<String>, id: &str) -> Vec<String> {
    if folder_of(&pins, id).is_none() {
        return pins;
    }
    let mut v = without(pins, id);
    v.push(id.into());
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

/// Why a folder rename cannot be accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenameError {
    Empty,
    Invalid,
    Taken,
    Missing,
}

impl RenameError {
    pub fn hint(self) -> &'static str {
        match self {
            RenameError::Taken => tr("This name is taken"),
            RenameError::Invalid => tr("Name cannot contain |"),
            RenameError::Empty | RenameError::Missing => "",
        }
    }
}

/// One-shot landing state so a dropped app icon flies smoothly into its new folder slot.
#[derive(Clone, Debug)]
pub struct PinLand {
    pub folder: String,
    pub from_app: Option<String>,
    pub from: (f32, f32),
    pub slot: usize,
    pub app: String,
}

impl PinLand {
    /// Only the first four apps stay on the plate. Later ones sink into its centre
    /// at the same size, even though they start smaller when a folder is ungrouped.
    pub fn target(&self, tile: Rect) -> Rect {
        let back = folder_back(tile);
        if self.slot < 4 {
            folder_slot(back, self.slot)
        } else {
            let mini = folder_slot(back, 0);
            back.center(mini.w, mini.h)
        }
    }
}

pub fn folder_back(tile: Rect) -> Rect {
    rect(tile.cx() - 24.0, tile.y + 11.0, 48.0, 48.0)
}

/// The same picture for drawing, landing and leaving, in the scroller's coordinates.
pub fn folder_slot(back: Rect, slot: usize) -> Rect {
    if slot < 4 {
        rect(back.x + 6.0 + (slot % 2) as f32 * 19.0, back.y + 6.0 + (slot / 2) as f32 * 19.0, 17.0, 17.0)
    } else {
        back.center(10.0, 10.0)
    }
}

/// One-shot handoff from the pointer to a Start tile.
#[derive(Clone, Debug, PartialEq)]
pub struct PinOut {
    pub app: String,
    /// Release point in the destination main body's scrolled coordinates.
    pub from: (f32, f32),
}

/// The lifted card stays centred on this desktop pixel for the whole fade.
#[derive(Clone, Debug, PartialEq)]
pub struct PinMelt {
    pub app: String,
    pub at: (i32, i32),
}

/// Planned flight trajectory in body-viewport coordinates (logical units, before scale).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PinFlightPlan {
    pub start: (f32, f32),
    pub end: (f32, f32),
    /// Whether the destination tile's icon is inside the visible scroll viewport.
    pub visible: bool,
}

/// Compute start and end icon centres for an app flying from a list or folder
/// onto `tile` without changing `scroll`. When `tile` is outside the visible scroll viewport, `end`
/// aims for the nearest viewport edge and `visible` is `false` so the icon fades out there.
pub fn plan_pin_flight(from: (f32, f32), tile: Rect, scroll: f32, view_h: f32) -> PinFlightPlan {
    let q = tile.inset(4.0, 3.0);
    let pic = rect(q.cx() - 20.0, q.y + 12.0, 40.0, 40.0);
    let start = (from.0, from.1 - scroll);
    let visible = pic.bottom() > scroll + 4.0 && pic.y < scroll + view_h - 4.0;
    let end_y = if visible {
        pic.cy() - scroll
    } else if pic.bottom() <= scroll + 4.0 {
        12.0f32.min(view_h * 0.5)
    } else {
        (view_h - 12.0).max(view_h * 0.5)
    };
    PinFlightPlan { start, end: (pic.cx(), end_y), visible }
}

/// Whether `pins` already has a folder with this name (case-insensitive).
pub fn has_folder(pins: &[String], name: &str) -> bool {
    let want = name.trim().to_lowercase();
    !want.is_empty() && folders(pins).iter().any(|f| f.to_lowercase() == want)
}

/// Next free default name built from `base`: `base`, `base 2`, `base 3`, …
pub fn next_folder_name_with(pins: &[String], base: &str) -> String {
    let base = base.trim();
    let base = if base.is_empty() || base.contains('|') { "Folder" } else { base };
    if !has_folder(pins, base) {
        return base.to_string();
    }
    for n in 2usize.. {
        let candidate = format!("{base} {n}");
        if !has_folder(pins, &candidate) {
            return candidate;
        }
    }
    unreachable!()
}

/// Next free default folder name in the active UI language ("Папка" / "Folder", then "… 2", "… 3").
pub fn next_folder_name(pins: &[String]) -> String {
    next_folder_name_with(pins, tr("Folder"))
}

/// Create a new folder in place of `target` containing `[target, dragged]`.
/// Removes `dragged` from its previous place (main grid or another folder).
/// Refuses folder-on-folder, app-on-self, missing target, or invalid/duplicate name.
pub fn make_folder(pins: Vec<String>, target: &str, dragged: &str, name: &str) -> Option<(Vec<String>, String)> {
    let name = name.trim();
    if target.is_empty()
        || dragged.is_empty()
        || target == dragged
        || folder(target).is_some()
        || folder(dragged).is_some()
        || name.is_empty()
        || name.contains('|')
        || name.chars().any(char::is_control)
        || has_folder(&pins, name)
    {
        return None;
    }
    if !pins.iter().any(|p| p == target) {
        return None;
    }
    let mut v = without(pins, dragged);
    let pos = v.iter().position(|p| p == target)?;
    v[pos] = format!("folder:{name}|{target}|{dragged}");
    Some((v, name.to_string()))
}

/// Rename folder `old_name` to `new_raw`, keeping all apps and order intact.
pub fn rename_folder(pins: Vec<String>, old_name: &str, new_raw: &str) -> Result<(Vec<String>, String), RenameError> {
    let new_name = new_raw.trim();
    if new_name.is_empty() {
        return Err(RenameError::Empty);
    }
    if new_name.contains('|') || new_name.chars().any(char::is_control) {
        return Err(RenameError::Invalid);
    }
    let Some(pos) = pins.iter().position(|p| folder(p).is_some_and(|f| f.0 == old_name)) else {
        return Err(RenameError::Missing);
    };
    let lower = new_name.to_lowercase();
    if pins.iter().enumerate().any(|(i, p)| i != pos && folder(p).is_some_and(|f| f.0.to_lowercase() == lower)) {
        return Err(RenameError::Taken);
    }
    let apps: Vec<String> = folder(&pins[pos])
        .map(|f| f.1.into_iter().map(str::to_string).collect())
        .unwrap_or_default();
    let mut rebuilt = format!("folder:{new_name}");
    for a in apps {
        rebuilt.push('|');
        rebuilt.push_str(&a);
    }
    let mut v = pins;
    v[pos] = rebuilt;
    Ok((v, new_name.to_string()))
}

/// Dissolve folder `name`, putting its apps in the exact same order at the folder's position.
/// Nothing is dropped or duplicated.
pub fn ungroup_folder(pins: Vec<String>, name: &str) -> Vec<String> {
    let Some(pos) = pins.iter().position(|p| folder(p).is_some_and(|f| f.0 == name)) else {
        return pins;
    };
    let apps: Vec<String> = folder(&pins[pos])
        .map(|f| f.1.into_iter().filter(|a| !a.is_empty()).map(str::to_string).collect())
        .unwrap_or_default();
    let mut v = pins;
    v.remove(pos);
    let mut at = pos;
    for app in apps {
        if !is_pinned_in(&v, &app) {
            v.insert(at, app);
            at += 1;
        }
    }
    v
}

/// What dragging `id` to body-local coordinates `(bx, by)` over a grid of width `body_w` means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PinDrop {
    /// Reorder/insert at slot index `usize` on the active grid (main pins or open folder).
    Slot(usize),
    /// Drop an app into the folder named `String` (pointer is over the centre of that folder).
    IntoFolder(String),
    /// Drop an app onto another pinned app `String` to create a new folder in its place.
    MakeFolder(String),
}

/// Centre hit band when entering a folder or merge target (fraction of cell width/height).
const ENTER_X: (f32, f32) = (0.25, 0.75);
const ENTER_Y: (f32, f32) = (0.14, 0.86);
/// Wider band kept while already targeting that same cell, preventing jitter on the boundary.
const STAY_X: (f32, f32) = (0.17, 0.83);
const STAY_Y: (f32, f32) = (0.06, 0.94);

pub fn grid_bottom(count: usize) -> f32 {
    HEAD + count.div_ceil(COLS).max(1) as f32 * TILE
}

pub fn unpin_preview(saved: &[String], id: &str, from_grid: bool, point: Option<(f32, f32, f32)>) -> Option<Vec<String>> {
    let (x, y, width) = point?;
    (from_grid && !id.starts_with("folder:") && x >= 0.0 && x < width && y >= grid_bottom(saved.len())
        && saved.iter().any(|p| p == id)).then(|| without(saved.to_vec(), id))
}

/// Resolve a pointer position inside Start's scrolled body against the unshifted base grid `items`,
/// with boundary hysteresis given `prev`.
pub fn grid_drop_with(
    items: &[String],
    id: &str,
    open_folder: Option<&str>,
    body_w: f32,
    bx: f32,
    by: f32,
    prev: Option<&PinDrop>,
) -> Option<PinDrop> {
    let bottom = grid_bottom(items.len());
    if body_w <= 0.0 || bx < 0.0 || bx >= body_w || by < HEAD || by >= bottom {
        return None;
    }
    let cell_w = body_w / COLS as f32;
    let col = ((bx / cell_w).floor() as usize).min(COLS - 1);
    let row = ((by - HEAD) / TILE).floor() as usize;
    let idx = row * COLS + col;
    let frac_x = ((bx - col as f32 * cell_w) / cell_w).clamp(0.0, 1.0);
    let frac_y = ((by - HEAD - row as f32 * TILE) / TILE).clamp(0.0, 1.0);

    let dragging_folder = folder(id).map(|f| f.0);
    let cur_pos = items.iter().position(|p| {
        p == id || dragging_folder.is_some_and(|fname| folder(p).is_some_and(|f| f.0 == fname))
    });
    let max_slot = if cur_pos.is_some() { items.len().saturating_sub(1) } else { items.len() };

    if open_folder.is_some() || dragging_folder.is_some() {
        return Some(PinDrop::Slot(idx.min(max_slot)));
    }
    let edge_slot = |idx: usize| {
        let target = if frac_x < 0.5 {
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
        PinDrop::Slot(target.min(max_slot))
    };
    // Dragging an app on the main pinned grid: centre of a folder drops into it,
    // centre of another pinned app forms a new folder, edges slide neighbours aside.
    if let Some(pin) = items.get(idx) {
        if let Some((fname, _)) = folder(pin) {
            let holding = matches!(prev, Some(PinDrop::IntoFolder(p)) if p == fname);
            let ((x0, x1), (y0, y1)) = if holding { (STAY_X, STAY_Y) } else { (ENTER_X, ENTER_Y) };
            if (x0..=x1).contains(&frac_x) && (y0..=y1).contains(&frac_y) {
                return Some(PinDrop::IntoFolder(fname.to_string()));
            }
            return Some(edge_slot(idx));
        }
        if pin == id {
            return Some(PinDrop::Slot(cur_pos.unwrap_or(idx).min(max_slot)));
        }
        let holding = matches!(prev, Some(PinDrop::MakeFolder(p)) if p == pin);
        let ((x0, x1), (y0, y1)) = if holding { (STAY_X, STAY_Y) } else { (ENTER_X, ENTER_Y) };
        if (x0..=x1).contains(&frac_x) && (y0..=y1).contains(&frac_y) {
            return Some(PinDrop::MakeFolder(pin.clone()));
        }
        return Some(edge_slot(idx));
    }
    Some(PinDrop::Slot(idx.min(max_slot)))
}

/// Resolve a pointer position inside Start's scrolled body into either a reorder slot (so neighbours
/// glide aside and leave room between them), a drop into a folder's centre, or forming a new folder.
#[cfg(test)]
pub fn grid_drop(items: &[String], id: &str, open_folder: Option<&str>, body_w: f32, bx: f32, by: f32) -> Option<PinDrop> {
    grid_drop_with(items, id, open_folder, body_w, bx, by, None)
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

pub fn showing_pins(st: &State) -> bool {
    st.folder.is_none() && !st.letters && !st.search_recents && !searching(st)
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    if searching(st) {
        let list = (st.results.len().min(ROWS) as f32 * ROW).max(CARD + 3.0 * LINE);
        // Enough for any of them, so that it stays as it is while going through the list.
        let list = st.results.iter().take(ROWS).map(|h| CARD + h.more.len() as f32 * LINE).fold(list, f32::max);
        return (800.0f32.min(ctx.w - 24.0), PAD + 48.0 + 12.0 + list + 12.0 + 20.0 + PAD);
    }
    let pins = layout_count(st).div_ceil(COLS).clamp(1, 3) as f32;
    let recent = if st.cfg.search.recent { st.recent.len().min(6).div_ceil(2) as f32 } else { 0.0 };
    // Pins, recent files and the beginning of all apps, so that it is clear there is more below.
    let apps = if listed(st).is_empty() { 0.0 } else { 34.0 + 2.4 * TILE };
    let list = 30.0 + pins * TILE + added_height(st) + if recent > 0.0 { 34.0 + recent * 48.0 } else { 0.0 } + apps;
    (640.0, (PAD + 48.0 + 12.0 + list + 10.0 + 40.0 + PAD).min(ctx.h - 24.0))
}

// Keep the viewport and scroll range stable while the preview closes a row.
fn layout_count(st: &State) -> usize {
    let count = pinned(st).len();
    if st.lifted.is_some() { count.max(saved_pinned(st).len()) } else { count }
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
    let total = if st.search_recents {
        let mut head = a.cut_top(HEAD).inset(6.0, 0.0);
        let back = head.cut_left(34.0);
        ui.center("\u{2190}", back, 17.0, 600, c.text);
        ui.spot(back, tr("Back"), 10.0, Act::SearchBack);
        let ru = smooth_core::i18n::russian();
        let enabled = st.cfg.search.remember;
        if enabled && !st.results.is_empty() {
            let clear = if ru { tr("Clear recent searches") } else { "Clear" };
            ui.button(head.cut_right(94.0), None, clear, Kind::Quiet, Act::ClearRecentSearches);
        }
        ui.text(if ru { tr("Recent searches") } else { tr("Recent") }, head, 14.0, 600, c.text);
        a.cut_top(6.0);
        if enabled && !st.results.is_empty() {
            (st.results.len() as f32 * ROW).max(a.h)
        } else {
            a.h
        }
    } else if st.letters {
        a.h
    } else if let Some((_, apps)) = opened(st) {
        HEAD + apps.len().div_ceil(COLS).max(1) as f32 * TILE
    } else {
        grid_bottom(layout_count(st))
            + added_height(st)
            + if recent(st) > 0 { 34.0 + recent(st).div_ceil(2) as f32 * 48.0 } else { 0.0 }
            + if listed(st).is_empty() { 0.0 } else { 34.0 + lettered(st).len() as f32 * LETTER + listed(st).len() as f32 * LINE_APP }
    };
    ui.out.body = Some((a, total));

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
    let Some(id) = ui.st.lifted.as_deref().or_else(|| ui.st.pin_melt.as_ref().map(|m| m.app.as_str())) else { return };
    if let Some((_, apps)) = folder(id) {
        folder_picture(ui, ui.p.area().center(48.0, 48.0), &apps);
        return;
    }
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    ui.start_app(key, ui.p.area().center(40.0, 40.0));
}

fn folder_field_rect(bounds: Rect, text: f32, centred: bool) -> Rect {
    let w = (text + 20.0).max(if centred { 48.0 } else { 120.0 }).min(bounds.w);
    if centred { bounds.center(w, bounds.h) } else { Rect { w, ..bounds } }
}

/// Keep the text on the same baseline and centre as the finished label.
fn compact_folder_field(ui: &mut Ui, r: Rect, size: f32, invalid: bool, centred: bool) {
    let c = ui.c;
    let text = ui.st.draft(Field::FolderName);
    let w = ui.p.measure(if text.is_empty() { tr("Folder name") } else { text }, size, 400);
    let r = folder_field_rect(r, w, centred);
    let q = r.h / 2.0;
    ui.p.fill(r, q, c.raised);
    if invalid {
        ui.p.stroke(r, q, 1.0, c.bad.alpha(0.7));
    }
    let s = ui.spot(r, tr("Folder name"), q, Act::Field(Field::FolderName));
    s.role = Role::Field;
    s.glow = None;
    let mut a = r.inset(if centred { 5.0 } else { 10.0 }, 0.0);
    if centred {
        a.cut_left(((a.w - w) / 2.0).max(0.0));
    }
    ui.edit(a, Field::FolderName, tr("Folder name"), size);
}

fn tile(ui: &mut Ui, r: Rect, id: &str) {
    let name = ui.st.app_name(id);
    let q = r.inset(4.0, 3.0);
    let s = ui.spot(q, &name, 16.0, Act::Launch(id.into()));
    s.alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    s.drag = Some(id.into());
    let lifted = ui.st.lifted.as_deref() == Some(id);
    let preview_folder = !lifted && ui.st.folder.is_none() && ui.st.folder_preview.as_deref() == Some(id);
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    let icon = if lifted { None } else { ui.st.start_icon(key) };
    ui.out.sprites.push(Sprite {
        key: format!("start-pin:{id}"),
        r,
        draw: Drawn::PinTile { icon, name, lifted, preview_folder },
        magnify: false,
    });
}

/// A folder among the pins: the first four of its apps in a square, and its name.
fn folder_tile(ui: &mut Ui, r: Rect, pin: &str, name: &str, apps: &[&str]) {
    let q = r.inset(4.0, 3.0);
    let editing = ui.st.folder.is_none() && ui.st.renaming_folder.as_deref() == Some(name);
    let s = ui.spot(q, name, 16.0, Act::Folder(Some(name.into())));
    s.alt = Act::Open(What::Menu(Menu::StartFolder(name.into())));
    s.drag = if editing { None } else { Some(pin.into()) };
    if editing {
        s.glow = None;
    }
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
        draw: Drawn::FolderTile { name: name.into(), icons, lifted, editing },
        magnify: false,
    });
    if editing {
        let field_r = rect(r.x + 4.0, r.bottom() - 31.0, r.w - 8.0, 20.0);
        compact_folder_field(ui, field_r, 12.0, ui.st.folder_error.is_some(), true);
    }
}

fn folder_picture(ui: &mut Ui, back: Rect, apps: &[&str]) {
    ui.p.fill(back, 12.0, ui.c.track);
    if apps.is_empty() {
        ui.p.icon(g::FOLDER, back, 24.0, ui.c.dim);
    }
    for (n, id) in apps.iter().take(4).enumerate() {
        let key = ui.st.cfg.bar.icons.get(*id).map_or(*id, |s| s.as_str());
        ui.start_app(key, folder_slot(back, n));
    }
}

fn row_icon(ui: &mut Ui, id: &str, pic: Rect) {
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    ui.start_app(key, pic);
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    if st.search_recents {
        return recents(ui, a);
    }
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
        if out {
            ui.text(tr("Hold here to go back or drop to ungroup"), head, 14.0, 600, c.accent);
        } else if st.renaming_folder.as_deref() == Some(name.as_str()) {
            let field_w = (head.w * 0.45).clamp(120.0, 240.0).min(head.w);
            let field_r = head.cut_left(field_w).inset(0.0, 2.0).offset(-4.0, 0.0);
            compact_folder_field(ui, field_r, 14.0, st.folder_error.is_some(), false);
            if let Some(err) = st.folder_error {
                head.cut_left(10.0);
                ui.text(err.hint(), head, 12.0, 500, c.bad);
            }
        } else {
            let title_w = (ui.p.measure(&name, 14.0, 600) + 16.0).clamp(48.0, head.w);
            let title_r = rect(head.x, head.y, title_w, head.h);
            let s = ui.spot(title_r, &name, 8.0, Act::RenameFolder(name.clone()));
            s.alt = Act::Open(What::Menu(Menu::StartFolder(name.clone())));
            s.tip = Some(tr("Rename").into());
            ui.text(&name, title_r.inset(6.0, 0.0), 14.0, 600, c.text);
        }
        for row in apps.chunks(COLS) {
            for (id, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
                tile(ui, r, id);
            }
        }
        return;
    }
    let saved = saved_pinned(st);
    let pins = pinned(st);
    let mut header = a.cut_top(30.0).inset(6.0, 0.0);
    if st.lifted.as_deref().is_some_and(|id| folder_of(&saved, id).is_some()) {
        let hint = tr("Drop here to ungroup or on another folder to move");
        ui.text(hint, header, 13.0, 600, c.accent);
        ui.spot(header, hint, 10.0, Act::Folder(None));
    } else {
        if let Some(err) = st.folder_error.filter(|_| st.renaming_folder.is_some()) {
            let msg = err.hint();
            let ew = (ui.p.measure(msg, 12.0, 500) + 8.0).min(header.w * 0.65);
            ui.right(msg, header.cut_right(ew), 12.0, 500, c.bad);
        }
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
                row_icon(ui, id, r.cut_left(28.0).center(26.0, 26.0));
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
            row_icon(ui, &id, r.cut_left(28.0).center(24.0, 24.0));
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

pub fn pointed_recent_row(act: &Act, role: Role, results: &[Hit]) -> Option<usize> {
    result_row(act, role).or_else(|| match act {
        Act::ForgetSearch(key) => results.iter().position(|h| h.key.as_deref() == Some(key.as_str())),
        _ => None,
    })
}

#[test]
fn only_search_rows_share_the_selection_highlight() {
    let act = Act::Result(2);
    assert_eq!(result_row(&act, Role::Radio(false)), Some(2));
    assert_eq!(result_row(&act, Role::Radio(true)), Some(2));
    assert_eq!(result_row(&act, Role::Button), None);
    assert_eq!(result_row(&Act::None, Role::Radio(false)), None);
}

fn result_spot(ui: &mut Ui, h: &Hit, i: usize, q: Rect) {
    let st = ui.st;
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
}

#[test]
fn recent_rows_scroll_with_fixed_head_and_keep_panel_size() {
    use windows::Win32::System::WinRT::*;
    let _ = unsafe { RoInitialize(RO_INIT_SINGLETHREADED) };
    let _queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })
    };
    struct LangGuard;
    impl Drop for LangGuard {
        fn drop(&mut self) {
            smooth_core::i18n::set_russian_here(None);
        }
    }
    let _lang = LangGuard;
    smooth_core::i18n::set_russian_here(Some(false));

    let gfx = smooth_compose::Gfx::new().unwrap();
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
    let mut st = State::new(Default::default(), look);
    st.cfg.bar.start_pins = Some((0..18).map(|i| i.to_string()).collect());
    st.apps.push(Default::default());
    for i in 0..30 {
        st.search_history.remember(&format!("web:q{i}"), false);
    }
    st.results = crate::search::recents(&st);
    assert_eq!(st.results.len(), 30);
    for (w, h) in [(1920.0, 1080.0), (800.0, 600.0), (800.0 / 1.5, 600.0 / 1.5)] {
        let ctx = Ctx { apps: 4, monitor: 0, w, h, zoom: 1.0 };
        st.search_recents = false;
        let home = size(&st, ctx);
        st.search_recents = true;
        assert_eq!(size(&st, ctx), home);

        let mut chrome = Out::default();
        let _ = gfx.offscreen(home.0.ceil() as u32, home.1.ceil() as u32, 1.0, |p| {
            let mut ui = Ui::new(p, &st, ctx);
            draw(&mut ui);
            chrome = ui.out;
        });
        assert!(chrome.spots.iter().any(|s| matches!(s.act, Act::SearchBack)));
        assert!(chrome.spots.iter().any(|s| matches!(s.act, Act::ClearRecentSearches) && s.label == "Clear"));
        let (area, total) = chrome.body.expect("recents uses scrolling body");
        assert!(area.y > PAD + 48.0 + HEAD);
        assert_eq!(total, (30.0 * ROW).max(area.h));

        let mut list = Out::default();
        let _ = gfx.offscreen(area.w.ceil() as u32, total.ceil() as u32, 1.0, |p| {
            let mut ui = Ui::new(p, &st, ctx);
            body(&mut ui);
            list = ui.out;
        });
        assert_eq!(list.sprites.len(), 30);
    }

    // In Russian mode, the Clear button reads «Очистить», while weather "Clear" remains «Ясно».
    smooth_core::i18n::set_russian_here(Some(true));
    let ctx = Ctx { apps: 4, monitor: 0, w: 1920.0, h: 1080.0, zoom: 1.0 };
    let (w, h) = size(&st, ctx);
    let mut chrome = Out::default();
    let _ = gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
        let mut ui = Ui::new(p, &st, ctx);
        draw(&mut ui);
        chrome = ui.out;
    });
    assert!(chrome.spots.iter().any(|s| matches!(s.act, Act::ClearRecentSearches) && s.label == "Очистить"));
    assert_eq!(tr("Clear"), "Ясно");
}

fn recents(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let enabled = st.cfg.search.remember;
    if !enabled {
        let label = tr("Search settings");
        let text = tr("Search history is off");
        let button = if a.h < 120.0 {
            ui.center(text, a.cut_top(36.0), 13.0, 600, ui.c.dim);
            a.center(200.0, 34.0)
        } else {
            let mut prompt = a.center(a.w, 120.0);
            ui.empty(prompt.cut_top(80.0), g::SEARCH, text, tr("Turn it on to see recent searches here."));
            prompt.center(200.0, 34.0)
        };
        ui.button(button, None, label, Kind::Normal, Act::Open(What::Settings(Page::Search)));
        return;
    }
    if st.results.is_empty() {
        ui.empty(a, g::SEARCH, tr("Nothing here yet"), tr("What you open from search will appear here."));
        return;
    }
    for (i, h) in st.results.iter().enumerate() {
        let Some(key) = &h.key else { continue };
        let q = a.cut_top(ROW).inset(0.0, 1.5);
        result_spot(ui, h, i, q);
        let remove = i == st.selected;
        if remove {
            let cross = q.inset(10.0, 0.0).cut_right(30.0).center(30.0, 30.0);
            ui.icon_spot(cross, tr("Remove from the list"), 12.0, Act::ForgetSearch(key.clone())).detail = h.title.clone();
        }
        let (icon, glyph) = match &h.icon {
            IconRef::App(id) => (st.start_icon(id), None),
            IconRef::File(path) => (st.icon(path), None),
            IconRef::Glyph(g) => (None, Some(*g)),
        };
        ui.out.sprites.push(Sprite {
            key: format!("search:{key}"), r: q, magnify: false,
            draw: Drawn::SearchRow { icon, glyph, title: h.title.clone(), kind: h.kind, remove },
        });
    }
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
        result_spot(ui, h, i, q);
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
    assert_eq!(take_out(pins.clone(), "a"), v(&["folder:Games|b", "c", "folder:Empty", "d", "a"]));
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

#[test]
fn make_folder_from_two_apps_and_from_another_folder() {
    let v = |p: &[&str]| p.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    // Two pinned apps: new folder appears at target's spot, target first, dragged second.
    let pins = v(&["a", "b", "c", "d"]);
    let (made, name) = make_folder(pins.clone(), "b", "d", "Папка").unwrap();
    assert_eq!(name, "Папка");
    assert_eq!(made, v(&["a", "folder:Папка|b|d", "c"]));
    // Dragged app before target: target still stays first inside the new folder and nothing is lost.
    let (made2, _) = make_folder(pins.clone(), "c", "a", "Folder").unwrap();
    assert_eq!(made2, v(&["b", "folder:Folder|c|a", "d"]));

    // Dragged app pulled out of another folder: removed from source folder, new folder created at target.
    let with_folder = v(&["folder:Games|x|y", "b", "c"]);
    let (from_other, _) = make_folder(with_folder, "b", "x", "Папка").unwrap();
    assert_eq!(from_other, v(&["folder:Games|y", "folder:Папка|b|x", "c"]));

    // Unpinned app dragged onto a pinned app also forms a folder at target's place.
    let (from_all, _) = make_folder(pins.clone(), "b", "fresh", "Folder").unwrap();
    assert_eq!(from_all, v(&["a", "folder:Folder|b|fresh", "c", "d"]));

    // Disallowed: folder onto app, app onto folder, folder onto folder, app onto itself.
    let mixed = v(&["folder:Games|x|y", "b", "folder:Work|w"]);
    assert!(make_folder(mixed.clone(), "b", "folder:Games|x|y", "New").is_none());
    assert!(make_folder(mixed.clone(), "folder:Games|x|y", "b", "New").is_none());
    assert!(make_folder(mixed.clone(), "folder:Games|x|y", "folder:Work|w", "New").is_none());
    assert!(make_folder(mixed, "b", "b", "New").is_none());
}

#[test]
fn unique_folder_names_and_validation_with_pipes_and_spaces() {
    let v = |p: &[&str]| p.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    // Russian and English sequential naming.
    let empty = v(&["a", "b"]);
    assert_eq!(next_folder_name_with(&empty, "Папка"), "Папка");
    assert_eq!(next_folder_name_with(&empty, "Folder"), "Folder");
    let one = v(&["folder:Папка|a|b"]);
    assert_eq!(next_folder_name_with(&one, "Папка"), "Папка 2");
    let two = v(&["folder:Папка|a|b", "folder:Папка 2|c|d"]);
    assert_eq!(next_folder_name_with(&two, "Папка"), "Папка 3");
    // Case-insensitive uniqueness check.
    let lower = v(&["folder:folder|a|b"]);
    assert_eq!(next_folder_name_with(&lower, "Folder"), "Folder 2");

    // Pipe and control characters rejected, whitespace trimmed, empty rejected.
    let pins = v(&["folder:Папка|a|b", "folder:Игры|c|d"]);
    assert_eq!(rename_folder(pins.clone(), "Папка", ""), Err(RenameError::Empty));
    assert_eq!(rename_folder(pins.clone(), "Папка", "   \t  "), Err(RenameError::Empty));
    assert_eq!(rename_folder(pins.clone(), "Папка", "A|B"), Err(RenameError::Invalid));
    assert_eq!(rename_folder(pins.clone(), "Папка", "|"), Err(RenameError::Invalid));
    assert_eq!(rename_folder(pins.clone(), "Папка", "A\nB"), Err(RenameError::Invalid));
    assert_eq!(rename_folder(pins.clone(), "Папка", "Игры"), Err(RenameError::Taken));
    assert_eq!(rename_folder(pins.clone(), "Папка", "  игры  "), Err(RenameError::Taken));
    assert!(make_folder(v(&["a", "b"]), "a", "b", "Bad|Name").is_none());
    assert!(make_folder(v(&["a", "b"]), "a", "b", "   ").is_none());

    // Valid name with spaces is trimmed cleanly and keeps inner spaces and app order.
    let (renamed, key) = rename_folder(pins.clone(), "Папка", "  Мои программы  ").unwrap();
    assert_eq!(key, "Мои программы");
    assert_eq!(renamed, v(&["folder:Мои программы|a|b", "folder:Игры|c|d"]));

    // Renaming to the same name (or changing only its case) succeeds.
    let (same, key) = rename_folder(pins, "Папка", "  папка  ").unwrap();
    assert_eq!(key, "папка");
    assert_eq!(same, v(&["folder:папка|a|b", "folder:Игры|c|d"]));
}

#[test]
fn folder_field_fits_the_label_and_stays_inside_the_tile_or_header() {
    let bounds = rect(504.0, 183.0, 92.0, 20.0);
    for (text, width) in [(0.0, 48.0), (36.0, 56.0), (60.0, 80.0), (200.0, 92.0), (8.0, 48.0)] {
        let field = folder_field_rect(bounds, text, true);
        assert_eq!(field.w, width);
        assert_eq!(field.center_point(), (550.0, 193.0));
    }
    let head = rect(36.0, 2.0, 240.0, 26.0);
    for (text, width) in [(8.0, 120.0), (116.0, 136.0), (300.0, 240.0)] {
        assert_eq!(folder_field_rect(head, text, false), Rect { w: width, ..head });
    }
}

#[test]
fn ungroup_starts_in_the_four_miniatures_then_the_middle_across_rows() {
    let tile = rect(500.0, 214.0, 100.0, TILE);
    let back = folder_back(tile);
    let expected = [
        rect(532.0, 231.0, 17.0, 17.0), rect(551.0, 231.0, 17.0, 17.0),
        rect(532.0, 250.0, 17.0, 17.0), rect(551.0, 250.0, 17.0, 17.0),
    ];
    for count in [1, 2, 4, 5, 12] {
        let apps: Vec<_> = (0..count).map(|i| format!("id{i}")).collect();
        let mut pins = ["a", "b", "c", "d", "e"].map(String::from).to_vec();
        pins.push(format!("folder:Work|{}", apps.join("|")));
        pins.push("last".into());
        let after = ungroup_folder(pins, "Work");
        assert_eq!(&after[..5], ["a", "b", "c", "d", "e"]);
        assert_eq!(&after[5..5 + count], apps.as_slice());
        assert_eq!(&after[5 + count..], ["last"]);
        for i in 0..count {
            let from = folder_slot(back, i);
            if i < 4 {
                assert_eq!(from, expected[i]);
            } else {
                assert_eq!(from, rect(545.0, 244.0, 10.0, 10.0));
            }
        }
    }
}

#[test]
fn ungroup_folder_preserves_all_apps_and_order() {
    let v = |p: &[&str]| p.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let pins = v(&["a", "folder:Work|b|c|d", "e"]);
    assert_eq!(ungroup_folder(pins.clone(), "Work"), v(&["a", "b", "c", "d", "e"]));
    // Single-app folder stays a folder until ungrouped.
    let single = v(&["a", "folder:Solo|b", "c"]);
    assert_eq!(folder(&single[1]), Some(("Solo", vec!["b"])));
    assert_eq!(ungroup_folder(single, "Solo"), v(&["a", "b", "c"]));
    // Unknown folder leaves pins unchanged.
    assert_eq!(ungroup_folder(pins.clone(), "Missing"), pins);
}

#[test]
fn center_makes_folder_edge_reorders_hysteresis_stops_jitter_and_folder_never_nests() {
    let v = |p: &[&str]| p.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let w = 600.0; // 6 cells of 100.0 each; cell 1 is x=100..200, y=30..122
    let grid = v(&["a", "b", "c", "folder:Work|w"]);

    // Edges of app `b` (cell 1) slide neighbours; centre targets `MakeFolder("b")`.
    assert_eq!(grid_drop_with(&grid, "a", None, w, 110.0, 76.0, None), Some(PinDrop::Slot(0)));
    assert_eq!(grid_drop_with(&grid, "a", None, w, 150.0, 76.0, None), Some(PinDrop::MakeFolder("b".into())));
    assert_eq!(grid_drop_with(&grid, "a", None, w, 190.0, 76.0, None), Some(PinDrop::Slot(1)));

    // Hysteresis on boundary (ENTER_X=0.25..0.75, STAY_X=0.17..0.83):
    // Approaching from Slot: x=122 (frac_x=0.22) stays Slot, x=126 enters MakeFolder.
    let slot = PinDrop::Slot(0);
    assert_eq!(grid_drop_with(&grid, "a", None, w, 122.0, 76.0, Some(&slot)), Some(PinDrop::Slot(0)));
    let entered = grid_drop_with(&grid, "a", None, w, 126.0, 76.0, Some(&slot));
    assert_eq!(entered, Some(PinDrop::MakeFolder("b".into())));
    // Small wiggle back across 0.25 to x=120 (frac_x=0.20) stays MakeFolder without oscillating!
    assert_eq!(grid_drop_with(&grid, "a", None, w, 120.0, 76.0, entered.as_ref()), Some(PinDrop::MakeFolder("b".into())));
    // Moving past STAY_X (x=115, frac_x=0.15) leaves MakeFolder cleanly.
    let left = grid_drop_with(&grid, "a", None, w, 115.0, 76.0, entered.as_ref());
    assert_eq!(left, Some(PinDrop::Slot(0)));
    // Wiggling back to x=120 stays Slot (no bounce back into MakeFolder!).
    assert_eq!(grid_drop_with(&grid, "a", None, w, 120.0, 76.0, left.as_ref()), Some(PinDrop::Slot(0)));

    // Dragging an app onto itself never makes a folder.
    assert_eq!(grid_drop_with(&grid, "a", None, w, 50.0, 76.0, None), Some(PinDrop::Slot(0)));

    // Dragging a folder onto an app or another folder NEVER creates or nests a folder.
    assert_eq!(grid_drop_with(&grid, "folder:Work|w", None, w, 150.0, 76.0, None), Some(PinDrop::Slot(1)));
    assert_eq!(grid_drop_with(&grid, "folder:Work|w", None, w, 50.0, 76.0, None), Some(PinDrop::Slot(0)));
}

#[test]
fn random_sequence_of_folder_actions_never_loses_or_duplicates_apps() {
    let mut pins: Vec<String> = (0..10).map(|i| format!("app{i}")).collect();
    let expected: std::collections::BTreeSet<String> = pins.iter().cloned().collect();
    let mut seed: u64 = 0x5EED_F01D_CAFE_1234;
    let mut next = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize
    };
    let check = |pins: &[String]| {
        let mut seen = std::collections::BTreeSet::new();
        let mut folder_keys = std::collections::BTreeSet::new();
        for p in pins {
            if let Some((name, apps)) = folder(p) {
                assert!(!name.is_empty() && !name.contains('|'), "bad folder key: {p}");
                assert!(folder_keys.insert(name.to_lowercase()), "duplicate folder key: {name}");
                for a in apps {
                    assert!(seen.insert(a.to_string()), "duplicate app {a} in {pins:?}");
                }
            } else {
                assert!(seen.insert(p.clone()), "duplicate app {p} in {pins:?}");
            }
        }
        assert_eq!(seen, expected, "apps lost or changed in {pins:?}");
    };
    for _ in 0..400 {
        let all_apps: Vec<String> = (0..10).map(|i| format!("app{i}")).collect();
        let top_apps: Vec<String> = pins.iter().filter(|p| folder(p).is_none()).cloned().collect();
        let fnames: Vec<String> = folders(&pins).into_iter().map(str::to_string).collect();
        match next() % 7 {
            0 if !top_apps.is_empty() => {
                let target = top_apps[next() % top_apps.len()].clone();
                let dragged = all_apps[next() % all_apps.len()].clone();
                let name = next_folder_name_with(&pins, "Папка");
                if let Some((next_pins, _)) = make_folder(pins.clone(), &target, &dragged, &name) {
                    pins = next_pins;
                }
            }
            1 if !fnames.is_empty() => {
                let fname = fnames[next() % fnames.len()].clone();
                let app = all_apps[next() % all_apps.len()].clone();
                pins = put(pins, &app, &fname);
            }
            2 => {
                let app = all_apps[next() % all_apps.len()].clone();
                pins = take_out(pins, &app);
            }
            3 if !fnames.is_empty() => {
                let fname = fnames[next() % fnames.len()].clone();
                let cand = match next() % 4 {
                    0 => format!("Set {}", next() % 12),
                    1 => "bad|name".into(),
                    2 => "   ".into(),
                    _ => format!("  Group {}  ", next() % 6),
                };
                if let Ok((next_pins, _)) = rename_folder(pins.clone(), &fname, &cand) {
                    pins = next_pins;
                }
            }
            4 if !fnames.is_empty() => {
                let fname = fnames[next() % fnames.len()].clone();
                pins = ungroup_folder(pins, &fname);
            }
            5 if !pins.is_empty() => {
                let item = pins[next() % pins.len()].clone();
                let to = next() % pins.len();
                pins = move_on_grid(pins, &item, to);
            }
            6 if !fnames.is_empty() => {
                let fname = fnames[next() % fnames.len()].clone();
                let items = folder_items(&pins, &fname);
                if !items.is_empty() {
                    let app = items[next() % items.len()].clone();
                    let to = next() % items.len();
                    pins = move_in_folder(pins, &fname, &app, to);
                }
            }
            _ => {}
        }
        check(&pins);
    }
}

#[test]
fn start_folder_ui_spots_preview_rename_and_drag_return_bar() {
    use windows::Win32::System::WinRT::*;
    let _ = unsafe { RoInitialize(RO_INIT_SINGLETHREADED) };
    let _queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })
    };
    let gfx = smooth_compose::Gfx::new().unwrap();
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: true, accent: None };
    let mut st = State::new(Default::default(), look);
    st.cfg.bar.start_pins = Some(["a", "b", "folder:Work|c|d"].map(String::from).to_vec());
    let ctx = Ctx { apps: 4, monitor: 0, w: 1280.0, h: 720.0, zoom: 1.0 };
    let probe = |st: &State| {
        let mut out = Out::default();
        let _ = gfx.offscreen(604, 300, 1.0, |p| {
            let mut ui = Ui::new(p, st, ctx);
            body(&mut ui);
            out = ui.out;
        });
        out
    };

    // Main grid: folder has right-click menu; preview_folder sets PinTile::preview_folder.
    st.lifted = Some("a".into());
    st.folder_preview = Some("b".into());
    let out = probe(&st);
    assert!(out.spots.iter().any(|s| matches!(&s.alt, Act::Open(What::Menu(Menu::StartFolder(n))) if n == "Work")));
    assert!(out.sprites.iter().any(|s| s.key == "start-pin:b" && matches!(s.draw, Drawn::PinTile { preview_folder: true, .. })));
    assert!(out.sprites.iter().any(|s| s.key == "start-pin:a" && matches!(s.draw, Drawn::PinTile { lifted: true, preview_folder: false, .. })));

    // Main grid: inline folder rename shows Field::FolderName and hides static folder label.
    st.lifted = None;
    st.folder_preview = None;
    st.renaming_folder = Some("Work".into());
    st.field = Some(Field::FolderName);
    let out = probe(&st);
    assert!(out.spots.iter().any(|s| matches!(s.act, Act::Field(Field::FolderName))));
    assert!(out.spots.iter().any(|s| matches!(&s.act, Act::Folder(Some(n)) if n == "Work") && s.glow.is_none()));
    assert!(out.sprites.iter().any(|s| s.key == "start-folder:Work" && matches!(s.draw, Drawn::FolderTile { editing: true, .. })));

    // Open folder: clicking title renames when idle; dragging restores full-width back/ungroup bar.
    st.renaming_folder = None;
    st.field = Some(Field::Search);
    st.folder = Some("Work".into());
    let idle = probe(&st);
    assert!(idle.spots.iter().any(|s| matches!(&s.act, Act::RenameFolder(n) if n == "Work")));
    assert!(idle.spots.iter().any(|s| matches!(s.act, Act::Folder(None))));

    st.lifted = Some("c".into());
    let dragging = probe(&st);
    assert!(!dragging.spots.iter().any(|s| matches!(s.act, Act::RenameFolder(_))));
    let back = dragging.spots.iter().find(|s| matches!(s.act, Act::Folder(None))).expect("back bar");
    assert!(back.r.w > 400.0, "drag return bar must span the full header");
}

#[test]
fn drag_back_uses_saved_last_row_even_when_the_preview_loses_it() {
    let pins = ["a", "b", "c", "d", "e", "f", "g"].map(String::from);
    let bottom = grid_bottom(pins.len());
    let preview = unpin_preview(&pins, "a", true, Some((550.0, bottom, 600.0))).unwrap();
    assert_eq!(preview, ["b", "c", "d", "e", "f", "g"]);
    assert_eq!(grid_bottom(preview.len()), bottom - TILE);
    assert!(unpin_preview(&pins, "a", true, Some((550.0, bottom - 1.0, 600.0))).is_none());
    assert_eq!(grid_drop(&pins, "a", None, 600.0, 550.0, bottom - 1.0), Some(PinDrop::Slot(6)));
    assert!(unpin_preview(&pins, "a", true, Some((-1.0, bottom, 600.0))).is_none());
}

#[test]
fn pin_out_flight_plan_targets_tile_when_visible_and_viewport_edge_when_scrolled_out() {
    // Tile at row 0, col 1: icon sits at x=130..170 (cx=150), y=45..85 (cy=65).
    let row0 = rect(100.0, 30.0, 100.0, 92.0);
    let p = plan_pin_flight((200.0, 15.0), row0, 0.0, 300.0);
    assert!(p.visible);
    assert_eq!(p.start, (200.0, 15.0));
    assert_eq!(p.end, (150.0, 65.0));

    // Tile below the visible viewport: fly toward the bottom edge and fade out, scroll untouched.
    let row4 = rect(200.0, 30.0 + 4.0 * 92.0, 100.0, 92.0);
    let below = plan_pin_flight((120.0, 14.0), row4, 0.0, 300.0);
    assert!(!below.visible);
    assert_eq!(below.start, (120.0, 14.0));
    assert_eq!(below.end, (250.0, 288.0));

    // Tile scrolled above the viewport: fly toward the top edge and fade out.
    let above = plan_pin_flight((120.0, 214.0), row0, 200.0, 300.0);
    assert!(!above.visible);
    assert_eq!(above.start, (120.0, 14.0));
    assert_eq!(above.end, (150.0, 12.0));
}
