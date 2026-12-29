//! The shelf and the editor stay put. Only the middle column uses the tiled list.
use crate::notes::{Action, Shelf};
use crate::state::{Act, Field, Menu, State, What};
use crate::ui::{g, Ctx, Kind, Role, Ui};
use smooth_core::date::{self, Date};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

const ROW: f32 = 76.;

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let margin = 24. * ctx.zoom.max(1.);
    let w = if st.pad.narrow { 490_f32 } else { 940. };
    (w.min(ctx.w - margin), 620_f32.min(ctx.h - margin))
}

pub fn count(st: &State, shelf: Shelf) -> usize {
    st.notebook.notes.iter().filter(|n| match shelf {
        Shelf::All => n.removed.is_none(),
        Shelf::Bin => n.removed.is_some(),
        Shelf::Book(id) => n.book == id && n.removed.is_none(),
    }).count()
}

pub fn label(st: &State, s: Shelf) -> &str {
    match s {
        Shelf::All => tr("All notes"),
        Shelf::Bin => tr("Bin"),
        Shelf::Book(id) => st.notebook.books.iter().find(|b| b.id == id).map_or("", |b| &b.name),
    }
}

pub fn stamp(st: &State, t: i64) -> String {
    let d = Date::of(t);
    format!("{:02}.{:02}.{}   {}", d.d, d.m, d.y, st.clock(date::minutes(t)))
}

fn menu(m: Menu) -> Act { Act::Open(What::Menu(m)) }

fn name(ui: &mut Ui, mut r: Rect) {
    ui.icon_button(r.cut_right(30.), g::CHECK, tr("Save"), Act::Submit(Field::BookName));
    ui.field(r, Field::BookName, tr("Notebook name"), None, 13.);
}

fn book(ui: &mut Ui, mut r: Rect, s: Shelf) {
    let (st, c) = (ui.st, ui.c);
    let on = st.pad.shelf == s;
    let text = label(st, s);
    let glyph = match s { Shelf::All => g::NOTE, Shelf::Book(_) => g::FOLDER, Shelf::Bin => g::DELETE };
    if on { ui.p.fill(r, 12., c.accent.alpha(0.14)); }
    let spot = ui.spot(r, text, 12., Act::Memo(Action::Browse(s)));
    spot.role = Role::Radio(on);
    spot.tip = Some(text.into());
    if let Shelf::Book(id) = s {
        spot.alt = menu(Menu::Book(id));
    }
    let fg = if on { c.accent } else { c.dim };
    ui.p.icon(glyph, r.cut_left(32.), 15., fg);
    r.cut_right(9.);
    let number = count(st, s).to_string();
    ui.right(&number, r.cut_right(ui.p.measure(&number, 12., 500) + 6.), 12., 500, fg);
    ui.text(text, r, 13., if on { 600 } else { 400 }, c.text);
}

fn books(ui: &mut Ui, mut r: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.text(tr("Notes"), r.cut_top(42.).inset(9., 0.), 23., 600, c.text);
    r.cut_top(9.);
    book(ui, r.cut_top(38.), Shelf::All);
    r.cut_top(8.);
    let bottom = r.cut_bottom(36.);
    if st.field == Some(Field::BookName) {
        name(ui, bottom);
    } else {
        ui.button(bottom, Some(g::ADD), tr("New notebook"), Kind::Quiet, Act::Memo(Action::Name(None)));
    }
    if count(st, Shelf::Bin) > 0 {
        r.cut_bottom(6.);
        book(ui, r.cut_bottom(38.), Shelf::Bin);
    }
    let n = st.notebook.books.len();
    let pages = n as f32 * 38. > r.h;
    let length = ((r.h - if pages { 34. } else { 0. }) / 38.).max(1.) as usize;
    let start = st.pad.first_book.min(n.saturating_sub(length));
    if pages {
        let mut line = r.cut_bottom(34.);
        if start > 0 { ui.icon_button(line.cut_left(34.), g::UP, tr("Previous"), Act::Memo(Action::Page(start.saturating_sub(length)))); }
        if start + length < n { ui.icon_button(line.cut_right(34.), g::DOWN, tr("Next"), Act::Memo(Action::Page(start + length))); }
    }
    for b in st.notebook.books.iter().skip(start).take(length) {
        book(ui, r.cut_top(38.).inset(0., 1.), Shelf::Book(b.id));
    }
}

