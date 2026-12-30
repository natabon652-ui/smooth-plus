//! What a design puts into the glass, in numbers: the compositor draws it on the bar, and the painter for pictures of it.
use crate::gfx::STILL;
use crate::painter::Painter;
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::design::Slope;
use smooth_shapes::{rect, Rect};

/// How far the light in a thick edge reaches in.
pub const DEPTH: f32 = 11.0;
/// How much of that light there is at the very edge.
pub const THICK: f32 = 0.42;

/// The lines, one over the other and the widest first, that make up a light which is `peak` at the edge and fades
/// inwards: how far each reaches in, and how strong it is. So many that none of them is seen by itself.
pub fn edge(depth: f32, peak: f32, lines: usize) -> impl Iterator<Item = (f32, f32)> {
    let light = move |i: usize| if i >= lines { 0.0 } else { peak * (1.0 - (i as f32 + 0.5) / lines as f32).powf(2.6) };
    (0..lines).rev().map(move |i| (depth * (i + 1) as f32 / lines as f32, 1.0 - (1.0 - light(i)) / (1.0 - light(i + 1))))
}

pub fn fainter<const N: usize>(s: &Slope<N>, k: f32) -> Slope<N> {
    let mut s = *s;
    s.stops.iter_mut().for_each(|x| x.1.a *= k);
    s
}
/// Round light, fading towards its rim.
pub fn fall(c: Color) -> [(f32, Color); 4] {
    [(0.0, 1.0), (0.35, 0.66), (0.70, 0.20), (1.0, 0.0)].map(|(at, k)| (at, c.alpha(c.a * k)))
}

/// A light that swings to and fro in the glass. It is an oval, larger than a small piece and as large as a large one.
pub struct Light {
    /// How often it swings while the clock goes around once, and where it begins.
    pub laps: f32,
    pub begin: f32,
    /// Where across the glass it swings around.
    pub x: f32,
    pub y: f32,
}
pub const LIGHTS: [Light; 3] = [Light { laps: 1.0, begin: 0.0, x: 0.36, y: 0.72 }, Light { laps: 2.0, begin: 2.1, x: 0.56, y: 0.30 }, Light { laps: 1.0, begin: 3.9, x: 0.66, y: 0.62 }];
const SWING: (f32, f32) = (0.40, 0.26);
/// By how much the lights are further along in the next piece of glass, for each unit of the interface.
const ALONG: f32 = 0.0042;
const TURN: f32 = std::f32::consts::TAU;

impl Light {
    /// `g` is the shape of the glass, as in `Glass`.
    pub const SIZE: &str = "Vector2(g.w * 0.72 + Min(g.w, g.h) * 0.55, g.h * 0.72 + Min(g.w, g.h) * 0.55)";
    /// The same with the clock `c`.
    pub fn offset(&self, scale: f32) -> String {
        let Light { laps, begin, x, y } = self;
        let angle = format!("(c.t * {} + {begin} + (g.px + g.py) * {})", TURN * laps, ALONG / scale.max(0.1));
        let (sx, sy) = SWING;
        format!(
            "Vector3(g.px - g.w * g.ax + g.w * ({x} + {sx} * Sin({angle})) - (g.w * 0.72 + Min(g.w, g.h) * 0.55) / 2, \
             g.py - g.h * g.ay + g.h * ({y} + {sy} * Cos({angle})) - (g.h * 0.72 + Min(g.w, g.h) * 0.55) / 2, 0)"
        )
    }
    /// Where it is in `a` at the time `t` of the clock.
    pub fn at(&self, a: Rect, t: f32) -> Rect {
        let angle = t * TURN * self.laps + self.begin + (a.cx() + a.y) * ALONG;
        let (w, h) = (a.w * 0.72 + a.w.min(a.h) * 0.55, a.h * 0.72 + a.w.min(a.h) * 0.55);
        let (x, y) = (a.x + a.w * (self.x + SWING.0 * angle.sin()), a.y + a.h * (self.y + SWING.1 * angle.cos()));
        rect(x - w / 2.0, y - h / 2.0, w, h)
    }
}

