//! A QR code for a link, made here, without the internet. Bytes only, as every camera reads them.

/// The code: `size` × `size` squares, true where it is dark. Without the empty border.
#[derive(Clone, Debug, PartialEq)]
pub struct Qr {
    pub size: usize,
    dark: Vec<bool>,
}

#[derive(Clone, Copy)]
enum Level {
    Low,
    Medium,
}
/// Correction bytes in each block and the number of blocks, for versions 1–40.
const LOW: [(u8, u8); 40] = [
    (7, 1), (10, 1), (15, 1), (20, 1), (26, 1), (18, 2), (20, 2), (24, 2), (30, 2), (18, 4),
    (20, 4), (24, 4), (26, 4), (30, 4), (22, 6), (24, 6), (28, 6), (30, 6), (28, 7), (28, 8),
    (28, 8), (28, 9), (30, 9), (30, 10), (26, 12), (28, 12), (30, 12), (30, 13), (30, 14), (30, 15),
    (30, 16), (30, 17), (30, 18), (30, 19), (30, 19), (30, 20), (30, 21), (30, 22), (30, 24), (30, 25),
];
const MEDIUM: [(u8, u8); 40] = [
    (10, 1), (16, 1), (26, 1), (18, 2), (24, 2), (16, 4), (18, 4), (22, 4), (22, 5), (26, 5),
    (30, 5), (22, 8), (22, 9), (24, 9), (24, 10), (28, 10), (28, 11), (26, 13), (26, 14), (26, 16),
    (26, 17), (28, 17), (28, 18), (28, 20), (28, 21), (28, 23), (28, 25), (28, 26), (28, 28), (28, 29),
    (28, 31), (28, 33), (28, 35), (28, 37), (28, 38), (28, 40), (28, 43), (28, 45), (28, 47), (28, 49),
];
/// More than this is hard for a camera to read from a screen.
const LARGEST: usize = 25;

impl Qr {
    /// None when the text is empty or too long.
    pub fn new(text: &str) -> Option<Qr> {
        let data = text.as_bytes();
        if data.is_empty() {
            return None;
        }
        let version = |level| (1..=LARGEST).find(|v| bits_needed(*v, data.len()) <= room(*v, level) * 8);
        let low = version(Level::Low)?;
        // Better corrected when that costs no larger code.
        let level = if version(Level::Medium) == Some(low) { Level::Medium } else { Level::Low };
        Some(Self::draw(low, level, &with_correction(low, level, &packed(low, level, data))))
    }
    pub fn dark(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.size + x]
    }

    fn draw(version: usize, level: Level, bytes: &[u8]) -> Qr {
        let size = version * 4 + 17;
        let mut c = Canvas { size, dark: vec![false; size * size], fixed: vec![false; size * size] };
        c.frame(version);
        c.fill(bytes);
        let mut best: Option<(u32, Canvas)> = None;
        for mask in 0..8 {
            let mut t = c.clone();
            t.mask(mask);
            t.format(level, mask);
            let bad = t.penalty();
            if best.as_ref().is_none_or(|b| bad < b.0) {
                best = Some((bad, t));
            }
        }
        Qr { size, dark: best.map(|b| b.1.dark).unwrap_or_default() }
    }
}

fn bits_needed(version: usize, len: usize) -> usize {
    4 + if version < 10 { 8 } else { 16 } + len * 8
}
fn table(level: Level) -> &'static [(u8, u8); 40] {
    match level {
        Level::Low => &LOW,
        Level::Medium => &MEDIUM,
    }
}
/// Squares left for data, in bits.
fn raw_bits(v: usize) -> usize {
    let mut n = (16 * v + 128) * v + 64;
    if v >= 2 {
        let a = v / 7 + 2;
        n -= (25 * a - 10) * a - 55;
        if v >= 7 {
            n -= 36;
        }
    }
    n
}
/// Bytes of text it can hold, with the header.
fn room(v: usize, level: Level) -> usize {
    let (ecc, blocks) = table(level)[v - 1];
    raw_bits(v) / 8 - ecc as usize * blocks as usize
}
fn packed(v: usize, level: Level, data: &[u8]) -> Vec<u8> {
    let mut bits: Vec<bool> = vec![];
    let mut push = |value: usize, n: usize| bits.extend((0..n).rev().map(|i| value >> i & 1 == 1));
    push(0b0100, 4);
    push(data.len(), if v < 10 { 8 } else { 16 });
    data.iter().for_each(|b| push(*b as usize, 8));
    let room = room(v, level);
    bits.resize((bits.len() + 4).min(room * 8), false);
    bits.resize(bits.len().next_multiple_of(8), false);
    let mut out: Vec<u8> = bits.chunks(8).map(|c| c.iter().fold(0, |a, b| a << 1 | *b as u8)).collect();
    let pad = [0xEC, 0x11];
    (0..room - out.len()).for_each(|i| out.push(pad[i % 2]));
    out
}

