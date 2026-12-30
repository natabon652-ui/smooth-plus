//! What was copied: the list under Win+V with a closer look at what is selected, and the card of a
//! screenshot that was just taken.
use super::home::ago;
use crate::icons::BIG;
use crate::jobs::ocr::TextStage;
use crate::state::*;
use crate::ui::*;
use smooth_compose::{Align, TextStyle};
use smooth_core::color::{Color, Palette};
use smooth_core::i18n::{plural, tr};
use smooth_core::stash::{Sort, StashItem, StashKind};
use smooth_core::{rect, Rect};

const PAD: f32 = 18.0;
const TOP: f32 = 44.0;
const LIST: f32 = 440.0;
const ROW: f32 = 56.0;
const HEAD: f32 = 28.0;
/// Pictures stand next to each other when there is nothing else in the list.
pub const COLS: usize = 4;
const CELL: f32 = 138.0;
/// Emojis and symbols sit in a compact grid across the whole panel width.
pub const EMOJI_COLS: usize = 12;
const EMOJI_CELL: f32 = 52.0;
const EMOJI_GAP: f32 = 6.0;
/// How many rows Page Up and Page Down go.
pub const PAGE: usize = 6;
/// Required empty white border around the QR matrix, in cells.
pub const QR_QUIET: u32 = 4;
/// Minimum screen pixels per QR cell for reliable phone camera scanning.
pub const QR_MIN_CELL: u32 = 3;
const QR_RADIUS: f32 = 10.0;
const QR_CAPTION_H: f32 = 50.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QrLayout {
    /// Whole screen pixels per QR cell (>= `QR_MIN_CELL`).
    pub cell_px: u32,
    /// White margin outside the 4-cell quiet zone so plaque rounding never cuts the border.
    pub pad_px: u32,
    /// Total white plaque width and height in screen pixels.
    pub plaque_px: u32,
    /// Offset of the QR matrix from the plaque's top-left, in screen pixels (`pad_px + QR_QUIET * cell_px`).
    pub inset_px: u32,
    /// Plaque corner radius in DIPs.
    pub radius: f32,
}

/// Lay out a QR code into `avail_w × avail_h` DIPs at `scale`, using whole screen pixels per cell.
/// Returns `None` if cells would fall below `QR_MIN_CELL` screen pixels.
pub fn qr_layout(qr_size: usize, avail_w: f32, avail_h: f32, scale: f32) -> Option<QrLayout> {
    if qr_size == 0 || scale <= 0.0 || avail_w <= 0.0 || avail_h <= 0.0 {
        return None;
    }
    let radius = QR_RADIUS;
    let r_px = radius * scale;
    let stroke_px = scale.ceil().max(1.0) as u32;
    let r_in = (r_px - stroke_px as f32).max(0.0);
    let pad_px = stroke_px + (r_in * (1.0 - std::f32::consts::FRAC_1_SQRT_2)).ceil() as u32 + 1;
    let avail_px = ((avail_w.min(avail_h) * scale).floor() as i32).max(0) as u32;
    let usable = avail_px.checked_sub(2 * pad_px)?;
    let total_cells = qr_size as u32 + 2 * QR_QUIET;
    let cell_px = usable / total_cells;
    if cell_px < QR_MIN_CELL {
        return None;
    }
    let inset_px = pad_px + QR_QUIET * cell_px;
    let radius = radius.min(inset_px as f32 / scale);
    let plaque_px = total_cells * cell_px + 2 * pad_px;
    Some(QrLayout { cell_px, pad_px, plaque_px, inset_px, radius })
}

/// Whether a QR code of `qr_size` modules fits in the Win+V preview on `monitor`.
pub fn qr_fits_on(st: &State, monitor: isize, qr_size: usize) -> bool {
    let (mw, mh, scale) = st.monitor_info(monitor)
        .map_or((1920.0, 1080.0, 1.0), |m| (m.w as f32 / m.scale, m.h as f32 / m.scale, m.scale));
    let ctx = Ctx { apps: 0, monitor, w: mw, h: mh, zoom: st.scale_on(monitor) };
    let host = crate::overlay::hosted_by(st, &What::Clips)
        .or_else(|| crate::overlay::panel_owner(st, &What::Clips))
        .unwrap_or(smooth_core::config::Island::Pill);
    let view_ctx = crate::layout::beside(st, ctx, host);
    let (pw, ph) = size(view_ctx);
    let inner_w = pw - 2.0 * PAD;
    let inner_h = ph - 2.0 * PAD - TOP - 12.0 - 20.0 - 12.0;
    let side_w = inner_w * 0.42 - 24.0;
    let preview_h = inner_h - 24.0 - 72.0;
    qr_layout(qr_size, (side_w - 12.0).max(0.0), (preview_h - QR_CAPTION_H - 4.0).max(0.0), scale).is_some()
}

fn qr_rects(qr: &smooth_core::qr::Qr, lay: QrLayout) -> Vec<(u32, u32, u32, u32)> {
    let mut rects = Vec::new();
    let c = lay.cell_px;
    for y in 0..qr.size {
        let mut x = 0;
        while x < qr.size {
            if !qr.dark(x, y) {
                x += 1;
                continue;
            }
            let start = x;
            while x < qr.size && qr.dark(x, y) {
                x += 1;
            }
            rects.push((
                lay.inset_px + start as u32 * c,
                lay.inset_px + y as u32 * c,
                (x - start) as u32 * c,
                c,
            ));
        }
    }
    rects
}

