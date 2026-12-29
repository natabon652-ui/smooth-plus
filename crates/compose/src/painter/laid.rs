use super::*;

/// A row after word wrapping. 'end' excludes a paragraph break.
#[derive(Clone, Copy, Debug)]
pub struct Line {
    pub start: usize,
    pub end: usize,
    pub top: f32,
    pub height: f32,
    pub baseline: f32,
    pub paragraph: usize,
    /// A checklist line, and whether it is ticked. The box itself is up to whoever draws the text.
    pub item: Option<bool>,
    block: usize,
}

/// One document in character coordinates. Break at hard returns so a small edit
/// doesn't reshape every paragraph, and Direct2D never draws pages off screen.
pub struct Laid {
    blocks: Vec<Block>,
    pub lines: Vec<Line>,
    pub height: f32,
    text: String,
    size: f32,
    width: f32,
    family: HSTRING,
}
struct Block {
    start: usize,
    top: f32,
    run: Rc<Run>,
}
struct Run {
    text: String,
    title: bool,
    layout: IDWriteTextLayout,
    units: Vec<u32>,
    rows: Vec<DWRITE_LINE_METRICS>,
    done: Vec<DWRITE_TEXT_RANGE>,
    boxes: Vec<DWRITE_TEXT_RANGE>,
}

impl Run {
    fn new(sh: &Shared, text: &str, width: f32, size: f32, title: bool) -> Result<Self> {
        let mut wide = Vec::with_capacity(text.len());
        let mut units = Vec::with_capacity(text.len() + 1);
        for c in text.chars() {
            units.push(wide.len() as u32);
            wide.extend_from_slice(c.encode_utf16(&mut [0; 2]));
        }
        units.push(wide.len() as u32);
        let (mut done, mut boxes) = (vec![], vec![]);
        let mut heading = title;
        unsafe {
            let format = sh.format(size, 400, Align::Left, true, false)?;
            let layout = sh.dwrite.CreateTextLayout(&wide, &format, width.max(1.), 1e7)?;
            layout.SetTrimming(&DWRITE_TRIMMING::default(), None)?;
            let mut start = 0;
            for line in text.split('\n') {
                let end = start + line.chars().count();
                let range = DWRITE_TEXT_RANGE { startPosition: units[start], length: units[end] - units[start] };
                if heading && !line.trim().is_empty() {
                    layout.SetFontSize(size * 1.35, range)?;
                    layout.SetFontWeight(DWRITE_FONT_WEIGHT_SEMI_BOLD, range)?;
                    heading = false;
                }
                let ticked = line.starts_with("☑ ");
                if ticked || line.starts_with("☐ ") {
                    // One plain font for both signs: their place is equally wide and never a colour picture.
                    let sign = DWRITE_TEXT_RANGE { startPosition: units[start], length: 1 };
                    layout.SetFontFamilyName(w!("Segoe UI Symbol"), sign)?;
                    layout.SetFontSize(size, sign)?;
                    layout.cast::<IDWriteTextLayout1>()?.SetCharacterSpacing(0., size * 0.3, 0., DWRITE_TEXT_RANGE { startPosition: units[start] + 1, length: 1 })?;
                    boxes.push(sign);
                }
                if ticked {
                    if end > start + 2 {
                        layout.SetStrikethrough(true, DWRITE_TEXT_RANGE { startPosition: units[start + 2], length: range.length - 2 })?;
                    }
                    done.push(range);
                }
                start = end + 1;
            }
            let mut m = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut m)?;
            let mut rows = vec![DWRITE_LINE_METRICS::default();
            m.lineCount as usize];
            let mut count = 0;
            layout.GetLineMetrics(Some(&mut rows), &mut count)?;
            Ok(Self { text: text.into(), title, layout, units, rows, done, boxes })
        }
    }

    fn pos(&self, unit: u32) -> usize {
        self.units.partition_point(|u| *u <= unit).saturating_sub(1)
    }
    fn unit(&self, pos: usize) -> u32 {
        self.units[pos.min(self.units.len() - 1)]
    }
}

