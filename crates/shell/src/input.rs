//! The mouse and the keyboard.
use crate::acts::At;
use crate::app::{App, Tick};
use crate::colour::{Channel, Hsv};
use crate::overlay::{Cargo, Panel, Side, Slot};
use crate::state::*;
use crate::surface::{Place, Poke};
use crate::ui::{Role, Spot};
use crate::uia::Ask;
use crate::views::topic;
use crate::win::{self, Button, Ev};
use smooth_core::config::{Bar, Games, Island, Look, QuickTile};
use smooth_core::edit::{Move, TextBox};
use smooth_core::i18n::tr;
use smooth_core::layout::{drop_index, move_item, move_shown};
use smooth_core::{rect, Rect};
use smooth_platform::{audio, clipboard, keys, util, wins};
use std::collections::HashSet;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// A quick settings tile being reordered in settings.
#[derive(Clone, Copy)]
pub struct TileDrag {
    pub tile: QuickTile,
    pub win: isize,
    pub left: f32,
    pub top: f32,
    pub cell_w: f32,
    pub cell_h: f32,
    pub grip_x: f32,
    pub grip_y: f32,
}

/// What the held mouse button is doing. Screens are given by their input window.
pub enum Grab {
    None,
    /// Pressed on a place; it counts when released on the same one.
    Press {
        win: isize,
        slot: Slot,
        place: Place,
        label: String,
        button: Button,
        x: f32,
        y: f32,
        drag: Option<String>,
        take: Option<u64>,
    },
    /// The slider and its box, and whether it is one of the thick ones.
    Slide(Slide, Rect, bool),
    Text(Field, Slot),
    /// An app being moved along the bar.
    App(String, isize),
    /// Left button pressed on empty glass of a bar island, ready to drag if moved.
    IslandPress { win: isize, island: Island, x: f32, y: f32 },
    Island(Island),
    /// An island being moved in the settings: on which screen, where its strip begins, how wide a place is, and
    /// where it is held.
    Chip(Island, isize, f32, f32, f32),
    /// A quick settings tile being moved in the settings 2D grid.
    QuickTile(TileDrag),
    /// The settings, held at this point of theirs.
    Desk(f32, f32),
    /// The scroll mark of a list.
    Thumb(Slot),
    /// A window hanging on the pointer by its picture.
    Window,
    /// An app of Start on its way into a folder or out of one, and the page it is over.
    Pin(String, isize, Slot),
}

/// Pointer travel that turns a click into a drag.
const APP_DRAG: f32 = 5.0;
const ISLAND_DRAG: f32 = 9.0;
const CHIP_DRAG: f32 = 4.0;
const TAKE_DRAG: f32 = 6.0;
/// A click on a preview may be a hurried one.
const WINDOW_DRAG: f32 = 14.0;
/// How far one notch of the wheel scrolls.
const NOTCH: f32 = 92.0;

impl App {
    pub(crate) fn index(&self, win: isize) -> Option<usize> {
        self.screens.iter().position(|s| s.input == win || s.settings_hwnd == win)
    }

    pub fn input(&mut self, mut e: Ev) {
        if let Some(t) = &self.taking {
            match e {
                Ev::Key(k) if k == VK_ESCAPE.0 => t.signal.cancel(),
                // If capture was lost and the release came here, OLE cannot safely drop it.
                Ev::Release(_, Button::Left, ..) if !self.run.hands_off && !crate::take::held() => {
                    t.signal.cancel();
                    self.clear_file_hover(None);
                }
                _ => {}
            }
            return;
        }
        // Only the settings use window-local coordinates. Bar events already
        // use the owning overlay's pixels.
        if let Ev::Move(h, x, y) | Ev::Press(h, _, x, y) | Ev::Release(h, _, x, y) | Ev::Wheel(h, _, x, y) = &mut e {
            if let Some(s) = self.screens.iter().find(|s| s.settings_hwnd == *h) {
                (*x, *y) = s.desk_map.local(*x, *y);
            }
        }
        match e {
            Ev::Move(h, ..) | Ev::Leave(h) if self.screens.iter().any(|s| s.input == h && s.drops.active()) => {}
            Ev::Move(h, x, y) => self.moved(h, x, y),
            Ev::Leave(h) => {
                self.stop_peek();
                // Automatic checks only pretend to have a pointer, so Windows says it is not here.
                if matches!(self.grab, Grab::None) && !self.run.hands_off {
                    if let Some(n) = self.index(h) {
                        self.point(n, None);
                    }
                }
            }
            Ev::Press(h, b, x, y) => self.press(h, b, x, y),
            Ev::Release(h, b, x, y) => self.release(h, b, x, y),
            // Letting go ourselves also reports this, perhaps after the next press.
            Ev::Lost if !win::captured() => self.let_go(),
            Ev::Wheel(h, d, x, y) => self.wheel(h, d, x, y),
            Ev::Key(k) => self.key_down(k),
            Ev::Char(c) => self.typed(c),
            _ => {}
        }
    }

    // The mouse.

