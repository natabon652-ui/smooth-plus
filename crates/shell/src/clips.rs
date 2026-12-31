//! What was copied: keeping it, choosing from it, putting it where the user was writing, and offering
//! a screenshot in the pill.
use crate::app::{file, App, Tick};
use crate::icons::BIG;
use crate::jobs::Copied;
use crate::overlay::Slot;
use crate::state::*;
use crate::surface::Place;
use crate::take::{self, Load};
use crate::ui::Ui;
use crate::views::{clips, topic};
use crate::win;
use smooth_compose::Bitmap;
use smooth_core::config::Island;
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::rect;
use smooth_core::stash::{is_shot, Picture, Sort, StashKind};
use smooth_platform::image::Pixels;
use smooth_platform::{apps, clipboard, keys, util, wins};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// On its way to where the user was writing.
pub struct Pasting {
    what: Option<StashKind>,
    to: isize,
    since: Instant,
    /// Since when that window has the keyboard.
    there: Option<Instant>,
}
/// On the pointer, on its way into another program.
pub struct Taking {
    id: u64,
    pub signal: std::sync::Arc<take::Signal>,
    /// What hangs on the pointer, and how large.
    look: Rc<Bitmap>,
    pub size: (f32, f32),
    /// The picture itself, if it is one.
    face: Option<Rc<Bitmap>>,
    pub at: (i32, i32),
    when: Instant,
    /// How fast it goes to the right, in pixels a second, and how far it leans for that.
    speed: f32,
    lean: f32,
}
/// A picture that is about to fly into the pill, and from where.
pub struct Flight {
    pub picture: Rc<Bitmap>,
    pub at: (i32, i32),
    pub width: f32,
    /// It has not been seen yet.
    pub fresh: bool,
}
/// How long a screenshot stays after somebody looked at it, and after a drag that came to nothing.
const LINGER: Duration = Duration::from_millis(2500);
const AGAIN: Duration = Duration::from_secs(5);
/// The Snipping Tool tells about its screenshot too.
const SNIPPING: &str = "Microsoft.ScreenSketch_";
/// How many large pictures stay in memory while the list is open.
const LARGE: usize = 12;

pub fn retire_pictures(stash: &smooth_core::stash::Stash, gone: Vec<String>) {
    let ours = file("stash");
    for p in gone {
        let path = std::path::Path::new(&p);
        if path.starts_with(&ours) && !stash.items.iter().any(|i| i.face() == Some(p.as_str())) {
            let _ = std::fs::remove_file(path);
            // Its folder goes with it; one that is not empty stays by itself.
            if let Some(dir) = path.parent().filter(|d| *d != ours) {
                let _ = std::fs::remove_dir(dir);
            }
        }
    }
}