fn list(ui: &mut Ui, mut r: Rect, folded: bool) {
    let (st, c) = (ui.st, ui.c);
    if folded {
        let mut line = r.cut_top(38.);
        if st.field == Some(Field::BookName) {
            name(ui, line);
        } else {
            let shelf = st.pad.shelf;
            let text = format!("{}   {}", label(st, shelf), count(st, shelf));
            let spot = ui.spot(line, &text, 12., menu(Menu::Books(0)));
            spot.tip = Some(tr("Notebooks").into());
            if let Shelf::Book(id) = shelf { spot.alt = menu(Menu::Book(id)); }
            ui.p.icon(g::DOWN, line.cut_right(32.), 12., c.dim);
            ui.text(&text, line.inset(8., 0.), 15., 600, c.text);
        }
        r.cut_top(6.);
    }
    if st.pad.shelf == Shelf::Bin {
        let mut top = r.cut_top(38.);
        if top.w < 420. {
            ui.center(tr("Deleted after 30 days"), top, 12., 400, c.dim);
            top = r.cut_top(34.);
        } else {
            ui.text(tr("Deleted after 30 days"), top.cut_left(top.w - 184.), 13., 400, c.dim);
        }
        ui.button(top, Some(g::DELETE), tr("Empty bin"), Kind::Normal, st.memo_question(Menu::EmptyBin));
    } else {
        let mut top = r.cut_top(38.);
        let add = top.cut_right(38.);
        ui.p.fill(add, 19., c.accent);
        ui.p.icon(g::ADD, add, 17., c.on_accent);
        ui.icon_spot(add, tr("New note"), 19., Act::Memo(Action::New)).tip = Some(format!("{}  Ctrl+N", tr("New note")));
        top.cut_right(8.);
        let hint = if top.w < 180. { tr("Search") } else { tr("Search all notes") };
        ui.field(top, Field::NoteSearch, hint, Some(g::SEARCH), 13.);
    }
    r.cut_top(12.);
    if let Some(id) = st.pad.undo {
        let mut foot = r.cut_bottom(36.);
        ui.button(foot.cut_right(94.), None, tr("Undo"), Kind::Normal, Act::Memo(Action::Restore(id)));
        ui.text(tr("In the bin"), foot.inset(6., 0.), 12., 400, c.dim);
        r.cut_bottom(6.);
    }
    if st.pad.rows.is_empty() {
        if st.pad.single.get() || !st.draft(Field::NoteSearch).is_empty() {
            let msg = if st.draft(Field::NoteSearch).is_empty() { tr("Press + to start a note") } else { tr("Nothing found") };
            ui.center(msg, r, 13., 400, c.dim);
        }
    } else if r.h > 0. {
        ui.out.body = Some((r, ROW * st.pad.rows.len() as f32));
    }
}

fn editor(ui: &mut Ui, mut r: Rect, single: bool) {
    let (st, c) = (ui.st, ui.c);
    let Some(n) = st.pad.current.and_then(|id| st.memo(id)) else {
        if st.draft(Field::NoteSearch).is_empty() {
            ui.center(tr("Press + to start a note"), r, 15., 400, c.dim);
        }
        return;
    };
    let mut top = r.cut_top(38.);
    if single {
        ui.icon_button(top.cut_left(36.), g::BACK, tr("Back"), Act::Memo(Action::Back));
    }
    if st.field == Some(Field::RemindTime) {
        ui.icon_button(top.cut_right(32.), g::CHECK, tr("Save"), Act::Submit(Field::RemindTime));
        ui.field(top, Field::RemindTime, tr("Tomorrow 9:00"), Some(g::CLOCK), 13.);
        if st.pad.invalid { ui.center(tr("Enter a future time"), r.cut_top(22.), 12., 500, c.warn); }
    } else {
        ui.center(&stamp(st, n.changed), top, 12., 400, c.faint);
    }
    let mut foot = r.cut_bottom(38.);
    let (status, col) = if st.pad.failed { (tr("Not saved"), c.warn) }
        else if st.pad.pending { (tr("Saving…"), c.dim) }
        else if n.text.trim().is_empty() { ("", c.dim) }
        else { (tr("Saved"), c.faint) };
    let sw = ui.p.measure(status, 12., 400) + 10.;
    if foot.w < 188. + sw {
        ui.right(status, r.cut_bottom(20.), 12., 400, col);
    } else {
        ui.right(status, foot.cut_right(sw), 12., 400, col);
    }
    let pin = if n.pinned { (g::UNPIN, tr("Unpin")) } else { (g::PIN, tr("Pin")) };
    let titles = foot.w >= 314.;
    let side = (foot.w / 5.).min(36.);
    for (glyph, text, action, on) in [
        (g::TODO, tr("List"), Act::Memo(Action::List), false),
        (g::BELL, tr("Remind me"), menu(Menu::Remind(n.id)), n.remind.is_some()),
        (pin.0, pin.1, Act::Memo(Action::Pin), n.pinned),
        (g::COPY, tr("Copy"), Act::Memo(Action::Copy), false),
        (g::DELETE, tr("Move to bin"), Act::Memo(Action::Trash), false),
    ] {
        if titles && matches!(glyph, g::TODO | g::BELL) {
            let w = if glyph == g::TODO { 86. } else { 118. };
            ui.button(foot.cut_left(w), Some(glyph), text, if on { Kind::Normal } else { Kind::Quiet }, action).tip = Some(text.into());
        } else {
            let b = foot.cut_left(side);
            ui.p.icon(glyph, b, 15., if on { c.accent } else { c.dim });
            ui.icon_spot(b, text, 15., action);
        }
    }
    r.cut_bottom(6.);
    if r.h > 12. { ui.area(r, Field::Note, tr("Start writing…")); }
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let a = ui.p.area();
    let folded = a.w < 760.;
    let single = a.w < 560.;
    st.pad.single.set(single);
    let mut r = a.inset(14., 15.);
    if !folded {
        let shelf = r.cut_left((a.w * 0.20).max(168.));
        books(ui, shelf);
        ui.p.fill(r.cut_left(22.).center(1., r.h - 10.), 0., c.line);
    }
    if single && st.pad.detail && st.pad.current.is_some() {
        return editor(ui, r, true);
    }
    if single || st.pad.shelf == Shelf::Bin {
        r.cut_right(6.);
        return list(ui, r, folded);
    }
    let w = (r.w * 0.36).clamp(204., 256.);
    list(ui, r.cut_left(w), folded);
    ui.p.fill(r.cut_left(28.).center(1., r.h - 10.), 0., c.line);
    editor(ui, r, false);
}