impl Laid {
    pub fn matches(&self, sh: &Shared, text: &str, width: f32, size: f32) -> bool {
        self.width == width && self.size == size && self.family == sh.family.borrow().0 && self.text == text
    }
    pub fn new(sh: &Shared, text: &str, width: f32, size: f32, previous: Option<&Self>) -> Result<Self> {
        let family = sh.family.borrow().0.clone();
        let mut cached = HashMap::new();
        if let Some(old) = previous.filter(|l| l.width == width && l.size == size && l.family == family) {
            for b in &old.blocks {
                cached.insert((b.run.text.as_str(), b.run.title), b.run.clone());
            }
        }
        let mut blocks = vec![];
        let mut lines = vec![];
        let (mut top, mut start, mut paragraph, mut title) = (0., 0, 0, true);
        let mut rest = text;
        loop {
            // Keep each native layout small without introducing artificial line breaks.
            let cut = if rest.len() > 2048 {
                rest.as_bytes()[..2048].iter().rposition(|b| *b == b'\n').or_else(|| rest.find('\n'))
            } else {
                None
            };
            let part = &rest[..cut.unwrap_or(rest.len())];
            let run = if let Some(r) = cached.get(&(part, title)) { r.clone() } else {
                let r = Rc::new(Run::new(sh, part, width, size, title)?);
                cached.insert((part, title), r.clone());
                r
            };
            let mut u = 0;
            let mut first = true;
            let mut logical = part.split('\n');
            let y = top;
            for row in &run.rows {
                let item = first.then(|| logical.next()).flatten().and_then(|s| if s.starts_with("☑ ") { Some(true) } else { s.starts_with("☐ ").then_some(false) });
                let a = start + run.pos(u);
                u += row.length;
                lines.push(Line { start: a, end: start + run.pos(u - row.newlineLength as u32), top, height: row.height, baseline: row.baseline, paragraph, item, block: blocks.len() });
                first = row.newlineLength != 0;
                if first {
                    paragraph += 1;
                }
                top += row.height;
            }
            title = title && part.trim().is_empty();
            let next = start + run.units.len();
            blocks.push(Block { start, top: y, run });
            let Some(cut) = cut else { break };
            rest = &rest[cut + 1..];
            start = next;
            paragraph += 1;
        }
        Ok(Self { blocks, lines, height: top, width, size, text: text.into(), family })
    }
    pub fn line(&self, at: usize, trailing: bool) -> usize {
        let i = self.lines.partition_point(|l| l.start <= at).saturating_sub(1);
        if trailing && i > 0 && self.lines[i - 1].end == at { i - 1 } else { i }
    }
    pub fn row_at(&self, y: f32) -> usize {
        self.lines.partition_point(|l| l.top <= y).saturating_sub(1)
    }
    pub fn caret(&self, at: usize, trailing: bool) -> Rect {
        let line = self.lines[self.line(at, trailing)];
        let b = &self.blocks[line.block];
        let tail = trailing && line.end == at && at > line.start;
        let pos = b.run.unit(at - b.start - usize::from(tail));
        let (mut x, mut y, mut m) = (0., 0., DWRITE_HIT_TEST_METRICS::default());
        unsafe {
            let _ = b.run.layout.HitTestTextPosition(pos, tail, &mut x, &mut y, &mut m);
        }
        rect(x, line.top, 1.6, line.height)
    }
    pub fn point(&self, x: f32, y: f32) -> usize {
        let row = self.lines[self.row_at(y)];
        let b = &self.blocks[row.block];
        let (mut tail, mut inside, mut m) = (BOOL(0), BOOL(0), DWRITE_HIT_TEST_METRICS::default());
        unsafe {
            let _ = b.run.layout.HitTestPoint(x, row.top + row.height / 2. - b.top, &mut tail, &mut inside, &mut m);
        }
        let u = m.textPosition + if tail.as_bool() { m.length } else { 0 };
        (b.start + b.run.pos(u)).clamp(row.start, row.end)
    }
    pub fn checkbox(&self, x: f32, y: f32) -> Option<usize> {
        let row = self.lines[self.row_at(y)];
        (row.item.is_some() && y >= row.top && y < row.top + row.height && x >= 0. && x < self.caret(row.start + 1, true).x).then_some(row.paragraph)
    }

    /// Selection rectangles only for rows that intersect the viewport.
    pub fn selection(&self, a: usize, z: usize, top: f32, bottom: f32) -> Vec<Rect> {
        let first = self.lines[self.row_at(top)];
        let last = self.lines[self.row_at(bottom)];
        let mut rects = vec![];
        let mut hits = vec![DWRITE_HIT_TEST_METRICS::default(); 16];
        for (i, b) in self.blocks.iter().enumerate().take(last.block + 1).skip(first.block) {
            // The hard return between two native layouts belongs to neither of them.
            let end = b.start + b.run.units.len() - 1;
            if i + 1 < self.blocks.len() && a <= end && z > end && end <= last.end {
                let mut c = self.caret(end, false);
                c.w = 3.;
                rects.push(c);
            }
            let lo = b.run.unit(a.max(first.start).saturating_sub(b.start));
            let hi = b.run.unit(z.min(last.end + 1).saturating_sub(b.start));
            if hi <= lo {
                continue;
            }
            let mut n = 0;
            unsafe {
                if b.run.layout.HitTestTextRange(lo, hi - lo, 0., b.top, Some(&mut hits), &mut n).is_err() {
                    if n == 0 {
                        continue;
                    }
                    hits.resize(n as usize, Default::default());
                    if b.run.layout.HitTestTextRange(lo, hi - lo, 0., b.top, Some(&mut hits), &mut n).is_err() {
                        continue;
                    }
                }
            }
            rects.extend(hits[..n as usize].iter().map(|m| rect(m.left, m.top, m.width.max(3.), m.height)));
        }
        rects
    }

