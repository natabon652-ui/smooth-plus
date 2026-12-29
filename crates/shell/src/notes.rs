//! Notes keep their own selection and scroll, independent of Start and the clipboard.
use crate::app::{file, App, Tick};
use crate::state::{Act, Field, Menu, State, To, What};
use crate::views::topic;
use smooth_core::date::Date;
use smooth_core::edit::{TextArea, TextBox};
use smooth_core::i18n::tr;
use smooth_core::{quickadd, store};
use smooth_platform::util;
use std::cell::Cell;
use std::cmp::Reverse;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Shelf {
    #[default]
    All,
    Book(u64),
    Bin,
}

#[derive(Clone, Copy)]
pub enum Action {
    New,
    Open(u64),
    Row(u64),
    Browse(Shelf),
    Page(usize),
    Name(Option<u64>),
    DeleteBook(u64),
    DefaultBook(u64),
    Back,
    List,
    Pin,
    Copy,
    Trash,
    Restore(u64),
    Erase(u64),
    Empty,
    Remind(u64, Option<i64>),
    Custom,
}

#[derive(Default)]
pub struct Pad {
    pub shelf: Shelf,
    pub current: Option<u64>,
    pub detail: bool,
    pub rows: Vec<usize>,
    pub selected: usize,
    pub scroll: Cell<f32>,
    pub first_book: usize,
    pub rename: Option<u64>,
    pub undo: Option<u64>,
    pub pending: bool,
    pub failed: bool,
    pub narrow: bool,
    pub single: Cell<bool>,
    pub invalid: bool,
}

impl State {
    pub fn memo(&self, id: u64) -> Option<&smooth_core::notes::Note> {
        self.notebook.notes.iter().find(|n| n.id == id)
    }

    pub fn select_note(&mut self, id: Option<u64>) {
        if id != self.pad.current {
            self.area = Default::default();
            self.pad.current = id;
            if let Some(n) = id.and_then(|id| self.memo(id)) {
                self.area.edit = TextArea::new(&n.text);
                self.area.edit.place(0, false);
            }
        }
        if let Some(i) = id.and_then(|id| self.pad.rows.iter().position(|&i| self.notebook.notes[i].id == id)) {
            self.pad.selected = i;
        }
    }

    // Rebuild only on navigation or a structural change, never under the pointer while typing.
    pub fn note_rows(&mut self) {
        let q = self.draft(Field::NoteSearch).trim();
        let data = &self.notebook.notes;
        let mut rows: Vec<_> = if !q.is_empty() {
            let ids: std::collections::HashSet<_> = self.notebook.find(q).iter().map(|n| n.id).collect();
            (0..data.len()).filter(|&i| ids.contains(&data[i].id)).collect()
        } else {
            (0..data.len()).filter(|&i| match self.pad.shelf {
                Shelf::All => data[i].removed.is_none(),
                Shelf::Book(id) => data[i].removed.is_none() && data[i].book == id,
                Shelf::Bin => data[i].removed.is_some(),
            }).collect()
        };
        rows.sort_by_key(|&i| Reverse((data[i].pinned, data[i].changed, data[i].id)));
        self.pad.rows = rows;
        self.pad.selected = self.pad.selected.min(self.pad.rows.len().saturating_sub(1));
        if self.pad.shelf == Shelf::Bin {
            self.select_note(None);
        } else if let Some(i) = self.pad.rows.iter().position(|&i| Some(data[i].id) == self.pad.current) {
            self.pad.selected = i;
        } else {
            self.select_note(self.pad.rows.first().map(|&i| data[i].id));
            self.pad.detail = false;
        }
    }

    pub fn memo_question(&self, m: Menu) -> Act {
        let c = &self.cfg.confirm;
        match m {
            Menu::RemoveBook(id) if !c.delete_book => Act::Memo(Action::DeleteBook(id)),
            Menu::EraseNote(id) if !c.erase_note => Act::Memo(Action::Erase(id)),
            Menu::EmptyBin if !c.empty_bin => Act::Memo(Action::Empty),
            _ => Act::Open(What::Menu(m)),
        }
    }
}