/// A piece of glass as it stands still, without what is behind it.
pub fn draw(p: &Painter, c: &Palette, a: Rect, radius: f32) {
    p.exactly(|p| exact(p, c, a, radius, 1.0))
}
pub fn draw_island(p: &Painter, c: &Palette, a: Rect, radius: f32) {
    p.exactly(|p| exact(p, c, a, radius, 1.0 / p.scale))
}

/// Snap the destination, never the positions sampled along the spring.
/// A translating island must not alternate between two pixel widths.
/// Touching neighbours still need their common boundary rounded together.
pub fn island_pixels(a: Rect, k: f32, touching: bool) -> Rect {
    let (x, y) = ((a.x * k).round(), (a.y * k).round());
    if touching {
        rect(x, y, (a.right() * k).round() - x, (a.bottom() * k).round() - y)
    } else {
        rect(x, y, (a.w * k).round(), (a.h * k).round())
    }
}

fn exact(p: &Painter, c: &Palette, a: Rect, radius: f32, rim: f32) {
    p.fill_gradient(a, radius, &[(0.0, c.tint.0), (1.0, c.tint.1)], false);
    let f = &c.finish;
    for (l, col) in LIGHTS.iter().zip(f.drift.iter().flatten()) {
        p.fill_light(a, radius, l.at(a, STILL), &fall(*col));
    }
    p.fill_slope(a, radius, &f.sheen);
    if let Some(s) = &f.bevel {
        for (width, k) in edge(DEPTH, THICK, 14) {
            p.stroke_slope(a, radius, width, &fainter(s, k));
        }
    }
    p.stroke_slope(a, radius, rim, &f.rim);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn translating_islands_keep_size_and_shared_edges() {
        for k in [1.0, 1.25, 1.5, 1.75, 2.0] {
            for z in [0.6, 0.95, 1.0, 1.33, 1.5] {
                for step in 0..64 {
                    let x = step as f32 / 64.0;
                    let a = rect(x, 8.0 + x, 47.6 * z, 40.0 * z);
                    let r = island_pixels(a, k, false);
                    assert_eq!((r.w, r.h), ((a.w * k).round(), (a.h * k).round()));
                    let r = island_pixels(a, k, true);
                    assert_eq!(r.right(), island_pixels(a.offset(a.w, 0.0), k, true).x);
                    assert_eq!(r.bottom(), island_pixels(a.offset(0.0, a.h), k, true).y);
                }
            }
        }
    }
    #[test]
    fn lights_come_back_to_where_they_began_and_stay_near_the_glass() {
        for a in [rect(500.0, 11.0, 620.0, 40.0), rect(11.0, 80.0, 40.0, 420.0), rect(700.0, 60.0, 640.0, 460.0)] {
            for l in &LIGHTS {
                let (x, y) = (l.at(a, 0.0), l.at(a, 1.0));
                assert!((x.x - y.x).abs() < 0.5 && (x.y - y.y).abs() < 0.5);
                for i in 0..48 {
                    let r = l.at(a, i as f32 / 48.0);
                    assert!(r.right() > a.x && r.x < a.right() && r.bottom() > a.y && r.y < a.bottom());
                }
            }
        }
    }
    #[test]
    fn a_thick_edge_has_no_steps() {
        for peak in [THICK, 0.98] {
            let lines: Vec<_> = edge(DEPTH, peak, 24).collect();
            // From the inside to the edge, what is seen is the sum of all that reach there.
            let mut clear = 1.0;
            let seen: Vec<f32> = lines.iter().map(|(_, a)| { clear *= 1.0 - a; 1.0 - clear }).collect();
            assert!(seen[0] < 0.01 && (seen[23] - peak).abs() < peak * 0.08);
            assert!(seen.windows(2).all(|s| s[1] >= s[0] && s[1] - s[0] < 0.12));
            assert!(lines.windows(2).all(|l| l[1].0 < l[0].0) && lines.iter().all(|l| (0.0..1.0).contains(&l.1)));
        }
    }
    #[test]
    fn formulas_have_only_what_the_glass_knows() {
        let e = LIGHTS[1].offset(1.5);
        assert_eq!(e.matches('(').count(), e.matches(')').count());
        assert!(!e.contains("NaN") && !e.contains("inf") && !e.contains('\n'));
    }
}