    /// The pointer moved on screen `n`; if the bar is away, see whether it is being called.
    fn at_the_edge(&mut self, n: usize) {
        // What is full screen has the edge to itself: a video has buttons there, and in a game the
        // pointer goes anywhere without being seen.
        if self.screens[n].side == Side::Here || self.waiting(Tick::Reveal) || self.covered.contains(&self.screens[n].m.id) {
            return;
        }
        let screen = &mut self.screens[n];
        let (x, y) = screen.point(self.last.0 - screen.m.x, self.last.1 - screen.m.y);
        let along = screen.edge.along(x, y);
        screen.touched(&self.st, self.motion, along);
        self.after(Tick::Reveal, 30);
    }
    fn moved(&mut self, h: isize, x: i32, y: i32) {
        let Some(n) = self.index(h) else { return };
        let pos = (self.screens[n].m.x + x, self.screens[n].m.y + y);
        let moved = self.last != pos;
        self.last = pos;
        if self.switch_cursor.is_some() && pointer_moved(&mut self.switch_cursor, pos) && matches!(self.hover, Some((_, Slot::Sheet, _))) {
            // Re-evaluate hover if a synthetic move already cached the spot under the still cursor.
            self.hover = None;
        }
        if matches!(self.grab, Grab::Window) {
            return self.haul();
        }
        if h != self.screens[n].settings_hwnd { self.at_the_edge(n); }
        let (x, y) = self.screens[n].point(x, y);
        let along = self.screens[n].edge.along(x, y);
        match &self.grab {
            Grab::None => {
                self.point(n, Some((x, y)));
                if matches!(self.panel(), Some(What::Windows(_))) {
                    self.track_peek();
                }
                if moved || self.panel() != Some(&What::Notes) { self.point_clip(); }
                // Repainting under a stationary cursor must not undo typing or arrow keys.
                if moved && self.shown.menu.is_none() && !self.st.draft(Field::FindSetting).is_empty() {
                    if let Some((_, Slot::Desk, Some(place))) = self.hover {
                        if let Some((spot, _)) = self.screens[n].spot(Slot::Desk, place) {
                            if let Act::FindSetting(page, row) = spot.act {
                                let hits = crate::views::settings::matches(&self.st, self.st.draft(Field::FindSetting));
                                if let Some(i) = hits.iter().position(|s| (s.page, s.row) == (page, row)) {
                                    if i != self.st.find.selected {
                                        self.st.find.selected = i;
                                        self.dirty |= topic::EDIT;
                                    }
                                }
                            }
                        }
                    }
                }
                if moved && self.panel() == Some(&What::Start) && self.shown.menu.is_none() {
                    if let Some((_, slot, Some(place))) = self.hover {
                        let row = self.screens[n].spot(slot, place)
                            .and_then(|(s, _)| crate::views::start::pointed_recent_row(&s.act, s.role, &self.st.results));
                        if let Some(i) = row.filter(|&i| i != self.st.selected && i < self.st.results.len()) {
                            self.st.selected = i;
                            self.sync_recents_pointer = false;
                            self.dirty |= topic::SEARCH;
                        }
                    }
                }
            }
            Grab::Press { slot, place, x: px, y: py, take: Some(id), button: Button::Left, .. } => {
                if (x - px).hypot(y - py) > TAKE_DRAG {
                    let (id, slot, place, monitor, scale) = (*id, *slot, *place, self.screens[n].m.id, self.screens[n].scale);
                    self.grab = Grab::None;
                    self.squeeze(n, slot, false);
                    self.feel(n, slot, place, None);
                    self.point(n, None);
                    self.take_out(id, monitor, scale);
                }
            }
            Grab::Press { slot, place, x: px, y: py, drag, button, .. } => {
                let far = (x - px).hypot(y - py);
                if *button != Button::Left {
                    return;
                }
                match (slot, drag.clone()) {
                    (Slot::Bar(Island::Apps), Some(key)) if far > APP_DRAG => {
                        let place = *place;
                        self.hide_tip();
                        self.feel(n, Slot::Bar(Island::Apps), place, None);
                        self.grab = Grab::App(key, h);
                        self.drag_app(n, along);
                    }
                    (Slot::Desk, Some(key)) if far > CHIP_DRAG => {
                        let shown = self.st.cfg.bar.shown();
                        if let Some(at) = shown.iter().position(|i| crate::views::settings::chip_key(*i) == key) {
                            let (place, px) = (*place, *px);
                            let Some((_, r)) = self.screens[n].spot(Slot::Desk, place) else { return };
                            let cell = r.w + crate::views::settings::CHIP_GAP;
                            self.hide_tip();
                            self.feel(n, Slot::Desk, place, None);
                            self.point(n, None);
                            let _ = self.screens[n].with(&self.st, self.motion, Slot::Desk, |cx, s| s.page.hold_chip(cx, Some(&key)));
                            self.st.undo.begin(UndoGroup::Chip);
                            self.grab = Grab::Chip(shown[at], h, r.x - at as f32 * cell, cell, px - r.x);
                            self.drag_chip(x);
                        } else if let Some(at) = self.st.cfg.bar.quick_tiles.iter().position(|t| crate::views::settings::quick_tile_key(*t) == key) {
                            let tile = self.st.cfg.bar.quick_tiles[at];
                            let (place, px, py) = (*place, *px, *py);
                            let Some((_, r)) = self.screens[n].spot(Slot::Desk, place) else { return };
                            let cols = crate::views::settings::TILE_COLS;
                            let cell_w = r.w + crate::views::settings::TILE_GAP;
                            let cell_h = r.h + crate::views::settings::TILE_GAP;
                            let (col0, row0) = (at % cols, at / cols);
                            self.hide_tip();
                            self.feel(n, Slot::Desk, place, None);
                            self.point(n, None);
                            let _ = self.screens[n].with(&self.st, self.motion, Slot::Desk, |cx, s| s.page.hold_chip(cx, Some(&key)));
                            self.st.undo.begin(UndoGroup::QuickTile);
                            self.grab = Grab::QuickTile(TileDrag {
                                tile,
                                win: h,
                                left: r.x - col0 as f32 * cell_w,
                                top: r.y - row0 as f32 * cell_h,
                                cell_w,
                                cell_h,
                                grip_x: px - r.x,
                                grip_y: py - r.y,
                            });
                            self.drag_quick_tile(x, y);
                        }
                    }
                    (Slot::Bar(i), None) if far > ISLAND_DRAG && can_drag_island(self.st.cfg.bar.locked, self.shown.panel.is_some() || self.st.island_replying(), self.screens[n].side) => {
                        let i = *i;
                        let place = *place;
                        self.hide_tip();
                        self.squeeze(n, Slot::Bar(i), false);
                        self.feel(n, Slot::Bar(i), place, None);
                        self.grab = Grab::Island(i);
                        self.drag_island(n, i, along);
                    }
                    (s @ (Slot::Pop | Slot::Sheet), Some(id)) if far > TAKE_DRAG && self.panel() == Some(&What::Start) => {
                        let (s, place) = (*s, *place);
                        self.st.pin_from_grid = self.st.folder.is_none()
                            && self.screens[n].body_point(s, *px, *py).is_some_and(|(_, y, _)| {
                                y < crate::views::start::grid_bottom(crate::views::start::saved_pinned(&self.st).len())
                            });
                        self.st.pin_appear.set(None);
                        if self.st.renaming_folder.is_some() {
                            self.commit_or_cancel_folder_rename();
                        }
                        self.hide_tip();
                        self.feel(n, s, place, None);
                        self.point(n, None);
                        self.st.pin_drop = None;
                        self.st.folder_preview = None;
                        self.st.pin_preview = None;
                        self.st.pin_land.set(None);
                        self.st.pin_out.set(None);
                        self.st.pin_melt = None;
                        self.st.cargo_instant.set(false);
                        self.st.lifted = Some(id.clone());
                        self.grab = Grab::Pin(id, h, s);
                        self.shown.cargo = Some(Cargo::pin(self.last));
                        self.dirty |= topic::APPS;
                        self.drag_pin(n, x, y);
                    }
                    (Slot::Pop, None) if far > WINDOW_DRAG && matches!(self.panel(), Some(What::Windows(_))) => {
                        let (place, px, py) = (*place, *px, *py);
                        let Some((Act::Window(win), r)) = self.screens[n].spot(Slot::Pop, place).map(|(s, r)| (s.act.clone(), r)) else { return };
                        let home = self.screens[n].nest(&self.st).unwrap_or_default();
                        self.feel(n, Slot::Pop, place, None);
                        self.shown.cargo = Some(Cargo { win, app: false, at: self.last, grip: (px - r.x, py - r.y), home, to: None });
                        self.close(false);
                        self.point(n, None);
                        // An earlier press does not count.
                        util::pressed(VK_ESCAPE);
                        self.grab = Grab::Window;
                        self.haul();
                    }
                    _ => {}
                }
            }
            Grab::Slide(s, r, thick) => {
                let (s, r, thick) = (s.clone(), *r, *thick);
                self.slide(&s, r, thick, x, y, false);
            }
            Grab::Text(Field::Note, slot) => self.note_pointer(n, *slot, x, y, false),
            Grab::Text(f, slot) => {
                let (f, slot) = (*f, *slot);
                self.place_caret(n, slot, f, x, true);
            }
            Grab::App(..) => self.drag_app(n, along),
            Grab::Chip(..) => self.drag_chip(x),
            Grab::QuickTile(..) => self.drag_quick_tile(x, y),
            Grab::Desk(gx, gy) => self.drag_desk((*gx, *gy), false),
            Grab::Pin(..) => self.drag_pin(n, x, y),
            Grab::Thumb(slot) => {
                let slot = *slot;
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
                    let what = s.what.clone();
                    s.page.drag_thumb(cx, &what, s.within(x, y).1)
                });
            }
            Grab::IslandPress { island, x: px, y: py, .. } => {
                if (x - px).hypot(y - py) > ISLAND_DRAG && can_drag_island(self.st.cfg.bar.locked, self.shown.panel.is_some() || self.st.island_replying(), self.screens[n].side) {
                    let i = *island;
                    self.hide_tip();
                    self.squeeze(n, Slot::Bar(i), false);
                    self.grab = Grab::Island(i);
                    self.drag_island(n, i, along);
                }
            }
            Grab::Island(i) => {
                let i = *i;
                self.drag_island(n, i, along);
            }
            Grab::Window => {}
        }
    }

    /// The window on the pointer follows it, and where it would go is marked.
    pub fn haul(&mut self) {
        let Some(mut c) = self.shown.cargo else { return };
        // The keyboard belongs to another program, so nobody tells us about its keys.
        self.later(Tick::Haul, 60);
        if util::pressed(VK_ESCAPE) || !wins::exists(c.win) {
            win::capture(None);
            return self.let_go();
        }
        c.at = self.last;
        let (x, y) = c.at;
        let glass = |s: &crate::overlay::Overlay| {
            let (x, y) = s.point(x - s.m.x, y - s.m.y);
            s.hit(&self.st, x, y).is_some()
        };
        let back = c.home.contains(x as f32, y as f32) || self.screens.iter().any(glass);
        c.to = if back { None } else { wins::landing(c.win, x, y) };
        self.shown.cargo = Some(c);
        if self.dirty == 0 {
            // Nothing else has changed, so there is no need to look at everything.
            self.aside();
            for s in &mut self.screens {
                if s.haul(&self.st, self.motion, Some(&c), 0).is_err() {
                    self.dirty |= topic::VIEW;
                }
            }
        }
    }
    fn drop_window(&mut self) {
        self.mouse_watch.stop();
        self.dirty |= topic::VIEW;
        let Some((win, to)) = self.shown.cargo.take().and_then(|c| Some((c.win, c.to?))) else { return };
        if wins::move_to(win, &to) {
            if !self.run.hands_off {
                wins::front(win);
            }
            self.after(Tick::Windows, 200);
        } else {
            self.say(tr("This window stays where it is"), tr("It runs as administrator, so Windows does not let others move it."));
        }
    }

    /// The pointer is at a point of screen `n`, or has left it.
    pub fn point(&mut self, n: usize, at: Option<(f32, f32)>) {
        let win = self.screens[n].input;
        let hit = at.and_then(|(x, y)| self.screens[n].hit(&self.st, x, y)).map(|(s, p)| (win, s, p));
        let grown = self.shown.panel.as_ref().and_then(|p| p.grows).map(Slot::Bar);
        for slot in [Slot::Sheet, Slot::Pop, Slot::Desk].into_iter().chain(grown) {
            let Some(s) = self.screens[n].surface(slot) else { continue };
            let near = at.filter(|_| hit.is_some_and(|h| h.1 == slot)).is_some_and(|(x, y)| {
                let (x, y) = s.within(x, y);
                s.page.on_thumb(x, y)
            });
            if s.page.thumb_changed(near) {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.near_thumb(cx, near));
            }
        }
        self.pointer = at.map(|(x, y)| (win, x, y));
        // Not when a panel has taken their place.
        let over_apps = matches!(hit, Some((_, Slot::Bar(Island::Apps), _))) && self.is_island(n, Slot::Bar(Island::Apps));
        let along = at.map(|(x, y)| self.screens[n].edge.along(x, y));
        if hit == self.hover {
            if let (true, Some(x)) = (over_apps, along) {
                self.screens[n].lens_to(x, self.motion);
            }
            return;
        }
        let was = std::mem::replace(&mut self.hover, hit);
        // Another surface than before: that one loses its highlight.
        if let Some((w, slot, _)) = was.filter(|w| hit.is_none_or(|h| (h.0, h.1) != (w.0, w.1))) {
            if let Some(k) = self.index(w) {
                let _ = self.screens[k].with(&self.st, self.motion, slot, |cx, s| s.page.unhover(cx));
                if let Slot::Bar(i) = slot {
                    self.screens[k].lift(&self.st, i, false, self.motion);
                }
                if slot == Slot::Bar(Island::Apps) {
                    self.screens[k].magnify(None, self.motion);
                }
            }
        }
        if let Some((_, slot, place)) = hit {
            let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, place));
            if let (Slot::Bar(i), true) = (slot, was.is_none_or(|w| (w.0, w.1) != (win, slot))) {
                self.screens[n].lift(&self.st, i, true, self.motion);
            }
            if over_apps && !matches!(was, Some((w, Slot::Bar(Island::Apps), _)) if w == win) {
                self.screens[n].magnify(along, self.motion);
            }
        }
        let spot = hit.and_then(|(_, s, p)| self.screens[n].spot(s, p?)).map(|(s, _)| s.clone());
        if self.taking.is_none() {
            win::text_cursor(spot.as_ref().is_some_and(|s| s.role == Role::Field));
        }
        // Pointing chooses in the switcher only after the cursor has moved.
        if let (Some(What::Switcher), Some(Act::Window(w))) = (self.panel(), spot.as_ref().map(|s| &s.act)) {
            if self.switch_cursor.is_none() {
                if let Some(i) = self.st.switch.iter().position(|x| x == w).filter(|i| *i != self.st.selected) {
                    self.st.selected = i;
                    self.dirty |= topic::VIEW;
                }
            }
        }
        if !self.screens[n].drops.active() && self.taking.is_none() {
            self.previews(hit, spot);
        }
        self.sync_toast_hold();
    }

    fn inside_popup(&self, s: Slot) -> bool {
        s == Slot::Pop || matches!(s, Slot::Bar(i) if self.shown.panel.as_ref().and_then(|p| p.grows.or(p.hosts).or_else(|| crate::overlay::panel_owner(&self.st, &p.what))) == Some(i))
    }

    /// Tooltips, and pictures of an app's windows when pointing at it.
    fn previews(&mut self, hit: Option<(isize, Slot, Option<Place>)>, spot: Option<Spot>) {
        let rows = spot.as_ref().is_some_and(Spot::tip_only) && self.shown.tip.as_ref().is_some_and(|p| p.row_tip.is_some());
        let settings = matches!(hit, Some((_, Slot::Desk, _)))
            && self.shown.tip.as_ref().is_some_and(|p| p.what.is_settings_tip())
            && spot.as_ref().and_then(|s| s.tip.as_ref()).is_some_and(|t| !t.is_empty());
        if rows || settings {
            self.cancel(Tick::Tip);
            self.show_tip();
            return;
        }
        self.hide_tip();
        let spot = spot.map(|s| (s.act, s.tip));
        // Whoever has just called the bar is still looking for something, not pointing at it.
        let calling = self.revealed.is_some() && self.screens.iter().any(|s| self.at_edge(s));
        let rest = if calling { 1000 } else { 450 };
        let windows = match &spot {
            Some((Act::App(id), _)) if matches!(hit, Some((_, Slot::Bar(_), _))) => self.st.tasks.iter().find(|t| t.id == *id).filter(|t| !t.windows.is_empty() || self.st.discord_over(&t.id)).map(|t| t.id.clone()),
            _ => None,
        };
        if self.soft {
            let over_it = hit.is_some_and(|(_, slot, _)| self.inside_popup(slot));
            match (&windows, self.panel()) {
                (Some(a), Some(What::Windows(b))) if a == b => self.cancel(Tick::Unhover),
                // From one app to the next without waiting.
                (Some(_), Some(What::Windows(_))) => {
                    self.cancel(Tick::Unhover);
                    self.after(Tick::Tip, 60);
                }
                _ if over_it => self.cancel(Tick::Unhover),
                _ => self.after(Tick::Unhover, 260),
            }
            if windows.is_none() && spot.as_ref().is_some_and(|s| s.1.is_some()) {
                self.after(Tick::Tip, rest);
            }
        } else if self.shown.panel.is_none() && !self.st.island_replying() && matches!(spot, Some((Act::Open(What::Shot), _))) {
            // Long enough for a pointer that only passes by.
            self.after(Tick::Tip, 140);
        } else if windows.is_some() && self.shown.panel.is_none() && !self.st.island_replying() || windows.is_none() && spot.is_some_and(|s| s.1.is_some()) {
            self.after(Tick::Tip, rest);
        }
    }
    fn hide_tip(&mut self) {
        self.cancel(Tick::Tip);
        if let Some(tip) = self.shown.tip.take() {
            self.dirty |= if tip.what.is_settings_tip() { topic::SETTINGS_TIP } else { topic::VIEW };
        }
    }
    /// The pointer has rested on something long enough.
    pub fn show_tip(&mut self) {
        if self.taking.is_some() { return; }
        let Some((win, slot, Some(place))) = self.hover else { return };
        let Some(n) = self.index(win) else { return };
        if !matches!(self.grab, Grab::None) || self.shown.menu.is_some() {
            return;
        }
        let Some((s, r)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
        let mon = self.screens[n].m.id;
        if let (Act::App(id), Slot::Bar(_)) = (&s.act, slot) {
            if self.st.tasks.iter().any(|t| t.id == *id && (!t.windows.is_empty() || self.st.discord_over(id))) {
                if self.soft || self.shown.panel.is_none() {
                    self.clear_app_volume();
                    self.open_soft(What::Windows(id.clone()), mon, r);
                }
                return;
            }
        }
        if matches!(s.act, Act::Open(What::Shot)) && self.shown.panel.is_none() {
            self.clear_app_volume();
            return self.open_soft(What::Shot, mon, r);
        }
        // Names on the bar itself can be turned off. Buttons in windows keep theirs.
        if matches!(slot, Slot::Bar(_)) && !self.inside_popup(slot) && !self.st.cfg.bar.labels {
            return;
        }
        let row_tip = self.screens[n].surface(slot).filter(|_| s.tip_only()).map(|f| f.full(f.rect));
        if let Some(t) = s.tip.filter(|t| !t.is_empty()) {
            self.clear_app_volume();
            if self.soft && !self.inside_popup(slot) {
                self.close(false);
            }
            // Anchor row-wide switch hints beside the actual control. Small
            // island tiles already have their switch centred.
            let r = if slot == Slot::Desk && matches!(s.role, Role::Toggle(_)) && r.w > 220.0 {
                rect(r.right() - 76.0, r.y, 60.0, r.h)
            } else { r };
            let (mon, r) = if slot == Slot::Desk {
                let a = self.screens[n].desk_screen_rect(r);
                let target = self.screens.iter().find(|s| {
                    let m = &s.m;
                    (m.x..m.x + m.w).contains(&(a.cx() as i32)) && (m.y..m.y + m.h).contains(&(a.cy() as i32))
                });
                let Some(s) = target else { return };
                let k = s.scale;
                (s.m.id, rect((a.x - s.m.x as f32) / k, (a.y - s.m.y as f32) / k, a.w / k, a.h / k))
            } else { (mon, r) };
            let what = if slot == Slot::Desk {
                let owner = self.shown.desk.as_ref().map_or(self.screens[n].m.id, |desk| desk.monitor);
                What::SettingsTip(t, owner)
            } else {
                What::Tip(t)
            };
            self.shown.tip = Some(Panel { row_tip, ..Panel::new(what, mon, r) });
            self.dirty |= if slot == Slot::Desk { topic::SETTINGS_TIP } else { topic::VIEW };
        }
    }

    fn press(&mut self, h: isize, button: Button, x: i32, y: i32) {
        self.finish_colour_drag();
        self.stop_peek();
        let Some(n) = self.index(h) else { return };
        if matches!(self.grab, Grab::Window) {
            // Any other button means "never mind".
            win::capture(None);
            return self.let_go();
        }
        let (x, y) = self.screens[n].point(x, y);
        self.point(n, Some((x, y)));
        self.hide_tip();
        self.clear_app_volume();
        self.show_focus(None);
        let hit = self.screens[n].hit(&self.st, x, y);
        if self.shown.menu.is_some() && !matches!(hit, Some((Slot::Menu, _))) {
            self.close_menu();
            // The menu was in the way of whatever is under it: this click only closed it.
            return;
        }
        // An empty place on the bar of another screen is as good as any other place to click away.
        let bare = match hit {
            None => true,
            Some((Slot::Bar(_), None)) => button == Button::Left,
            _ => false,
        };
        if bare && self.closes_outside() && self.shown.panel.as_ref().is_some_and(|p| p.monitor != self.screens[n].m.id) {
            return self.close(true);
        }
        let Some((slot, place)) = hit else { return };
        if slot == Slot::Desk {
            // Back to the settings: what was open above them closes.
            if self.shown.panel.is_some() {
                self.fold();
            }
            if self.st.island_replying() {
                self.leave_island_reply();
            }
            self.desk_left = false;
            self.take_keyboard(self.screens[n].m.id);
        } else if slot != Slot::Bar(Island::Pill) && self.st.island_replying() {
            if self.st.draft(Field::Reply).trim().is_empty() {
                self.cancel_reply_quiet();
            } else if self.st.field == Some(Field::Reply) {
                self.set_field(None);
            }
        }
        if self.panel() == Some(&What::Start) && self.st.renaming_folder.is_some() {
            let spot_act = place.and_then(|p| self.screens[n].spot(slot, p)).map(|(s, _)| s.act.clone());
            if !matches!(spot_act, Some(Act::Field(Field::FolderName))) {
                if !self.finish_folder_rename() {
                    return;
                }
                if button == Button::Left && !matches!(spot_act, Some(Act::Field(Field::Search))) {
                    return;
                }
            }
        }
        if button == Button::Left {
            let mut held = false;
            let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
                let (px, py) = s.within(x, y);
                held = s.page.on_thumb(px, py);
                if held {
                    let what = s.what.clone();
                    s.page.drag_thumb(cx, &what, py)?;
                }
                Ok::<(), smooth_platform::Error>(())
            });
            if held {
                win::capture(Some(h));
                self.grab = Grab::Thumb(slot);
                return;
            }
        }
        let Some((spot, r)) = place.and_then(|p| self.screens[n].spot(slot, p)).map(|(s, r)| (s.clone(), r)) else {
            // Empty padding inside an active island reply leaves the field alone.
            if slot == Slot::Bar(Island::Pill) && self.st.island_replying() {
                return;
            }
            // On an empty part of the bar the right button still means the bar's menu,
            // and the left button can drag the island when unlocked.
            if let (Slot::Bar(island), Button::Left) = (slot, button) {
                if can_drag_island(self.st.cfg.bar.locked, self.shown.panel.is_some() || self.st.island_replying(), self.screens[n].side) {
                    win::capture(Some(h));
                    self.squeeze(n, slot, true);
                    self.grab = Grab::IslandPress { win: h, island, x, y };
                    return;
                }
            }
            if self.is_island(n, slot) && button == Button::Right {
                self.open_menu(What::Menu(Menu::Bar), self.screens[n].m.id, rect(x, y, 0.0, 0.0));
            } else {
                self.set_field(self.home_field());
            }
            let desk = self.screens[n].surface(slot).filter(|_| slot == Slot::Desk && button == Button::Left).filter(|s| x >= s.rect.x + s.page.nav_right() * s.zoom).map(|s| (s.rect, s.zoom));
            if let Some((r, _)) = desk.filter(|(r, zoom)| y - r.y < crate::views::settings::head_height(r.w / zoom, r.h / zoom) * zoom) {
                win::capture(Some(h));
                let k = self.screens[n].scale;
                self.grab = Grab::Desk((x - r.x) * k, (y - r.y) * k);
            }
            return;
        };
        if spot.tip_only() { return; }
        if self.st.field == Some(Field::ColourCode) && !matches!(spot.act, Act::Field(Field::ColourCode)) {
            self.set_field(None);
        }
        let place = place.unwrap();
        // A tray right-click hands focus over on release, after the click is confirmed.
        if button != Button::Right || !matches!(spot.alt, Act::TrayMenu(_)) {
            self.resume_tray_input(h);
        }
        // Using a panel that opened by itself makes it stay, and gives it the keyboard.
        if self.soft && button == Button::Left && matches!(spot.act, Act::Field(_)) {
            self.keep_open(h);
        }
        win::capture(Some(h));
        self.grab = match (&spot.act, button) {
            (Act::Slide(s), Button::Left) => self.begin_slide(slot, s, r, spot.r.h > 26.0, x, y),
            (Act::Field(f), Button::Left) => {
                if *f == Field::Search {
                    self.click_search(At { monitor: self.screens[n].m.id, slot, from: r, x, y });
                } else {
                    self.set_field(Some(*f));
                }
                if matches!(slot, Slot::Bar(_)) {
                    self.desk_left = true;
                    self.take_keyboard(self.screens[n].m.id);
                }
                if *f == Field::Note {
                    self.note_pointer(n, slot, x, y, true);
                } else {
                    self.place_caret(n, slot, *f, x, win::held(VK_SHIFT));
                }
                Grab::Text(*f, slot)
            }
            _ => {
                if button == Button::Left && matches!(slot, Slot::Bar(_)) {
                    self.squeeze(n, slot, true);
                }
                self.feel(n, slot, place, Some((x, y)));
                Grab::Press { win: h, slot, place, label: spot.label.clone(), button, x, y, drag: spot.drag.clone(), take: spot.take }
            }
        };
        self.sync_toast_hold();
    }
    /// What was pressed gives way and lights up at that point; `None` when it is let go.
    fn feel(&mut self, n: usize, slot: Slot, place: Place, at: Option<(f32, f32)>) {
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            s.page.press(cx, place, at.map(|(x, y)| s.within(x, y)))?;
            match s.page.spot(place).and_then(|p| p.pic.as_ref()) {
                Some(key) => s.page.poke(cx, key, if at.is_some() { Poke::Down } else { Poke::Up }),
                None => Ok(()),
            }
        });
    }
    /// A panel that has grown out of an island takes its place, but is not the bar.
    fn is_island(&self, n: usize, slot: Slot) -> bool {
        matches!(slot, Slot::Bar(_)) && matches!(self.screens[n].surface(slot).map(|s| &s.what), Some(What::Island(_)))
    }
    /// The glass gives way a little under the finger.
    fn squeeze(&mut self, n: usize, slot: Slot, down: bool) {
        let on = if down { self.motion.feedback() } else { self.motion.bounce() };
        let island = matches!(self.screens[n].surface(slot).map(|s| &s.what), Some(What::Island(i)) if *i != Island::Apps && self.screens[n].hosted() != Some(*i));
        // Letting go always counts, whatever the island has become since.
        if !down || island && !self.motion.reduced {
            let _ = self.screens[n].with(&self.st, self.motion, slot, |_, s| s.glass.press(down, on));
        }
    }

    fn release(&mut self, h: isize, button: Button, x: i32, y: i32) {
        let Some(n) = self.index(h) else { return };
        if matches!(self.grab, Grab::Window) {
            self.moved(h, x, y);
        } else if matches!(self.grab, Grab::Pin(..)) {
            // Button-up can be ahead of the last delivered pointer move.
            self.last = (self.screens[n].m.x + x, self.screens[n].m.y + y);
        }
        let (x, y) = self.screens[n].point(x, y);
        let monitor = self.screens[n].m.id;
        let grab = std::mem::replace(&mut self.grab, Grab::None);
        win::capture(None);
        match grab {
            Grab::Press { win, slot, place, label, button: b, .. } if win == h && b == button => {
                self.squeeze(n, slot, false);
                self.feel(n, slot, place, None);
                let hit = self.screens[n].hit(&self.st, x, y);
                let Some((spot, from)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
                // The page may have changed in the meantime; then this is a different button.
                if hit != Some((slot, Some(place))) || spot.label != label {
                    return;
                }
                let at = At { monitor, slot, from, x, y };
                match button {
                    Button::Left => self.act(spot.act, at),
                    Button::Right => {
                        // The menu is about this one, so the card next to the results should be too.
                        if let Act::Result(i) = spot.act {
                            self.st.selected = i;
                            self.dirty |= topic::SEARCH;
                        }
                        let act = match (&spot.alt, slot) {
                            (Act::None, _) if self.is_island(n, slot) => Act::Open(What::Menu(Menu::Bar)),
                            (Act::TrayMenu(i), _) if win::held(VK_SHIFT) => {
                                let Some(icon) = self.st.tray.get(*i) else { return };
                                let pid = smooth_platform::tray::owner_pid(icon);
                                let end = (pid != 0 && !wins::is_shell(pid)).then_some(pid);
                                Act::Open(What::Menu(Menu::Tray(end, icon.pin_key.clone())))
                            }
                            _ => spot.alt,
                        };
                        // The generic bar menu belongs to the point of a right click.
                        // Item menus belong to their button, including keyboard activation.
                        let from = if matches!(act, Act::Open(What::Menu(Menu::Bar))) { rect(x, y, 0.0, 0.0) } else { at.from };
                        self.act(act, At { from, ..at });
                    }
                    Button::Middle => match spot.act {
                        Act::App(id) if slot == Slot::Bar(Island::Apps) && self.st.cfg.bar.middle_click_closes => self.act(Act::CloseApp(id), at),
                        Act::App(id) => self.act(Act::NewWindow(id), at),
                        Act::Window(w) => self.act(Act::CloseWindow(w), at),
                        _ => {}
                    },
                }
            }
            Grab::Press { slot, place, .. } => {
                self.squeeze(n, slot, false);
                self.feel(n, slot, place, None);
            }
            Grab::Slide(s, r, thick) => self.release_slide(&s, r, thick, x, y),
            Grab::App(id, _) => self.drop_app(n, &id),
            Grab::Chip(_, h, ..) => self.drop_chip(h),
            Grab::QuickTile(d) => self.drop_chip(d.win),
            Grab::Desk(gx, gy) => {
                self.drag_desk((gx, gy), true);
                self.drop_desk();
            }
            Grab::IslandPress { island, .. } => {
                self.squeeze(n, Slot::Bar(island), false);
            }
            Grab::Island(..) => {
                self.shown.held = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Text(Field::Note, _) => self.st.area.drag = None,
            Grab::Window => self.drop_window(),
            Grab::Pin(id, _, slot) => self.drop_pin(n, id, slot, Some((x, y))),
            _ => {}
        }
        // What was pressed may have taken the bar off this screen.
        if let Some(n) = self.screens.iter().position(|s| s.m.id == monitor) {
            self.point(n, Some((x, y)));
        }
        self.sync_toast_hold();
    }
    /// The button was released where we could not see it.
    pub fn let_go(&mut self) {
        match std::mem::replace(&mut self.grab, Grab::None) {
            Grab::None => {}
            Grab::Press { win, slot, place, .. } => {
                if let Some(n) = self.index(win) {
                    self.squeeze(n, slot, false);
                    self.feel(n, slot, place, None);
                }
            }
            Grab::Slide(s, ..) => {
                self.end_drag(&s);
            }
            Grab::App(id, win) => {
                if let Some(n) = self.index(win) {
                    self.drop_app(n, &id);
                }
            }
            Grab::IslandPress { win, island, .. } => {
                if let Some(n) = self.index(win) {
                    self.squeeze(n, Slot::Bar(island), false);
                }
            }
            Grab::Island(..) => {
                self.shown.held = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Window => {
                self.shown.cargo = None;
                self.mouse_watch.stop();
                self.dirty |= topic::VIEW;
            }
            Grab::Chip(_, h, ..) => self.drop_chip(h),
            Grab::QuickTile(d) => self.drop_chip(d.win),
            Grab::Desk(..) => self.drop_desk(),
            Grab::Pin(id, win, slot) => {
                if let Some(n) = self.index(win) {
                    self.drop_pin(n, id, slot, None);
                } else {
                    self.cancel_pin_drag();
                }
            }
            Grab::Text(Field::Note, _) => self.st.area.drag = None,
            Grab::Text(..) | Grab::Thumb(..) => {}
        }
        self.sync_toast_hold();
    }

    pub(crate) fn begin_slide(&mut self, slot: Slot, s: &Slide, r: Rect, thick: bool, x: f32, y: f32) -> Grab {
        let mut finger = Finger::down(x, Instant::now());
        if let Slide::Colour(channel) = s {
            finger.colour = Some((*channel, y));
        }
        self.st.finger = Some(finger);
        if slot == Slot::Desk {
            self.st.undo.begin(UndoGroup::Slide(s.clone()));
        }
        self.slide(s, r, thick, x, y, true);
        Grab::Slide(s.clone(), r, thick)
    }

    pub(crate) fn release_slide(&mut self, s: &Slide, r: Rect, thick: bool, x: f32, y: f32) {
        // A fast release can arrive ahead of the last pointer move.
        if matches!(s, Slide::Colour(_)) {
            self.slide(s, r, thick, x, y, false);
        }
        self.end_drag(s);
    }

    pub(crate) fn slide(&mut self, s: &Slide, r: Rect, thick: bool, x: f32, y: f32, begin: bool) {
        if !begin {
            if let Some(f) = &mut self.st.finger { f.drag(x, y, Instant::now()); }
        }
        if let Slide::Colour(channel) = s {
            if let Some(hsv) = self.st.settings_view.own_colour {
                let next = hsv.at(*channel, r, x, y, begin);
                if self.st.finger.is_some_and(|f| f.colour.is_some()) {
                    if begin || next != hsv {
                        self.st.show_colour(next);
                        self.st.settings_view.colour_frame = true;
                    }
                    self.later(Tick::Colour, 120);
                } else if begin || next != hsv {
                    self.slide_colour(*channel, next);
                }
            }
            return;
        }
        let v = if thick { (x - r.x - r.h / 2.0) / (r.w - r.h) } else { (x - r.x) / r.w };
        self.slide_to(s, v.clamp(0.0, 1.0));
    }
    pub(crate) fn paint_colour_frame(&mut self) {
        if !std::mem::take(&mut self.st.settings_view.colour_frame) { return; }
        let Some(desk) = &self.shown.desk else { return };
        let Some(screen) = self.screens.iter_mut().find(|s| s.m.id == desk.monitor) else { return };
        let win = screen.input;
        if let Some(Err(_)) = screen.with(&self.st, self.motion, Slot::Desk, |cx, s| s.page.preview_colour(cx, win)) {
            // Let the regular refresh handle device loss.
            self.dirty |= topic::VIEW;
        }
    }

    pub(crate) fn apply_drag_colour(&mut self) {
        let Some((channel, _)) = self.st.finger.and_then(|f| f.colour) else { return };
        let Some(hsv) = self.st.settings_view.own_colour else { return };
        if self.st.draft(Field::ColourCode) != self.st.cfg.look.accent {
            self.try_out_grouped(Some(UndoGroup::Slide(Slide::Colour(channel))), |c| c.look.use_colour(hsv.colour()));
        }
    }

    pub(crate) fn finish_colour_drag(&mut self) {
        if matches!(self.grab, Grab::Slide(Slide::Colour(_), ..)) {
            if !self.run.hands_off { win::capture(None); }
            self.let_go();
        }
    }

    fn end_drag(&mut self, s: &Slide) {
        if matches!(s, Slide::Colour(_)) {
            self.cancel(Tick::Colour);
            // A release may itself supply the last point. Move there while still
            // held, and record the result before sealing this undo group.
            self.paint_colour_frame();
            self.apply_drag_colour();
        }
        self.st.undo.end();
        self.slide_end(s);
    }

    fn slide_colour(&mut self, channel: Channel, hsv: Hsv) {
        if self.st.field == Some(Field::ColourCode) { self.set_field(None); }
        self.st.show_colour(hsv);
        if self.st.draft(Field::ColourCode) != self.st.cfg.look.accent {
            self.try_out_grouped(Some(UndoGroup::Slide(Slide::Colour(channel))), |c| c.look.use_colour(hsv.colour()));
        }
        // A handle can move without changing the rounded RGB value.
        self.dirty |= topic::VIEW;
    }
    pub fn slide_to(&mut self, s: &Slide, v: f32) {
        match s {
            Slide::Volume => {
                if self.st.sound.muted && v > 0.0 {
                    let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                }
                (self.st.sound.volume, self.st.sound.muted) = (v, false);
                let _ = self.to.audio.send(audio::Cmd::Volume(v));
                self.dirty |= topic::SOUND;
            }
            Slide::App(exe) => {
                for x in self.st.sound.sessions.iter_mut().filter(|x| x.exe == *exe) {
                    x.volume = v;
                }
                let _ = self.to.audio.send(audio::Cmd::Session(exe.clone(), v));
                self.dirty |= topic::SOUND;
            }
            Slide::Brightness(m) => {
                for x in self.st.screens.iter_mut().filter(|x| x.monitor == *m) {
                    x.level = v;
                }
                let _ = self.to.light.send(smooth_platform::power::Cmd::Set(*m, v));
                self.dirty |= topic::SOUND;
            }
            Slide::Seek => {
                if let Some(t) = &mut self.st.track {
                    (t.position, t.at) = (t.duration * v as f64, Instant::now());
                    self.dirty |= topic::MEDIA;
                }
            }
            Slide::Shadow => self.try_out_grouped(Some(UndoGroup::Slide(s.clone())), |c| c.look.shadow_soft = v),
            // Whole steps, so that what is said beside the slider is what it is.
            Slide::Scale => self.try_out_grouped(Some(UndoGroup::Slide(s.clone())), |c| c.bar.scale = step(between(Bar::SCALE, v), 20.0)),
            Slide::ScreenScale(key, name) => {
                let (key, name, val) = (key.clone(), name.clone(), step(between(Bar::SCALE, v), 20.0));
                self.try_out_grouped(Some(UndoGroup::Slide(s.clone())), |c| c.edit_screen(&key, &name, |s| s.scale = Some(val)));
            }
            Slide::GameHold => self.try_out_grouped(Some(UndoGroup::Slide(s.clone())), |c| c.games.hold = step(between(Games::HOLD, v), 10.0)),
            Slide::Gap => self.try_out_grouped(Some(UndoGroup::Slide(s.clone())), |c| c.bar.gap = between(Bar::GAP, v).round()),
            Slide::Round => self.try_out_grouped(Some(UndoGroup::Slide(s.clone())), |c| c.look.round = step(v, 20.0)),
            // Twice as fast is as far from the middle as half as fast.
            Slide::Pace => self.try_out_grouped(Some(UndoGroup::Slide(s.clone())), |c| c.look.pace = Some(step(Look::PACE.0 * (Look::PACE.1 / Look::PACE.0).powf(v), 20.0))),
            Slide::Bounce => self.try_out_grouped(Some(UndoGroup::Slide(s.clone())), |c| c.look.bounce = Some(step(between(Look::BOUNCE, v), 20.0))),
            Slide::Tint => self.try_out_grouped(Some(UndoGroup::Slide(s.clone())), |c| c.look.tint = 0.3 + 0.65 * v),
            Slide::Colour(channel) => {
                let Some(hsv) = self.st.settings_view.own_colour else { return };
                self.slide_colour(*channel, match channel {
                    Channel::Field => Hsv { saturation: v.clamp(0.0, 1.0), ..hsv },
                    Channel::Hue => hsv.with_hue(v, false),
                });
            }
            Slide::IconSize => self.try_out_grouped(Some(UndoGroup::Slide(s.clone())), |c| c.bar.icon_size = (Bar::ICON_SIZE_MIN + (Bar::ICON_SIZE_MAX - Bar::ICON_SIZE_MIN) * v).round()),
        }
    }
    fn slide_end(&mut self, s: &Slide) {
        if matches!(s, Slide::Colour(_)) {
            self.st.finger = None;
            self.st.settings_view.colour_frame = true;
        }
        // A song is moved once, when the finger lifts.
        if let (Slide::Seek, Some(t)) = (s, &self.st.track) {
            let _ = self.to.media.send(smooth_platform::media::Cmd::Seek(t.position));
        }
    }

    fn drag_app(&mut self, n: usize, x: f32) {
        let Grab::App(id, _) = &self.grab else { return };
        let id = id.clone();
        let edge = self.screens[n].edge;
        let _ = self.screens[n].with(&self.st, self.motion, Slot::Bar(Island::Apps), |cx, s| {
            s.page.held = Some(id.clone());
            let (px, py) = s.within(x, x);
            s.page.carry(&id, edge.along(px, py), cx.scale, edge)
        });
        // The others make room.
        let Some(s) = self.screens[n].surface(Slot::Bar(Island::Apps)) else { return };
        let centres: Vec<(String, f32)> = s.page.out.spots.iter().filter_map(|p| {
            let r = s.outer(p.r);
            Some((p.drag.clone()?, edge.along(r.cx(), r.cy())))
        }).collect();
        let Some(from) = centres.iter().position(|c| c.0 == id) else { return };
        let to = drop_index(&centres.iter().map(|c| c.1).collect::<Vec<_>>(), from, x);
        if to != from {
            let place = |st: &State, k: &str| st.order.iter().position(|o| o == k);
            if let (Some(a), Some(b)) = (place(&self.st, &id), place(&self.st, &centres[to].0)) {
                move_item(&mut self.st.order, a, b);
                self.windows();
            }
        }
    }
    fn drop_app(&mut self, n: usize, _id: &str) {
        let _ = self.screens[n].with(&self.st, self.motion, Slot::Bar(Island::Apps), |_, s| s.page.held = None);
        self.dirty |= topic::APPS;
        let pins: Vec<String> = self.st.order.iter().filter(|o| self.st.pins().contains(o)).cloned().collect();
        if pins != self.st.pins() {
            self.set(|c| c.bar.pins = Some(pins));
        }
    }
    /// Folder header (back / ungroup) under the pointer while dragging a pin.
    fn pin_header_target(&self, n: usize, id: &str, slot: Slot, x: f32, y: f32) -> Option<(Place, Act)> {
        if id.starts_with("folder:") {
            return None;
        }
        let (_, place) = self.screens[n].hit(&self.st, x, y).filter(|h| h.0 == slot && self.panel() == Some(&What::Start))?;
        let place = place?;
        let spot = self.screens[n].spot(slot, place)?.0;
        matches!(spot.act, Act::Folder(None)).then(|| (place, Act::FromFolder(id.into())))
    }
    // Navigate without committing a move. Only drop_pin may change the pins.
    pub fn pin_back(&mut self) {
        let Grab::Pin(ref id, win, slot) = self.grab else { return };
        let Some(n) = self.index(win) else { return };
        let screen = &self.screens[n];
        let (x, y) = screen.point(self.last.0 - screen.m.x, self.last.1 - screen.m.y);
        let monitor = screen.m.id;
        if self.st.folder.is_none() || self.pin_header_target(n, id, slot, x, y).is_none() {
            return;
        }
        self.return_from_folder(At { monitor, slot, from: rect(x, y, 0.0, 0.0), x, y });
    }
    /// Fold an open Start folder back to the main grid while keeping the dragged pin under the pointer.
    pub(crate) fn return_from_folder(&mut self, at: At) {
        if self.st.folder.is_none() {
            return;
        }
        self.cancel(Tick::PinFolder);
        self.st.pin_preview = None;
        self.st.pin_drop = None;
        self.st.folder_preview = None;
        self.act(Act::Folder(None), at);
    }
    /// Show the growing folder backdrop after holding an app over the centre of another pinned app.
    pub fn pin_folder(&mut self) {
        let Grab::Pin(ref id, _, _) = self.grab else { return };
        if self.panel() != Some(&What::Start) || self.st.folder.is_some() || id.starts_with("folder:") {
            return;
        }
        let Some(crate::views::start::PinDrop::MakeFolder(target)) = self.st.pin_drop.clone() else {
            return;
        };
        let saved = crate::views::start::saved_pinned(&self.st);
        if target == *id || !saved.iter().any(|p| p == &target) || crate::views::start::folder(&target).is_some() {
            return;
        }
        if self.st.folder_preview.as_deref() != Some(target.as_str()) {
            self.st.folder_preview = Some(target);
            self.dirty |= topic::APPS | topic::VIEW;
        }
    }

    /// The app or folder follows the pointer while neighbouring tiles glide aside or a target prepares a folder.
    fn drag_pin(&mut self, n: usize, x: f32, y: f32) {
        use crate::views::start::{self, PinDrop};
        let Grab::Pin(id, _, slot) = &self.grab else { return };
        let (id, slot) = (id.clone(), *slot);
        let mut over = None;
        if let Some((place, _)) = self.pin_header_target(n, &id, slot, x, y) {
            over = Some(place);
            self.cancel(Tick::PinFolder);
            self.st.pin_drop = None;
            if self.st.folder_preview.take().is_some() | self.st.pin_preview.take().is_some() {
                self.dirty |= topic::APPS | topic::VIEW;
            }
            if self.st.folder.is_some() {
                if !self.waiting(Tick::PinBack) {
                    self.after(Tick::PinBack, 400);
                }
            } else {
                self.cancel(Tick::PinBack);
            }
        } else {
            self.cancel(Tick::PinBack);
            if self.panel() == Some(&What::Start) {
                if let Some((bx, by, body_w)) = self.screens[n].body_point(slot, x, y) {
                    let saved = start::saved_pinned(&self.st);
                    let open_folder = self.st.folder.clone();
                    let base_items = match open_folder.as_deref() {
                        Some(fname) => start::folder_items(&saved, fname),
                        None => saved.clone(),
                    };
                    let resolved = start::grid_drop_with(
                        &base_items,
                        &id,
                        open_folder.as_deref(),
                        body_w,
                        bx,
                        by,
                        self.st.pin_drop.as_ref(),
                    );
                    match resolved {
                        Some(PinDrop::MakeFolder(target)) => {
                            // Neighbours stay in place so the target does not escape from under the pointer.
                            if self.st.pin_preview.take().is_some() {
                                self.dirty |= topic::APPS | topic::VIEW;
                            }
                            let same = matches!(&self.st.pin_drop, Some(PinDrop::MakeFolder(prev)) if prev == &target);
                            if self.st.folder_preview.as_deref() != Some(target.as_str()) {
                                if self.st.folder_preview.take().is_some() {
                                    self.dirty |= topic::APPS | topic::VIEW;
                                }
                                if !same || !self.waiting(Tick::PinFolder) {
                                    self.later(Tick::PinFolder, 250);
                                }
                            }
                            self.st.pin_drop = Some(PinDrop::MakeFolder(target));
                        }
                        Some(PinDrop::IntoFolder(fname)) => {
                            self.cancel(Tick::PinFolder);
                            if self.st.folder_preview.take().is_some() {
                                self.dirty |= topic::APPS | topic::VIEW;
                            }
                            if self.st.pin_preview.take().is_some() {
                                self.dirty |= topic::APPS | topic::VIEW;
                            }
                            self.st.pin_drop = Some(PinDrop::IntoFolder(fname));
                            over = self.screens[n].hit(&self.st, x, y).filter(|h| h.0 == slot).and_then(|h| h.1);
                        }
                        Some(PinDrop::Slot(to)) => {
                            self.cancel(Tick::PinFolder);
                            if self.st.folder_preview.take().is_some() {
                                self.dirty |= topic::APPS | topic::VIEW;
                            }
                            self.st.pin_drop = Some(PinDrop::Slot(to));
                            let next = match open_folder.as_deref() {
                                Some(fname) => start::move_in_folder(saved.clone(), fname, &id, to),
                                None => start::move_on_grid(saved.clone(), &id, to),
                            };
                            let desired = (next != saved).then_some(next);
                            if self.st.pin_preview != desired {
                                self.st.pin_preview = desired;
                                self.dirty |= topic::APPS | topic::VIEW;
                            }
                        }
                        None => {
                            self.cancel(Tick::PinFolder);
                            self.st.pin_drop = None;
                            if self.st.folder_preview.take().is_some() {
                                self.dirty |= topic::APPS | topic::VIEW;
                            }
                            if open_folder.is_none() && !id.starts_with("folder:") && start::folder_of(&saved, &id).is_none() {
                                let next = start::unpin_preview(&saved, &id, self.st.pin_from_grid, Some((bx, by, body_w)));
                                if self.st.pin_preview != next {
                                    self.st.pin_preview = next;
                                    self.dirty |= topic::APPS | topic::VIEW;
                                }
                            }
                        }
                    }
                } else {
                    self.cancel(Tick::PinFolder);
                    self.st.pin_drop = None;
                    if self.st.pin_from_grid && self.st.pin_preview.take().is_some() {
                        self.dirty |= topic::APPS | topic::VIEW;
                    }
                    if self.st.folder_preview.take().is_some() {
                        self.dirty |= topic::APPS | topic::VIEW;
                    }
                }
            }
        }
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, over));
        let Some(c) = &mut self.shown.cargo else { return };
        c.at = self.last;
        let c = *c;
        if self.dirty == 0 {
            for s in &mut self.screens {
                if s.haul(&self.st, self.motion, Some(&c), 0).is_err() {
                    self.dirty |= topic::VIEW;
                }
            }
        }
    }
    fn cancel_pin_drag(&mut self) {
        self.st.pin_from_grid = false;
        self.cancel(Tick::PinBack);
        self.cancel(Tick::PinFolder);
        self.st.pin_drop = None;
        self.st.folder_preview = None;
        self.st.pin_preview = None;
        (self.st.lifted, self.shown.cargo) = (None, None);
        self.dirty |= topic::APPS | topic::VIEW;
    }
    /// Let go at a point, or not at all when it was called off.
    fn drop_pin(&mut self, n: usize, id: String, slot: Slot, at: Option<(f32, f32)>) {
        self.cancel(Tick::PinBack);
        self.cancel(Tick::PinFolder);
        let prev_drop = self.st.pin_drop.take();
        let from_grid = std::mem::take(&mut self.st.pin_from_grid);
        self.st.folder_preview = None;
        let preview = self.st.pin_preview.take();
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.unhover(cx));
        (self.st.lifted, self.shown.cargo) = (None, None);
        self.dirty |= topic::APPS | topic::VIEW;
        let Some((x, y)) = at else { return };
        if self.pin_header_target(n, &id, slot, x, y).is_some() {
            let monitor = self.screens[n].m.id;
            let body_from = self.screens[n].body_point(slot, x, y).map(|(bx, by, _)| {
                if self.st.folder.is_some() {
                    let old_scroll = self.screens[n].surface(slot).map_or(0.0, |s| s.page.scrolled());
                    (bx, (by - old_scroll).max(0.0))
                } else {
                    (bx, by)
                }
            });
            self.drop_from_folder(id, At { monitor, slot, from: rect(x, y, 0.0, 0.0), x, y }, body_from);
            return;
        }
        if self.panel() != Some(&What::Start) { return; }
        let point = self.screens[n].body_point(slot, x, y);
        self.drop_pin_body(id, from_grid, point, prev_drop, preview);
    }

    /// Only body_point supplies a point here. Chrome, footer and outside releases cancel.
    pub(crate) fn drop_pin_body(
        &mut self,
        id: String,
        from_grid: bool,
        point: Option<(f32, f32, f32)>,
        prev_drop: Option<crate::views::start::PinDrop>,
        preview: Option<Vec<String>>,
    ) {
        use crate::views::start::{self, PinDrop, PinLand};
        let Some((bx, by, body_w)) = point else { return };
        if !id.starts_with("folder:") && self.st.folder.is_none() {
            let saved = start::saved_pinned(&self.st);
            match start::grid_drop_with(&saved, &id, None, body_w, bx, by, prev_drop.as_ref()) {
                Some(PinDrop::MakeFolder(target)) => {
                    let name = start::next_folder_name(&saved);
                    if let Some((pins, name)) = start::make_folder(saved, &target, &id, &name) {
                        self.st.pin_land.set((!self.motion.reduced).then_some(PinLand {
                            folder: name.clone(),
                            from_app: Some(target),
                            from: (bx, by),
                            slot: 1,
                            app: id,
                        }));
                        self.set(|c| c.bar.start_pins = Some(pins));
                        self.start_folder_rename(name);
                    }
                    return;
                }
                Some(PinDrop::IntoFolder(fname)) => {
                    let slot_idx = start::folder_items(&saved, &fname).len();
                    let v = start::put(saved.clone(), &id, &fname);
                    if v != saved {
                        self.st.pin_land.set((!self.motion.reduced).then_some(PinLand {
                            folder: fname,
                            from_app: None,
                            from: (bx, by),
                            slot: slot_idx,
                            app: id,
                        }));
                        self.set(|c| c.bar.start_pins = Some(v));
                    }
                    return;
                }
                Some(PinDrop::Slot(to)) if !saved.contains(&id) => {
                    let pins = start::move_on_grid(saved, &id, to);
                    self.st.pin_out.set((!self.motion.reduced).then_some(start::PinOut { app: id, from: (bx, by) }));
                    self.st.cargo_instant.set(!self.motion.reduced);
                    self.set(|c| c.bar.start_pins = Some(pins));
                    return;
                }
                Some(PinDrop::Slot(to)) if from_grid => {
                    let pins = start::move_on_grid(saved.clone(), &id, to);
                    if pins != saved {
                        self.set(|c| c.bar.start_pins = Some(pins));
                    }
                    return;
                }
                None if start::folder_of(&saved, &id).is_none() => {
                    if let Some(pins) = start::unpin_preview(&saved, &id, from_grid, point) {
                        self.st.pin_melt = (!self.motion.reduced).then_some(start::PinMelt { app: id, at: self.last });
                        self.set(|c| c.bar.start_pins = Some(pins));
                    }
                    return;
                }
                _ => {}
            }
        }
        if let Some(pins) = preview.filter(|p| *p != start::saved_pinned(&self.st)) {
            self.set(|c| c.bar.start_pins = Some(pins));
        }
    }

    /// Drop a dragged app on the folder or main ungroup header: take it out of its folder,
    /// return Start to the main pinned grid, and arm a one-shot fly-out animation.
    pub(crate) fn drop_from_folder(&mut self, id: String, at: At, body_from: Option<(f32, f32)>) {
        let saved = crate::views::start::saved_pinned(&self.st);
        let next = crate::views::start::take_out(saved.clone(), &id);
        let moved = next != saved;
        if let Some(open) = self.st.folder.take() {
            if self.st.renaming_folder.is_some() {
                self.commit_or_cancel_folder_rename();
            }
            self.st.closing_folder.set(Some(open));
            self.opens(&at, false);
            self.dirty |= topic::VIEW;
        }
        if moved {
            if !self.motion.reduced {
                if let Some(from) = body_from {
                    self.st.pin_out.set(Some(crate::views::start::PinOut { app: id, from }));
                    self.st.cargo_instant.set(true);
                }
            }
            self.set(|c| c.bar.start_pins = Some(next));
        }
    }
    /// An island in the settings follows the pointer, and the others make room; so does the bar itself.
    fn drag_chip(&mut self, x: f32) {
        let Grab::Chip(i, h, left, cell, grip) = self.grab else { return };
        let Some(n) = self.index(h) else { return };
        let shown = self.st.cfg.bar.shown();
        let Some(from) = shown.iter().position(|o| *o == i) else { return };
        let at = ((x - grip - left) / cell).clamp(0.0, (shown.len() - 1) as f32);
        let scale = self.screens[n].scale;
        let _ = self.screens[n].with(&self.st, self.motion, Slot::Desk, |_, s| s.page.carry_chip(left + at * cell - s.rect.x, scale));
        let to = at.round() as usize;
        if to != from {
            self.try_out_grouped(Some(UndoGroup::Chip), |c| move_shown(&mut c.bar.order, &shown, from, to));
        }
    }
    fn drop_chip(&mut self, h: isize) {
        self.st.undo.end();
        if let Some(n) = self.index(h) {
            let _ = self.screens[n].with(&self.st, self.motion, Slot::Desk, |cx, s| s.page.hold_chip(cx, None));
        }
        self.dirty |= topic::VIEW;
    }
    /// A quick settings tile in settings follows the pointer across the 4-column grid while others glide aside.
    fn drag_quick_tile(&mut self, x: f32, y: f32) {
        let Grab::QuickTile(d) = self.grab else { return };
        let Some(n) = self.index(d.win) else { return };
        let tiles = &self.st.cfg.bar.quick_tiles;
        let Some(from) = tiles.iter().position(|t| *t == d.tile) else { return };
        let cols = crate::views::settings::TILE_COLS;
        let max_col = tiles.len().min(cols).saturating_sub(1) as f32;
        let max_row = tiles.len().div_ceil(cols).saturating_sub(1) as f32;
        let cx = ((x - d.grip_x - d.left) / d.cell_w).clamp(0.0, max_col);
        let cy = ((y - d.grip_y - d.top) / d.cell_h).clamp(0.0, max_row);
        let scale = self.screens[n].scale;
        let _ = self.screens[n].with(&self.st, self.motion, Slot::Desk, |_, s| {
            s.page.carry_chip_at(d.left + cx * d.cell_w - s.rect.x, d.top + cy * d.cell_h - s.rect.y, scale)
        });
        let to = (cy.round() as usize * cols + cx.round() as usize).min(tiles.len() - 1);
        if to != from {
            self.try_out_grouped(Some(UndoGroup::QuickTile), |c| c.bar.move_quick_tile(from, to));
        }
    }
    /// One captured HWND across the entire desktop, even on monitors without a bar.
    fn drag_desk(&mut self, grip: (f32, f32), released: bool) {
        let Some(id) = self.shown.desk.as_ref().map(|p| p.monitor) else { return };
        let cursor = self.pointer();
        let Some(screen) = self.screens.iter_mut().find(|s| s.m.id == id) else { return };
        let Some(desk) = screen.surface(Slot::Desk) else { return };
        let mut z = screen.desk_map.z;
        // Don't resize under the pointer as it passes a seam. At release use
        // the DPI of the display containing most of the window.
        if released {
            let r = screen.desk_screen_rect(desk.rect);
            let area = |m: &&util::Monitor| {
                let w = r.right().min((m.x + m.w) as f32) - r.x.max(m.x as f32);
                let h = r.bottom().min((m.y + m.h) as f32) - r.y.max(m.y as f32);
                (w.max(0.0) * h.max(0.0)) as u64
            };
            if let Some(m) = self.st.monitors.iter().max_by_key(area) {
                let fit = ((m.w - 24) as f32 / (desk.rect.w * screen.scale))
                    .min((m.h - 24) as f32 / (desk.rect.h * screen.scale));
                z = (m.scale / screen.m.scale).min(fit).max(0.1);
            }
        }
        self.shown.desk_at = Some(crate::layout::dragged_settings(cursor, grip, z));
        if screen.position_settings(self.shown.desk_at).is_err() {
            self.dirty |= topic::VIEW;
        }
    }
    fn drop_desk(&mut self) {
        let Some(m) = self.shown.desk.as_ref().map(|p| p.monitor) else { return };
        self.take_keyboard(m);
        self.dirty |= topic::VIEW;
    }
    fn drag_island(&mut self, n: usize, i: Island, x: f32) {
        self.shown.held = Some((i, x));
        self.dirty |= topic::VIEW;
        // The first island past the pointer comes after it.
        let edge = self.screens[n].edge;
        let centre = |r: Rect| edge.along(r.cx(), r.cy());
        let next = self.screens[n].bar.iter().filter(|b| b.0 != i && centre(b.1.rect) > x).min_by(|a, b| centre(a.1.rect).total_cmp(&centre(b.1.rect))).map(|b| b.0);
        let mut order = self.st.cfg.bar.order.clone();
        order.retain(|o| *o != i);
        let at = next.and_then(|k| order.iter().position(|o| *o == k)).unwrap_or(order.len());
        order.insert(at, i);
        if order != self.st.cfg.bar.order {
            self.set(|c| c.bar.order = order);
        }
    }

    fn wheel(&mut self, h: isize, delta: i32, x: i32, y: i32) {
        if matches!(self.grab, Grab::Slide(Slide::Colour(_), ..)) { return; }
        let Some(n) = self.index(h) else { return };
        let (x, y) = self.screens[n].point(x, y);
        let Some((slot, place)) = self.screens[n].hit(&self.st, x, y) else { return };
        if place.and_then(|p| self.screens[n].spot(slot, p)).is_some_and(|(s, _)| matches!(s.act, Act::Field(Field::Note))) {
            let area = &self.st.area;
            let mut scroll = area.scroll.get();
            let target = (scroll.target() - delta as f32 * 0.55).clamp(0., area.max_scroll());
            scroll.go(Instant::now(), target, self.motion.follow());
            area.scroll.set(scroll);
            area.follow.set(false);
            self.after(Tick::NoteScroll, 0);
            return;
        }
        let what = self.screens[n].surface(slot).map(|s| &s.what);
        if let Some(What::Settings(section)) = what {
            if let Some(desk) = self.screens[n].surface(slot) {
                let r = desk.rect;
                if x < r.x + desk.page.nav_right() * desk.zoom {
                    let (first, count) = crate::views::settings::visible(*section, r.h / desk.zoom, self.st.settings_from);
                    if count < Page::MAIN.len() {
                        self.st.settings_from = Some(if delta > 0 { first.saturating_sub(2) } else { (first + 2).min(Page::MAIN.len() - count) });
                        self.st.gentle = true;
                        self.dirty |= topic::VIEW;
                        self.hover = None;
                    }
                    return;
                }
            }
        }
        if matches!(what, Some(What::Island(Island::Apps))) {
            if let Some((Act::App(id), from)) = place.and_then(|p| self.screens[n].spot(slot, p)).map(|(s, r)| (s.act.clone(), r)) {
                let steps = wheel_steps(&mut self.turned, &mut self.turned_for, Some(&id), delta);
                if steps != 0 {
                    let monitor = self.screens[n].m.id;
                    self.app_volume(&id, steps, monitor, from);
                }
            }
            return;
        }
        let bar = matches!(what, Some(What::Island(Island::Pill | Island::Status | Island::Sound)));
        if bar {
            // Fine wheels send many small steps.
            let steps = wheel_steps(&mut self.turned, &mut self.turned_for, None, delta);
            if steps != 0 {
                self.volume(steps);
                // This one says it itself, and the pill growing would push it from under the pointer.
                if slot == Slot::Bar(Island::Sound) {
                    self.st.volume_until = None;
                }
            }
            return;
        }
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            let what = s.what.clone();
            s.page.scroll(cx, &what, -delta as f32 / 120.0 * NOTCH)
        });
        self.hover = None;
        self.point(n, Some((x, y)));
        self.point_clip();
    }
    /// Change the volume of one app on the bar.
    fn app_volume(&mut self, id: &str, steps: i32, monitor: isize, from: Rect) {
        self.app_vol_seq += 1;
        let since = match &self.app_volume_at {
            Some((since, prev, ..)) if prev == id => *since,
            _ => self.app_vol_seq,
        };
        self.app_volume_at = Some((since, id.to_string(), monitor, from));
        let target = self.st.audio_app(id);
        let _ = self.to.audio.send(audio::Cmd::StepApp(target, steps, self.app_vol_seq));
    }
    /// Louder or quieter, and show how much.
    pub fn volume(&mut self, steps: i32) {
        self.clear_app_volume();
        let _ = self.to.audio.send(audio::Cmd::Step(steps));
        self.st.sound.volume = (self.st.sound.volume + steps as f32 / 100.0).clamp(0.0, 1.0);
        if steps > 0 {
            self.st.sound.muted = false;
        }
        self.volume_shown();
    }
    fn volume_shown(&mut self) {
        self.st.volume_until = Some(Instant::now() + Duration::from_millis(1500));
        self.dirty |= topic::SOUND | topic::PILL;
    }

    // Text.

    /// The field that has the caret when nothing else does.
    fn home_field(&self) -> Option<Field> {
        match self.panel()? {
            What::Start => Some(Field::Search),
            What::Notes if self.st.pad.single.get() && self.st.pad.detail => Some(Field::Note),
            What::Notes => Some(Field::NoteSearch),
            What::Clips => Some(Field::Clips),
            _ => None,
        }
    }
    pub fn set_field(&mut self, f: Option<Field>) {
        if f.is_some() { self.finish_colour_drag(); }
        if self.st.field == f {
            return;
        }
        if self.st.field == Some(Field::Note) && f == Some(Field::NoteSearch) {
            self.leave_note();
        }
        self.commit_field();
        self.st.field = f;
        if f == Some(Field::Note) {
            self.st.pad.detail = self.st.pad.current.is_some();
            self.st.area.follow.set(true);
        } else if let Some(f) = f {
            self.st.drafts.entry(f).or_default();
        }
        self.dirty |= topic::EDIT;
    }
    fn place_caret(&mut self, n: usize, slot: Slot, f: Field, x: f32, select: bool) {
        let Some((left, size)) = self.screens[n].surface(slot).and_then(|s| s.page.edit(f).map(|(r, q)| (s.outer(r).x, q * s.zoom))) else { return };
        let sh = self.gfx.shared.clone();
        let Some(t) = self.st.drafts.get_mut(&f) else { return };
        let shown = if f == Field::WifiPassword { "•".repeat(t.len()) } else { t.text.clone() };
        t.place(sh.char_at(&shown, size, 400, x - left), select);
        self.dirty |= topic::EDIT;
    }
    fn note_pointer(&mut self, n: usize, slot: Slot, x: f32, y: f32, press: bool) {
        let Some(s) = self.screens[n].surface(slot) else { return };
        let Some((r, _)) = s.page.edit(Field::Note) else { return };
        let (x, y) = s.within(x, y);
        if !self.st.area.layout(&self.gfx.shared, r.w - 2.) {
            return;
        }
        if self.st.area.pointer(x - r.x, y - r.y, press, win::held(VK_SHIFT)) {
            self.edited(Field::Note);
        }
        self.dirty |= topic::EDIT;
        if !press && self.st.area.edge_step() != 0. {
            self.after(Tick::NoteScroll, 16);
        }
    }

    pub fn note_scroll(&mut self) {
        let area = &mut self.st.area;
        let mut again = !area.scroll.get().settled(Instant::now());
        if matches!(self.grab, Grab::Text(Field::Note, _)) {
            if let Some((x, y)) = area.drag {
                let step = area.edge_step();
                if step != 0. {
                    area.scroll.set(smooth_motion::Animated::new(area.offset() + step));
                    area.pointer(x, y, false, true);
                    again = true;
                }
            }
        }
        self.dirty |= topic::EDIT;
        if again {
            self.after(Tick::NoteScroll, 16);
        }
    }

    pub(crate) fn note_key(&mut self, k: VIRTUAL_KEY, ctrl: bool, shift: bool) {
        let host = self.link_host();
        let area = &mut self.st.area;
        // A second key can arrive before the first edit is painted.
        if matches!(k, VK_HOME | VK_END | VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT) && area.width.get() > 0. && !area.layout(&self.gfx.shared, area.width.get()) {
            return;
        }
        let t = &mut area.edit;
        let mut changed = false;
        match k {
            VK_LEFT => t.go(if ctrl { Move::WordLeft } else { Move::Left }, shift),
            VK_RIGHT => t.go(if ctrl { Move::WordRight } else { Move::Right }, shift),
            VK_HOME | VK_END if ctrl => t.go(if k == VK_HOME { Move::Start } else { Move::End }, shift),
            VK_UP | VK_DOWN if ctrl => t.by_paragraph(k == VK_DOWN, shift),
            VK_HOME | VK_END | VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT => {
                let rows = area.rows.borrow();
                let Some(rows) = rows.as_ref() else { return };
                if k == VK_HOME || k == VK_END {
                    t.edge(rows, k == VK_END, shift);
                } else {
                    let l = &rows.0;
                    let i = l.line(t.caret(), t.trailing());
                    let delta = match k {
                        VK_UP => -1,
                        VK_DOWN => 1,
                        _ => {
                            let dir = if k == VK_PRIOR { -1. } else { 1. };
                            l.row_at(l.lines[i].top + dir * area.height.get()) as isize - i as isize
                        }
                    };
                    t.vertical(rows, delta, shift);
                }
            }
            VK_A if ctrl => t.select_all(),
            VK_C | VK_X | VK_INSERT if ctrl => {
                if !t.selected().is_empty() && clipboard::write(host, &clipboard::Clip::Text(t.selected().replace('\n', "\r\n"))) && k == VK_X {
                    t.insert("");
                    changed = true;
                }
            }
            _ => {
                changed = true;
                match k {
                    VK_BACK => t.delete(if ctrl { Move::WordLeft } else { Move::Left }),
                    VK_DELETE => t.delete(if ctrl { Move::WordRight } else { Move::Right }),
                    VK_RETURN => t.enter(),
                    VK_TAB => t.insert("\t"),
                    VK_Z if ctrl && !shift => t.undo(),
                    VK_Y | VK_Z if ctrl => t.redo(),
                    VK_V if ctrl => {
                        let Some(text) = clipboard::paste_text(host, smooth_core::notes::LIMIT) else { return };
                        t.insert(&text);
                    }
                    _ => return,
                }
            }
        }
        area.follow.set(true);
        self.dirty |= topic::EDIT;
        if changed {
            self.edited(Field::Note);
        }
    }

    /// Typing into a field; `true` when it changed the text.
    fn edit_key(&mut self, f: Field, k: VIRTUAL_KEY, ctrl: bool, shift: bool) -> bool {
        let host = self.link_host();
        let t = self.st.drafts.entry(f).or_default();
        let before = t.text.clone();
        match k {
            VK_LEFT => t.go(if ctrl { Move::WordLeft } else { Move::Left }, shift),
            VK_RIGHT => t.go(if ctrl { Move::WordRight } else { Move::Right }, shift),
            VK_HOME => t.go(Move::Start, shift),
            VK_END => t.go(Move::End, shift),
            VK_BACK => t.delete(if ctrl { Move::WordLeft } else { Move::Left }),
            VK_DELETE => t.delete(if ctrl { Move::WordRight } else { Move::Right }),
            VK_A if ctrl => t.select_all(),
            VK_C | VK_X | VK_INSERT if ctrl => {
                let s = t.selected();
                // Keep passwords and replies out of the persistent clipboard history.
                if !s.is_empty() && !matches!(f, Field::WifiPassword | Field::Reply) {
                    clipboard::write(host, &clipboard::Clip::Text(s));
                    if k == VK_X {
                        t.insert("");
                    }
                }
            }
            VK_V if ctrl => {
                if let Some(clipboard::Clip::Text(s)) = clipboard::read(host) {
                    t.insert(&s);
                }
            }
            _ => return false,
        }
        self.dirty |= topic::EDIT;
        self.st.drafts[&f].text != before
    }
    pub fn typed(&mut self, c: char) {
        if self.st.recording_set.is_some() {
            return;
        }
        if c == ' ' && std::mem::take(&mut self.space_button) {
            return;
        }
        if c.is_control() || win::held(VK_CONTROL) && !win::held(VK_MENU) {
            return;
        }
        if self.shown.menu.is_some() {
            return;
        }
        if self.st.field.is_none() {
            self.set_field(self.home_field());
        }
        let Some(f) = self.st.field else { return };
        self.show_focus(None);
        if f == Field::Note {
            self.st.area.edit.type_char(c, Instant::now());
            self.st.area.follow.set(true);
        } else {
            self.st.drafts.entry(f).or_default().insert(c.encode_utf8(&mut [0; 4]));
        }
        self.dirty |= topic::EDIT;
        self.edited(f);
    }
    /// The text of a field is different now.
    pub fn edited(&mut self, f: Field) {
        match f {
            Field::FindSetting => {
                self.st.find.selected = 0;
                self.st.find.reveal.set(true);
                self.dirty |= topic::EDIT;
            }
            Field::Search => {
                if self.st.showing_recents() {
                    self.st.selected = usize::MAX;
                    self.refresh_recents();
                } else {
                    (self.st.results, self.st.selected) = (crate::search::results(&self.st, self.st.draft(f)), 0);
                }
                self.later(Tick::Files, 120);
                self.dirty |= topic::SEARCH;
            }
            Field::Town => self.later(Tick::Towns, 350),
            Field::Elsewhere => self.later(Tick::Places, 350),
            Field::Filter => self.filter_switcher(),
            Field::Note => self.sync_note(),
            Field::NoteSearch => self.filter_notes(),
            Field::RemindTime => self.st.pad.invalid = false,
            Field::Clips => self.first_clip(),
            Field::SetAppFilter => self.dirty |= topic::VIEW,
            Field::FolderName => {
                if self.st.folder_error.take().is_some() {
                    self.dirty |= topic::VIEW;
                }
            }
            _ => {}
        }
    }

    // The keyboard.

    fn key_down(&mut self, k: u16) {
        if k == VK_ESCAPE.0 { self.finish_colour_drag(); }
        self.space_button = k == VK_SPACE.0 && self.focus.is_some();
        let k = VIRTUAL_KEY(k);
        let (ctrl, shift) = (win::held(VK_CONTROL), win::held(VK_SHIFT));
        if self.st.recording_set.is_some() && self.shown.desk.is_some() && self.shown.menu.is_none() {
            let alt = win::held(VK_MENU);
            let win_held = win::held(VK_LWIN) || win::held(VK_RWIN);
            if k == VK_ESCAPE {
                self.set_recording(None);
                return;
            }
            if matches!(k, VK_BACK | VK_DELETE) && !ctrl && !alt && !shift && !win_held {
                if let Some(name) = self.st.recording_set.clone() {
                    self.set_recording(None);
                    self.try_out(|c| {
                        let _ = c.set_hotkey(&name, None);
                    });
                }
                return;
            }
            if !smooth_core::sets::Hotkey::is_modifier(k.0) {
                let hk = smooth_core::sets::Hotkey::new(ctrl, alt, shift, win_held, k.0);
                self.record_hotkey(hk);
            }
            return;
        }
        if self.shown.panel.is_none() && self.shown.menu.is_none() && self.shown.desk.is_none() && !self.st.island_replying() {
            return;
        }
        let menu = self.shown.menu.is_some();
        let recents = self.panel() == Some(&What::Start) && self.st.showing_recents();
        let searching = recents || self.panel() == Some(&What::Start) && !self.st.draft(Field::Search).trim().is_empty();
        let desk = !menu && self.shown.desk.is_some() && self.shown.panel.is_none();
        let finding = desk && !self.st.draft(Field::FindSetting).is_empty();
        match k {
            VK_F if ctrl && desk => {
                self.show_focus(None);
                self.st.language_choices = false;
                self.set_field(Some(Field::FindSetting));
                if let Some(t) = self.st.drafts.get_mut(&Field::FindSetting) { t.select_all(); }
                self.dirty |= topic::EDIT;
                return;
            }
            VK_Z if ctrl && !win::held(VK_MENU) && desk && self.st.field.is_none() => {
                self.step_settings(shift);
                return;
            }
            VK_Y if ctrl && !win::held(VK_MENU) && !shift && desk && self.st.field.is_none() => {
                self.step_settings(true);
                return;
            }
            VK_ESCAPE if finding => {
                self.st.drafts.insert(Field::FindSetting, TextBox::default());
                self.show_focus(None);
                return self.edited(Field::FindSetting);
            }
            VK_UP | VK_DOWN if finding && self.focus.is_none() => {
                let n = crate::views::settings::matches(&self.st, self.st.draft(Field::FindSetting)).len();
                if n > 0 {
                    self.st.find.selected = (self.st.find.selected + if k == VK_UP { n - 1 } else { 1 }) % n;
                    self.st.find.reveal.set(true);
                    self.dirty |= topic::EDIT;
                }
                return;
            }
            VK_RETURN if finding && self.focus.is_none() => return self.submit(Field::FindSetting),
            VK_ESCAPE if matches!(self.grab, Grab::Pin(..)) => {
                win::capture(None);
                return self.let_go();
            }
            VK_ESCAPE if menu => return self.close_menu(),
            VK_ESCAPE if recents => return self.act(Act::SearchBack, self.keyboard()),
            VK_ESCAPE if self.st.field == Some(Field::FolderName) || self.st.renaming_folder.is_some() => {
                self.cancel_folder_rename();
                return;
            }
            VK_ESCAPE if self.st.field == Some(Field::RemindTime) => return self.set_field(Some(Field::Note)),
            VK_ESCAPE if self.st.field == Some(Field::BookName) => return self.set_field(Some(Field::NoteSearch)),
            VK_ESCAPE if self.st.language_choices && self.shown.panel.is_none() => {
                self.st.language_choices = false;
                self.st.gentle = true;
                self.show_focus(None);
                self.dirty |= topic::VIEW;
                return;
            }
            VK_ESCAPE => {
                match self.st.field {
                    _ if self.st.replying.as_ref().is_some_and(|r| {
                        r.stage != ReplyStage::Sending
                            && (matches!(r.where_, ReplyWhere::Island(_))
                                || self.panel() == Some(&What::Home) && self.st.tab == Tab::Notes)
                    }) => {
                        self.cancel_reply();
                    }
                    Some(f) if !self.st.draft(f).is_empty() && matches!(f, Field::Search | Field::Filter | Field::Clips) => {
                        self.st.drafts.insert(f, TextBox::default());
                        self.dirty |= topic::EDIT;
                        self.edited(f);
                    }
                    Some(Field::WifiPassword) => {
                        self.set_field(None);
                        self.forget_password();
                        self.dirty |= topic::VIEW;
                    }
                    _ if self.shown.panel.is_some() => self.close(true),
                    // The same as its cross, and the question comes up there.
                    _ => self.leave_desk(),
                }
                return;
            }
            _ if self.notes_key(k, ctrl) => return,
            _ if !menu && self.st.field == Some(Field::Note) && self.focus.is_none() => return self.note_key(k, ctrl, shift),
            _ if self.clips_key(k, ctrl) => return,
            VK_TAB => return self.step(if shift { -1 } else { 1 }),
            VK_UP | VK_DOWN if menu => return self.step(if k == VK_UP { -1 } else { 1 }),
            VK_UP | VK_DOWN if searching && self.focus.is_none() => {
                let n = if recents { self.st.results.len() } else { self.st.results.len().min(crate::views::start::ROWS) };
                if n > 0 {
                    self.st.selected = match (self.st.selected, k == VK_UP) {
                        (i, true) if i == 0 || i >= n => n - 1,
                        (i, true) => i - 1,
                        (i, false) if i >= n - 1 => 0,
                        (i, false) => i + 1,
                    };
                    if recents {
                        self.reveal = true;
                        self.sync_recents_pointer = false;
                    }
                    self.dirty |= topic::SEARCH;
                }
                return;
            }
            VK_RETURN if self.focus.is_none() => {
                if searching {
                    self.open_result(self.st.selected, ctrl, self.keyboard());
                } else if let Some(f) = self.st.field {
                    self.submit(f);
                } else if let Some(What::Welcome(n)) = self.panel() {
                    let next = crate::views::welcome::next(self.st.trial, *n);
                    self.act(next, self.keyboard());
                }
                return;
            }
            VK_RETURN | VK_SPACE if self.focus.is_some() => return self.press_focus(false),
            VK_APPS | VK_F10 if (k == VK_APPS || shift) && (!menu || matches!(self.shown.menu.as_ref().map(|p| &p.what), Some(What::Menu(Menu::Books(_))))) => return self.press_focus(true),
            _ => {}
        }
        if let (Some(f), None) = (self.st.field, self.focus) {
            if f != Field::Note && self.edit_key(f, k, ctrl, shift) {
                self.edited(f);
            }
            if !matches!(k, VK_UP | VK_DOWN) || f == Field::FolderName {
                return;
            }
        }
        match k {
            VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN if self.nudge(k) => {}
            VK_LEFT => self.go(-1.0, 0.0),
            VK_RIGHT => self.go(1.0, 0.0),
            VK_UP => self.go(0.0, -1.0),
            VK_DOWN => self.go(0.0, 1.0),
            _ => {}
        }
    }
    /// An action started from the keyboard happens on the open panel.
    pub fn keyboard(&self) -> At {
        let monitor = self.shown.panel.as_ref().or(self.shown.desk.as_ref()).map_or(self.st.monitor, |p| p.monitor);
        let r = self.screens.iter().find(|s| s.m.id == monitor).map(|s| s.island(Island::Pill).unwrap_or_else(|| s.middle())).unwrap_or_default();
        At { monitor, slot: Slot::Pop, from: r, x: r.cx(), y: r.y }
    }
    /// The surface that has the keyboard.
    pub fn front(&self) -> Option<(usize, Slot)> {
        // What opens by itself does not take the keyboard from the settings.
        let panel = self.shown.panel.as_ref().filter(|_| !self.soft || self.shown.desk.is_none());
        let index = |p: &crate::overlay::Panel| self.screens.iter().position(|s| s.m.id == p.monitor);
        let Some(p) = self.shown.menu.as_ref().or(panel) else {
            if let Some(m) = self.st.island_reply_monitor() {
                if self.island_reply_focused_on(m) {
                    if let Some(n) = self.screens.iter().position(|s| s.m.id == m) {
                        return Some((n, Slot::Bar(Island::Pill)));
                    }
                }
            }
            return Some((self.shown.desk.as_ref().and_then(index)?, Slot::Desk));
        };
        let n = index(p)?;
        let slot = [Slot::Menu, Slot::Sheet, Slot::Pop].into_iter().find(|s| self.screens[n].surface(*s).is_some());
        Some((n, slot.or_else(|| p.grows.map(Slot::Bar))?))
    }
    /// Move the focus along the reading order.
    fn step(&mut self, by: isize) {
        let Some((n, slot)) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        let all = s.page.order();
        if all.is_empty() {
            return;
        }
        let now = self.focus.filter(|f| f.1 == slot).and_then(|f| all.iter().position(|p| *p == f.2));
        let next = match now {
            Some(i) => (i as isize + by).rem_euclid(all.len() as isize) as usize,
            None if by < 0 => all.len() - 1,
            // From a field to what comes after it.
            None => {
                let field = self.st.field.and_then(|f| all.iter().position(|p| matches!(s.page.spot(*p).map(|s| &s.act), Some(Act::Field(g)) if *g == f)));
                field.map_or(0, |i| (i + 1) % all.len())
            }
        };
        self.focus_on(n, slot, all[next]);
    }
    /// Move the focus to the nearest place in a direction.
    fn go(&mut self, dx: f32, dy: f32) {
        let Some((n, slot)) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        let all: Vec<(Place, Rect)> = s.page.order().into_iter().filter_map(|p| Some((p, s.page.place(p)?))).collect();
        let here = match self.focus.filter(|f| f.1 == slot).and_then(|f| s.page.place(f.2)) {
            Some(r) => r,
            None => match self.st.field.and_then(|f| s.page.edit(f)) {
                Some((r, _)) => r,
                None => return self.step(1),
            },
        };
        let best = all
            .into_iter()
            .filter_map(|(p, r)| {
                let (ox, oy) = (r.cx() - here.cx(), r.cy() - here.cy());
                let (along, across) = if dx != 0.0 { (ox * dx, (oy.abs() - (r.h + here.h) / 2.0).max(0.0)) } else { (oy * dy, (ox.abs() - (r.w + here.w) / 2.0).max(0.0)) };
                let edge = if dx != 0.0 { along - (r.w + here.w) / 2.0 } else { along - (r.h + here.h) / 2.0 };
                (edge > -4.0 && along > 1.0).then(|| (p, edge.max(0.0) + across * 3.0 + if dx != 0.0 { oy.abs() } else { ox.abs() } * 0.2))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((p, _)) = best {
            self.focus_on(n, slot, p);
        }
    }
    fn focus_on(&mut self, n: usize, slot: Slot, p: Place) {
        let act = self.screens[n].spot(slot, p).map(|s| s.0.act.clone());
        if let Some(Act::Field(f)) = act {
            // A field shows its own caret.
            self.show_focus(None);
            self.set_field(Some(f));
            return;
        }
        if self.st.field.is_some() && self.st.field != self.home_field() {
            self.set_field(None);
        }
        self.show_focus(Some((self.screens[n].input, slot, p)));
    }
    pub fn show_focus(&mut self, f: Option<(isize, Slot, Place)>) {
        self.show_focus_mode(f, true);
    }
    fn show_focus_mode(&mut self, f: Option<(isize, Slot, Place)>, scroll: bool) {
        if f.is_none() && self.focus.is_none() {
            return;
        }
        if let Some((w, slot, _)) = self.focus.filter(|o| f.is_none_or(|n| (n.0, n.1) != (o.0, o.1))) {
            if let Some(n) = self.index(w) {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.focus(cx, &s.what.clone(), None));
            }
        }
        self.focus = f;
        if let Some((w, slot, p)) = f {
            if let Some(n) = self.index(w) {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.focus_mode(cx, &s.what.clone(), Some(p), scroll));
                self.focus_name = self.screens[n].spot(slot, p).map(|s| s.0.label.clone()).unwrap_or_default();
            }
        }
        crate::uia::focused(self);
    }
    fn press_focus(&mut self, menu: bool) {
        let Some((w, slot, p)) = self.focus else { return };
        let Some(n) = self.index(w) else { return };
        let Some((s, r)) = self.screens[n].spot(slot, p).map(|(s, r)| (s.clone(), r)) else { return };
        // Shift+F10 opens the normal menu, never the Shift+right click action (End task).
        let act = if menu { s.alt } else { s.act };
        let (x, y) = if matches!(act, Act::Tray(_) | Act::TrayMenu(_)) { r.center_point() } else { (r.x, r.bottom()) };
        self.act(act, At { monitor: self.screens[n].m.id, slot, from: r, x, y });
    }
    fn adjust_hold(&mut self, steps: i32) {
        self.try_out_grouped(Some(UndoGroup::Slide(Slide::GameHold)), |c| c.games.hold = step(c.games.hold + steps as f32 / 10.0, 10.0));
    }
    /// Arrow keys on a slider change it.
    fn nudge(&mut self, key: VIRTUAL_KEY) -> bool {
        let Some((w, slot, p)) = self.focus else { return false };
        let Some(n) = self.index(w) else { return false };
        let Some((Act::Slide(s), v)) = self.screens[n].spot(slot, p).map(|(s, _)| (s.act.clone(), s.value)) else { return false };
        if let Slide::Colour(channel) = s {
            let Some(hsv) = self.st.settings_view.own_colour else { return false };
            let Some(next) = colour_arrow(hsv, channel, key) else { return false };
            self.slide_colour(channel, next);
            return true;
        }
        if matches!(key, VK_UP | VK_DOWN) { return false; }
        let by: f32 = if key == VK_LEFT { -0.05 } else { 0.05 };
        if matches!(s, Slide::GameHold) {
            self.adjust_hold(by.signum() as i32);
            return true;
        }
        self.slide_to(&s, (v + by).clamp(0.0, 1.0));
        self.slide_end(&s);
        true
    }
    /// After repainting: places have new numbers or are gone, and pages may be new.
    pub fn check_focus(&mut self) {
        // A list changed under its chrome: a place kept by number would be another control.
        let swapped: Vec<(isize, Slot)> = self.screens.iter_mut().flat_map(|s| s.swapped().into_iter().map(move |slot| (s.input, slot))).collect();
        if let Some((w, slot, p)) = self.focus.filter(|f| swapped.contains(&(f.0, f.1))) {
            // The tab that was pressed is still there, and the keyboard goes on from it.
            let name = self.index(w).and_then(|n| self.screens[n].spot(slot, p)).map(|s| s.0.label.as_str());
            if name != Some(self.focus_name.as_str()) {
                self.show_focus(None);
            }
        }
        if self.hover.is_some_and(|h| swapped.contains(&(h.0, h.1))) {
            self.hover = None;
        }
        let fold_revealed = self.st.settings_view.fold_revealed.take();
        if std::mem::take(&mut self.focus_tray) && self.panel() == Some(&What::Quick(Quick::Main)) && self.shown.menu.is_none() {
            if let Some((n, slot)) = self.front() {
                let p = self.screens[n].surface(slot).and_then(|s| first_tray(s.page.order().into_iter().filter_map(|p| Some((p, &s.page.spot(p)?.act)))));
                if let Some(p) = p {
                    self.focus_on(n, slot, p);
                }
            }
        } else if let Some((w, slot, p)) = self.focus {
            let there = self.index(w).is_some_and(|n| self.screens[n].spot(slot, p).is_some());
            self.show_focus_mode(there.then_some((w, slot, p)), !fold_revealed || slot != Slot::Desk);
        }
        if let (Some((w, x, y)), Grab::None) = (self.pointer, &self.grab) {
            if let Some(n) = self.index(w) {
                let over = self.hover;
                let hit = self.screens[n].hit(&self.st, x, y).map(|(s, p)| (w, s, p));
                if hit == over {
                    if let Some((_, slot, place)) = over {
                        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, place));
                    }
                } else {
                    self.point(n, Some((x, y)));
                }
                self.sync_recents_pointer(Instant::now());
            }
        }
        if self.st.field.is_some() {
            if let Some((n, slot)) = self.front() {
                let s = &self.screens[n];
                if let Some(r) = s.surface(slot).and_then(|f| Some(f.outer(f.page.caret()?))) {
                    let r = crate::surface::px(r, s.scale);
                    if slot == Slot::Desk {
                        win::caret(s.settings_hwnd, s.desk_map.x(r.x), s.desk_map.y(r.y), (r.h * s.desk_map.z).round() as i32);
                    } else {
                        win::caret(s.input, r.x as i32, r.y as i32, r.h as i32);
                    }
                }
            }
        }
    }

    // Keys pressed anywhere, from the hook.

    pub fn key(&mut self, k: keys::Key) {
        use keys::Key;
        let toggle = |a: &mut App, w: What| {
            let m = a.working();
            if a.is_open(&w, m) && !a.soft {
                a.close(true)
            } else {
                a.open(w, Some(m), None)
            }
        };
        match k {
            Key::Win => {
                if self.shown.panel.is_some() && !self.soft && self.panel() != Some(&What::Start) {
                    self.close(true)
                } else {
                    toggle(self, What::Start)
                }
            }
            Key::Start | Key::Search => toggle(self, What::Start),
            Key::Notes => {
                let m = self.working();
                if self.is_open(&What::Home, m) && !self.soft && self.st.tab == Tab::Notes {
                    self.close(true);
                } else {
                    self.st.tab = Tab::Notes;
                    self.open(What::Home, Some(m), None);
                    self.dirty |= topic::VIEW;
                }
            }
            Key::Sound => toggle(self, What::Widget(Island::Sound)),
            Key::NewNote => self.memo_action(crate::notes::Action::New, self.working()),
            Key::Clips => toggle(self, What::Clips),
            Key::Quick => toggle(self, What::Quick(Quick::Main)),
            Key::Tray => {
                self.open(What::Quick(Quick::Main), Some(self.working()), None);
                // The icons only have places once Quick settings has been painted.
                self.focus_tray = true;
            }
            Key::App(n, new) => {
                // Counted along the bar of the main screen, whatever the others show.
                let at = At { monitor: self.st.main, ..self.keyboard() };
                if let Some(id) = self.st.tasks_on(at.monitor).get(n).map(|t| t.id.clone()) {
                    self.act(if new { Act::NewWindow(id) } else { Act::App(id) }, at);
                }
            }
            Key::VolumeUp => self.volume(2),
            Key::VolumeDown => self.volume(-2),
            Key::Language => self.ask_language(40),
            Key::Mute => {
                self.clear_app_volume();
                let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                self.st.sound.muted ^= true;
                self.volume_shown();
            }
            Key::Switch(back) => {
                if self.st.switch.is_empty() {
                    self.windows();
                    self.switch_all = switch_order(&self.st.wins, &self.activation_history);
                    self.st.switch = self.switch_all.clone();
                    self.st.selected = first_switch_selection(&self.st.switch, self.switch_active(), back);
                    self.st.drafts.remove(&Field::Filter);
                    // A quick press switches at once, without showing anything.
                    self.after(Tick::Switcher, 90);
                    if !self.st.switch.is_empty() {
                        self.dirty |= topic::VIEW;
                    }
                } else {
                    self.choose(if back { -1 } else { 1 });
                }
            }
            Key::SwitchKey(k) => self.switch_key(VIRTUAL_KEY(k)),
            Key::SwitchDone => {
                let to = self.st.switch.get(self.st.selected).copied();
                self.end_switch(to.is_none());
                if let Some(h) = to {
                    self.mouse_watch.stop();
                    wins::activate(h);
                }
            }
            Key::Hotkey(hk) => {
                if let Some(name) = self.st.cfg.set_by_hotkey(hk).map(str::to_owned) {
                    self.run_set(&name);
                }
            }
            Key::Record(hk) => {
                if self.st.recording_set.is_some() {
                    self.record_hotkey(hk);
                }
            }
        }
    }
    fn choose(&mut self, by: isize) {
        let n = self.st.switch.len();
        if n > 0 {
            self.st.selected = (self.st.selected as isize + by).rem_euclid(n as isize) as usize;
            self.dirty |= topic::VIEW;
        }
    }
    pub fn open_switcher(&mut self) {
        if keys::switching() && !self.switch_all.is_empty() {
            self.open(What::Switcher, Some(self.working()), None);
        }
    }
    pub fn clear_switch(&mut self) {
        self.cancel(Tick::Switcher);
        keys::end_switch(self.switch_generation);
        self.st.switch.clear();
        self.switch_all.clear();
    }
    fn end_switch(&mut self, cancel: bool) {
        if self.switch_focused && self.panel() == Some(&What::Switcher) {
            // close also ends the hook session for a mouse pick while Alt is down.
            return self.close(cancel);
        }
        self.clear_switch();
        if self.panel() == Some(&What::Switcher) {
            self.close(false);
        }
    }
    fn switch_key(&mut self, k: VIRTUAL_KEY) {
        let filter = !self.st.draft(Field::Filter).is_empty();
        match k {
            VK_ESCAPE => return self.end_switch(true),
            VK_LEFT => return self.choose(-1),
            VK_RIGHT => return self.choose(1),
            VK_UP | VK_DOWN => return self.go_switcher(if k == VK_UP { -1.0 } else { 1.0 }),
            VK_DELETE => {
                if let Some(h) = self.st.switch.get(self.st.selected).copied() {
                    wins::close(h);
                    self.drop_from_switcher(h);
                }
                return;
            }
            VK_RETURN => return self.key(keys::Key::SwitchDone),
            VIRTUAL_KEY(0x31..=0x39) if !filter => {
                let i = (k.0 - VK_1.0) as usize;
                if i < self.st.switch.len() {
                    self.st.selected = i;
                    self.key(keys::Key::SwitchDone);
                }
                return;
            }
            VK_BACK => self.st.drafts.entry(Field::Filter).or_default().delete(Move::Left),
            _ => {
                let c = unsafe { char::from_u32(MapVirtualKeyW(k.0 as u32, MAPVK_VK_TO_CHAR) & 0xffff) };
                let Some(c) = c.filter(|c| c.is_alphanumeric() || *c == ' ') else { return };
                self.st.drafts.entry(Field::Filter).or_default().insert(&c.to_lowercase().to_string());
            }
        }
        self.filter_switcher();
    }
    /// A window that is being closed has no place there any more. What was chosen stays so, or the next one is.
    pub fn drop_from_switcher(&mut self, h: isize) {
        let before = self.st.switch.iter().take(self.st.selected).any(|x| *x == h);
        self.st.switch.retain(|x| *x != h);
        self.switch_all.retain(|x| *x != h);
        self.st.selected = (self.st.selected - before as usize).min(self.st.switch.len().saturating_sub(1));
        self.dirty |= topic::VIEW;
    }
    /// One row up or down.
    fn go_switcher(&mut self, dy: f32) {
        let Some((n, slot)) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        let Some(here) = s.page.out.spots.get(self.st.selected).map(|s| s.r) else { return };
        let best = s.page.out.spots.iter().enumerate().filter(|(_, s)| matches!(s.act, Act::Window(_)) && (s.r.y - here.y) * dy > 1.0).min_by(|a, b| {
            let d = |r: &Rect| (r.y - here.y).abs() * 10.0 + (r.cx() - here.cx()).abs();
            d(&a.1.r).total_cmp(&d(&b.1.r))
        });
        if let Some((i, _)) = best {
            self.st.selected = i;
            self.dirty |= topic::VIEW;
        }
    }
    fn filter_switcher(&mut self) {
        let q = self.st.draft(Field::Filter).trim().to_string();
        let st = &self.st;
        let fits = |h: &isize| {
            let Some(w) = st.wins.iter().find(|w| w.hwnd == *h) else { return false };
            let app = st.owner.get(h).map(|o| st.app_name(o)).unwrap_or_default();
            q.is_empty() || smooth_core::search::score(&q, &app).max(smooth_core::search::score(&q, &w.title)).is_some()
        };
        let v: Vec<isize> = self.switch_all.iter().filter(|h| fits(h)).copied().collect();
        self.st.switch = v;
        self.st.selected = 0;
        self.dirty |= topic::VIEW | topic::EDIT;
        if self.waiting(Tick::Switcher) {
            self.later(Tick::Switcher, 0);
        }
    }

    /// Put a panel that opened by itself under the user's control.
    fn keep_open(&mut self, h: isize) {
        self.soft = false;
        self.cancel(Tick::Unhover);
        if !self.run.hands_off {
            win::focus(h);
        }
    }

    // Dragging from other programs, and hovering icons with our own items.

    pub(crate) fn set_file_hover(&mut self, icon: Option<(isize, String)>) {
        if self.file_hover.icon != icon {
            self.cancel(Tick::FileHover);
            self.file_hover.icon = icon;
            if self.file_hover.icon.is_some() {
                self.after(Tick::FileHover, 600);
            }
        }
    }

    pub(crate) fn clear_file_hover(&mut self, win: Option<isize>) {
        if self.file_hover.icon.as_ref().is_some_and(|a| win.is_none_or(|h| a.0 == h)) {
            self.file_hover.icon = None;
            self.cancel(Tick::FileHover);
        }
        if let Some((p_win, ..)) = self.pointer {
            if win.is_none_or(|h| p_win == h) {
                if let Some(n) = self.index(p_win) {
                    self.point(n, None);
                }
            }
        }
    }

    pub(crate) fn still_taking(&self) -> bool {
        self.taking.as_ref().is_some_and(|t| self.run.hands_off || t.signal.active())
    }

    pub(crate) fn hover_taking(&mut self) {
        if self.taking.is_none() || !matches!(self.grab, Grab::None) {
            return;
        }
        if !self.still_taking() {
            return self.clear_file_hover(None);
        }
        let at = self.pointer();
        self.last = at;
        let Some(n) = screen_index_at(self.screens.iter().map(|s| (s.m.x, s.m.y, s.m.w, s.m.h)), at) else {
            self.clear_file_hover(None);
            return;
        };
        let screen = &self.screens[n];
        let covered = self.covered.contains(&screen.m.id);
        if covered {
            self.clear_file_hover(None);
            return;
        }
        let h = screen.input;
        let win_at = if self.run.hands_off { Some(h) } else { win::window_at(at.0, at.1) };
        if screen.side != Side::Here {
            if can_reveal_under_drag(screen.side, covered, self.at_edge(screen), h, win_at, win::is_topmost) {
                self.at_the_edge(n);
            }
            self.clear_file_hover(None);
            return;
        }
        if win_at != Some(h) {
            self.clear_file_hover(None);
            return;
        }
        let local = screen.point(at.0 - screen.m.x, at.1 - screen.m.y);
        let hit = screen.hit(&self.st, local.0, local.1);
        let icon = self.file_icon(n, hit).map(|id| (h, id));
        self.point(n, icon.is_some().then_some(local));
        self.set_file_hover(icon);
    }

    pub fn dragged(&mut self, h: isize, at: Option<(i32, i32)>) {
        if self.taking.is_some() { return; }
        if at.is_none() {
            self.later(Tick::Unhover, 350);
        }
        let Some(n) = self.index(h) else { return };
        let screen = &self.screens[n];
        let Some((x, y)) = at.filter(|_| screen.drops.active() && !self.covered.contains(&screen.m.id)) else {
            self.clear_file_hover(Some(h));
            return;
        };
        if !matches!(self.grab, Grab::None) {
            return;
        }
        let local = screen.point(x - screen.m.x, y - screen.m.y);
        let regular = screen.drops.regular_files();
        screen.drops.describe();
        self.stop_peek();
        self.hide_tip();
        self.last = (x, y);
        self.at_the_edge(n);
        let hit = self.screens[n].hit(&self.st, local.0, local.1);
        if matches!(hit, Some((Slot::Bar(Island::Pill), _))) && self.shown.panel.is_none() && self.st.cfg.home.stash {
            if let Some(r) = self.screens[n].island(Island::Pill) {
                (self.st.tab, self.st.day) = (Tab::Stash, self.st.today());
                self.open_soft(What::Home, self.screens[n].m.id, r);
            }
        }
        self.cancel(Tick::Unhover);
        let icon = if regular { self.file_icon(n, hit).map(|id| (h, id)) } else { None };
        let folder = regular && matches!(hit, Some((Slot::Bar(Island::Folder), _))) && self.is_island(n, Slot::Bar(Island::Folder));
        self.point(n, (icon.is_some() || folder).then_some(local));
        self.set_file_hover(icon);
    }

    fn file_icon(&self, n: usize, hit: Option<(Slot, Option<Place>)>) -> Option<String> {
        let (slot @ Slot::Bar(Island::Apps), Some(place)) = hit? else { return None };
        if !self.is_island(n, slot) { return None }
        self.screens[n].spot(slot, place)?.0.drag.clone()
    }

    pub fn raise_under_file(&mut self) {
        let Some((h, id)) = &self.file_hover.icon else { return };
        let Some(n) = self.index(*h) else { return };
        let s = &self.screens[n];
        let ours = self.still_taking();
        if self.taking.is_some() && !ours {
            return self.clear_file_hover(None);
        }
        if !can_raise_under_drag(s.drops.regular_files(), ours, self.covered.contains(&s.m.id), !matches!(self.grab, Grab::None)) {
            return;
        }
        // The layout can change under a stationary pointer during the 600 ms wait.
        let (x, y) = self.pointer();
        if !self.run.hands_off && ours && win::window_at(x, y) != Some(*h) {
            return self.clear_file_hover(None);
        }
        let (x, y) = s.point(x - s.m.x, y - s.m.y);
        if self.file_icon(n, s.hit(&self.st, x, y)).as_ref() != Some(id) {
            if ours { self.hover_taking(); }
            return;
        }
        let windows: Vec<_> = self.st.windows_on(id, s.m.id).iter().map(|w| w.hwnd).collect();
        if let Some(w) = self.file_hover.window(&windows, self.st.active) {
            wins::activate(w);
            if ours {
                self.raise_overlays(w);
            }
        }
    }
    /// Asked for by a screen reader.
    pub fn asked(&mut self, h: isize, id: usize, what: Ask) {
        self.finish_colour_drag();
        let Some((slot, place)) = crate::uia::decode(id) else { return };
        let Some(n) = self.index(h) else { return };
        let Some((s, r)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
        match (what, &s.act) {
            (Ask::Focus, _) => {
                if matches!(slot, Slot::Bar(_)) && self.st.island_replying() {
                    self.desk_left = true;
                    self.take_keyboard(self.screens[n].m.id);
                }
                self.focus_on(n, slot, place);
            }
            (Ask::Value(v), Act::Slide(x)) => {
                self.slide_to(x, v);
                self.slide_end(x);
            }
            (Ask::Text(t), Act::Field(f)) => {
                if matches!(slot, Slot::Bar(_)) {
                    self.desk_left = true;
                    self.take_keyboard(self.screens[n].m.id);
                }
                self.set_field(Some(*f));
                if *f == Field::Note {
                    self.st.area.edit.select_all();
                    self.st.area.edit.insert(&t);
                    self.st.area.follow.set(true);
                } else {
                    self.st.drafts.insert(*f, TextBox::new(&t));
                }
                self.dirty |= topic::EDIT;
                self.edited(*f);
            }
            _ => self.act(s.act, At { monitor: self.screens[n].m.id, slot, from: r, x: r.x, y: r.bottom() }),
        }
    }

    /// Beside the pointer, far enough for its shadow not to change the colour being picked.
    pub fn cursor_tip(&mut self, text: String, x: i32, y: i32) {
        let id = util::monitor_at(x, y);
        let Some(s) = self.screens.iter().find(|s| s.m.id == id) else { return };
        let (ux, uy) = s.point(x - s.m.x, y - s.m.y);
        let side = if ux + 180.0 > s.ctx.w { -90.0 } else { 90.0 };
        self.shown.picker = Some(Panel::new(What::Tip(text), id, rect(ux + side - 20.0, uy + 10.0, 40.0, 20.0)));
        self.dirty |= topic::VIEW;
    }
}