impl App {
    /// Something was copied somewhere.
    pub fn copied(&mut self, c: Copied) {
        // A code that was just offered is already there.
        if let (StashKind::Text(t), Some(code)) = (&c.kind, &self.st.code) {
            if *t == code.digits {
                return;
            }
        }
        if !self.st.cfg.feeds.clipboard {
            return;
        }
        if self.st.cfg.feeds.skip_secrets && matches!(&c.kind, StashKind::Text(t) if smooth_core::secrets::looks_secret(t)) {
            return;
        }
        let shot = c.picture.is_some_and(|p| p.shot);
        // Its editor copies after every stroke. Only the last version is worth keeping.
        let front = wins::foreground();
        let editing = shot && self.st.wins.iter().any(|w| w.hwnd == front && is_shot(&w.exe, None));
        if let Some(old) = self.sketch.take().filter(|_| editing) {
            if self.st.stash.items.first().is_some_and(|i| i.id == old && !i.pinned && i.kind != c.kind) {
                let gone = self.st.stash.remove(old);
                self.forget_pictures(gone);
            }
        }
        self.keep_as(c.kind, c.picture);
        let Some(id) = self.st.stash.items.first().map(|i| i.id) else { return };
        if editing {
            self.sketch = Some(id);
        } else if let Some(p) = c.small.filter(|_| shot) {
            self.offer(id, p);
        }
    }
    pub fn keep(&mut self, k: StashKind) {
        self.keep_as(k, None);
    }
    fn keep_as(&mut self, k: StashKind, p: Option<Picture>) {
        let gone = self.st.stash.push(k, util::now(), p);
        self.forget_pictures(gone);
    }
    /// The list has changed, and these pictures are no longer in it.
    pub fn forget_pictures(&mut self, gone: Vec<String>) {
        self.to.ocr.changed();
        self.scan_shots();
        self.to.text_copy.drop_missing(&self.st.stash);
        if self.st.text_copy.as_ref().is_some_and(|c| self.st.stash.get(c.id).is_none()) {
            self.st.text_copy = None;
            self.cancel(Tick::OcrCopy);
        }
        if self.st.qr_item.is_some_and(|id| self.st.stash.get(id).is_none()) {
            self.st.qr_item = None;
        }
        self.st.qr_cache.borrow_mut().retain(|id, _| self.st.stash.get(*id).is_some());
        let ours = file("stash");
        for p in gone {
            let path = std::path::Path::new(&p);
            if path.starts_with(&ours) {
                let mut icons = self.st.icons.borrow_mut();
                icons.remove(&format!("preview:{p}"));
                icons.remove(&format!("{BIG}{p}"));
                // A failed save must leave the previous history's pictures usable.
                if self.clipboard_history.writable() {
                    self.clipboard_history.retired_pictures.push(p);
                }
            }
        }
        if self.st.shot.is_some_and(|s| self.st.stash.get(s.id).is_none()) {
            self.drop_shot();
        }
        if self.panel() == Some(&What::Clips) {
            self.list_clips();
        }
        self.unsaved.stash = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::LISTS;
    }
    /// Large pictures come in one by one while somebody goes through the list.
    pub fn thin_out(&mut self) {
        let shot = self.st.shot.and_then(|s| Some(format!("{BIG}{}", self.st.stash.get(s.id)?.face()?)));
        let open = matches!(self.panel(), Some(What::Clips | What::Shot));
        let mut icons = self.st.icons.borrow_mut();
        let n = icons.keys().filter(|k| k.starts_with(BIG)).count();
        if !open && n > 0 || n > LARGE {
            icons.retain(|k, _| !k.starts_with(BIG) || shot.as_ref() == Some(k));
        }
    }

    // Pause on any covered monitor, independent of the "step aside" keyboard preference.
    pub fn scan_shots(&mut self) {
        self.to.ocr.dispatch(&self.link, &self.st.stash, self.st.cfg.feeds.recognizes_shots(), !self.covered.is_empty());
    }

    pub fn recognized(&mut self, answer: crate::jobs::ocr::Answer) {
        let enabled = self.st.cfg.feeds.recognizes_shots() && self.covered.is_empty();
        if self.to.ocr.finish(answer, &mut self.st.stash, enabled) {
            // Piggyback on normal saves (including exit) instead of syncing the disk per frame.
            self.unsaved.stash = true;
            if self.panel() == Some(&What::Clips) && !self.st.draft(Field::Clips).trim().is_empty() {
                self.st.gentle = true;
                self.list_clips();
            }
            self.scan_shots();
        }
        // After cancellation or a failure, the normal fullscreen check resumes the queue.
    }

    /// Explicitly recognize real lines from a picture and copy them to the Windows clipboard.
    /// Runs even when background screenshot OCR is off or a full-screen window is active.
    pub fn copy_text_from_image(&mut self, id: u64) {
        let Some(StashKind::Image(path)) = self.st.stash.get(id).map(|i| i.kind.clone()) else { return };
        let sequence = if self.run.hands_off { 0 } else { clipboard::sequence() };
        let Some(copy) = self.to.text_copy.dispatch(&self.link, id, path, sequence) else { return };
        self.cancel(Tick::OcrCopy);
        self.st.text_copy = Some(copy);
        self.st.gentle = true;
        self.dirty |= topic::LISTS;
    }

