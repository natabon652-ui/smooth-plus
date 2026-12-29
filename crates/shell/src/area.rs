//! The multi-line field. Drawing and pointer/keyboard input share the same DirectWrite layout.
use crate::state::{Act, Field};
use crate::ui::{g, Role, Ui};
use smooth_compose::painter::{Laid, Shared};
use smooth_core::edit::{TextArea, VisualLines};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_motion::Animated;
use std::cell::{Cell, RefCell};
use std::time::Instant;

pub struct Rows(pub Laid);
impl VisualLines for Rows {
    fn line(&self, at: usize, trailing: bool) -> usize {
        self.0.line(at, trailing)
    }
    fn bounds(&self, i: usize) -> (usize, usize) {
        let l = self.0.lines[i];
        (l.start, l.end)
    }
    fn x(&self, at: usize, trailing: bool) -> f32 {
        self.0.caret(at, trailing).x
    }
    fn hit(&self, i: usize, x: f32) -> usize {
        self.0.point(x, self.0.lines[i].top)
    }
}

pub struct Area {
    pub edit: TextArea,
    pub size: Cell<f32>,
    pub rows: RefCell<Option<Rows>>,
    pub width: Cell<f32>,
    pub height: Cell<f32>,
    pub scroll: Cell<Animated>,
    pub follow: Cell<bool>,
    pub drag: Option<(f32, f32)>,
    pub click: Option<(Instant, f32, f32, u8)>,
}

impl Default for Area {
    fn default() -> Self {
        Self { size: Cell::new(16.), edit: TextArea::default(), rows: RefCell::new(None), width: Cell::new(0.), height: Cell::new(0.), scroll: Cell::new(Animated::new(0.)), follow: Cell::new(true), drag: None, click: None }
    }
}
impl Area {
    pub fn layout(&self, sh: &Shared, width: f32) -> bool {
        let mut rows = self.rows.borrow_mut();
        let old = rows.as_ref().map(|r| &r.0);
        if old.is_some_and(|l| l.matches(sh, self.edit.text(), width, self.size.get())) {
            return true;
        }
        let Ok(l) = Laid::new(sh, self.edit.text(), width, self.size.get(), old) else { return false };
        if old.is_some() && self.width.get() != width {
            self.follow.set(true);
        }
        self.width.set(width);
        *rows = Some(Rows(l));
        true
    }
    pub fn max_scroll(&self) -> f32 {
        self.rows.borrow().as_ref().map_or(0., |r| (r.0.height - self.height.get()).max(0.))
    }
    pub fn offset(&self) -> f32 {
        self.scroll.get().value(Instant::now()).clamp(0., self.max_scroll())
    }

    fn view(&self, caret: Rect, on: bool) -> f32 {
        let mut y = self.offset();
        let h = self.height.get();
        if on && self.follow.replace(false) {
            y = y.max(caret.bottom() - h).min(caret.y).max(0.);
            self.scroll.set(Animated::new(y));
        }
        y
    }

    /// The point is relative to the field, before scrolling.
    pub fn pointer(&mut self, x: f32, y: f32, press: bool, shift: bool) -> bool {
        let scroll = self.offset();
        let h = self.height.get();
        let Some(rows) = &*self.rows.borrow() else { return false };
        let l = &rows.0;
        let py = y.clamp(0., (h - 1.).max(0.)) + scroll;
        let at = l.point(x, py);
        self.follow.set(false);
        if press {
            self.scroll.set(Animated::new(scroll));
            if let Some(line) = l.checkbox(x, py) {
                self.edit.toggle(line);
                self.click = None;
                self.drag = None;
                return true;
            }
            let now = Instant::now();
            let count = self.click.filter(|(t, a, b, _)| now.duration_since(*t) <= smooth_platform::tray::double_click_time() && (x - a).abs() < 4. && (y - b).abs() < 4.).map_or(1, |(_, _, _, n)| n % 3 + 1);
            self.click = Some((now, x, y, count));
            self.drag = Some((x, y));
            match count {
                2 => self.edit.word(if at > 0 && x < l.caret(at, true).x { at - 1 } else { at }),
                3 => self.edit.paragraph(at),
                _ => self.edit.on_line(rows, l.row_at(py), at, shift)
            }
        } else if let Some((a, b)) = self.drag {
            if self.click.is_some() && (a - x).abs() < 3. && (b - y).abs() < 3. {
                return false;
            }
            self.click = None;
            self.drag = Some((x, y));
            self.edit.on_line(rows, l.row_at(py), at, true);
        }
        false
    }