fn switch_order(windows: &[wins::Win], history: &[isize]) -> Vec<isize> {
    let handles = windows.iter().map(|w| w.hwnd);
    let mut remaining: HashSet<_> = handles.clone().collect();
    history.iter().copied().chain(handles).filter(|h| remaining.remove(h)).collect()
}

fn first_switch_selection(windows: &[isize], active: isize, back: bool) -> usize {
    let last = windows.len().saturating_sub(1);
    match (windows.iter().position(|&h| h == active), back) {
        (Some(i), false) if i < last => i + 1,
        (Some(i), true) if i > 0 => i - 1,
        (_, true) => last,
        _ => 0,
    }
}

fn colour_arrow(hsv: Hsv, channel: Channel, key: VIRTUAL_KEY) -> Option<Hsv> {
    let by = if matches!(key, VK_LEFT | VK_DOWN) { -0.05 } else { 0.05 };
    Some(match (channel, key) {
        (Channel::Field, VK_LEFT | VK_RIGHT) => Hsv { saturation: (hsv.saturation + by).clamp(0.0, 1.0), ..hsv },
        (Channel::Field, VK_UP | VK_DOWN) => Hsv { value: (hsv.value + by).clamp(0.0, 1.0), ..hsv },
        (Channel::Hue, VK_LEFT | VK_RIGHT) => hsv.with_hue(hsv.hue + by, true),
        _ => return None,
    })
}