    pub fn copied_text(&mut self, reply: crate::jobs::ocr::TextReply) {
        if !self.to.text_copy.take_reply(reply.token, reply.id, &self.st.stash) {
            if self.st.text_copy.as_ref().is_some_and(|c| c.token == reply.token) {
                self.st.text_copy = None;
                self.dirty |= topic::LISTS;
            }
            return;
        }
        let hands_off = self.run.hands_off;
        let host = self.link_host();
        let (stage, copied) = crate::jobs::ocr::resolve_copy_result(reply.result, |text| {
            if hands_off {
                clipboard::WriteChecked::Written
            } else {
                clipboard::write_if_unchanged(host, reply.sequence, &clipboard::Clip::Text(text.into()))
            }
        });
        if let Some(text) = copied {
            self.copied(Copied { kind: StashKind::Text(text), picture: None, small: None });
        }
        let until = Instant::now() + stage.linger();
        self.st.text_copy = Some(crate::jobs::ocr::TextCopy {
            id: reply.id,
            token: reply.token,
            stage,
            until: Some(until),
        });
        self.st.gentle = true;
        self.at(Tick::OcrCopy, until);
        self.dirty |= topic::LISTS;
        if !self.shows_text_copy(reply.id) {
            self.say(stage.label(), "");
        }
    }

    fn shows_text_copy(&self, id: u64) -> bool {
        match self.panel() {
            Some(What::Shot) => self.st.shot.is_some_and(|s| s.id == id),
            Some(What::Clips) => {
                if self.st.sort == Sort::Pictures {
                    self.st.clips.contains(&id)
                } else {
                    self.st.clips.get(self.st.selected) == Some(&id)
                }
            }
            _ => false,
        }
    }

    /// Toggle the QR code preview for a copied link item.
    pub fn toggle_qr(&mut self, id: u64, monitor: isize) {
        let Some(item) = self.st.stash.get(id).cloned() else { return };
        let Some(qr) = self.st.qr_for(&item) else { return };
        if !clips::qr_fits_on(&self.st, monitor, qr.size) {
            return;
        }
        if self.panel() != Some(&What::Clips) {
            self.open(What::Clips, Some(monitor), None);
        }
        if !self.st.clips.contains(&id) {
            self.st.drafts.insert(Field::Clips, TextBox::default());
            self.st.sort = Sort::All;
            self.list_clips();
        }
        let Some(idx) = self.st.clips.iter().position(|&c| c == id) else { return };
        if self.st.selected == idx && self.st.qr_item == Some(id) {
            self.st.qr_item = None;
        } else {
            self.st.selected = idx;
            self.st.qr_item = Some(id);
            self.reveal = true;
        }
        self.st.gentle = true;
        self.dirty |= topic::VIEW | topic::LISTS;
    }

    // The list.