pub fn size(ctx: Ctx) -> (f32, f32) {
    (800.0f32.min(ctx.w - 24.0), (PAD + TOP + 12.0 + LIST + 12.0 + 20.0 + PAD).min(ctx.h - 24.0))
}
fn grid(st: &State) -> bool {
    st.sort == Sort::Pictures
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut top = a.cut_top(TOP);
    let top_w = top.w;
    let emoji = st.sort == Sort::Emoji;
    let has_clear = !emoji && st.stash.items.iter().any(|i| !i.pinned);
    if has_clear {
        let label = tr("Clear everything");
        let bw = (ui.p.measure(label, 13.0, 600) + 42.0).min(top_w * 0.23);
        ui.button(top.cut_right(bw), Some(g::DELETE), label, Kind::Normal, st.stash_clear_act()).tip = Some(tr("Pinned items will stay").into());
        top.cut_right(8.0);
    }
    let sorts: Vec<_> = Sort::ALL.iter().map(|s| (sort_name(*s).to_string(), *s == st.sort, Act::Sort(*s))).collect();
    let w: f32 = sorts.iter().map(|s| ui.p.measure(&s.0, 12.5, 600) + 20.0).fold(0.0, f32::max) * sorts.len() as f32;
    let max_tabs = if has_clear { top_w * 0.50 } else { top_w * 0.56 };
    ui.segments(top.cut_right(w.min(max_tabs)), &sorts);
    top.cut_right(10.0);
    let hint = if emoji { tr("Search emoji and symbols") } else { tr("Search what you copied") };
    ui.field(top, Field::Clips, hint, Some(g::SEARCH), 15.0);
    a.cut_top(12.0);

    let mut foot = a.cut_bottom(20.0);
    a.cut_bottom(12.0);
    if emoji {
        let total = smooth_core::emoji::total(&st.emoji_sections);
        if let Some(cat_idx) = smooth_core::emoji::at(&st.emoji_sections, st.selected) {
            let entry = &smooth_core::emoji::CATALOG[cat_idx];
            let shown = format!("{}  {}", entry.glyph, smooth_core::emoji::name(entry));
            let w = (ui.p.measure(&shown, 12.0, 600) + 8.0).min(foot.w * 0.45);
            ui.right(&shown, foot.cut_right(w), 12.0, 600, c.dim);
        }
        for (key, what) in [("Enter", tr("Paste")), ("Ctrl + Enter", tr("Only copy")), ("Esc", tr("Close"))] {
            let k = foot.cut_left(ui.p.measure(key, 11.0, 600) + 12.0);
            ui.p.fill(k, 6.0, c.track);
            ui.center(key, k, 11.0, 600, c.dim);
            foot.cut_left(7.0);
            let w = ui.p.measure(what, 11.5, 400) + 18.0;
            ui.text(what, foot.cut_left(w), 11.5, 400, c.faint);
        }
        if total == 0 {
            return ui.empty(a, g::SEARCH, tr("Nothing found"), st.draft(Field::Clips));
        }
        let body_h: f32 = st.emoji_sections.iter().map(|s| {
            let head = if s.title.is_empty() { 0.0 } else { HEAD };
            head + s.items.len().div_ceil(EMOJI_COLS) as f32 * EMOJI_CELL + EMOJI_GAP
        }).sum();
        ui.out.body = Some((a, body_h));
        return;
    }

    let n = plural(st.clips.len() as u64, "item", "items", ["запись", "записи", "записей"]);
    let w = ui.p.measure(&n, 11.5, 400) + 4.0;
    ui.right(&n, foot.cut_right(w), 11.5, 400, c.faint);
    for (key, what) in [("Enter", tr("Paste")), ("Ctrl + Enter", tr("Only copy")), ("Ctrl + P", tr("Keep")), ("Del", tr("Delete")), ("Esc", tr("Close"))] {
        let k = foot.cut_left(ui.p.measure(key, 11.0, 600) + 12.0);
        ui.p.fill(k, 6.0, c.track);
        ui.center(key, k, 11.0, 600, c.dim);
        foot.cut_left(7.0);
        let w = ui.p.measure(what, 11.5, 400) + 18.0;
        ui.text(what, foot.cut_left(w), 11.5, 400, c.faint);
    }

    if st.clips.is_empty() {
        if !st.draft(Field::Clips).trim().is_empty() {
            return ui.empty(a, g::SEARCH, tr("Nothing found"), st.draft(Field::Clips));
        }
        if !st.cfg.feeds.clipboard {
            ui.empty(rect(a.x, a.y, a.w, a.h - 40.0), g::STASH, tr("What you copy is not remembered"), tr("Turn on clipboard history in Settings → Clipboard"));
            ui.button(rect(a.cx() - 80.0, a.cy() + 26.0, 160.0, 32.0), None, tr("Open settings"), Kind::Normal, Act::Open(What::Settings(Page::Clipboard)));
            return;
        }
        return ui.empty(a, g::STASH, tr("Nothing here yet"), tr("What you copy waits here for you"));
    }
    if grid(st) {
        ui.out.body = Some((a, st.clips.len().div_ceil(COLS) as f32 * CELL));
        return;
    }
    let side = a.cut_right(a.w * 0.42);
    a.cut_right(14.0);
    let pins = pins(st);
    ui.out.body = Some((a, st.clips.len() as f32 * ROW + if pins > 0 { HEAD * if pins < st.clips.len() { 2.0 } else { 1.0 } } else { 0.0 }));
    if let Some(i) = st.clips.get(st.selected).and_then(|id| st.stash.get(*id)) {
        closer(ui, i, side);
    }
}

fn sort_name(s: Sort) -> &'static str {
    match s {
        Sort::All => tr("All"),
        Sort::Pictures => tr("Pictures"),
        Sort::Texts => tr("Texts"),
        Sort::Files => tr("Files"),
        Sort::Emoji => tr("Emoji"),
    }
}
/// How many of those in the list are kept for good; they come first.
fn pins(st: &State) -> usize {
    st.clips.iter().take_while(|id| st.stash.get(**id).is_some_and(|i| i.pinned)).count()
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    if st.sort == Sort::Emoji {
        let mut flat = 0usize;
        for sec in &st.emoji_sections {
            if !sec.title.is_empty() {
                ui.text(sec.title, a.cut_top(HEAD).inset(6.0, 0.0), 12.0, 600, c.faint);
            }
            for chunk in sec.items.chunks(EMOJI_COLS) {
                let cols = a.cut_top(EMOJI_CELL).columns(EMOJI_COLS, 4.0);
                for (&cat_idx, cell) in chunk.iter().zip(cols) {
                    let q = cell.inset(1.0, 2.0);
                    let on = flat == st.selected;
                    if on {
                        ui.out.ring = Some((q, 12.0));
                    }
                    let entry = &smooth_core::emoji::CATALOG[cat_idx];
                    let label = smooth_core::emoji::name(entry);
                    let s = ui.spot(q, &format!("{} {label}", entry.glyph), 12.0, Act::PasteEmoji(flat));
                    s.role = Role::Radio(on);
                    s.tip = Some(label.into());
                    if ui.p.sees(q) {
                        ui.center(entry.glyph, q, 23.0, 400, c.text);
                    }
                    flat += 1;
                }
            }
            a.cut_top(EMOJI_GAP);
        }
        return;
    }
    if grid(st) {
        for (n, row) in st.clips.chunks(COLS).enumerate() {
            for (k, (id, r)) in row.iter().zip(a.cut_top(CELL).columns(COLS, 10.0)).enumerate() {
                if let Some(i) = st.stash.get(*id) {
                    cell(ui, i, r, n * COLS + k);
                }
            }
        }
        return;
    }
    let pins = pins(st);
    for (n, id) in st.clips.iter().enumerate() {
        if pins > 0 && (n == 0 || n == pins) {
            ui.text(if n == 0 { tr("Kept") } else { tr("Recent") }, a.cut_top(HEAD).inset(6.0, 0.0), 12.0, 600, c.faint);
        }
        let r = a.cut_top(ROW);
        if let Some(i) = st.stash.get(*id) {
            row(ui, i, r, n);
        }
    }
}