fn custom_time(text: &str, now: i64) -> Option<i64> {
    let today = Date::of(now);
    let mut time = text.trim().to_lowercase();
    for word in ["today", "tomorrow"] {
        time = time.replace(&tr(word).to_lowercase(), word);
    }
    let entry = quickadd::parse(&format!("@note {time}"), today)?;
    if entry.title != "@note" { return None }
    let at = entry.day.at(entry.minutes?);
    (at > now).then_some(at)
}

impl App {
    fn notes_changed(&mut self) {
        self.unsaved.notebook = true;
        self.st.pad.pending = true;
        self.later(Tick::NoteSave, 500);
        self.dirty |= topic::EDIT;
    }

    pub fn sync_note(&mut self) {
        let Some(id) = self.st.pad.current else { return };
        let Some(n) = self.st.notebook.get_mut(id) else { return };
        let text = self.st.area.edit.text();
        if n.removed.is_none() && n.text != text {
            n.text.clear();
            n.text.push_str(text);
            n.changed = util::local_now();
            self.notes_changed();
        }
    }

    pub fn save_notes(&mut self) {
        self.sync_note();
        if !self.unsaved.notebook || self.run.hands_off { return }
        self.note_save_result(store::save(&file("notes.json"), &self.st.notebook));
    }

    pub(crate) fn note_save_result(&mut self, result: std::io::Result<()>) {
        let failed = result.is_err();
        self.cancel(Tick::NoteSave);
        self.st.pad.failed = failed;
        self.st.pad.pending = failed;
        self.unsaved.notebook = failed;
        if failed {
            self.after(Tick::NoteSave, 3000);
        }
        self.dirty |= topic::EDIT;
    }

    pub fn leave_note(&mut self) {
        self.sync_note();
        if let Some(id) = self.st.pad.current.filter(|_| self.st.area.edit.text().trim().is_empty()) {
            self.st.notebook.notes.retain(|n| n.id != id);
            self.st.select_note(None);
            self.st.pad.detail = false;
            self.st.note_rows();
            self.notes_changed();
        }
        self.save_notes();
    }

    pub fn open_notes(&mut self) {
        // A search result can stop matching its query while it is being edited.
        // Reopening it should still give the same document, caret and undo stack.
        if self.st.pad.current.is_none() || self.st.draft(Field::NoteSearch).is_empty() {
            self.st.note_rows();
        }
        let edit = self.st.pad.detail && self.st.pad.current.is_some();
        let follow = self.st.area.follow.get();
        self.set_field(Some(if edit { Field::Note } else { Field::NoteSearch }));
        self.st.area.follow.set(follow);
    }

    pub fn filter_notes(&mut self) {
        self.leave_note();
        self.st.pad.shelf = Shelf::All;
        self.st.pad.detail = false;
        self.st.pad.scroll.set(0.);
        self.st.note_rows();
        self.st.pad.selected = 0;
        self.dirty |= topic::VIEW;
    }

    fn browse_notes(&mut self, shelf: Shelf) {
        self.set_field(Some(Field::NoteSearch));
        self.st.pad.shelf = shelf;
        self.st.pad.scroll.set(0.);
        self.st.pad.detail = false;
        self.st.drafts.insert(Field::NoteSearch, TextBox::default());
        self.st.note_rows();
    }

    fn edit_note(&mut self, id: u64) {
        self.st.select_note(Some(id));
        self.st.pad.detail = true;
        self.set_field(Some(Field::Note));
        self.reveal = true;
    }