    /// Look up what the list shows, and stay with what was selected.
    pub fn list_clips(&mut self) {
        let st = &mut self.st;
        if st.sort == Sort::Emoji {
            st.emoji_sections = smooth_core::emoji::sections(st.draft(Field::Clips), &st.recent_emojis);
            let n = smooth_core::emoji::total(&st.emoji_sections);
            st.selected = st.selected.min(n.saturating_sub(1));
            st.qr_item = None;
            self.dirty |= topic::LISTS;
            return;
        }
        let on = st.clips.get(st.selected).copied();
        st.clips = st.stash.find_with_ocr(st.draft(Field::Clips), st.sort, st.cfg.feeds.recognizes_shots());
        let at = on.and_then(|o| st.clips.iter().position(|c| *c == o));
        st.selected = at.unwrap_or(st.selected.min(st.clips.len().saturating_sub(1)));
        if st.sort == Sort::Pictures || st.clips.get(st.selected).copied() != st.qr_item {
            st.qr_item = None;
        }
        self.dirty |= topic::LISTS;
    }
    pub fn open_clips(&mut self) {
        self.st.qr_item = None;
        self.st.drafts.insert(Field::Clips, TextBox::default());
        self.st.now = util::local_now();
        self.sort_clips(Sort::All);
        self.set_field(Some(Field::Clips));
    }
    pub fn sort_clips(&mut self, s: Sort) {
        self.st.sort = s;
        self.first_clip();
    }
    /// Another list: begin at its top.
    pub fn first_clip(&mut self) {
        self.st.qr_item = None;
        self.st.clips.clear();
        self.list_clips();
        self.st.selected = if self.st.sort == Sort::Emoji { 0 } else { self.st.newest() };
        self.reveal = true;
        self.dirty |= topic::VIEW;
    }
    /// The pointer has moved: what it is on is selected.
    pub fn point_clip(&mut self) {
        if !matches!(self.panel(), Some(What::Clips | What::Notes)) || self.shown.menu.is_some() {
            return;
        }
        let Some((h, slot, Some(place @ Place::Body(_)))) = self.hover else { return };
        let Some(act) = self.screens.iter().find(|s| s.input == h).and_then(|s| s.spot(slot, place)).map(|(s, _)| s.act.clone()) else { return };
        match act {
            Act::Memo(crate::notes::Action::Row(id)) => {
                if let Some(i) = self.st.pad.rows.iter().position(|&i| self.st.notebook.notes[i].id == id).filter(|i| *i != self.st.pad.selected) {
                    self.st.pad.selected = i;
                    self.dirty |= topic::VIEW;
                }
            }
            Act::Paste(id) => {
                if let Some(i) = self.st.clips.iter().position(|c| *c == id).filter(|i| *i != self.st.selected) {
                    self.st.selected = i;
                    self.st.qr_item = None;
                    self.dirty |= topic::VIEW;
                }
            }
            Act::PasteEmoji(i) => {
                if i < smooth_core::emoji::total(&self.st.emoji_sections) && i != self.st.selected {
                    self.st.selected = i;
                    self.dirty |= topic::VIEW;
                }
            }
            _ => {}
        }
    }
    /// The keyboard in the list; `false` when the key means nothing there.
    pub fn clips_key(&mut self, k: VIRTUAL_KEY, ctrl: bool) -> bool {
        if self.panel() != Some(&What::Clips) || self.focus.is_some() || self.shown.menu.is_some() {
            return false;
        }
        if self.st.sort == Sort::Emoji {
            let n = smooth_core::emoji::total(&self.st.emoji_sections);
            let at = self.st.selected.min(n.saturating_sub(1));
            let last = n.saturating_sub(1);
            let to = match k {
                VK_UP => smooth_core::emoji::move_in_grid(&self.st.emoji_sections, clips::EMOJI_COLS, at, -1, 0),
                VK_DOWN => smooth_core::emoji::move_in_grid(&self.st.emoji_sections, clips::EMOJI_COLS, at, 1, 0),
                VK_LEFT => smooth_core::emoji::move_in_grid(&self.st.emoji_sections, clips::EMOJI_COLS, at, 0, -1),
                VK_RIGHT => smooth_core::emoji::move_in_grid(&self.st.emoji_sections, clips::EMOJI_COLS, at, 0, 1),
                VK_PRIOR => smooth_core::emoji::move_in_grid(&self.st.emoji_sections, clips::EMOJI_COLS, at, -(clips::PAGE as isize), 0),
                VK_NEXT => smooth_core::emoji::move_in_grid(&self.st.emoji_sections, clips::EMOJI_COLS, at, clips::PAGE as isize, 0),
                VK_HOME if ctrl => 0,
                VK_END if ctrl => last,
                VK_TAB if ctrl => {
                    let i = Sort::ALL.iter().position(|s| *s == self.st.sort).unwrap_or(0);
                    self.sort_clips(Sort::ALL[(i + 1) % Sort::ALL.len()]);
                    return true;
                }
                _ => {
                    if n == 0 {
                        return false;
                    }
                    let text = self.st.drafts.get(&Field::Clips);
                    let act = match k {
                        VK_RETURN if ctrl => Act::CopyEmoji(at),
                        VK_RETURN => Act::PasteEmoji(at),
                        VK_C if ctrl && text.is_none_or(|t| t.selected().is_empty()) => Act::CopyEmoji(at),
                        _ => return false,
                    };
                    self.act(act, self.keyboard());
                    return true;
                }
            };
            self.st.selected = to;
            self.reveal = true;
            self.dirty |= topic::VIEW;
            return true;
        }
        let (n, at) = (self.st.clips.len(), self.st.selected);
        let grid = self.st.sort == Sort::Pictures;
        let row = if grid { clips::COLS } else { 1 };
        let last = n.saturating_sub(1);
        let on = self.st.clips.get(at).copied();
        let to = match k {
            VK_UP if at >= row => at - row,
            // The last row may be a short one.
            VK_DOWN if at / row < last / row => (at + row).min(last),
            VK_UP | VK_DOWN => at,
            VK_LEFT if grid => at.saturating_sub(1),
            VK_RIGHT if grid => (at + 1).min(last),
            VK_PRIOR => at.saturating_sub(row * clips::PAGE),
            VK_NEXT => (at + row * clips::PAGE).min(last),
            VK_HOME if ctrl => 0,
            VK_END if ctrl => last,
            VK_TAB if ctrl => {
                let i = Sort::ALL.iter().position(|s| *s == self.st.sort).unwrap_or(0);
                self.sort_clips(Sort::ALL[(i + 1) % Sort::ALL.len()]);
                return true;
            }
            _ => {
                let Some(id) = on else { return false };
                let text = self.st.drafts.get(&Field::Clips);
                let act = match k {
                    VK_RETURN if ctrl => Act::StashCopy(id),
                    VK_RETURN => Act::Paste(id),
                    VK_P if ctrl => Act::StashPin(id),
                    // These belong to the text of the search as long as they can do something there.
                    VK_C if ctrl && text.is_none_or(|t| t.selected().is_empty()) => Act::StashCopy(id),
                    VK_DELETE if text.is_none_or(|t| t.selected().is_empty() && t.caret == t.len()) => Act::StashDelete(id),
                    _ => return false,
                };
                self.act(act, self.keyboard());
                return true;
            }
        };
        if to != self.st.selected {
            self.st.selected = to;
            self.st.qr_item = None;
        }
        self.reveal = true;
        self.dirty |= topic::VIEW;
        true
    }

