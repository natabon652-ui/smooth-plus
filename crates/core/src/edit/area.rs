use super::Move;
use crate::notes::{self, LIMIT};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// At a soft wrap the same position can be shown at the end of one line or the start of the next.
pub trait VisualLines {
    fn line(&self, at: usize, trailing: bool) -> usize;
    fn bounds(&self, line: usize) -> (usize, usize);
    fn x(&self, at: usize, trailing: bool) -> f32;
    fn hit(&self, line: usize, x: f32) -> usize;
}

#[derive(Default, Clone, Copy)]
struct Mark {
    anchor: usize,
    caret: usize,
    trailing: bool,
}

struct Change {
    start: usize,
    old: String,
    new: String,
    before: Mark,
    after: Mark,
}

/// History holds only the changed spans. Even full-document replacements are bounded
/// (128 pairs of at most 400 KB each). Positions outside this module count Unicode scalars.
pub struct TextArea {
    text: String,
    bytes: Vec<usize>,
    mark: Mark,
    column: Option<f32>,
    undo: VecDeque<Change>,
    redo: Vec<Change>,
    typing: Option<(Instant, u8)>,
    pub limited: bool,
}

impl Default for TextArea {
    fn default() -> Self {
        Self::new("")
    }
}

/// What `typing` says while Backspace or Delete is held, beside the kinds of letters.
const BACK: u8 = 3;
const AHEAD: u8 = 4;

fn extends(c: char) -> bool {
    matches!(c as u32, 0x300..=0x36f|0x483..=0x489|0x591..=0x5bd|0x64b..=0x65f|0x1ab0..=0x1aff|0x1dc0..=0x1dff|0x20d0..=0x20ff|0xfe00..=0xfe0f|0xfe20..=0xfe2f|0x1f3fb..=0x1f3ff|0xe0020..=0xe007f|0xe0100..=0xe01ef)
}

fn joined(left: char, right: char) -> bool {
    left != '\n' && right != '\n' && (left == '\u{200d}' || right == '\u{200d}' || extends(right))
}

fn kind(c: char) -> u8 {
    if c.is_whitespace() { 0 } else if c.is_alphanumeric() || c == '_' || extends(c) { 1 } else { 2 }
}

/// Stop reading after the first character that won't fit, even on a very large paste.
pub(crate) fn clean(s: &str, room: usize) -> (String, bool) {
    let mut out = String::new();
    let mut input = s.chars().peekable();
    let mut left = room;
    while let Some(c) = input.next() {
        let c = match c {
            '\r' => { if input.peek() == Some(&'\n') { input.next(); } '\n' },
            '\t' if left >= 4 => { out.push_str("    "); left -= 4; continue; },
            '\t' => return (out, true),
            // DirectWrite breaks a line at these as well, and then the rows would not match the text.
            '\n' | '\u{85}' | '\u{2028}' | '\u{2029}' => '\n',
            c if c.is_control() => ' ',
            c => c,
        };
        if left == 0 {
            let mut next = c;
            while let Some(last) = out.chars().next_back() {
                if !joined(last, next) {
                    break;
                }
                next = out.pop().unwrap();
            }
            return (out, true);
        }
        out.push(c);
        left -= 1;
    }
    (out, false)
}

