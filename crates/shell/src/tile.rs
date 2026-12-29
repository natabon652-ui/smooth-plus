//! One shape for all the icons on the bar: a square whose sides run into round corners, filled to its edges.
use smooth_platform::image::Pixels;

/// The radius that comes closest to the corners, as part of the side, for what is drawn as a plain rounded square.
pub const ROUND: f32 = 0.23;
/// Where the corners begin, as part of the side, and how they bend. Together this is the outline of the icons on a Mac,
/// to within a thousandth of the side.
const CORNER: f32 = 0.27;
const BEND: f32 = 2.5;
/// The part of the side that a drawing without a ground of its own takes.
const INNER: f32 = 0.70;

/// From here on a pixel counts as covered.
const SOLID: f32 = 225.0;

/// Blue, green, red and alpha, 0 to 255.
type Bgra = [f32; 4];

/// How much of the pixel at `x`, `y` (0 to 1, middle at 0.5) belongs to the shape; `px` is one pixel.
fn inside(x: f32, y: f32, px: f32) -> f32 {
    let (x, y) = ((x - 0.5).abs(), (y - 0.5).abs());
    let (a, b) = ((x - 0.5 + CORNER) / CORNER, (y - 0.5 + CORNER) / CORNER);
    let d = if a <= 0.0 || b <= 0.0 {
        x.max(y) - 0.5
    } else {
        let far = (a.powf(BEND) + b.powf(BEND)).powf(1.0 / BEND);
        let slope = (a / far).powf(BEND - 1.0).hypot((b / far).powf(BEND - 1.0));
        (far - 1.0) * CORNER / slope
    };
    (0.5 - d / px).clamp(0.0, 1.0)
}