fn plain(line: &str) -> &str {
    line.strip_prefix("☐ ").or_else(|| line.strip_prefix("☑ ")).unwrap_or(line)
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    for (j, &i) in st.pad.rows.iter().enumerate() {
        let n = &st.notebook.notes[i];
        let row = a.cut_top(ROW).inset(0., 2.);
        let bin = st.pad.shelf == Shelf::Bin;
        if j == st.pad.selected { ui.out.ring = Some((row, 12.)); }
        let mut r = row.inset(10., 6.);
        let mut buttons = None;
        if bin {
            buttons = Some(if r.w >= 470. { r.cut_right(244.) } else { r.cut_right(74.) });
            r.cut_right(10.);
        }
        let seen = ui.p.sees(row);
        let spot = ui.spot(if bin { Rect { w: r.w, ..row } } else { row }, "", 12., Act::Memo(Action::Row(n.id)));
        spot.role = Role::Radio(j == st.pad.selected);
        if !seen {
            // Every tile publishes the same hit map, including the two bin controls.
            if let Some(mut b) = buttons {
                let wide = b.w > 100.;
                b = b.center(b.w, 34.);
                ui.spot(b.cut_left(if wide { 90. } else { 36. }), tr("Restore"), 12., Act::Memo(Action::Restore(n.id)));
                ui.spot(b, tr("Delete permanently"), 12., st.memo_question(Menu::EraseNote(n.id)));
            }
            continue;
        }
        let title: String = plain(n.title()).chars().take(100).collect();
        let title = if title.is_empty() { tr("New note") } else { &title };
        spot.label = title.into();
        if let Some(mut b) = buttons {
            let restore = Act::Memo(Action::Restore(n.id));
            let erase = st.memo_question(Menu::EraseNote(n.id));
            if b.w > 100. {
                b = b.center(b.w, 34.);
                ui.button(b.cut_left(90.), None, tr("Restore"), Kind::Normal, restore);
                ui.button(b, None, tr("Delete permanently"), Kind::Quiet, erase);
            } else {
                ui.icon_button(b.cut_left(36.).center(34., 34.), g::RESTART, tr("Restore"), restore);
                ui.icon_button(b.center(34., 34.), g::DELETE, tr("Delete permanently"), erase);
            }
        }
        if st.pad.current == Some(n.id) {
            ui.p.fill(rect(row.x + 1., row.cy() - 13., 3., 26.), 1.5, c.accent);
        }
        let mut headline = r.cut_top(22.);
        if n.pinned { ui.p.icon(g::PIN, headline.cut_right(18.), 12., c.accent); }
        if n.remind.is_some() { ui.p.icon(g::BELL, headline.cut_right(18.), 12., c.dim); }
        ui.text(title, headline, 14., 600, c.text);
        let preview: String = n.text.lines().map(str::trim).filter(|s| !s.is_empty()).skip(1)
            .flat_map(|line| plain(line)
                .chars().chain(std::iter::once(' '))).take(100).collect();
        ui.text(&preview, r.cut_top(19.), 12.5, 400, c.dim);
        let (done, total) = n.counts();
        if total > 0 { ui.right(&format!("{done}/{total}"), r.cut_right(75.), 11.5, 600, c.dim); }
        let day = Date::of(n.changed);
        let time = if day == st.today() { st.clock(date::minutes(n.changed)) }
            else if day == st.today().add(-1) { tr("yesterday").to_string() }
            else { format!("{:02}.{:02}.{}", day.d, day.m, day.y) };
        ui.text(&time, r, 11.5, 400, c.faint);
    }
}