fn times(a: u8, b: u8) -> u8 {
    let mut z = 0u8;
    for i in (0..8).rev() {
        z = z << 1 ^ (z >> 7) * 0x1D;
        z ^= (b >> i & 1) * a;
    }
    z
}
fn divisor(n: usize) -> Vec<u8> {
    let mut v = vec![0; n];
    v[n - 1] = 1;
    let mut root = 1;
    for _ in 0..n {
        for j in 0..n {
            v[j] = times(v[j], root);
            if j + 1 < n {
                v[j] ^= v[j + 1];
            }
        }
        root = times(root, 2);
    }
    v
}
fn remainder(data: &[u8], div: &[u8]) -> Vec<u8> {
    let mut r = vec![0; div.len()];
    for b in data {
        let f = b ^ r[0];
        r.rotate_left(1);
        *r.last_mut().expect("a divisor is never empty") = 0;
        r.iter_mut().zip(div).for_each(|(x, d)| *x ^= times(*d, f));
    }
    r
}
/// Cut into blocks, each with its correction, and dealt out like cards.
fn with_correction(v: usize, level: Level, data: &[u8]) -> Vec<u8> {
    let (ecc, blocks) = table(level)[v - 1];
    let (ecc, blocks) = (ecc as usize, blocks as usize);
    let raw = raw_bits(v) / 8;
    let (short, shorts) = (raw / blocks - ecc, blocks - raw % blocks);
    let div = divisor(ecc);
    let mut at = 0;
    let parts: Vec<(&[u8], Vec<u8>)> = (0..blocks)
        .map(|i| {
            let n = short + usize::from(i >= shorts);
            let d = &data[at..at + n];
            at += n;
            (d, remainder(d, &div))
        })
        .collect();
    let mut out = Vec::with_capacity(raw);
    for i in 0..=short {
        out.extend(parts.iter().filter_map(|p| p.0.get(i)));
    }
    for i in 0..ecc {
        out.extend(parts.iter().map(|p| p.1[i]));
    }
    out
}