    // Using it.

    /// Put it on the clipboard, if it is still there.
    fn put(&mut self, k: &StashKind) -> bool {
        // Automatic checks leave the user's clipboard alone.
        if self.run.hands_off {
            return true;
        }
        let clip = match k {
            StashKind::Text(t) | StashKind::Code { code: t, .. } => Some(clipboard::Clip::Text(t.clone())),
            StashKind::Files(f) => Some(f.iter().filter(|f| std::path::Path::new(f).exists()).cloned().collect::<Vec<_>>()).filter(|f| !f.is_empty()).map(clipboard::Clip::Files),
            StashKind::Image(p) => std::fs::read(p).ok().map(clipboard::Clip::Png),
        };
        match clip {
            Some(c) => clipboard::write(self.link_host(), &c),
            None => {
                self.say(tr("It is no longer there"), tr("The file was moved or deleted"));
                false
            }
        }
    }
    pub fn copy_item(&mut self, id: u64) {
        let Some(k) = self.st.stash.get(id).map(|i| i.kind.clone()) else { return };
        if self.put(&k) {
            self.keep(k);
            self.close(true);
            self.say(tr("Copied"), "");
        }
    }
    /// Copy it, go back to the window the user was in, and press Ctrl+V there.
    pub fn paste(&mut self, id: u64) {
        let Some(k) = self.st.stash.get(id).map(|i| i.kind.clone()) else { return };
        let to = self.before();
        // Windows does not pass keys on to a program that may do more than we may.
        let blocked = to == 0 || !wins::exists(to) || wins::is_shell(wins::pid(util::hwnd(to))) || wins::elevated(wins::pid(util::hwnd(to))) && !wins::elevated(std::process::id());
        if blocked || self.run.hands_off {
            return self.copy_item(id);
        }
        // Moving up is for when nobody is looking any more.
        self.close(false);
        self.keep(k.clone());
        self.pasting = Some(Pasting { what: Some(k), to, since: Instant::now(), there: None });
        self.later(Tick::Paste, 0);
    }
    fn record_recent_emoji(&mut self, glyph: &str) {
        if self.st.recent_emojis.record(glyph) {
            self.unsaved.emoji = true;
            self.after(Tick::Save, 500);
        }
    }
    pub fn copy_emoji(&mut self, flat: usize) {
        let Some(cat_idx) = smooth_core::emoji::at(&self.st.emoji_sections, flat) else { return };
        let glyph = smooth_core::emoji::CATALOG[cat_idx].glyph;
        self.record_recent_emoji(glyph);
        if self.put(&StashKind::Text(glyph.to_string())) {
            self.close(true);
            self.say(tr("Copied"), glyph);
        }
    }
    /// Insert the chosen emoji/symbol into the window the user was typing in without cluttering clipboard history.
    pub fn paste_emoji(&mut self, flat: usize) {
        let Some(cat_idx) = smooth_core::emoji::at(&self.st.emoji_sections, flat) else { return };
        let glyph = smooth_core::emoji::CATALOG[cat_idx].glyph;
        self.record_recent_emoji(glyph);
        let to = self.before();
        let blocked = to == 0 || !wins::exists(to) || wins::is_shell(wins::pid(util::hwnd(to))) || wins::elevated(wins::pid(util::hwnd(to))) && !wins::elevated(std::process::id());
        if blocked || self.run.hands_off {
            if self.put(&StashKind::Text(glyph.to_string())) {
                self.close(true);
                self.say(tr("Copied"), glyph);
            }
            return;
        }
        self.close(false);
        self.pasting = Some(Pasting { what: Some(StashKind::Text(glyph.to_string())), to, since: Instant::now(), there: None });
        self.later(Tick::Paste, 0);
    }
    /// The next step on the way. It waits for the keys that chose it to be released: an Enter that is
    /// still down would repeat in the other window, and in a chat that sends the message.
    pub fn go_on_pasting(&mut self) {
        let Some(mut p) = self.pasting.take() else { return };
        if let Some(k) = p.what.take() {
            if !self.put(&k) {
                return;
            }
            wins::activate(p.to);
        }
        if p.since.elapsed() > Duration::from_secs(3) || !wins::exists(p.to) {
            return self.say(tr("Copied"), tr("Ctrl+V puts it where you want it"));
        }
        if wins::foreground() != p.to {
            p.there = None;
        } else if !keys::busy() {
            // The window needs a moment to give the keyboard to the field that had it.
            if p.there.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(30) {
                return keys::paste();
            }
        }
        self.pasting = Some(p);
        self.after(Tick::Paste, 12);
    }