fn wheel_steps(turned: &mut i32, target: &mut Option<String>, now: Option<&str>, delta: i32) -> i32 {
    if target.as_deref() != now {
        *turned = 0;
        *target = now.map(str::to_string);
    }
    *turned += delta;
    let steps = *turned / 60;
    *turned -= steps * 60;
    steps
}

fn can_drag_island(locked: bool, panel_open: bool, side: Side) -> bool {
    !locked && !panel_open && side == Side::Here
}

fn screen_index_at(mut bounds: impl Iterator<Item = (i32, i32, i32, i32)>, (x, y): (i32, i32)) -> Option<usize> {
    bounds.position(|(mx, my, mw, mh)| (mx..mx + mw).contains(&x) && (my..my + mh).contains(&y))
}

fn can_reveal_under_drag(
    side: Side,
    covered: bool,
    at_edge: bool,
    input: isize,
    win_at: Option<isize>,
    topmost: impl FnOnce(isize) -> bool,
) -> bool {
    side != Side::Here && !covered && at_edge && (win_at == Some(input) || !win_at.is_some_and(topmost))
}

fn can_raise_under_drag(regular_files: bool, taking_active: bool, covered: bool, grabbing: bool) -> bool {
    (regular_files || taking_active) && !covered && !grabbing
}