    pub fn submit_memo(&mut self, f: Field, text: &str) {
        match f {
            Field::BookName if !text.is_empty() => {
                let name = text.chars().take(80).collect::<String>();
                if let Some(id) = self.st.pad.rename.take() {
                    if let Some(b) = self.st.notebook.books.iter_mut().find(|b| b.id == id) {
                        b.name = name;
                    }
                    self.set_field(Some(Field::NoteSearch));
                } else {
                    self.leave_note();
                    let id = self.st.notebook.add_book(name);
                    self.browse_notes(Shelf::Book(id));
                }
                self.notes_changed();
                self.dirty |= topic::VIEW;
            }
            Field::RemindTime => {
                let Some(at) = custom_time(text, util::local_now()) else {
                    self.st.pad.invalid = true;
                    self.dirty |= topic::EDIT;
                    return;
                };
                if let Some(id) = self.st.pad.current {
                    self.memo_action(Action::Remind(id, Some(at)), self.st.monitor);
                }
            }
            _ => {}
        }
    }

    pub fn memo_action(&mut self, action: Action, monitor: isize) {
        use Action::*;
        self.show_focus(None);
        self.dirty |= topic::VIEW;
        let now = util::local_now();
        match action {
            New | Open(_) => {
                let inside = self.is_open(&What::Notes, monitor);
                if !inside {
                    self.open(What::Notes, Some(monitor), None);
                }
                self.leave_note();
                let id = if let Open(id) = action {
                    if self.st.toast.as_ref().is_some_and(|t| t.to == To::Memo(id)) {
                        self.st.toast = None;
                        self.dirty |= topic::PILL;
                    }
                    if !self.st.memo(id).is_some_and(|n| n.removed.is_none()) { return }
                    self.browse_notes(Shelf::All);
                    id
                } else {
                    let shelf = match self.st.pad.shelf {
                        Shelf::Book(id) if inside => Shelf::Book(id),
                        _ => Shelf::All,
                    };
                    let book = if let Shelf::Book(id) = shelf { id } else { self.st.cfg.home.note_book };
                    let id = self.st.notebook.add(book, now);
                    self.browse_notes(shelf);
                    id
                };
                self.edit_note(id);
            }
            Row(id) => {
                if self.st.memo(id).is_some_and(|n| n.removed.is_none()) {
                    if self.st.pad.current != Some(id) {
                        self.leave_note();
                        self.st.note_rows();
                    }
                    self.edit_note(id);
                }
            }
            Browse(shelf) => {
                self.leave_note();
                self.browse_notes(shelf);
            }
            Page(first) => self.st.pad.first_book = first,
            Name(id) => {
                self.save_notes();
                self.st.pad.rename = id;
                let name = self.st.notebook.books.iter().find(|b| Some(b.id) == id).map_or("", |b| b.name.as_str());
                let mut field = TextBox::new(name);
                field.select_all();
                self.st.drafts.insert(Field::BookName, field);
                self.set_field(Some(Field::BookName));
            }
            DefaultBook(id) => self.try_out(|c| c.home.note_book = id),
            Back => {
                self.leave_note();
                self.st.pad.detail = false;
                self.set_field(Some(Field::NoteSearch));
            }
            List => {
                self.st.area.edit.list();
                self.set_field(Some(Field::Note));
                self.st.area.follow.set(true);
                self.sync_note();
            }
            Copy => { self.copy(self.st.area.edit.text()); }
            Custom => {
                self.st.pad.invalid = false;
                self.st.drafts.insert(Field::RemindTime, TextBox::default());
                self.set_field(Some(Field::RemindTime));
            }
            Remind(id, at) => {
                if let Some(n) = self.st.notebook.get_mut(id) {
                    n.remind = at;
                    self.notes_changed();
                    self.save_notes();
                }
                self.set_field(Some(Field::Note));
            }
            Pin => {
                self.sync_note();
                if let Some(n) = self.st.pad.current.and_then(|id| self.st.notebook.get_mut(id)) {
                    n.pinned ^= true;
                    self.notes_changed();
                    self.st.note_rows();
                    self.reveal = true;
                }
            }
            Trash | DeleteBook(_) | Restore(_) | Erase(_) | Empty => {
                let current = self.st.pad.current;
                self.leave_note();
                let notes = &mut self.st.notebook;
                match action {
                    Trash => {
                        if let Some(id) = current.filter(|id| notes.notes.iter().any(|n| n.id == *id)) {
                            notes.remove(id, now);
                            self.st.pad.undo = Some(id);
                            self.later(Tick::NoteUndo, 6000);
                        }
                    }
                    DeleteBook(id) => {
                        notes.remove_book(id, now);
                        if self.st.pad.shelf == Shelf::Book(id) {
                            self.st.pad.shelf = Shelf::All;
                        }
                    }
                    Restore(id) => notes.restore(id),
                    Erase(id) => notes.erase(id),
                    Empty => notes.notes.retain(|n| n.removed.is_none()),
                    _ => unreachable!(),
                }
                if !self.st.notebook.notes.iter().any(|n| n.removed.is_some()) && self.st.pad.shelf == Shelf::Bin {
                    self.st.pad.shelf = Shelf::All;
                }
                if !self.st.pad.undo.is_some_and(|id| self.st.memo(id).is_some_and(|n| n.removed.is_some())) {
                    self.st.pad.undo = None;
                }
                self.st.note_rows();
                self.st.pad.detail = false;
                self.set_field(Some(Field::NoteSearch));
                if let Restore(id) = action {
                    if self.st.pad.rows.iter().any(|&i| self.st.notebook.notes[i].id == id) {
                        self.edit_note(id);
                    }
                }
                self.notes_changed();
                self.save_notes();
            }
        }
    }