    // A screenshot on offer.

    fn offer(&mut self, id: u64, p: Pixels) {
        if !self.st.cfg.alerts.shots || self.game {
            return;
        }
        let Some(path) = self.st.stash.get(id).and_then(|i| i.face()).map(str::to_string) else { return };
        let now = Instant::now();
        if !self.shots.accept(id, now) {
            return;
        }
        self.stop_flight();
        let b = Bitmap::new(p.w, p.h, p.bgra);
        self.st.icons.borrow_mut().insert(format!("{BIG}{path}"), Some(b.clone()));
        if self.st.toast.as_ref().is_some_and(|t| t.note.aumid.starts_with(SNIPPING)) {
            self.st.toast = None;
        }
        // The old one makes room.
        if self.panel() == Some(&What::Shot) {
            self.close(false);
        }
        let away = !self.motion.flight().is_zero();
        let until = now + Duration::from_secs(self.st.cfg.alerts.seconds as u64) + self.motion.flight();
        self.st.shot = Some(Shot { id, until, away });
        self.flight = away.then(|| Flight { picture: b, at: self.pointer(), width: 230.0, fresh: true });
        self.dirty |= topic::PILL | topic::NOTES;
    }
    /// The pill knows where the picture goes, so off it flies.
    pub fn take_off(&mut self) {
        let Some(f) = self.flight.take() else { return };
        let m = util::monitor_at(f.at.0, f.at.1);
        let (st, motion) = (&self.st, self.motion);
        let time = self.screens.iter_mut().find(|s| s.m.id == m).and_then(|s| s.fly(st, motion, &f));
        // Switch from the moving picture to the thumbnail in the same compositor update.
        self.at(Tick::Land, Instant::now() + time.unwrap_or_default());
    }
    pub fn land(&mut self) {
        let Some(s) = self.st.shot.as_mut().filter(|s| s.away) else { return };
        s.away = false;
        self.dirty |= topic::PILL;
        for screen in &mut self.screens {
            if screen.end_flight() {
                screen.land(Island::Pill, self.motion);
            }
        }
    }