fn first_tray<'a>(mut spots: impl Iterator<Item = (Place, &'a Act)>) -> Option<Place> {
    spots.find_map(|(p, a)| matches!(a, Act::Tray(_)).then_some(p))
}

fn pointer_moved(origin: &mut Option<(i32, i32)>, at: (i32, i32)) -> bool {
    match *origin {
        Some(start) if (at.0 - start.0).abs().max((at.1 - start.1).abs()) <= 4 => false,
        Some(_) => {
            *origin = None;
            true
        }
        None => true,
    }
}

fn between((from, to): (f32, f32), v: f32) -> f32 {
    from + (to - from) * v
}
/// To the nearest of `n` parts of one.
fn step(v: f32, n: f32) -> f32 {
    (v * n).round() / n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_arrows_keep_both_axes_in_the_field_and_lift_only_on_hue() {
        let h = Hsv { hue: 0.5, saturation: 0.0, value: 0.5 };
        for (key, saturation, value) in [(VK_LEFT, 0., 0.5), (VK_RIGHT, 0.05, 0.5), (VK_UP, 0., 0.55), (VK_DOWN, 0., 0.45)] {
            assert_eq!(colour_arrow(h, Channel::Field, key), Some(Hsv { saturation, value, ..h }));
        }
        assert_eq!(colour_arrow(h, Channel::Hue, VK_RIGHT), Some(Hsv { hue: 0.55, saturation: 0.7, value: 0.9 }));
        assert_eq!(colour_arrow(h, Channel::Hue, VK_UP), None);
        let now = Instant::now();
        let mut f = Finger::down(25.0, now);
        f.colour = Some((Channel::Field, 50.0));
        assert!(f.runs(now));
        f.drag(25.0, 51.0, now);
        assert!(!f.runs(now));
    }

    #[test]
    fn win_b_skips_controls_and_hidden_icons() {
        let controls = [(Place::Chrome(0), &Act::Wifi(true))];
        assert_eq!(first_tray(controls.into_iter()), None);
        let icons = [(Place::Chrome(1), &Act::Tray(3)), (Place::Chrome(2), &Act::Tray(6))];
        assert_eq!(first_tray(controls.into_iter().chain(icons)), Some(Place::Chrome(1)));
    }

    #[test]
    fn switcher_ignores_still_cursor_until_it_moves() {
        let mut origin = Some((500, 300));
        assert!(!pointer_moved(&mut origin, (500, 300)));
        assert!(!pointer_moved(&mut origin, (504, 297)));
        assert_eq!(origin, Some((500, 300)));
        assert!(pointer_moved(&mut origin, (505, 300)));
        assert_eq!(origin, None);
        assert!(pointer_moved(&mut origin, (500, 300)));
    }

    #[test]
    fn switch_order_uses_recency_before_window_stacking() {
        let window = |hwnd, minimized| wins::Win {
            hwnd,
            minimized,
            title: String::new(),
            aumid: String::new(),
            exe: String::new(),
            pid: 0,
            class: String::new(),
            monitor: 0,
        };
        // The topmost window is first in the enumeration and the minimized one is last.
        let windows = [window(3, false), window(1, false), window(5, false), window(4, false), window(2, true)];
        assert_eq!(switch_order(&windows, &[1, 2, 3]), [1, 2, 3, 5, 4]);
        assert_eq!(switch_order(&windows, &[1, 2, 99, 2, 3]), [1, 2, 3, 5, 4]);
    }

    #[test]
    fn first_switch_selection_steps_from_the_active_window_or_starts_at_an_end() {
        let windows = [1, 2, 3];
        assert_eq!(first_switch_selection(&windows, 1, false), 1);
        assert_eq!(first_switch_selection(&windows, 1, true), 2);
        assert_eq!(first_switch_selection(&windows, 99, false), 0);
        assert_eq!(first_switch_selection(&windows, 99, true), 2);
    }

    #[test]
    fn first_switch_selection_handles_one_or_no_windows() {
        for back in [false, true] {
            assert_eq!(first_switch_selection(&[1], 1, back), 0);
            assert_eq!(first_switch_selection(&[1], 0, back), 0);
            assert_eq!(first_switch_selection(&[], 0, back), 0);
        }
    }

    #[test]
    fn wheel_steps_do_not_bleed_between_apps() {
        let (mut turned, mut target) = (0, None);
        assert_eq!(wheel_steps(&mut turned, &mut target, Some("Spotify"), 30), 0);
        assert_eq!(wheel_steps(&mut turned, &mut target, Some("Spotify"), 30), 1);
        assert_eq!(wheel_steps(&mut turned, &mut target, Some("Spotify"), 30), 0);
        // Switching to another app discards the partial notch from the previous one.
        assert_eq!(wheel_steps(&mut turned, &mut target, Some("Discord"), 30), 0);
        assert_eq!(wheel_steps(&mut turned, &mut target, Some("Discord"), 30), 1);
        assert_eq!(wheel_steps(&mut turned, &mut target, None, -120), -2);
    }

    #[test]
    fn unlocked_bar_allows_dragging_all_islands_including_pill() {
        assert!(can_drag_island(false, false, Side::Here));
        assert!(!can_drag_island(true, false, Side::Here));
        assert!(!can_drag_island(false, true, Side::Here));
        assert!(!can_drag_island(false, false, Side::Pill));
        assert!(!can_drag_island(false, false, Side::Gone));
    }

    #[test]
    fn taking_drag_helpers_respect_monitors_edges_coverage_and_occlusion() {
        let screens = [(-2560, -180, 2560, 1440), (0, 0, 1920, 1080)];
        assert_eq!(screen_index_at(screens.into_iter(), (-10, 20)), Some(0));
        assert_eq!(screen_index_at(screens.into_iter(), (0, 0)), Some(1));
        assert_eq!(screen_index_at(screens.into_iter(), (1919, 1079)), Some(1));
        assert_eq!(screen_index_at(screens.into_iter(), (1920, 100)), None);

        // Auto-hidden bars reveal at the edge unless covered or occluded by another topmost window.
        for side in [Side::Panel, Side::Pill, Side::Gone] {
            assert!(can_reveal_under_drag(side, false, true, 17, Some(17), |_| true));
            assert!(can_reveal_under_drag(side, false, true, 17, Some(99), |_| false));
            assert!(can_reveal_under_drag(side, false, true, 17, None, |_| false));
            assert!(!can_reveal_under_drag(side, false, true, 17, Some(99), |_| true));
            assert!(!can_reveal_under_drag(side, true, true, 17, Some(17), |_| false));
            assert!(!can_reveal_under_drag(side, false, false, 17, Some(17), |_| false));
        }
        assert!(!can_reveal_under_drag(Side::Here, false, true, 17, Some(17), |_| false));

        // Foreign drags require regular files; our own drags allow text, pictures and files too.
        assert!(can_raise_under_drag(true, false, false, false));
        assert!(!can_raise_under_drag(false, false, false, false));
        assert!(can_raise_under_drag(false, true, false, false));
        assert!(!can_raise_under_drag(false, true, true, false));
        assert!(!can_raise_under_drag(false, true, false, true));
    }
}