/// Makes a place in the list behave: choose, paste, menu, drag.
fn choice(ui: &mut Ui, i: &StashItem, q: Rect, radius: f32, n: usize) {
    let on = n == ui.st.selected;
    if on {
        ui.out.ring = Some((q, radius));
    }
    let label = format!("{}, {}", title(i), ago(ui.st, i.at));
    let s = ui.spot(q, &label, radius, Act::Paste(i.id));
    s.role = Role::Radio(on);
    s.alt = Act::Open(What::Menu(Menu::Stash(i.id)));
    s.take = Some(i.id);
}
fn row(ui: &mut Ui, i: &StashItem, r: Rect, n: usize) {
    let (st, c) = (ui.st, ui.c);
    let q = r.inset(2.0, 1.5);
    choice(ui, i, q, 14.0, n);
    if !ui.p.sees(q) {
        return;
    }
    let mut r = q.inset(5.0, 0.0);
    tile(ui, i, r.cut_left(44.0).center(43.0, 43.0), 10.0);
    r.cut_left(12.0);
    r.cut_right(5.0);
    if i.pinned {
        ui.p.icon(g::PIN, r.cut_right(18.0), 12.0, c.accent);
    }
    ui.text(&title(i), rect(r.x, r.y + 8.0, r.w, 20.0), 13.0, if matches!(i.kind, StashKind::Text(_)) { 400 } else { 600 }, c.text);
    let sub = [ago(st, i.at), about(i)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
    ui.text(&sub, rect(r.x, r.y + 28.0, r.w, 17.0), 11.5, 400, c.dim);
}
fn cell(ui: &mut Ui, i: &StashItem, r: Rect, n: usize) {
    let (st, c) = (ui.st, ui.c);
    let q = rect(r.x + 2.0, r.y + 2.0, r.w - 4.0, r.h - 6.0);
    choice(ui, i, q, 15.0, n);
    if !ui.p.sees(q) {
        return;
    }
    let mut a = q.inset(5.0, 5.0);
    let line = a.cut_bottom(20.0);
    tile(ui, i, a, 11.0);
    if i.pinned {
        let b = rect(a.right() - 25.0, a.y + 5.0, 20.0, 20.0);
        ui.p.fill(b, 10.0, c.accent);
        ui.p.icon(g::PIN, b, 10.0, c.on_accent);
    }
    let when = ago(st, i.at);
    let w = ui.p.measure(&when, 11.0, 400) + 3.0;
    let mut line = line.inset(4.0, 0.0);
    if let Some(stage) = st.text_copy_stage(i.id) {
        ui.center(stage.label(), line, 11.5, 600, text_copy_color(stage, c));
    } else {
        ui.right(&when, line.cut_right(w), 11.0, 400, c.faint);
        ui.text(&title(i), line, 11.5, 400, c.dim);
    }
}

fn base(path: &str) -> &str {
    path.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or(path)
}
/// What a copied thing is called.
pub fn title(i: &StashItem) -> String {
    match &i.kind {
        StashKind::Text(_) => match i.link() {
            Some(l) => l.split_once("://").map_or(l, |x| x.1).trim_start_matches("www.").trim_end_matches('/').to_string(),
            None => i.line(),
        },
        StashKind::Files(f) => {
            let first = f.first().map(|f| base(f)).unwrap_or_default();
            if f.len() > 1 {
                format!("{first} +{}", f.len() - 1)
            } else {
                first.to_string()
            }
        }
        StashKind::Image(_) if i.shot() => tr("Screenshot").into(),
        StashKind::Image(_) => tr("Picture").into(),
        StashKind::Code { code, .. } => super::bar::spaced(code),
    }
}
/// A few words more.
pub fn about(i: &StashItem) -> String {
    match &i.kind {
        StashKind::Image(_) => i.picture.map_or(String::new(), |p| format!("{} × {}", p.w, p.h)),
        StashKind::Code { from, .. } => format!("{} {from}", tr("Code from")),
        StashKind::Text(t) => match t.chars().filter(|c| !c.is_whitespace()).count() {
            n if n > 60 && i.link().is_none() => plural(n as u64, "character", "characters", ["символ", "символа", "символов"]),
            _ => String::new(),
        },
        StashKind::Files(f) => f.first().and_then(|f| f.rsplit_once(['\\', '/'])).map(|(dir, _)| base(dir).to_string()).unwrap_or_default(),
    }
}
/// The small picture of it: itself, its icon, its colour, or a sign.
pub fn tile(ui: &Ui, i: &StashItem, r: Rect, radius: f32) {
    let c = ui.c;
    if !ui.p.sees(r) {
        return;
    }
    let sign = match &i.kind {
        _ if i.face().is_some() => match i.face().and_then(|p| ui.st.icon(&format!("preview:{p}"))) {
            Some(b) => {
                ui.p.image(&b, r, radius, 1.0);
                return ui.p.stroke(r, radius, 1.0, c.line);
            }
            None => g::PICTURE,
        },
        StashKind::Text(_) if i.link().is_some() => g::LINK,
        StashKind::Text(_) => match i.color() {
            Some(col) => {
                ui.p.fill(r, radius, col);
                return ui.p.stroke(r, radius, 1.0, c.line);
            }
            None => g::TEXT,
        },
        StashKind::Code { .. } => g::KEY,
        StashKind::Files(f) => {
            let s = (r.h * 0.74).min(34.0);
            return ui.picture(&IconRef::File(f.first().cloned().unwrap_or_default()), r.center(s, s));
        }
        StashKind::Image(_) => g::PICTURE,
    };
    ui.p.fill(r, radius, c.track);
    ui.p.icon(sign, r, (r.h * 0.4).min(22.0), c.dim);
}

fn text_copy_color(stage: TextStage, c: Palette) -> Color {
    match stage {
        TextStage::Busy | TextStage::Done => c.accent,
        TextStage::NoLanguage | TextStage::Failed => c.bad,
        TextStage::Empty | TextStage::Changed => c.text,
    }
}

fn text_copy_button(ui: &mut Ui, r: Rect, id: u64) {
    let c = ui.c;
    match ui.st.text_copy_stage(id) {
        Some(TextStage::Busy) => {
            ui.p.fill(r, r.h / 2.0, c.accent.alpha(0.16));
            ui.p.icon(g::MORE, r, 15.0, c.accent);
            ui.icon_spot(r, tr("Reading text…"), r.h / 2.0, Act::None).glow = None;
        }
        Some(TextStage::Done) => {
            ui.p.fill(r, r.h / 2.0, c.accent.alpha(0.16));
            ui.p.icon(g::CHECK, r, 15.0, c.accent);
            ui.icon_spot(r, tr("Copied"), r.h / 2.0, Act::StashCopyText(id));
        }
        Some(TextStage::NoLanguage | TextStage::Failed) => {
            ui.p.icon(g::TEXT, r, 15.0, c.bad);
            ui.icon_spot(r, tr("Copy text"), r.h / 2.0, Act::StashCopyText(id));
        }
        _ => {
            ui.icon_button(r, g::TEXT, tr("Copy text"), Act::StashCopyText(id));
        }
    }
}

fn qr_button(ui: &mut Ui, r: Rect, id: u64, active: bool, ready: bool) {
    let c = ui.c;
    if active {
        ui.p.fill(r, r.h / 2.0, c.accent.alpha(0.16));
        ui.p.icon(g::LINK, r, 15.0, c.accent);
        ui.icon_spot(r, tr("Link"), r.h / 2.0, Act::StashQr(id));
    } else if ready {
        ui.icon_button(r, g::QR, tr("QR code"), Act::StashQr(id));
    } else {
        ui.p.icon(g::QR, r, 15.0, c.faint);
        let s = ui.icon_spot(r, tr("QR code"), r.h / 2.0, Act::None);
        s.glow = None;
        s.tip = Some(tr("Link is too long").into());
    }
}

/// A closer look at what is selected, and all that can be done with it.
fn closer(ui: &mut Ui, i: &StashItem, a: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.card(a);
    let mut a = a.inset(12.0, 12.0);
    let preview_h = (a.h - 72.0).max(0.0);
    let qr_data = i.link().map(|_| {
        let qr = st.qr_for(i);
        let lay = qr.as_ref().and_then(|q| qr_layout(q.size, (a.w - 12.0).max(0.0), (preview_h - QR_CAPTION_H - 4.0).max(0.0), ui.p.scale));
        (qr, lay)
    });
    let qr_ready = qr_data.as_ref().is_some_and(|(q, l)| q.is_some() && l.is_some());
    let showing_qr = qr_ready && st.qr_shown_for(i.id);
    let mut row = a.cut_bottom(36.0);
    enum CloserBtn {
        Icon(char, &'static str, Act),
        CopyText,
        Qr { active: bool, ready: bool },
    }
    let mut more = vec![CloserBtn::Icon(g::COPY, tr("Only copy"), Act::StashCopy(i.id))];
    match &i.kind {
        StashKind::Image(p) => more.extend([
            CloserBtn::CopyText,
            CloserBtn::Icon(g::EDIT, tr("Draw on it"), Act::Edit(p.clone())),
            CloserBtn::Icon(g::FOLDER, tr("Show in folder"), Act::Reveal(p.clone())),
        ]),
        StashKind::Files(f) => more.extend(f.first().map(|f| CloserBtn::Icon(g::FOLDER, tr("Show in folder"), Act::Reveal(f.clone())))),
        StashKind::Text(_) => {
            if let Some(l) = i.link() {
                more.push(CloserBtn::Qr { active: showing_qr, ready: qr_ready });
                more.push(CloserBtn::Icon(g::GLOBE, tr("Open link"), Act::Url(l.into())));
            }
        }
        StashKind::Code { .. } => {}
    }
    more.push(if i.pinned { CloserBtn::Icon(g::UNPIN, tr("Unpin"), Act::StashPin(i.id)) } else { CloserBtn::Icon(g::PIN, tr("Keep"), Act::StashPin(i.id)) });
    more.push(CloserBtn::Icon(g::DELETE, tr("Delete"), Act::StashDelete(i.id)));
    let (step, size) = if more.len() >= 6 || more.len() == 5 && a.w < 270.0 { (32.0, 31.0) } else { (36.0, 34.0) };
    for btn in more.into_iter().rev() {
        let r = row.cut_right(step).center(size, size);
        match btn {
            CloserBtn::Icon(glyph, label, act) => {
                ui.icon_button(r, glyph, label, act).tip = Some(label.into());
            }
            CloserBtn::CopyText => text_copy_button(ui, r, i.id),
            CloserBtn::Qr { active, ready } => qr_button(ui, r, i.id, active, ready),
        }
    }
    row.cut_right(6.0);
    ui.button(row, None, tr("Paste"), Kind::Primary, Act::Paste(i.id));
    a.cut_bottom(10.0);

    if let Some(stage) = st.text_copy_stage(i.id) {
        ui.center(stage.label(), a.cut_bottom(18.0), 12.0, 600, text_copy_color(stage, c));
    } else {
        let mut facts = vec![ago(st, i.at), about(i)];
        if let Some(p) = i.picture.filter(|p| p.bytes > 0) {
            facts.push(bytes(p.bytes));
        }
        facts.retain(|f| !f.is_empty());
        ui.center(&facts.join(" · "), a.cut_bottom(18.0), 11.5, 400, c.dim);
    }
    if !matches!(i.kind, StashKind::Text(_)) {
        ui.center(&title(i), a.cut_bottom(22.0), 14.0, 600, c.text);
    }
    a.cut_bottom(8.0);

    if let Some(p) = i.face() {
        // The small one stands in until the large one is there.
        let large = st.icon(&format!("{BIG}{p}"));
        match large.or_else(|| st.icon(&format!("preview:{p}"))) {
            Some(b) => framed(ui, &b, a),
            None => ui.p.icon(g::PICTURE, a, 34.0, c.faint),
        }
        return;
    }
    match &i.kind {
        StashKind::Text(t) => match i.color() {
            Some(col) => {
                ui.p.fill(a, 12.0, col);
                let ink = if col.luminance() > 0.4 { smooth_core::color::Color::BLACK } else { smooth_core::color::Color::WHITE };
                ui.center(t.trim(), a, 22.0, 600, ink);
            }
            None if showing_qr => {
                if let Some((Some(qr), Some(lay))) = qr_data {
                    let scale = ui.p.scale;
                    let plaque_dip = lay.plaque_px as f32 / scale;
                    let total_h = plaque_dip + QR_CAPTION_H;
                    let (px, py) = ui.p.snap_point(a.cx() - plaque_dip * 0.5, a.cy() - total_h * 0.5);
                    let plaque = rect(px, py, plaque_dip, plaque_dip);
                    ui.p.fill(plaque, lay.radius, Color::WHITE);
                    ui.p.stroke(plaque, lay.radius, 1.0, c.line);
                    let rects = qr_rects(&qr, lay);
                    ui.p.fill_pixels((plaque.x, plaque.y), &rects, Color::BLACK);
                    let site = title(i);
                    let domain = site.split(['/', '?', '#']).next().unwrap_or(&site);
                    let cap_y = plaque.bottom() + 10.0;
                    ui.center(domain, rect(a.x, cap_y, a.w, 20.0), 14.5, 600, c.text);
                    ui.center(tr("Point your phone camera"), rect(a.x, cap_y + 22.0, a.w, 18.0), 12.0, 400, c.dim);
                }
            }
            None if i.link().is_some() => {
                let (t, w) = (t.trim(), a.w - 24.0);
                let h = ui.p.height(t, 12.5, 400, w).min(120.0);
                let mut a = a.center(w, 72.0 + 16.0 + 24.0 + 4.0 + h);
                tile(ui, i, a.cut_top(72.0).center(72.0, 72.0), 20.0);
                a.cut_top(16.0);
                let site = title(i);
                ui.center(site.split(['/', '?', '#']).next().unwrap_or(&site), a.cut_top(24.0), 17.0, 600, c.text);
                a.cut_top(4.0);
                ui.p.clip(a);
                ui.p.text(t, a, TextStyle { size: 12.5, weight: 400, align: Align::Center, color: c.accent, wrap: true });
                ui.p.unclip();
            }
            // A few words get the whole place.
            None if t.trim().chars().count() <= 90 && t.trim().lines().count() <= 3 => {
                let (t, w) = (t.trim(), a.w - 24.0);
                let h = ui.p.height(t, 19.0, 400, w).min(a.h);
                ui.p.text(t, a.center(w, h + 2.0), TextStyle { size: 19.0, weight: 400, align: Align::Center, color: c.text, wrap: true });
            }
            None => {
                let a = a.inset(3.0, 2.0);
                let t: String = t.trim_matches(['\r', '\n']).replace('\t', "    ").chars().take(1600).collect();
                ui.p.clip(a);
                ui.p.text(&t, a, TextStyle { size: 13.0, weight: 400, align: Align::Left, color: c.text, wrap: true });
                ui.p.unclip();
            }
        },
        StashKind::Files(f) if f.len() > 1 => {
            for f in f {
                if a.h < 30.0 {
                    break;
                }
                let mut r = a.cut_top(30.0);
                ui.picture(&IconRef::File(f.clone()), r.cut_left(24.0).center(22.0, 22.0));
                r.cut_left(9.0);
                ui.text(base(f), r, 12.5, 400, c.text);
            }
        }
        _ => tile(ui, i, a.center(96.0, 96.0), 22.0),
    }
}
/// A picture as large as fits, but a small one is not blown up much.
fn framed(ui: &Ui, b: &smooth_compose::Bitmap, a: Rect) {
    let (w, h) = (b.w as f32, b.h as f32);
    let k = (a.w / w).min(a.h / h).min(2.0);
    let r = a.center((w * k).round(), (h * k).round());
    let q = 12.0f32.min(r.w.min(r.h) / 4.0);
    ui.p.image(b, r, q, 1.0);
    ui.p.stroke(r, q, 1.0, ui.c.line);
}

const SHOT_W: f32 = 380.0;
const SHOT_PAD: f32 = 10.0;
const SHOT_FOOT: f32 = 40.0;

fn shot_item(st: &State) -> Option<&StashItem> {
    st.stash.get(st.shot?.id)
}
pub fn shot_size(st: &State) -> (f32, f32) {
    let shape = shot_item(st).and_then(|i| i.picture).map_or(0.6, |p| p.h as f32 / p.w.max(1) as f32);
    (SHOT_W, SHOT_PAD + ((SHOT_W - 2.0 * SHOT_PAD) * shape).clamp(96.0, 250.0).round() + 8.0 + SHOT_FOOT + SHOT_PAD)
}
/// The screenshot preview, ready to drag away, draw on, keep or delete.
pub fn shot(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let Some(i) = shot_item(st) else { return };
    let Some(p) = i.face() else { return };
    let mut a = ui.p.area().inset(SHOT_PAD, SHOT_PAD);
    let mut foot = a.cut_bottom(SHOT_FOOT);
    a.cut_bottom(8.0);
    ui.p.fill(a, 18.0, c.well);
    if let Some(b) = st.icon(&format!("{BIG}{p}")) {
        let (w, h) = (b.w as f32, b.h as f32);
        let k = (a.w / w).min(a.h / h).min(2.0);
        let r = a.center(w * k, h * k);
        ui.p.image(&b, r, if r.h > a.h - 2.0 && r.w > a.w - 2.0 { 18.0 } else { 6.0 }, 1.0);
    }
    let s = ui.spot(a, &format!("{}: {}", tr("Screenshot"), tr("Draw on it")), 18.0, Act::Edit(p.into()));
    s.alt = Act::Open(What::Menu(Menu::Stash(i.id)));
    s.take = Some(i.id);
    // Light over it would only dull the picture.
    s.glow = None;
    let keep = if i.pinned { (g::UNPIN, tr("Unpin")) } else { (g::PIN, tr("Keep")) };
    for (glyph, label, act) in [
        (g::DELETE, tr("Delete"), Act::StashDelete(i.id)),
        (keep.0, keep.1, Act::StashPin(i.id)),
        (g::FOLDER, tr("Show in folder"), Act::Reveal(p.into())),
        (g::EDIT, tr("Draw on it"), Act::Edit(p.into())),
    ] {
        ui.icon_button(foot.cut_right(34.0).center(32.0, 32.0), glyph, label, act);
    }
    text_copy_button(ui, foot.cut_right(34.0).center(32.0, 32.0), i.id);
    foot.cut_left(6.0);
    foot.cut_right(6.0);
    if let Some(stage) = st.text_copy_stage(i.id) {
        let msg = stage.label();
        let col = text_copy_color(stage, c);
        if ui.p.measure(msg, 12.5, 600) <= foot.w {
            ui.text(msg, rect(foot.x, foot.y + 3.0, foot.w, 19.0), 12.5, 600, col);
            ui.text(&about(i), rect(foot.x, foot.y + 21.0, foot.w, 16.0), 11.5, 400, c.dim);
        } else {
            let h = ui.p.height(msg, 11.5, 600, foot.w).min(foot.h);
            ui.p.clip(foot);
            ui.p.text(msg, rect(foot.x, foot.cy() - h / 2.0, foot.w, h + 1.0), TextStyle { size: 11.5, weight: 600, align: Align::Left, color: col, wrap: true });
            ui.p.unclip();
        }
    } else {
        ui.text(tr("Drag it anywhere"), rect(foot.x, foot.y + 3.0, foot.w, 19.0), 13.0, 600, c.text);
        ui.text(&about(i), rect(foot.x, foot.y + 21.0, foot.w, 16.0), 11.5, 400, c.dim);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_gfx() -> (windows::System::DispatcherQueueController, std::rc::Rc<smooth_compose::Gfx>) {
        use windows::Win32::System::WinRT::*;
        unsafe {
            let _ = RoInitialize(RO_INIT_SINGLETHREADED);
            let q = CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })
            .unwrap();
            (q, smooth_compose::Gfx::new().unwrap())
        }
    }

    #[test]
    fn shot_card_buttons_and_caption_never_overlap_in_russian_or_english() {
        use smooth_core::stash::Picture;
        let (_q, gfx) = test_gfx();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0, zoom: 1.0 };
        let mut st = State::new(Default::default(), look);
        st.stash.push(StashKind::Image(r"C:\stash\shot.png".into()), 100, Some(Picture { w: 1920, h: 1080, bytes: 12345, shot: true }));
        let id = st.stash.items[0].id;
        st.shot = Some(Shot { id, until: std::time::Instant::now() + std::time::Duration::from_secs(60), away: false });
        let (w, h) = shot_size(&st);
        let drag_ru = smooth_core::i18n::ru("Drag it anywhere").expect("ru translation");
        for stage in [None, Some(TextStage::Busy), Some(TextStage::Done), Some(TextStage::Empty), Some(TextStage::Changed), Some(TextStage::NoLanguage), Some(TextStage::Failed)] {
            st.text_copy = stage.map(|s| crate::jobs::ocr::TextCopy::preview(id, s));
            let mut out = Out::default();
            let mut drag_en_w = 0.0f32;
            let mut drag_ru_w = 0.0f32;
            let _ = gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
                drag_en_w = p.measure("Drag it anywhere", 13.0, 600);
                drag_ru_w = p.measure(drag_ru, 13.0, 600);
                let mut ui = Ui::new(p, &st, ctx);
                shot(&mut ui);
                out = ui.out;
            }).unwrap();
            let btns: Vec<&Spot> = out.spots.iter().filter(|s| s.r.y > h - SHOT_PAD - SHOT_FOOT - 1.0).collect();
            assert_eq!(btns.len(), 5, "stage={stage:?}");
            for a in 0..btns.len() {
                for b in a + 1..btns.len() {
                    let (ra, rb) = (btns[a].r, btns[b].r);
                    assert!(ra.right() <= rb.x + 0.1 || rb.right() <= ra.x + 0.1, "overlap: {ra:?} vs {rb:?}");
                }
            }
            let left_btn = btns.iter().map(|s| s.r.x).fold(f32::INFINITY, f32::min);
            let caption_space = left_btn - (SHOT_PAD + 6.0) - 7.0;
            assert!(drag_en_w <= caption_space, "en drag caption {drag_en_w} > {caption_space}");
            assert!(drag_ru_w <= caption_space, "ru drag caption {drag_ru_w} > {caption_space}");
            let copy_btn = btns.last().unwrap();
            assert!(copy_btn.tip.is_some());
            if stage == Some(TextStage::Busy) {
                assert!(matches!(copy_btn.act, Act::None));
            } else {
                assert!(matches!(copy_btn.act, Act::StashCopyText(x) if x == id));
            }
        }
    }

    #[test]
    fn closer_offers_copy_text_for_any_image_and_leaves_room_for_paste() {
        use smooth_core::stash::Picture;
        let (_q, gfx) = test_gfx();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let ctx = Ctx { apps: 10, monitor: 1, w: 800.0, h: 600.0, zoom: 1.0 };
        let (w, h) = size(ctx);
        let paste_ru = smooth_core::i18n::ru("Paste").expect("ru translation");
        for shot_flag in [false, true] {
            let mut st = State::new(Default::default(), look);
            st.stash.push(StashKind::Image(r"C:\stash\pic.png".into()), 100, Some(Picture { w: 400, h: 300, bytes: 1000, shot: shot_flag }));
            let id = st.stash.items[0].id;
            st.clips = vec![id];
            st.selected = 0;
            let mut out = Out::default();
            let mut paste_en_w = 0.0f32;
            let mut paste_ru_w = 0.0f32;
            let _ = gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
                paste_en_w = p.measure("Paste", 13.0, 600) + 16.0;
                paste_ru_w = p.measure(paste_ru, 13.0, 600) + 16.0;
                let mut ui = Ui::new(p, &st, ctx);
                draw(&mut ui);
                out = ui.out;
            }).unwrap();
            let copy_text = out.spots.iter().find(|s| matches!(s.act, Act::StashCopyText(x) if x == id)).expect("Copy text spot");
            assert!(copy_text.tip.is_some());
            let paste = out.spots.iter().find(|s| matches!(s.act, Act::Paste(x) if x == id)).expect("Paste spot");
            assert!(paste.r.w >= paste_en_w, "en paste width {} < {paste_en_w}", paste.r.w);
            assert!(paste.r.w >= paste_ru_w, "ru paste width {} < {paste_ru_w}", paste.r.w);
        }
        // Plain text items do not offer Copy text.
        let mut st = State::new(Default::default(), look);
        st.stash.push(StashKind::Text("hello".into()), 100, None);
        st.clips = vec![st.stash.items[0].id];
        st.selected = 0;
        let mut out = Out::default();
        let _ = gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
            let mut ui = Ui::new(p, &st, ctx);
            draw(&mut ui);
            out = ui.out;
        }).unwrap();
        assert!(!out.spots.iter().any(|s| matches!(s.act, Act::StashCopyText(_))));
    }

    #[test]
    fn emoji_tab_works_even_when_clipboard_history_is_off() {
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
        st.cfg.feeds.clipboard = false;
        st.sort = Sort::Emoji;
        st.recent_emojis.record("🔥");
        st.recent_emojis.record("→");
        st.emoji_sections = smooth_core::emoji::sections("", &st.recent_emojis);
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0, zoom: 1.0 };
        let (w, h) = size(ctx);
        let gfx = smooth_compose::Gfx::new().unwrap();
        let mut out = Out::default();
        let mut body_out = Out::default();
        let _ = gfx.offscreen(w as u32, h as u32, 1.0, |p| {
            let mut ui = Ui::new(p, &st, ctx);
            draw(&mut ui);
            out = ui.out;
            if let Some((r, bh)) = out.body {
                p.inner(rect(r.x, r.y, r.w, bh), |p| {
                    let mut ui = Ui::new(p, &st, ctx);
                    body(&mut ui);
                    body_out = ui.out;
                });
            }
        }).unwrap();
        assert!(out.body.is_some(), "emoji grid should open even with clipboard history disabled");
        assert!(body_out.spots.iter().any(|s| matches!(s.act, Act::PasteEmoji(0))));
        assert!(body_out.ring.is_some());
    }

    #[test]
    fn qr_layout_uses_integer_cells_four_cell_quiet_zone_and_rejects_cramped_codes() {
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let lay = qr_layout(25, 260.0, 240.0, scale).expect("ordinary QR fits");
            assert!(lay.cell_px >= QR_MIN_CELL);
            assert_eq!(lay.inset_px, lay.pad_px + QR_QUIET * lay.cell_px);
            assert_eq!(lay.plaque_px, (25 + 2 * QR_QUIET) * lay.cell_px + 2 * lay.pad_px);
            assert!(lay.plaque_px as f32 <= (240.0 * scale).floor());
            // Rounding never cuts into the 4-cell quiet zone square.
            let r_px = lay.radius * scale;
            let corner_cut = r_px * (1.0 - std::f32::consts::FRAC_1_SQRT_2);
            assert!(lay.pad_px as f32 > corner_cut, "scale={scale} pad={} cut={corner_cut}", lay.pad_px);
            assert!(r_px <= lay.inset_px as f32);
        }
        // Dense code that cannot reach 3 screen pixels per cell is rejected.
        assert_eq!(qr_layout(113, 240.0, 240.0, 1.0), None);
        assert_eq!(qr_layout(21, 80.0, 80.0, 1.0), None);
    }

    #[test]
    fn qr_renders_crisp_integer_cells_with_untouched_four_cell_border_in_both_themes() {
        use smooth_core::config::Design;
        let (_q, gfx) = test_gfx();
        let url = "https://www.rust-lang.org/learn";
        let qr = smooth_core::qr::Qr::new(url).unwrap();
        let white = [255u8, 255, 255, 255];
        let black = [0u8, 0, 0, 255];

        for (dark, design, scale, vw, vh) in [
            (true, Design::Standard, 1.0f32, 1920.0f32, 1080.0f32),
            (false, Design::Silver, 1.0, 1920.0, 1080.0),
            (true, Design::Obsidian, 1.5, 1920.0, 1080.0),
            (false, Design::Liquid, 1.25, 800.0, 600.0),
        ] {
            let look = smooth_platform::util::SystemLook { dark, transparency: true, animations: true, h24: true, russian: false, accent: None };
            let mut cfg = smooth_core::config::Config::default();
            cfg.look.design = design;
            let mut st = State::new(cfg, look);
            st.pal = st.palette_of(&st.cfg.look);
            st.stash.push(StashKind::Text(url.into()), 100, None);
            let id = st.stash.items[0].id;
            st.clips = vec![id];
            st.selected = 0;
            st.qr_item = Some(id);
            let ctx = Ctx { apps: 10, monitor: 1, w: vw, h: vh, zoom: 1.0 };
            let (w, h) = size(ctx);
            let pw = (w * scale).ceil() as u32;
            let ph = (h * scale).ceil() as u32;

            // Compute exact plaque position the same way closer() does.
            let mut a = rect(0.0, 0.0, w, h).inset(PAD, PAD);
            a.cut_top(TOP + 12.0);
            a.cut_bottom(20.0 + 12.0);
            let side = a.cut_right(a.w * 0.42).inset(12.0, 12.0);
            let preview = rect(side.x, side.y, side.w, side.h - 72.0);
            let lay = qr_layout(qr.size, preview.w - 12.0, preview.h - QR_CAPTION_H - 4.0, scale).unwrap();
            let plaque_dip = lay.plaque_px as f32 / scale;
            let px0 = ((preview.cx() - plaque_dip * 0.5) * scale).round() as u32;
            let py0 = ((preview.cy() - (plaque_dip + QR_CAPTION_H) * 0.5) * scale).round() as u32;

            let bgra = gfx.offscreen(pw, ph, scale, |p| {
                let mut ui = Ui::new(p, &st, ctx);
                draw(&mut ui);
            }).unwrap();
            let pixel = |x: u32, y: u32| -> [u8; 4] {
                let i = ((y * pw + x) * 4) as usize;
                [bgra[i], bgra[i + 1], bgra[i + 2], bgra[i + 3]]
            };

            // Every cell in the QR matrix is an exact cell_px × cell_px square of pure black or pure white.
            let c = lay.cell_px;
            for my in 0..qr.size {
                for mx in 0..qr.size {
                    let want = if qr.dark(mx, my) { black } else { white };
                    let bx = px0 + lay.inset_px + mx as u32 * c;
                    let by = py0 + lay.inset_px + my as u32 * c;
                    for dy in 0..c {
                        for dx in 0..c {
                            assert_eq!(
                                pixel(bx + dx, by + dy), want,
                                "dark={dark} {design:?} scale={scale} cell=({mx},{my}) sub=({dx},{dy})"
                            );
                        }
                    }
                }
            }

            // Every pixel of the 4-cell quiet zone around the QR matrix (including its 4 corners) is pure white.
            let q0 = lay.pad_px;
            let q1 = lay.plaque_px - lay.pad_px;
            let m0 = lay.inset_px;
            let m1 = lay.inset_px + qr.size as u32 * c;
            for y in q0..q1 {
                for x in q0..q1 {
                    if x >= m0 && x < m1 && y >= m0 && y < m1 {
                        continue;
                    }
                    assert_eq!(
                        pixel(px0 + x, py0 + y), white,
                        "quiet zone cut at ({x},{y}) for dark={dark} {design:?} scale={scale}"
                    );
                }
            }
        }
    }

    #[test]
    fn closer_qr_button_toggles_caches_once_and_disables_too_long_links() {
        let (_q, gfx) = test_gfx();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let ctx = Ctx { apps: 10, monitor: 1, w: 800.0, h: 600.0, zoom: 1.0 };
        let (w, h) = size(ctx);
        let paste_ru = smooth_core::i18n::ru("Paste").expect("ru translation");

        // Normal link: QR button toggles to Link and QR is cached once per item.
        let mut st = State::new(Default::default(), look);
        st.stash.push(StashKind::Text("https://github.com/natabon652-ui/smooth-plus".into()), 100, None);
        let id = st.stash.items[0].id;
        st.clips = vec![id];
        st.selected = 0;
        let first_qr = st.qr_for(&st.stash.items[0]).expect("qr");
        let second_qr = st.qr_for(&st.stash.items[0]).expect("cached qr");
        assert!(std::rc::Rc::ptr_eq(&first_qr, &second_qr), "QR code must be cached per item");

        let mut out = Out::default();
        let mut paste_ru_w = 0.0f32;
        let _ = gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
            paste_ru_w = p.measure(paste_ru, 13.0, 600) + 16.0;
            let mut ui = Ui::new(p, &st, ctx);
            draw(&mut ui);
            out = ui.out;
        }).unwrap();
        let qr_spot = out.spots.iter().find(|s| matches!(s.act, Act::StashQr(x) if x == id)).expect("QR button");
        assert_eq!(qr_spot.label, tr("QR code"));
        assert_eq!(qr_spot.tip.as_deref(), Some(tr("QR code")));
        let paste = out.spots.iter().find(|s| matches!(s.act, Act::Paste(x) if x == id)).expect("Paste spot");
        assert!(paste.r.w >= paste_ru_w, "ru paste width {} < {paste_ru_w}", paste.r.w);

        st.qr_item = Some(id);
        let mut out_qr = Out::default();
        let _ = gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
            let mut ui = Ui::new(p, &st, ctx);
            draw(&mut ui);
            out_qr = ui.out;
        }).unwrap();
        let link_spot = out_qr.spots.iter().find(|s| matches!(s.act, Act::StashQr(x) if x == id)).expect("Link toggle button");
        assert_eq!(link_spot.label, tr("Link"));
        assert_eq!(link_spot.tip.as_deref(), Some(tr("Link")));

        // Too-long link (Qr::new == None) and cramped link (cells < 3 px on 800x600 @ 100%): pale disabled button.
        for link in [
            format!("https://example.com/{}", "a".repeat(1300)),
            format!("https://example.com/{}", "b".repeat(1000)),
        ] {
            let mut st = State::new(Default::default(), look);
            st.stash.push(StashKind::Text(link), 100, None);
            let id = st.stash.items[0].id;
            st.clips = vec![id];
            st.selected = 0;
            let mut out = Out::default();
            let _ = gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
                let mut ui = Ui::new(p, &st, ctx);
                draw(&mut ui);
                out = ui.out;
            }).unwrap();
            assert!(!out.spots.iter().any(|s| matches!(s.act, Act::StashQr(_))));
            let disabled = out.spots.iter().find(|s| s.label == tr("QR code")).expect("pale QR button");
            assert!(matches!(disabled.act, Act::None));
            assert!(disabled.glow.is_none());
            assert_eq!(disabled.tip.as_deref(), Some(tr("Link is too long")));
        }

        // Plain text items do not offer QR code.
        let mut st = State::new(Default::default(), look);
        st.stash.push(StashKind::Text("just plain words".into()), 100, None);
        st.clips = vec![st.stash.items[0].id];
        st.selected = 0;
        let mut out = Out::default();
        let _ = gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
            let mut ui = Ui::new(p, &st, ctx);
            draw(&mut ui);
            out = ui.out;
        }).unwrap();
        assert!(!out.spots.iter().any(|s| matches!(s.act, Act::StashQr(_)) || s.label == tr("QR code")));

        for key in ["QR code", "Link", "Point your phone camera", "Link is too long"] {
            assert!(smooth_core::i18n::known(key), "missing translation for {key}");
            let ru = smooth_core::i18n::ru(key).unwrap();
            assert!(!ru.to_lowercase().contains("пилюл") && !ru.to_lowercase().contains("копилк"), "forbidden word in {ru}");
        }
    }
}