    pub fn edge_step(&self) -> f32 {
        let Some((_, y)) = self.drag else { return 0. };
        let h = self.height.get();
        let step = if y < 10. { y - 10. } else { (y - h + 10.).max(0.) };
        let scroll = self.offset();
        (scroll + step.clamp(-28., 28.) * 0.6).clamp(0., self.max_scroll()) - scroll
    }
}

impl Ui<'_, '_> {
    pub fn area(&mut self, r: Rect, f: Field, placeholder: &str) {
        let on = self.st.field == Some(f);
        let area = &self.st.area;
        let size = match self.st.cfg.home.note_size { 14 => 14., 19 => 19., _ => 16. };
        if area.size.replace(size) != size {
            area.follow.set(true);
        }
        let edit = &area.edit;
        let spot = self.spot(r, placeholder, 0., Act::Field(f));
        spot.role = Role::Field;
        spot.glow = None;
        let mut view = r.inset(5., 4.);
        if edit.limited {
            self.text(tr("Note limit reached (100,000 characters)"), rect(view.x, view.bottom() - 22., view.w, 22.), 12., 500, self.c.warn);
            view.h -= 24.;
        }
        view.w -= 4.;
        if view.w < 4. || view.h < 1. || !area.layout(self.p.shared(), view.w - 2.) {
            return;
        }
        self.out.edits.push((f, view, size));
        area.height.set(view.h);
        let rows = area.rows.borrow();
        let l = &rows.as_ref().unwrap().0;
        let caret = l.caret(edit.caret(), edit.trailing());
        let y = area.view(caret, on);
        if on {
            let (a, b) = edit.selection();
            if a != b {
                self.p.clip(view);
                for q in l.selection(a, b, y, y + view.h) {
                    self.p.fill(q.offset(view.x, view.y - y), 2., self.c.accent.alpha(0.35));
                }
                self.p.unclip();
            }
            // The composited caret lives outside the text clip, so clip it here too.
            let mut c = caret.offset(view.x, view.y - y);
            c.h = c.bottom().min(view.bottom()) - c.y.max(view.y);
            c.y = c.y.max(view.y);
            c.x = c.x.clamp(view.x, view.right() - c.w);
            if c.h > 0. {
                self.out.caret = Some(c);
            }
        }
        if edit.is_empty() {
            self.text(placeholder, rect(view.x, view.y, view.w, caret.h), size, 400, self.c.faint);
        } else {
            l.draw(self.p, view, y, self.c.text, self.c.dim);
            self.p.clip(view);
            for line in &l.lines[l.row_at(y)..=l.row_at(y + view.h)] {
                let Some(done) = line.item else { continue };
                let b = rect(view.x + 0.5, view.y + line.top - y + (line.height - size) / 2., size, size);
                if done {
                    self.p.fill(b, 5., self.c.accent);
                    self.p.icon(g::CHECK, b, size * 0.65, self.c.on_accent);
                } else {
                    self.p.stroke(b.inset(0.5, 0.5), 4.5, 1.3, self.c.faint);
                }
            }
            self.p.unclip();
        }
        if l.height > view.h {
            let h = (view.h * view.h / l.height).max(18.).min(view.h);
            let top = view.y + (view.h - h) * y / (l.height - view.h);
            self.p.fill(rect(r.right() - 4., top, 3., h), 1.5, self.c.faint.alpha(0.6));
        }
    }
}

#[test]
fn clicks_drag_and_checkboxes_share_geometry() -> windows::core::Result<()> {
    let sh = smooth_compose::Gfx::fonts()?;
    let mut a = Area::default();
    a.edit.insert("Hello world\n☐ milk\ncoffee\ntea\n");
    a.height.set(60.);
    assert!(a.layout(&sh, 240.));
    let (x, y, item) = {
        let r = a.rows.borrow();
        let l = &r.as_ref().unwrap().0;
        (l.caret(2, false).x, l.lines[0].height / 2., l.lines[1].top + 2.)
    };
    a.pointer(x, y, true, false);
    assert_eq!(a.edit.caret(), 2);
    a.pointer(x, y, true, false);
    assert_eq!(a.edit.selected(), "Hello");
    a.pointer(x, y, true, false);
    assert_eq!(a.edit.selected(), "Hello world\n");
    assert!(a.pointer(4., item, true, false));
    assert!(a.edit.text().contains("☑ milk"));
    a.edit.undo();
    assert!(a.edit.text().contains("☐ milk"));
    a.pointer(x, y, true, false);
    a.pointer(25., 70., false, true);
    assert!(a.edge_step() > 0. && !a.edit.selected().is_empty());
    a.scroll.set(Animated::new(a.max_scroll()));
    a.pointer(x, -5., false, true);
    assert!(a.edge_step() < 0.);
    Ok(())
}