    fn stop_flight(&mut self) {
        self.cancel(Tick::Land);
        self.flight = None;
        for screen in &mut self.screens {
            screen.end_flight();
        }
    }

    /// Its time is up, unless somebody is busy with it.
    pub fn shot_expires(&mut self) {
        let now = Instant::now();
        let Some(s) = self.st.shot.filter(|s| s.until <= now) else { return };
        let looking = self.panel() == Some(&What::Shot) || self.taking.is_some() || matches!(self.hover, Some((_, Slot::Bar(Island::Pill), _)));
        if looking {
            self.st.shot = Some(Shot { until: now + LINGER, ..s });
        } else {
            self.drop_shot();
        }
    }
    pub fn drop_shot(&mut self) {
        if self.st.shot.take().is_some() {
            self.stop_flight();
            if self.panel() == Some(&What::Shot) {
                self.close(false);
            }
            self.dirty |= topic::PILL | topic::NOTES;
            self.thin_out();
        }
    }
    /// Hide the screenshot from the pill without deleting it from clipboard history or breaking a drag in progress.
    pub fn dismiss_shot(&mut self) {
        if self.taking.is_some() || self.st.shot.is_some_and(|s| s.away && self.flight.is_none() && !self.waiting(Tick::Land)) {
            return;
        }
        self.drop_shot();
    }
    /// Is this the Snipping Tool telling what the pill already shows?
    pub fn told_by_shot(&self, aumid: &str) -> bool {
        aumid.starts_with(SNIPPING) && self.shots.recent(Instant::now())
    }
    pub fn draw_on(&mut self, path: String) {
        self.expect();
        self.close(false);
        self.drop_shot();
        util::thread("edit", move || {
            apps::draw_on(&path);
        });
    }

    // Dragging it into another program.