    pub fn notes_key(&mut self, k: VIRTUAL_KEY, ctrl: bool) -> bool {
        if self.panel() != Some(&What::Notes) || self.shown.menu.is_some() { return false }
        if ctrl && k == VK_N {
            self.memo_action(Action::New, self.st.monitor);
            return true;
        }
        if self.focus.is_some() || !matches!(self.st.field, Some(Field::NoteSearch) | None) { return false }
        let p = &mut self.st.pad;
        match k {
            VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT => {
                let by = match k { VK_UP => -1, VK_DOWN => 1, VK_PRIOR => -5, _ => 5 };
                p.selected = p.selected.saturating_add_signed(by).min(p.rows.len().saturating_sub(1));
                self.reveal = true;
                self.dirty |= topic::VIEW;
            }
            VK_RETURN if p.shelf != Shelf::Bin => {
                if let Some(&i) = p.rows.get(p.selected) {
                    let id = self.st.notebook.notes[i].id;
                    self.memo_action(Action::Row(id), self.st.monitor);
                }
            }
            _ => return false,
        }
        true
    }

    pub fn remind_note(&mut self, now: i64) {
        if self.st.ringing.is_some() || self.st.answering() || self.st.toast.as_ref().is_some_and(|t| t.timer.active(std::time::Instant::now())) {
            return;
        }
        let Some(n) = self.st.notebook.notes.iter_mut()
            .filter(|n| n.removed.is_none() && n.remind.is_some_and(|at| at <= now))
            .min_by_key(|n| n.remind) else { return };
        let id = n.id;
        let title: String = n.title().chars().take(120).collect();
        n.remind = None;
        self.notes_changed();
        self.save_notes();
        self.say(&title, tr("Notes"));
        if let Some(t) = &mut self.st.toast {
            t.to = To::Memo(id);
        }
        if !self.run.hands_off {
            unsafe {
                let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(windows::Win32::UI::WindowsAndMessaging::MB_ICONEXCLAMATION);
            }
        }
        self.dirty |= topic::PILL | topic::VIEW;
    }
}

#[test]
fn reminders_need_a_valid_future_time() {
    let day = Date::new(2026, 12, 29);
    let now = day.at(12 * 60);
    assert_eq!(custom_time("tomorrow 9:00", now), Some(day.add(1).at(540)));
    assert_eq!(custom_time("19:30", now), Some(day.at(1170)));
    for bad in ["12:00", "yesterday 19:00", "25:00", "tomorrow"] {
        assert_eq!(custom_time(bad, now), None);
    }
}