#[derive(Clone)]
struct Canvas {
    size: usize,
    dark: Vec<bool>,
    /// Not for data.
    fixed: Vec<bool>,
}
impl Canvas {
    fn at(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.size + x]
    }
    fn set(&mut self, x: usize, y: usize, dark: bool) {
        self.dark[y * self.size + x] = dark;
        self.fixed[y * self.size + x] = true;
    }
    /// Everything that is there whatever the text is.
    fn frame(&mut self, v: usize) {
        let n = self.size;
        for i in 0..n {
            self.set(6, i, i % 2 == 0);
            self.set(i, 6, i % 2 == 0);
        }
        for (cx, cy) in [(3i32, 3i32), (n as i32 - 4, 3), (3, n as i32 - 4)] {
            for dy in -4i32..=4 {
                for dx in -4i32..=4 {
                    let (x, y) = (cx + dx, cy + dy);
                    if (0..n as i32).contains(&x) && (0..n as i32).contains(&y) {
                        let d = dx.abs().max(dy.abs());
                        self.set(x as usize, y as usize, d != 2 && d != 4);
                    }
                }
            }
        }
        let marks = marks(v);
        let last = marks.len().saturating_sub(1);
        for (i, cy) in marks.iter().enumerate() {
            for (j, cx) in marks.iter().enumerate() {
                if (i, j) == (0, 0) || (i, j) == (0, last) || (i, j) == (last, 0) {
                    continue;
                }
                for dy in 0..5usize {
                    for dx in 0..5usize {
                        self.set(cx + dx - 2, cy + dy - 2, dx.abs_diff(2).max(dy.abs_diff(2)) != 1);
                    }
                }
            }
        }
        // Kept free here, written once the mask is known.
        self.format(Level::Low, 0);
        if v >= 7 {
            let mut r = v;
            for _ in 0..12 {
                r = r << 1 ^ (r >> 11) * 0x1F25;
            }
            let bits = v << 12 | r;
            for i in 0..18 {
                let (a, b, on) = (n - 11 + i % 3, i / 3, bits >> i & 1 == 1);
                self.set(a, b, on);
                self.set(b, a, on);
            }
        }
    }
    fn format(&mut self, level: Level, mask: usize) {
        let n = self.size;
        let data = match level {
            Level::Low => 1 << 3,
            Level::Medium => 0,
        } | mask;
        let mut r = data;
        for _ in 0..10 {
            r = r << 1 ^ (r >> 9) * 0x537;
        }
        let bits = (data << 10 | r) ^ 0x5412;
        let bit = |i: usize| bits >> i & 1 == 1;
        for i in 0..6 {
            self.set(8, i, bit(i));
        }
        self.set(8, 7, bit(6));
        self.set(8, 8, bit(7));
        self.set(7, 8, bit(8));
        for i in 9..15 {
            self.set(14 - i, 8, bit(i));
        }
        for i in 0..8 {
            self.set(n - 1 - i, 8, bit(i));
        }
        for i in 8..15 {
            self.set(8, n - 15 + i, bit(i));
        }
        self.set(8, n - 8, true);
    }
    /// In pairs of columns, up and down, from the right.
    fn fill(&mut self, bytes: &[u8]) {
        let n = self.size;
        let mut bits = bytes.iter().flat_map(|b| (0..8).rev().map(move |i| b >> i & 1 == 1));
        let mut right = n - 1;
        loop {
            if right == 6 {
                right = 5;
            }
            for row in 0..n {
                let up = (right + 1) & 2 == 0;
                let y = if up { n - 1 - row } else { row };
                for x in [right, right - 1] {
                    if !self.fixed[y * n + x] {
                        self.dark[y * n + x] = bits.next().unwrap_or(false);
                    }
                }
            }
            if right < 3 {
                break;
            }
            right -= 2;
        }
    }
    fn mask(&mut self, m: usize) {
        for y in 0..self.size {
            for x in 0..self.size {
                let flip = match m {
                    0 => (x + y) % 2,
                    1 => y % 2,
                    2 => x % 3,
                    3 => (x + y) % 3,
                    4 => (x / 3 + y / 2) % 2,
                    5 => x * y % 2 + x * y % 3,
                    6 => (x * y % 2 + x * y % 3) % 2,
                    _ => ((x + y) % 2 + x * y % 3) % 2,
                } == 0;
                let i = y * self.size + x;
                self.dark[i] ^= flip && !self.fixed[i];
            }
        }
    }
    /// How hard it would be to read: long runs, blocks, things that look like a corner, too dark or too light.
    fn penalty(&self) -> u32 {
        let n = self.size;
        let mut bad = 0;
        for turned in [false, true] {
            for a in 0..n {
                let line: Vec<bool> = (0..n).map(|b| if turned { self.at(a, b) } else { self.at(b, a) }).collect();
                bad += line.chunk_by(|x, y| x == y).filter(|r| r.len() >= 5).map(|r| r.len() as u32 - 2).sum::<u32>();
                const CORNER: [bool; 11] = [true, false, true, true, true, false, true, false, false, false, false];
                bad += 40 * line.windows(11).filter(|w| w.iter().eq(CORNER.iter()) || w.iter().rev().eq(CORNER.iter())).count() as u32;
            }
        }
        for y in 1..n {
            for x in 1..n {
                let c = self.at(x, y);
                bad += 3 * u32::from(c == self.at(x - 1, y) && c == self.at(x, y - 1) && c == self.at(x - 1, y - 1));
            }
        }
        let dark = self.dark.iter().filter(|d| **d).count() as i64;
        let all = (n * n) as i64;
        bad + 10 * (((dark * 20 - all * 10).abs() + all - 1) / all - 1).max(0) as u32
    }
}
/// Where the small squares stand.
fn marks(v: usize) -> Vec<usize> {
    if v == 1 {
        return vec![];
    }
    let n = v / 7 + 2;
    let step = if v == 32 { 26 } else { (v * 4 + 4).div_ceil(n * 2 - 2) * 2 };
    let mut out: Vec<usize> = (0..n - 1).map(|i| v * 4 + 10 - i * step).collect();
    out.push(6);
    out.reverse();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_codes() {
        // Read back with another program when this was written.
        let q = Qr::new("http://a.b").unwrap();
        let row = |y: usize| (0..q.size).map(|x| if q.dark(x, y) { '#' } else { '.' }).collect::<String>();
        assert_eq!((q.size, row(0).as_str()), (21, "#######.#.###.#######"));
        assert_eq!(Qr::new("https://github.com/natabon652-ui/smooth-plus").unwrap().size, 29);
        assert_eq!(Qr::new(&"x".repeat(1100)).unwrap().size, 113);
    }
    #[test]
    fn nothing_and_too_much() {
        assert_eq!(Qr::new(""), None);
        assert!(Qr::new(&"x".repeat(1273)).is_some());
        assert_eq!(Qr::new(&"x".repeat(1274)), None);
        for n in (1..1274).step_by(37) {
            assert!(Qr::new(&"x".repeat(n)).is_some_and(|q| q.size <= 117), "{n}");
        }
    }
}