/// The drawing itself, without the empty space around it, in coordinates from 0 to 1.
struct Art<'a> {
    p: &'a Pixels,
    x: f32,
    y: f32,
    side: f32,
    /// The shorter side to the longer one.
    aspect: f32,
}
impl<'a> Art<'a> {
    fn new(p: &'a Pixels) -> Option<Art<'a>> {
        let (mut x0, mut y0, mut x1, mut y1) = (p.w, p.h, 0, 0);
        for y in 0..p.h {
            for x in 0..p.w {
                // Soft shadows do not count.
                if p.bgra[((y * p.w + x) * 4 + 3) as usize] > 90 {
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
                }
            }
        }
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let (w, h) = ((x1 - x0) as f32, (y1 - y0) as f32);
        let side = w.max(h);
        Some(Art { p, x: x0 as f32 - (side - w) / 2.0, y: y0 as f32 - (side - h) / 2.0, side, aspect: w.min(h) / side })
    }
    fn raw(&self, x: i32, y: i32) -> Bgra {
        if x < 0 || y < 0 || x >= self.p.w as i32 || y >= self.p.h as i32 {
            return [0.0; 4];
        }
        let i = ((y as u32 * self.p.w + x as u32) * 4) as usize;
        // Old icons have colours where they are transparent.
        std::array::from_fn(|k| self.p.bgra[i + k].min(self.p.bgra[i + 3]) as f32)
    }
    /// The colour at a point, premultiplied.
    fn at(&self, x: f32, y: f32) -> Bgra {
        let (x, y) = (self.x + x * self.side - 0.5, self.y + y * self.side - 0.5);
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let (x, y) = (x.floor() as i32, y.floor() as i32);
        let (a, b, c, d) = (self.raw(x, y), self.raw(x + 1, y), self.raw(x, y + 1), self.raw(x + 1, y + 1));
        std::array::from_fn(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy)
    }
    /// How much of a shape around the middle is covered.
    fn covers(&self, shape: impl Fn(f32, f32) -> bool) -> f32 {
        let (mut all, mut full) = (0.0, 0.0);
        for y in 0..48 {
            for x in 0..48 {
                let (x, y) = ((x as f32 + 0.5) / 48.0, (y as f32 + 0.5) / 48.0);
                if shape(x, y) {
                    all += 1.0;
                    full += f32::from(self.at(x, y)[3] > SOLID);
                }
            }
        }
        full / all
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// It has a ground of its own already.
    Square,
    Disc,
    /// Just a drawing.
    Free,
}

fn kind(a: &Art) -> Kind {
    let disc = |r: f32| move |x: f32, y: f32| (x - 0.5).hypot(y - 0.5) < r;
    if a.aspect > 0.88 && a.covers(|x, y| inside(x, y, 0.01) > 0.5 && (0.06..0.94).contains(&x) && (0.06..0.94).contains(&y)) > 0.965 {
        Kind::Square
    } else if a.aspect > 0.94 && a.covers(disc(0.46)) > 0.985 {
        Kind::Disc
    } else {
        Kind::Free
    }
}

/// The icon in the shape of the bar, `size` pixels wide. `None` if there is nothing on it.
pub fn shape(p: &Pixels, size: u32) -> Option<Pixels> {
    let art = Art::new(p)?;
    let kind = kind(&art);
    let px = 1.0 / size as f32;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    // How far the drawing is drawn in from its own edge, which is often soft or an outline.
    let (zoom, end) = match kind {
        Kind::Square => (0.96, 1.0),
        Kind::Disc => {
            let end = outline(&art).unwrap_or(0.48);
            (end * 1.94, end)
        }
        Kind::Free => (1.0 / INNER, 1.0),
    };
    let ground = ground(&art);
    for y in 0..size {
        for x in 0..size {
            let (x, y) = ((x as f32 + 0.5) * px, (y as f32 + 0.5) * px);
            let k = inside(x, y, px);
            let c = if k <= 0.0 {
                [0.0; 4]
            } else {
                let (u, v) = (0.5 + (x - 0.5) * zoom, 0.5 + (y - 0.5) * zoom);
                let c = if (u - 0.5).hypot(v - 0.5) < end { art.at(u, v) } else { [0.0; 4] };
                let under = match kind {
                    Kind::Free => ground,
                    // What is missing in the corners goes on in the colour next to it.
                    _ if c[3] < 254.0 => edge(&art, u, v, end.min(0.72)).unwrap_or(ground),
                    _ => c,
                };
                std::array::from_fn(|i| (c[i] + under[i] * (1.0 - c[3] / 255.0)) * k)
            };
            out.extend(c.map(|v| v.round().clamp(0.0, 255.0) as u8));
        }
    }
    Some(Pixels { w: size, h: size, bgra: out })
}

/// Where the line around a disc begins, if it has one: it would be cut to pieces.
fn outline(a: &Art) -> Option<f32> {
    let at = |r: f32, k: i32| {
        let (sin, cos) = (k as f32 * std::f32::consts::TAU / 60.0).sin_cos();
        a.at(0.5 + cos * r, 0.5 + sin * r)
    };
    (0..8).map(|n| 0.41 + n as f32 * 0.01).find(|r| {
        let far = (0..60).filter(|k| (0..3).map(|i| (at(*r, *k)[i] - at(r + 0.02, *k)[i]).abs()).sum::<f32>() > 90.0).count();
        far > 36
    })
}
/// The colour of the drawing where it ends in the direction of a point outside of it.
fn edge(a: &Art, x: f32, y: f32, from: f32) -> Option<Bgra> {
    let (dx, dy) = (x - 0.5, y - 0.5);
    let angle = dy.atan2(dx);
    let (mut s, mut n) = ([0.0; 4], 0.0);
    for k in -3..=3 {
        let (sin, cos) = (angle + k as f32 * 0.07).sin_cos();
        let mut r = from;
        while r > 0.1 {
            let c = a.at(0.5 + cos * r, 0.5 + sin * r);
            if c[3] > SOLID {
                // A little further in, where nothing is blended with what is around it.
                let c = a.at(0.5 + cos * (r - 0.02), 0.5 + sin * (r - 0.02));
                s = std::array::from_fn(|i| s[i] + c[i]);
                n += c[3];
                break;
            }
            r -= 0.01;
        }
    }
    (n > 0.0).then(|| s.map(|v| v / n * 255.0))
}

/// What to put behind a drawing: a light or a dark ground, whichever it stands out from.
fn ground(a: &Art) -> Bgra {
    let (mut l, mut n) = (0.0, 0.0);
    for y in 0..48 {
        for x in 0..48 {
            let c = a.at((x as f32 + 0.5) / 48.0, (y as f32 + 0.5) / 48.0);
            l += 0.114 * c[0] + 0.587 * c[1] + 0.299 * c[2];
            n += c[3];
        }
    }
    let l = if n > 0.0 { l / n } else { 0.0 };
    if l > 0.72 { [46.0, 42.0, 40.0, 255.0] } else { [246.0, 244.0, 243.0, 255.0] }
}

/// How bright a drawing in a single shade of grey is, 0 to 1; `None` for one with colours or shades.
pub fn plain(p: &Pixels) -> Option<f32> {
    let (mut low, mut high, mut sum, mut n) = (1.0f32, 0.0f32, 0.0, 0.0);
    for c in p.bgra.chunks_exact(4).filter(|c| c[3] > 160) {
        let v: [f32; 3] = std::array::from_fn(|i| (c[i] as f32 / c[3] as f32).min(1.0));
        let (a, b) = (v[0].min(v[1]).min(v[2]), v[0].max(v[1]).max(v[2]));
        if b - a > 0.09 {
            return None;
        }
        (low, high, sum, n) = (low.min(a), high.max(b), sum + b, n + 1.0);
    }
    (n > 0.0 && high - low < 0.3).then(|| sum / n)
}
/// The same drawing in another shade of grey.
pub fn shade(p: &Pixels, v: u8) -> Pixels {
    let one = |c: &[u8]| {
        let g = (v as u32 * c[3] as u32 / 255) as u8;
        [g, g, g, c[3]]
    };
    Pixels { w: p.w, h: p.h, bgra: p.bgra.chunks_exact(4).flat_map(one).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
    const RED: [u8; 4] = [20, 30, 220, 255];
    const WHITE: [u8; 4] = [255; 4];
    fn draw(n: u32, f: impl Fn(f32, f32) -> [u8; 4]) -> Pixels {
        let at = |i: u32| (i as f32 + 0.5) / n as f32;
        Pixels { w: n, h: n, bgra: (0..n * n).flat_map(|i| f(at(i % n), at(i / n))).collect() }
    }
    fn at(p: &Pixels, x: f32, y: f32) -> [u8; 4] {
        let i = (((y * p.h as f32) as u32 * p.w + (x * p.w as f32) as u32) * 4) as usize;
        p.bgra[i..i + 4].try_into().unwrap()
    }
    fn far(x: f32, y: f32) -> f32 {
        (x - 0.5).hypot(y - 0.5)
    }
    #[test]
    fn a_drawing_in_one_shade_takes_another() {
        let ring = |c: [u8; 4]| draw(16, move |x, y| if (0.25..0.45).contains(&far(x, y)) { c } else { [0; 4] });
        assert!(plain(&ring([0, 0, 0, 255])).unwrap() < 0.05 && plain(&ring(WHITE)).unwrap() > 0.95);
        assert_eq!(plain(&ring(RED)), None);
        assert_eq!(plain(&draw(16, |x, _| if x < 0.5 { [0, 0, 0, 255] } else { WHITE })), None);
        assert_eq!(plain(&draw(16, |_, _| [0; 4])), None);
        let light = shade(&ring([0, 0, 0, 255]), 245);
        assert_eq!((at(&light, 0.5, 0.15), at(&light, 0.5, 0.5)), ([245, 245, 245, 255], [0; 4]));
    }
    #[test]
    fn all_get_the_same_outline() {
        let list = [
            draw(64, |_, _| RED),
            draw(64, |x, y| if far(x, y) < 0.5 { RED } else { [0; 4] }),
            draw(48, |x, y| if (x - 0.5).abs() < 0.1 || (y - 0.5).abs() < 0.1 { RED } else { [0; 4] }),
            draw(48, |x, y| if y > 0.7 && x > 0.2 { RED } else { [0; 4] }),
        ];
        let alpha = |p: &Pixels| p.bgra.iter().skip(3).step_by(4).copied().collect::<Vec<_>>();
        let first = alpha(&shape(&list[0], 128).unwrap());
        assert_eq!(first[0], 0, "the corners are round");
        assert_eq!((first[64], first[64 * 128 + 64]), (255, 255), "and it reaches the edges");
        for p in &list[1..] {
            assert_eq!(alpha(&shape(p, 128).unwrap()), first);
        }
    }
    #[test]
    fn the_outline_follows_the_template() {
        // Measured on it: how far from the side the edge is, at so much of the height above the bottom.
        for (from_side, up) in [(0.0, 0.32), (0.0085, 0.177), (0.0328, 0.111), (0.0595, 0.0716), (0.0922, 0.0437), (0.15, 0.0146)] {
            let k = inside(from_side, up, 0.01);
            assert!((k - 0.5).abs() < 0.25, "{from_side} {up}: {k}");
        }
    }
    #[test]
    fn a_disc_fills_the_whole_shape() {
        let p = shape(&draw(64, |x, y| if far(x, y) < 0.5 { RED } else { [0; 4] }), 128).unwrap();
        for (x, y) in [(0.5, 0.5), (0.08, 0.08), (0.92, 0.08), (0.5, 0.01), (0.99, 0.5)] {
            assert_eq!(at(&p, x, y), RED, "{x} {y}");
        }
    }
    #[test]
    fn the_line_around_a_disc_is_left_out() {
        let p = shape(&draw(128, |x, y| if far(x, y) < 0.45 { RED } else if far(x, y) < 0.5 { WHITE } else { [0; 4] }), 128).unwrap();
        for n in 0..128 {
            let c = at(&p, (n as f32 + 0.5) / 128.0, (n as f32 + 0.5) / 128.0);
            assert!(c[3] < 255 || c == RED, "{n}: {c:?}");
        }
    }
    #[test]
    fn a_drawing_stands_on_a_ground_that_shows_it() {
        for (ink, light) in [([10, 10, 10, 255], true), (WHITE, false)] {
            let p = shape(&draw(64, |x, y| if (x - 0.5).abs() + (y - 0.5).abs() < 0.4 { ink } else { [0; 4] }), 128).unwrap();
            assert_eq!(at(&p, 0.5, 0.5), ink);
            assert_eq!(at(&p, 0.5, 0.05)[0] > 200, light);
            assert_eq!(at(&p, 0.5, 0.05)[3], 255);
        }
    }
    #[test]
    fn nothing_stays_nothing() {
        assert!(shape(&draw(16, |_, _| [0; 4]), 64).is_none());
        // Colours without substance, as old icons have them.
        assert!(shape(&draw(16, |_, _| [255, 255, 255, 0]), 64).is_none());
    }
}