impl TextArea {
    pub fn new(s: &str) -> Self {
        let (text, limited) = clean(s, LIMIT);
        let bytes: Vec<_> = text.char_indices().map(|(i, _)| i).chain([text.len()]).collect();
        let caret = bytes.len() - 1;
        Self { text, bytes, mark: Mark { caret, anchor: caret, trailing: false }, column: None, undo: VecDeque::new(), redo: vec![], typing: None, limited }
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn len(&self) -> usize {
        self.bytes.len() - 1
    }
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
    pub fn caret(&self) -> usize {
        self.mark.caret
    }
    pub fn trailing(&self) -> bool {
        self.mark.trailing
    }
    pub fn selection(&self) -> (usize, usize) {
        let Mark { anchor: a, caret: b, .. } = self.mark;
        (a.min(b), a.max(b))
    }
    fn span(&self, a: usize, b: usize) -> &str {
        &self.text[self.bytes[a]..self.bytes[b]]
    }
    pub fn selected(&self) -> &str {
        let (a, b) = self.selection();
        self.span(a, b)
    }
    fn ch(&self, i: usize) -> char {
        self.text[self.bytes[i]..].chars().next().unwrap_or('\n')
    }
    fn boundary(&self, i: usize) -> bool {
        i == 0 || i == self.len() || !joined(self.ch(i - 1), self.ch(i))
    }
    fn snap(&self, i: usize, right: bool) -> usize {
        let mut i = i.min(self.len());
        while !self.boundary(i) { if right { i += 1; } else { i -= 1; } }
        i
    }
    fn prev(&self, i: usize) -> usize {
        self.snap(i.saturating_sub(1), false)
    }
    fn next(&self, i: usize) -> usize {
        self.snap(i + 1, true)
    }
    fn to(&self, m: Move) -> usize {
        let mut i = self.caret();
        match m {
            Move::Start => 0,
            Move::End => self.len(),
            Move::Left => self.prev(i),
            Move::Right => self.next(i),
            Move::WordLeft => {
                while i > 0 && self.ch(self.prev(i)).is_whitespace() {
                    i = self.prev(i);
                }
                let w = kind(self.ch(self.prev(i)));
                while i > 0 && kind(self.ch(self.prev(i))) == w {
                    i = self.prev(i);
                }
                i
            }
            Move::WordRight => {
                let w = kind(self.ch(i));
                while i < self.len() && kind(self.ch(i)) == w {
                    i = self.next(i);
                }
                while i < self.len() && self.ch(i).is_whitespace() {
                    i = self.next(i);
                }
                i
            }
        }
    }

    pub fn place(&mut self, at: usize, select: bool) {
        self.column = None;
        self.typing = None;
        self.mark.trailing = false;
        self.mark.caret = self.snap(at, false);
        if !select {
            self.mark.anchor = self.caret();
        }
    }
    pub fn go(&mut self, m: Move, select: bool) {
        let (a, b) = self.selection();
        let at = match m {
            Move::Left if !select && a != b => a,
            Move::Right if !select && a != b => b,
            _ => self.to(m)
        };
        self.place(at, select);
    }
    pub fn on_line(&mut self, lines: &impl VisualLines, line: usize, at: usize, select: bool) {
        self.place(at, select);
        self.mark.trailing = lines.line(self.caret(), false) > line;
    }
    pub fn edge(&mut self, lines: &impl VisualLines, end: bool, select: bool) {
        let line = lines.line(self.caret(), self.trailing());
        let (a, b) = lines.bounds(line);
        self.on_line(lines, line, if end { b } else { a }, select);
    }
    /// Pass one row or the number of visible rows for Page Up/Down.
    pub fn vertical(&mut self, lines: &impl VisualLines, delta: isize, select: bool) {
        let x = self.column.unwrap_or_else(|| lines.x(self.caret(), self.trailing()));
        let line = lines.line(self.caret(), self.trailing()).saturating_add_signed(delta).min(lines.line(self.len(), false));
        self.on_line(lines, line, lines.hit(line, x), select);
        self.column = Some(x);
    }
    pub fn select_all(&mut self) {
        self.place(0, false);
        self.place(self.len(), true);
    }
    pub fn word(&mut self, at: usize) {
        let mut a = self.snap(at, false);
        if a == self.len() || self.ch(a) == '\n' {
            a = self.prev(a);
        }
        let mut b = self.next(a);
        let w = kind(self.ch(a));
        while a > 0 && self.ch(a - 1) != '\n' && kind(self.ch(self.prev(a))) == w {
            a = self.prev(a);
        }
        while b < self.len() && self.ch(b) != '\n' && kind(self.ch(b)) == w {
            b = self.next(b);
        }
        self.place(a, false);
        self.place(b, true);
    }
    fn start(&self, i: usize) -> usize {
        let p = self.span(0, i).rfind('\n').map_or(0, |p| p + 1);
        self.bytes.binary_search(&p).unwrap()
    }
    fn end(&self, i: usize) -> usize {
        let p = self.bytes[i];
        self.text[p..].find('\n').map_or(self.len(), |j| self.bytes.binary_search(&(p + j)).unwrap())
    }
    pub fn paragraph(&mut self, at: usize) {
        let i = at.min(self.len());
        self.place(self.start(i), false);
        self.place(self.end(i) + 1, true);
    }
    pub fn by_paragraph(&mut self, down: bool, select: bool) {
        let i = self.caret();
        self.place(if down { self.end(i) + 1 } else { self.start(i.saturating_sub(1)) }, select);
    }

    fn splice(&mut self, a: usize, b: usize, s: &str) -> usize {
        let (p, q) = (self.bytes[a], self.bytes[b]);
        self.text.replace_range(p..q, s);
        let n = s.chars().count();
        self.bytes.splice(a..b, s.char_indices().map(|(i, _)| p + i));
        if q - p != s.len() {
            for j in &mut self.bytes[a + n..] {
                *j = *j - (q - p) + s.len();
            }
        }
        self.column = None;
        a + n
    }
    fn replace(&mut self, a: usize, b: usize, s: String, typed: Option<(Instant, u8)>, mark: Option<Mark>) {
        if a == b && s.is_empty() {
            return;
        }
        let before = self.mark;
        let old = self.span(a, b).to_owned();
        let contiguous = self.undo.back().is_some_and(|c| self.bytes[c.start] + c.new.len() == self.bytes[a]);
        let at = self.splice(a, b, &s);
        let caret = self.snap(at, true);
        self.mark = mark.unwrap_or(Mark { caret, anchor: caret, trailing: false });
        self.mark.anchor = self.snap(self.mark.anchor, false);
        self.mark.caret = self.snap(self.mark.caret, true);
        self.redo.clear();
        let group = self.typing.zip(typed).is_some_and(|((last, w), (now, k))| w == k && now.saturating_duration_since(last) < Duration::from_millis(750));
        self.typing = typed;
        if group && a == b {
            if let Some(last) = self.undo.back_mut().filter(|c| c.after.caret == a && contiguous) {
                last.new.push_str(&s);
                last.after = self.mark;
                return;
            }
        }
        if self.undo.len() == 128 {
            self.undo.pop_front();
        }
        self.undo.push_back(Change { start: a, old, new: s, before, after: self.mark });
    }
    pub fn undo(&mut self) {
        self.typing = None;
        self.limited = false;
        if let Some(c) = self.undo.pop_back() {
            self.splice(c.start, c.start + c.new.chars().count(), &c.old);
            self.mark = c.before;
            self.redo.push(c);
        }
    }
    pub fn redo(&mut self) {
        self.typing = None;
        self.limited = false;
        if let Some(c) = self.redo.pop() {
            self.splice(c.start, c.start + c.old.chars().count(), &c.new);
            self.mark = c.after;
            self.undo.push_back(c);
        }
    }

    pub fn delete(&mut self, m: Move) {
        self.limited = false;
        let (mut a, mut b) = self.selection();
        let single = a == b;
        if single {
            let t = self.to(m);
            a = a.min(t);
            b = b.max(t);
        }
        if a == b {
            return;
        }
        // A held key is one step back, or it would push everything else out of the history.
        let (now, back) = (Instant::now(), b == self.caret());
        let key = if back { BACK } else { AHEAD };
        let run = single && self.typing.is_some_and(|(last, k)| k == key && now.saturating_duration_since(last) < Duration::from_millis(750));
        if run && self.undo.back().is_some_and(|c| c.new.is_empty() && c.start == if back { b } else { a }) {
            let gone = self.span(a, b).to_owned();
            self.splice(a, b, "");
            let at = self.snap(a, true);
            self.mark = Mark { anchor: at, caret: at, trailing: false };
            self.redo.clear();
            let after = self.mark;
            if let Some(last) = self.undo.back_mut() {
                if back {
                    last.old.insert_str(0, &gone);
                    last.start = a;
                } else {
                    last.old.push_str(&gone);
                }
                last.after = after;
            }
        } else {
            self.replace(a, b, String::new(), None, None);
        }
        self.typing = single.then_some((now, key));
    }
    pub fn insert(&mut self, s: &str) {
        let (a, b) = self.selection();
        let (new, limited) = clean(s, LIMIT - (self.len() - (b - a)));
        self.limited = limited;
        if !limited || !new.is_empty() {
            self.replace(a, b, new, None, None);
        }
    }
    pub fn type_char(&mut self, c: char, now: Instant) {
        let (a, b) = self.selection();
        if c == ' ' && a == b {
            for prefix in ["[]", "- [ ]"] {
                let n = prefix.len();
                if a >= n && (a == n || self.ch(a - n - 1) == '\n') && self.span(a - n, a) == prefix {
                    self.limited = false;
                    self.replace(a - n, a, "☐ ".into(), None, None);
                    return;
                }
            }
        }
        if c.is_control() {
            return;
        }
        self.limited = a == b && self.len() == LIMIT;
        if !self.limited {
            self.replace(a, b, c.to_string(), Some((now, kind(c))), None);
        }
    }

    pub fn enter(&mut self) {
        let (a, b) = self.selection();
        let start = self.start(a);
        if a >= start + 2 && notes::item(self.span(start, start + 2)).is_some() {
            if a == b && self.span(start + 2, self.end(a)).trim().is_empty() {
                self.limited = false;
                self.replace(start, self.end(a), String::new(), None, None);
            } else if self.len() - (b - a) + 3 <= LIMIT {
                self.insert("\n☐ ");
            } else { self.limited = true; }
        } else { self.insert("\n"); }
    }
    /// Logical (not wrapped) line, zero based. Leave the selection in place.
    pub fn toggle(&mut self, line: usize) {
        let Some(p) = std::iter::once(0).chain(self.text.match_indices('\n').map(|(i, _)| i + 1)).nth(line) else { return };
        let Some(done) = notes::item(&self.text[p..]) else { return };
        let a = self.bytes.binary_search(&p).unwrap();
        self.limited = false;
        self.replace(a, a + 1, if done { "☐" } else { "☑" }.into(), None, Some(self.mark));
    }
    pub fn list(&mut self) {
        let (a, b) = self.selection();
        let start = self.start(a);
        let end = self.end(if b > a && self.ch(b - 1) == '\n' { b - 1 } else { b });
        let old = self.span(start, end);
        let new = notes::list(old);
        let stop = start + new.chars().count();
        if self.len() - end + stop > LIMIT {
            self.limited = true;
            return;
        }
        let (left, right) = if a == b {
            let at = if stop >= end { a + stop - end } else { a.saturating_sub(2).max(start) };
            (at, at)
        } else { (start, stop) };
        let (anchor, caret) = if self.caret() == a { (right, left) } else { (left, right) };
        self.limited = false;
        self.replace(start, end, new, None, Some(Mark { anchor, caret, trailing: false }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn list_enter_toggle_and_history() {
        let mut t = TextArea::new("one\r\ntwo\r\nthree\t!\r");
        assert_eq!(t.text(), "one\ntwo\nthree    !\n");
        t.place(8, false);
        t.place(1, true);
        t.list();
        assert_eq!(t.selected(), "☐ one\n☐ two");
        t.toggle(1);
        assert_eq!(t.text(), "☐ one\n☑ two\nthree    !\n");
        t.list();
        assert_eq!(t.selected(), "one\ntwo");
        t.undo();
        assert_eq!(t.selected(), "☐ one\n☑ two");
        t.undo();
        t.undo();
        assert_eq!(t.selected(), "ne\ntwo\n");
        t.redo();
        t.redo();
        t.place(11, false);
        t.enter();
        assert_eq!(t.text(), "☐ one\n☑ two\n☐ \nthree    !\n");
        t.enter();
        assert_eq!(t.text(), "☐ one\n☑ two\n\nthree    !\n");
        t.undo();
        t.undo();
        assert_eq!(t.caret(), 11);
        assert_eq!(notes::list("☑ a\nb\n"), "☑ a\n☐ b\n☐ ");
    }
    #[test]
    fn shortcuts_and_typing_groups() {
        let now = Instant::now();
        for s in ["[] ", "- [ ] "] {
            let mut t = TextArea::default();
            for c in s.chars() {
                t.type_char(c, now);
            }
            assert_eq!(t.text(), "☐ ");
            t.undo();
            assert_eq!(t.text(), s.trim_end());
            t.redo();
            t.enter();
            assert!(t.is_empty());
        }
        let mut t = TextArea::default();
        for c in "abc[] def".chars() {
            t.type_char(c, now);
        }
        t.type_char('x', now+Duration::from_secs(2));
        t.undo();
        assert_eq!(t.text(), "abc[] def");
        t.undo();
        assert_eq!(t.text(), "abc[] ");
        t.insert("q");
        t.redo();
        assert_eq!(t.text(), "abc[] q");
    }
    #[test]
    fn a_held_key_is_one_step_back() {
        let mut t = TextArea::new("one 👍🏽 two\u{2028}three");
        assert_eq!(t.text(), "one 👍🏽 two\nthree");
        let all = t.text().to_owned();
        for _ in 0..12 {
            t.delete(Move::Left);
        }
        assert_eq!(t.text(), "one");
        t.undo();
        assert_eq!((t.text(), t.caret()), (all.as_str(), t.len()));
        t.redo();
        assert_eq!((t.text(), t.caret()), ("one", 3));
        t.undo();
        t.place(3, false);
        for _ in 0..50 {
            t.delete(Move::Right);
        }
        assert_eq!(t.text(), "one");
        t.insert("!");
        t.undo();
        t.undo();
        assert_eq!((t.text(), t.caret()), (all.as_str(), 3));
        // Another place, another step.
        t.delete(Move::Left);
        t.place(1, false);
        t.delete(Move::Left);
        t.undo();
        assert!(t.text().starts_with("on 👍🏽"));
    }
    #[test]
    fn grapheme_boundaries_and_word_selection() {
        let mut t = TextArea::new("👩‍👩‍👧👍🏽");
        t.place(2, false);
        assert_eq!(t.caret(), 0);
        t.go(Move::Right, false);
        assert_eq!(t.caret(), 5);
        t.delete(Move::Right);
        t.delete(Move::Left);
        assert!(t.is_empty());
        t.insert("Привет 👩‍👩‍👧 ё̈ конец\nnext");
        t.word(14);
        assert_eq!(t.selected(), "ё̈");
        t.go(Move::Left, false);
        t.go(Move::Right, false);
        assert_eq!(t.caret(), 15);
        t.go(Move::WordRight, true);
        assert_eq!(t.selected(), " ");
        t.go(Move::WordLeft, false);
        assert_eq!(t.caret(), 13);
        t.paragraph(9);
        assert_eq!(t.selected(), "Привет 👩‍👩‍👧 ё̈ конец\n");
        t.paragraph(t.len());
        assert_eq!(t.selected(), "next");
    }
    #[test]
    fn large_paste_and_history_are_bounded() {
        let now = Instant::now();
        let mut t = TextArea::default();
        t.insert(&"я".repeat(1_000_000));
        assert!(t.limited && t.len() == LIMIT);
        t.place(LIMIT - 1, false);
        t.place(LIMIT, true);
        t.insert("👍🏽");
        assert!(t.limited && t.selected() == "я");
        t.select_all();
        t.insert("");
        for _ in 0..LIMIT {
            t.type_char('a', now);
        }
        assert_eq!(t.len(), LIMIT);
        t.list();
        assert!(t.limited && t.len() == LIMIT);
        t.undo();
        assert!(t.is_empty());
        t.redo();
        for i in 0..150 {
            t.place(LIMIT - i, false);
            t.delete(Move::Left);
        }
        for _ in 0..150 {
            t.undo();
        }
        assert_eq!(t.len(), LIMIT - 22);
        assert!(now.elapsed() < Duration::from_secs(10));
    }
}