    pub fn draw(&self, p: &mut Painter, view: Rect, scroll: f32, color: Color, dim: Color) {
        let (Some(ink), Some(muted), Some(none)) = (p.brush(color), p.brush(dim), p.brush(color.alpha(0.))) else { return };
        p.clip(view);
        for b in &self.blocks[self.lines[self.row_at(scroll)].block..=self.lines[self.row_at(scroll + view.h)].block] {
            unsafe {
                for &range in &b.run.done {
                    let _ = b.run.layout.SetDrawingEffect(&muted, range);
                }
                for &range in &b.run.boxes {
                    let _ = b.run.layout.SetDrawingEffect(&none, range);
                }
                p.dc.DrawTextLayout(v2(view.x, view.y + b.top - scroll), &b.run.layout, &ink, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
            }
        }
        p.unclip();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn characters_not_code_units() -> Result<()> {
        let sh = Gfx::fonts()?;
        let text = "Привет 👩‍👩‍👧 ё̈ конец";
        let l = Laid::new(&sh, text, 600., 16., None)?;
        let r = &l.blocks[0].run;
        for i in 0..=text.chars().count() {
            assert_eq!(r.unit(i) as usize, text.chars().take(i).map(char::len_utf16).sum::<usize>());
            assert_eq!(r.pos(r.unit(i)), i);
        }
        for i in [0, 1, 7, 12, 13, 15, 16, text.chars().count()] {
            let c = l.caret(i, false);
            assert_eq!(l.point(c.x + 0.1, c.cy()), i);
        }
        assert!(!l.selection(7, 15, 0., 100.).is_empty());
        Ok(())
    }

    #[test]
    fn empty_wraps_lists_and_last_return() -> Result<()> {
        let sh = Gfx::fonts()?;
        let empty = Laid::new(&sh, "", 100., 16., None)?;
        assert!(empty.caret(0, false).h > 0.);
        let text = "Title\n☑ item\n☐ a long line that wraps\n";
        let l = Laid::new(&sh, text, 100., 16., None)?;
        assert!(l.lines[0].height > l.lines[1].height);
        assert_eq!(l.checkbox(3., l.lines[1].top + 1.), Some(1));
        assert_eq!(l.lines.last().unwrap().start, text.chars().count());
        assert!(l.lines.len() > 4);
        let end = l.lines[2].end;
        assert_eq!((l.line(end, true), l.line(end, false)), (2, 3));
        assert!(l.caret(end, true).x > l.caret(end, false).x);
        Ok(())
    }
}

#[test]
fn long_layout_reuses_unchanged_runs_and_limits_selection_to_visible_rows() -> Result<()> {
    let sh = Gfx::fonts()?;
    let start = std::time::Instant::now();
    for mut text in ["я".repeat(100_000), "☑ ab\n".repeat(20_000), "\n".repeat(100_000)] {
        let l = Laid::new(&sh, &text, 450., 16., None)?;
        assert_eq!(l.lines.last().unwrap().end, 100_000);
        let y = l.height / 2.;
        let rects = l.selection(0, 100_000, y, y + 200.);
        assert!(!rects.is_empty() && rects.len() < 100);
        for b in l.blocks.iter().skip(1).take(4) {
            assert_eq!(l.point(0., b.top + 1.), b.start);
        }
        if l.blocks.len() > 1 {
            let end = l.blocks[1].start - 1;
            let row = l.caret(end, false);
            assert!(!l.selection(end, end + 1, row.y, row.bottom()).is_empty());
            text.push('x');
            let next = Laid::new(&sh, &text, 450., 16., Some(&l))?;
            assert!(Rc::ptr_eq(&l.blocks[0].run, &next.blocks[0].run));
        }
    }
    assert!(start.elapsed().as_secs() < 15);
    Ok(())
}
