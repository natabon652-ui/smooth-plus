//! Plain text in notes.json. All times are local seconds, like State::now and snoozed alarms.
use crate::i18n::tr;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::cmp::Reverse;

pub const LIMIT: usize = 100_000;
const MONTH: i64 = 30 * 86400;
type Extra = BTreeMap<String, serde_json::Value>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Book {
    pub id: u64,
    pub name: String,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Note {
    pub id: u64,
    pub book: u64,
    pub text: String,
    pub made: i64,
    pub changed: i64,
    pub pinned: bool,
    pub remind: Option<i64>,
    pub removed: Option<i64>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notes {
    #[serde(deserialize_with = "books")]
    pub books: Vec<Book>,
    pub notes: Vec<Note>,
    pub next: u64,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for Notes {
    fn default() -> Self {
        Self { books: vec![Book { id: 1, name: tr("Notes").into(), ..Book::default() }], notes: vec![], next: 2, extra: Extra::new() }
    }
}

fn books<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Book>, D::Error> {
    let v = Vec::deserialize(d)?;
    Ok(if v.is_empty() { Notes::default().books } else { v })
}

impl Note {
    /// Replace the plain text, reporting a cut just as the editor does.
    pub fn set_text(&mut self, text: &str, now: i64) -> bool {
        let (text, limited) = crate::edit::clean(text, LIMIT);
        if self.text != text {
            self.text = text;
            self.changed = now;
        }
        limited
    }

    pub fn title(&self) -> &str {
        self.text.lines().map(str::trim).find(|s| !s.is_empty()).unwrap_or("")
    }
    pub fn preview(&self) -> String {
        let mut lines = self.text.lines();
        lines.find(|s| !s.trim().is_empty());
        lines.map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
    }
    pub fn counts(&self) -> (usize, usize) {
        self.text.lines().filter_map(item).fold((0, 0), |(done, n), tick| (done + usize::from(tick), n + 1))
    }
}

/// A marker is part of the text, including on the clipboard.
pub fn item(line: &str) -> Option<bool> {
    if line.starts_with("☑ ") { Some(true) } else { line.starts_with("☐ ").then_some(false) }
}

/// Operates on whole lines. A mixed selection becomes a list, preserving existing ticks.
pub fn list(lines: &str) -> String {
    let strip = lines.split('\n').all(|line| item(line).is_some());
    let mut out = String::new();
    for (i, line) in lines.split('\n').enumerate() {
        if i != 0 {
            out.push('\n');
        }
        if strip {
            out.push_str(&line["☐ ".len()..]);
        } else {
            if item(line).is_none() {
                out.push_str("☐ ");
            }
            out.push_str(line);
        }
    }
    out
}

fn folded(s: &str) -> String {
    s.chars().map(|c| match crate::search::fold(c) { 'ё' => 'е', c => c }).collect()
}

impl Notes {
    fn ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.books.iter().map(|b| b.id).chain(self.notes.iter().flat_map(|n| [n.id, n.book]))
    }

    fn fresh(&mut self) -> u64 {
        let mut id = self.next.max(1);
        while self.ids().any(|i| i == id) {
            id = id.wrapping_add(1).max(1);
        }
        self.next = id.wrapping_add(1).max(1);
        id
    }

    pub fn add_book(&mut self, name: String) -> u64 {
        let id = self.fresh();
        self.books.push(Book { id, name, ..Book::default() });
        id
    }

    fn home(&self, book: u64) -> u64 {
        if self.books.iter().any(|b| b.id == book) { book } else { self.books[0].id }
    }

    pub fn add(&mut self, book: u64, now: i64) -> u64 {
        let id = self.fresh();
        self.notes.push(Note { id, book: self.home(book), made: now, changed: now, ..Note::default() });
        id
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Note> {
        self.notes.iter_mut().find(|n| n.id == id)
    }

    pub fn remove(&mut self, id: u64, now: i64) {
        if let Some(n) = self.get_mut(id) {
            n.removed.get_or_insert(now);
        }
    }

    pub fn remove_book(&mut self, id: u64, now: i64) {
        if !self.books.iter().any(|b| b.id == id) {
            return;
        }
        for n in self.notes.iter_mut().filter(|n| n.book == id) {
            n.removed.get_or_insert(now);
        }
        if self.books.len() == 1 {
            self.add_book(tr("Notes").into());
        }
        self.books.retain(|b| b.id != id);
    }

    pub fn restore(&mut self, id: u64) {
        let Some(n) = self.notes.iter().find(|n| n.id == id && n.removed.is_some()) else { return };
        let book = self.home(n.book);
        if let Some(n) = self.get_mut(id) {
            n.book = book;
            n.removed = None;
        }
    }

    pub fn erase(&mut self, id: u64) {
        self.notes.retain(|n| n.id != id || n.removed.is_none());
    }

    pub fn expire(&mut self, now: i64) -> bool {
        let count = self.notes.len();
        self.notes.retain(|n| n.removed.is_none_or(|at| now.saturating_sub(at) < MONTH));
        count != self.notes.len()
    }

    /// After loading or closing a note. Keep the current blank draft until it loses focus.
    pub fn tidy(&mut self, open: Option<u64>) -> bool {
        let mut changed = false;
        if self.books.is_empty() {
            self.add_book(tr("Notes").into());
            changed = true;
        }
        let mut ids: HashSet<_> = self.ids().collect();
        let mut seen = HashSet::new();
        let mut fresh = || {
            while self.next == 0 || !ids.insert(self.next) {
                self.next = self.next.wrapping_add(1);
            }
            changed = true;
            let id = self.next;
            self.next = self.next.wrapping_add(1).max(1);
            id
        };
        for b in &mut self.books {
            if b.id == 0 || !seen.insert(b.id) {
                b.id = fresh();
            }
        }
        seen.clear();
        for n in &mut self.notes {
            if n.id == 0 || !seen.insert(n.id) {
                n.id = fresh();
            }
        }
        let count = self.notes.len();
        self.notes.retain(|n| Some(n.id) == open || !n.text.trim().is_empty());
        for n in &mut self.notes {
            if n.removed.is_none() && !self.books.iter().any(|b| b.id == n.book) {
                n.book = self.books[0].id;
                changed = true;
            }
        }
        changed || count != self.notes.len()
    }

    pub fn find(&self, query: &str) -> Vec<&Note> {
        let q = folded(query);
        let words: Vec<_> = q.split_whitespace().collect();
        let matches = |s: &str| words.iter().all(|w| s.contains(w));
        let mut found = Vec::new();
        for n in &self.notes {
            if n.removed.is_some() || n.text.trim().is_empty() {
                continue;
            }
            let title = words.is_empty() || matches(&folded(n.title()));
            if title || matches(&folded(&n.text)) {
                found.push((n, title));
            }
        }
        found.sort_by_key(|(n, title)| Reverse((n.pinned, *title, n.changed)));
        found.into_iter().map(|(n, _)| n).collect()
    }

    pub fn join(&mut self, mut other: Notes) {
        other.tidy(None);
        // Reserve incoming ids before resolving collisions, including references in the bin.
        let mut reserved: HashSet<_> = self.ids().chain(other.ids()).collect();
        let mut fresh = || {
            while self.next == 0 || !reserved.insert(self.next) {
                self.next = self.next.wrapping_add(1);
            }
            let id = self.next;
            self.next = self.next.wrapping_add(1).max(1);
            id
        };
        let mut map = BTreeMap::new();
        for mut b in other.books {
            let old = b.id;
            if self.books.iter().any(|x| x.id == old) {
                if let Some(same) = self.books.iter().find(|x| x.name == b.name) {
                    map.insert(old, same.id);
                    continue;
                }
                b.id = fresh();
            }
            map.insert(old, b.id);
            self.books.push(b);
        }
        for mut n in other.notes {
            if self.notes.iter().any(|x| x.id == n.id) {
                if self.notes.iter().any(|x| (x.id == n.id || x.extra.get("restored_from").and_then(|v| v.as_u64()) == Some(n.id)) && x.text == n.text) {
                    continue;
                }
                n.extra.insert("restored_from".into(), n.id.into());
                n.id = fresh();
            }
            n.book = map.get(&n.book).copied().unwrap_or(self.books[0].id);
            self.notes.push(n);
        }
        for (key, value) in other.extra {
            self.extra.entry(key).or_insert(value);
        }
        self.next = self.next.max(other.next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{backup, config::Config};
    fn add(s: &mut Notes, text: &str, at: i64) -> u64 {
        let id = s.add(s.books[0].id, at);
        s.get_mut(id).unwrap().text = text.into();
        id
    }

    #[test]
    fn plain_text_and_newer_json_survive() {
        let mut s: Notes = serde_json::from_str(r#"{"books":[],"notes":[{"text":"\r\n   \n Заголовок \r\n текст\n\n ☑ есть\n☑ один\n☐ два\n☐ три\n☑ четыре","more":33},{"text":"two"}],"x":[true,null]}"#).unwrap();
        assert!(s.tidy(None));
        let n = &s.notes[0];
        assert_eq!(n.title(), "Заголовок");
        assert_eq!(n.preview(), "текст ☑ есть ☑ один ☐ два ☐ три ☑ четыре");
        assert_eq!(n.counts(), (2, 4));
        assert_eq!(n.book, s.books[0].id);
        assert_ne!(n.id, s.notes[1].id);
        assert_eq!(n.extra["more"], 33);
        assert_eq!(s.extra["x"], serde_json::json!([true, null]));
        assert_eq!(serde_json::from_str::<Notes>(&serde_json::to_string(&s).unwrap()).unwrap(), s);
        let backup = backup::write(&Config::default(), &backup::More { notes: Some(s.clone()), ..Default::default() }).unwrap();
        assert_eq!(backup::read(&backup).unwrap().1.notes, Some(s));
    }

    #[test]
    fn limit_counts_characters_and_reports_partial_paste() {
        let mut note = Note::default();
        assert!(note.set_text(&"😄".repeat(LIMIT + 1), 42));
        assert_eq!(note.text.chars().count(), LIMIT);
        assert_eq!(note.changed, 42);
        assert!(!note.set_text("a\r\nb\t", 43));
        assert_eq!(note.text, "a\nb    ");
    }

    #[test]
    fn empty_drafts_and_bin() {
        let mut s = Notes::default();
        let a = add(&mut s, "  \n", 1);
        let b = add(&mut s, "text", 2);
        assert!(s.find("").len() == 1);
        assert!(!s.tidy(Some(a)));
        assert!(s.tidy(None));
        s.erase(b);
        assert_eq!(s.notes.len(), 1);
        s.remove(b, 4);
        assert!(!s.expire(4+MONTH - 1));
        s.restore(b);
        assert_eq!(s.notes[0].book, s.books[0].id);
        assert!(!s.expire(4+MONTH));
        s.remove_book(s.books[0].id, 8);
        assert_eq!(s.books.len(), 1);
        assert_ne!(s.notes[0].book, s.books[0].id);
        assert!(s.find("").is_empty());
        s.restore(b);
        assert_eq!(s.notes[0].book, s.books[0].id);
        let c = add(&mut s, "also", 10);
        s.remove(c, 11);
        s.remove(b, 12);
        assert!(s.expire(11+MONTH));
        s.erase(b);
        assert!(s.notes.is_empty());
    }

    #[test]
    fn all_words_title_pin_time_and_speed() {
        let mut s = Notes::default();
        let a = add(&mut s, "Хлеб\nИ ёлка", 9);
        let b = add(&mut s, "Елка ХЛЕБ", 1);
        let c = add(&mut s, "ещё\nХлеб ёлка", 2);
        s.get_mut(c).unwrap().pinned = true;
        let d = add(&mut s, "Хлеб ёлка", 5);
        let e = add(&mut s, "хлеб", 99);
        s.remove(e, 100);
        for i in 0..2000 {
            add(&mut s, "хлеб и молоко", i);
        }
        let start = std::time::Instant::now();
        assert_eq!(s.find(" ЁЛК  хЛе ").iter().map(|n| n.id).collect::<Vec<_>>(), [c, d, b, a]);
        assert_eq!(s.find("").len(), 2004);
        assert!(start.elapsed().as_secs() < 5);
    }

    #[test]
    fn restoring_twice_preserves_both_versions_and_their_books() {
        let mut s = Notes::default();
        let id = add(&mut s, "mine", 0);
        let mut copy = s.clone();
        let new = add(&mut copy, "new\n☑ пункт", 1);
        copy.get_mut(new).unwrap().remind = Some(86400);
        copy.get_mut(id).unwrap().text = "then".into();
        copy.books[0].name = "other".into();
        let cfg = Config::default();
        let text = backup::write(&cfg, &backup::More { notes: Some(copy.clone()), ..Default::default() }).unwrap();
        for _ in 0..2 {
            let other = backup::read(&text).unwrap().1.notes.unwrap();
            assert_eq!(other, copy);
            s.join(other);
        }
        assert_eq!(s.notes.len(), 3);
        assert_eq!(s.books.len(), 2);
        assert_eq!(s.get_mut(id).unwrap().text, "mine");
        assert_eq!(s.get_mut(new).unwrap().remind, Some(86400));
        assert_eq!(s.find("then")[0].book, s.books[1].id);
        assert!(backup::read(&toml::to_string(&cfg).unwrap()).unwrap().1.notes.is_none());
    }
}