    pub fn take_out(&mut self, id: u64, monitor: isize, scale: f32) {
        let Some(item) = self.st.stash.get(id).cloned() else { return };
        let load = match &item.kind {
            StashKind::Text(t) | StashKind::Code { code: t, .. } => Load::Text(t.clone()),
            StashKind::Files(f) => Load::Files(f.clone()),
            StashKind::Image(p) => Load::Files(vec![p.clone()]),
        };
        // What hangs on the pointer: the picture, or a scrap with the text or the name on it.
        let face = item.face().and_then(|p| [BIG, "preview:"].iter().find_map(|k| self.st.icons.borrow().get(&format!("{k}{p}")).cloned().flatten()));
        let (w, h) = match &face {
            Some(b) => {
                let k = (200.0 / b.w as f32).min(150.0 / b.h as f32).min(1.0);
                ((b.w as f32 * k).max(24.0), (b.h as f32 * k).max(24.0))
            }
            None => ((self.gfx.shared.measure(&clips::title(&item), 13.0, 400, None).0 + 62.0).clamp(90.0, 280.0), 44.0),
        };
        let (pw, ph) = ((w * scale).ceil() as u32, (h * scale).ceil() as u32);
        let st = &self.st;
        let pal = st.pal_on(monitor);
        let round = st.look_on(monitor).round;
        let drawn = self.gfx.shared.with_corners(round, || {
            let _scr = st.on_screen(monitor);
            self.gfx.offscreen(pw, ph, scale, |p| {
                let a = p.area();
                match &face {
                    Some(b) => {
                        p.image(b, a, 12.0, 1.0);
                        p.stroke(a, 12.0, 1.0, pal.line);
                    }
                    None => {
                        let mut ui = Ui::new(p, st, crate::ui::Ctx { apps: 0, monitor, w, h, zoom: 1.0 });
                        let c = ui.c;
                        ui.p.fill(a, 13.0, if c.dark { smooth_core::color::rgb(0x26262b) } else { smooth_core::color::rgb(0xf6f6f8) });
                        let mut r = a.inset(7.0, 7.0);
                        clips::tile(&ui, &item, r.cut_left(30.0), 9.0);
                        r.cut_left(9.0);
                        ui.text(&clips::title(&item), rect(r.x, r.y, r.w, r.h), 13.0, 400, c.text);
                        ui.out = Default::default();
                    }
                }
            })
        });
        let Ok(bgra) = drawn else { return };
        win::capture(None);
        self.clear_file_hover(None);
        // Back to the program the user came from, which is often where it goes.
        self.close(true);
        // It is on the pointer now, and no longer in the pill.
        if let Some(s) = self.st.shot.as_mut().filter(|s| s.id == id) {
            s.away = true;
            self.stop_flight();
            self.dirty |= topic::PILL;
        }
        let signal = std::sync::Arc::new(take::Signal::default());
        self.taking = Some(Taking { id, signal: signal.clone(), look: Bitmap::new(pw, ph, bgra), size: (w, h), face, at: self.pointer(), when: Instant::now(), speed: 0.0, lean: 0.0 });
        self.aside();
        self.hang();
        if self.run.hands_off || !take::start(&self.link, load, signal) {
            self.taken(false);
        }
    }
    /// The pointer goes somewhere with it.
    pub fn drag_on(&mut self) {
        let (at, calm) = (self.pointer(), self.motion.flight().is_zero());
        let Some(t) = self.taking.as_mut() else { return };
        if !self.run.hands_off && !t.signal.active() { return self.clear_file_hover(None); }
        // The first sample can already be resting on the destination icon.
        if t.at == at { return self.hover_taking(); }
        let secs = t.when.elapsed().as_secs_f32().max(0.001);
        // Smoothed over some 50 ms, because single steps of a mouse say little.
        t.speed += ((at.0 - t.at.0) as f32 / secs - t.speed) * (secs / 0.05).min(1.0);
        let lean = if calm { 0.0 } else { (t.speed * -0.006).clamp(-10.0, 10.0) };
        // Small differences are not worth a new start of the spring.
        if (lean - t.lean).abs() > 1.0 {
            t.lean = lean;
        }
        let other = util::monitor_at(at.0, at.1) != util::monitor_at(t.at.0, t.at.1);
        (t.at, t.when) = (at, Instant::now());
        self.later(Tick::Level, 70);
        if other {
            self.aside();
        }
        self.hang();
        self.hover_taking();
    }
    /// The pointer has stopped.
    pub fn level(&mut self) {
        if let Some(t) = &mut self.taking {
            (t.speed, t.lean) = (0.0, 0.0);
            self.hang();
        }
    }
    fn hang(&mut self) {
        let Some(t) = &self.taking else { return };
        for s in &mut self.screens {
            let _ = s.hold(self.motion, &t.look, t.size, t.at, t.lean);
        }
    }
    /// It was let go of, over a program that took it or not.
    pub fn taken(&mut self, yes: bool) {
        if self.taking.is_none() { return; }
        self.cancel(Tick::Level);
        self.cancel(Tick::Reveal);
        // Unhighlight while previews and tip timers are still suppressed.
        self.clear_file_hover(None);
        let Some(t) = self.taking.take() else { return };
        let shot = self.st.shot.filter(|s| s.id == t.id);
        // A screenshot nobody wanted returns to the pill.
        let back = t.face.filter(|_| shot.is_some() && !yes && !self.motion.flight().is_zero());
        for s in &mut self.screens {
            s.let_go(self.motion, back.is_none());
        }
        if let Some(s) = shot {
            if yes {
                self.drop_shot();
            } else {
                self.st.shot = Some(Shot { until: Instant::now() + AGAIN, away: back.is_some(), ..s });
                self.flight = back.map(|picture| Flight { picture, at: self.pointer(), width: t.size.0, fresh: false });
                self.dirty |= topic::PILL | topic::NOTES;
            }
        }
        self.aside();
    }
    #[cfg(test)]
    pub(crate) fn test_take(&mut self, id: u64, face: Option<Rc<Bitmap>>) {
        self.taking = Some(Taking {
            id,
            signal: Default::default(),
            look: Bitmap::new(10, 10, vec![0; 400]),
            size: (10.0, 10.0),
            face,
            at: self.pointer(),
            when: Instant::now(),
            speed: 0.0,
            lean: 0.0,
        });
    }
}
