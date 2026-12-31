//! The looks of the glass. Each is a palette and a finish: the light that lies on it, the line around it, and
//! whether anything moves in it. How that is drawn is up to whoever draws.
use crate::color::{readable, rgb, Color, Palette};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Design {
    #[default]
    Standard,
    /// Clear, with light along its edges.
    Liquid,
    Silver,
    /// Black whatever the theme is.
    Obsidian,
    /// Northern lights that drift.
    Aurora,
    Matte,
    /// In the colours of the wallpaper.
    Chameleon,
}
impl Design {
    pub const ALL: [Design; 7] = [Design::Standard, Design::Liquid, Design::Silver, Design::Obsidian, Design::Aurora, Design::Matte, Design::Chameleon];
    /// Whether it is dark in this theme.
    pub fn dark(self, theme: bool) -> bool {
        theme || self == Design::Obsidian
    }
}

/// Colours along a line, whose ends are in parts of the size of what it lies on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slope<const N: usize> {
    pub stops: [(f32, Color); N],
    pub from: (f32, f32),
    pub to: (f32, f32),
}
impl<const N: usize> Slope<N> {
    pub const fn new(stops: [(f32, Color); N], to: (f32, f32)) -> Self {
        Slope { stops, from: (0.0, 0.0), to }
    }
    pub fn clear(&self) -> bool {
        self.stops.iter().all(|s| s.1.a <= 0.0)
    }
    /// The same, not to be seen.
    pub fn gone(mut self) -> Self {
        self.stops.iter_mut().for_each(|s| s.1.a = 0.0);
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Finish {
    /// Light over the whole of it.
    pub sheen: Slope<6>,
    /// The line around it.
    pub rim: Slope<4>,
    /// Light that is bent at its edges, as in a thick piece.
    pub bevel: Option<Slope<3>>,
    /// Lights that drift in it.
    pub drift: Option<[Color; 3]>,
    /// How colourful what is behind it is; 1 leaves it as it is.
    pub vivid: f32,
}
impl Finish {
    /// Nothing but a line that is fainter at the bottom.
    pub fn plain(dark: bool, rim: Color) -> Finish {
        let line = |t: f32| (t, rim.alpha(rim.a * (1.0 - 0.7 * t)));
        Finish {
            sheen: Slope::new([0.0, 0.2, 0.4, 0.6, 0.8, 1.0].map(|t| (t, Color::WHITE.alpha(0.0))), (0.0, 1.0)),
            rim: Slope::new([0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0].map(line), (0.0, 1.0)),
            bevel: None,
            drift: None,
            // Raw blur washes colours out; put some life back.
            vivid: if dark { 1.55 } else { 1.35 },
        }
    }
}

const fn w(a: f32) -> Color {
    Color::WHITE.alpha(a)
}
const fn b(a: f32) -> Color {
    Color::BLACK.alpha(a)
}
const ACROSS: (f32, f32) = (1.0, 1.0);

impl Palette {
    /// `wall`: the two colours the wallpaper has most of. `strength`: how strongly the glass is coloured, 0.3–0.95.
    pub fn of(design: Design, dark: bool, accent: Color, wall: [Color; 2], strength: f32) -> Palette {
        let dark = design.dark(dark);
        let s = strength.clamp(0.3, 0.95);
        // From the clearest to the strongest that can be chosen.
        let t = (s - 0.3) / 0.65;
        let hue = accent.hsl().0;
        let p = Palette::new(dark, accent, s);
        let tint = |top: Color, a: f32, bottom: Color, z: f32| (top.alpha(a), bottom.alpha(z));
        let p = match design {
            Design::Standard => return p,
            Design::Liquid => {
                let k = 0.47 + 0.30 * t;
                let (tint, sheen, rim, bevel) = if dark {
                    (
                        tint(Color::from_hsl(hue, 0.10, 0.11), k - 0.02, Color::from_hsl(hue, 0.12, 0.07), k + 0.04),
                        [(0.0, w(0.10)), (0.2, w(0.055)), (0.4, w(0.02)), (0.6, w(0.0)), (0.8, w(0.01)), (1.0, w(0.05))],
                        [(0.0, w(0.95)), (0.30, w(0.34)), (0.65, w(0.16)), (1.0, w(0.80))],
                        [(0.0, w(0.95)), (0.5, w(0.22)), (1.0, w(0.70))],
                    )
                } else {
                    // Dark things behind must not make it look dirty.
                    let k = 1.0 - (1.0 - k) * 0.72;
                    (
                        tint(Color::from_hsl(hue, 0.35, 0.98), k - 0.05, Color::from_hsl(hue, 0.40, 0.93), k),
                        [(0.0, w(0.45)), (0.2, w(0.24)), (0.4, w(0.08)), (0.6, w(0.0)), (0.8, w(0.06)), (1.0, w(0.24))],
                        [(0.0, w(1.0)), (0.30, w(0.55)), (0.65, b(0.10)), (1.0, w(0.90))],
                        [(0.0, w(1.0)), (0.5, w(0.40)), (1.0, w(0.95))],
                    )
                };
                let more = if dark { 0.02 } else { 0.0 };
                Palette {
                    tint,
                    card: p.card.alpha(p.card.a + more),
                    track: p.track.alpha(p.track.a + more),
                    finish: Finish { sheen: Slope::new(sheen, (0.0, 1.0)), rim: Slope::new(rim, ACROSS), bevel: Some(Slope::new(bevel, ACROSS)), drift: None, vivid: 1.9 },
                    ..p
                }
            }
            Design::Silver => {
                let (tint, sheen, rim) = if dark {
                    (
                        tint(rgb(0x50545b), 0.76 + 0.22 * t, rgb(0x292c31), 0.80 + 0.18 * t),
                        [(0.0, w(0.24)), (0.20, w(0.02)), (0.42, w(0.15)), (0.58, w(0.01)), (0.80, w(0.12)), (1.0, w(0.02))],
                        [(0.0, w(0.78)), (0.35, w(0.20)), (0.65, b(0.30)), (1.0, w(0.42))],
                    )
                } else {
                    (
                        tint(rgb(0xf3f4f6), 0.84 + 0.14 * t, rgb(0xbfc3ca), 0.86 + 0.12 * t),
                        [(0.0, w(0.80)), (0.20, b(0.05)), (0.42, w(0.62)), (0.58, b(0.07)), (0.80, w(0.50)), (1.0, b(0.05))],
                        [(0.0, w(1.0)), (0.35, b(0.10)), (0.65, b(0.24)), (1.0, w(0.75))],
                    )
                };
                Palette {
                    tint,
                    well: if dark { b(0.20) } else { b(0.08) },
                    solid: if dark { rgb(0x393c42) } else { rgb(0xdcdee3) },
                    finish: Finish { sheen: Slope::new(sheen, ACROSS), rim: Slope::new(rim, ACROSS), bevel: None, drift: None, vivid: 0.45 },
                    ..p
                }
            }
            Design::Obsidian => Palette {
                tint: tint(rgb(0x0a0a0d), 0.70 + 0.25 * t, rgb(0x010102), 0.82 + 0.16 * t),
                card: w(0.055),
                solid: rgb(0x060608),
                finish: Finish {
                    // A polished face mirrors a window: light down to a sharp edge.
                    sheen: Slope::new([(0.0, w(0.17)), (0.28, w(0.07)), (0.44, w(0.04)), (0.46, w(0.0)), (0.80, w(0.0)), (1.0, w(0.035))], (0.22, 1.0)),
                    rim: Slope::new([(0.0, w(0.38)), (0.35, w(0.09)), (0.70, w(0.04)), (1.0, w(0.18))], ACROSS),
                    bevel: None,
                    drift: None,
                    vivid: 1.25,
                },
                ..p
            },
            Design::Aurora => {
                let (green, blue, violet) = if dark { (rgb(0x2ee6a6), rgb(0x2a9df4), rgb(0x9a5bff)) } else { (rgb(0x6fecc0), rgb(0x86c5ff), rgb(0xc3a0ff)) };
                let (tint, glow, line, shine) = if dark {
                    (tint(rgb(0x0a1024), 0.62 + 0.30 * t, rgb(0x070a18), 0.72 + 0.25 * t), [0.50, 0.44, 0.52], 0.55, w(0.07))
                } else {
                    (tint(rgb(0xf4f8ff), 0.76 + 0.20 * t, rgb(0xe8edfa), 0.82 + 0.15 * t), [0.62, 0.55, 0.60], 0.80, w(0.45))
                };
                Palette {
                    tint,
                    solid: if dark { rgb(0x0d1226) } else { rgb(0xeef2fb) },
                    finish: Finish {
                        sheen: Slope::new([(0.0, shine), (0.2, shine.alpha(shine.a * 0.4)), (0.4, w(0.0)), (0.6, w(0.0)), (0.8, w(0.0)), (1.0, w(0.0))], (0.0, 1.0)),
                        rim: Slope::new([(0.0, green.alpha(line)), (0.35, blue.alpha(line * 0.7)), (0.70, violet.alpha(line)), (1.0, green.alpha(line * 0.6))], ACROSS),
                        bevel: None,
                        drift: Some([green.alpha(glow[0]), blue.alpha(glow[1]), violet.alpha(glow[2])]),
                        vivid: 1.3,
                    },
                    ..p
                }
            }
            Design::Matte => {
                let (h, sat, l) = accent.hsl();
                let quiet = Color::from_hsl(h, sat * 0.62, l);
                let p = Palette::new(dark, if dark { readable(quiet) } else { quiet }, s);
                let face = if dark { rgb(0x1d1d20) } else { rgb(0xf1f0ed) };
                let a = 0.92 + 0.07 * t;
                let line = if dark { w(0.06) } else { b(0.06) };
                Palette {
                    tint: tint(face, a, face, a),
                    text: if dark { rgb(0xeaeaed) } else { rgb(0x1e1e20) },
                    card: if dark { w(0.045) } else { w(0.55) },
                    raised: if dark { w(0.14) } else { w(0.95) },
                    solid: face,
                    rim: line,
                    finish: Finish { rim: Slope::new([0.0, 0.33, 0.66, 1.0].map(|t| (t, line)), (0.0, 1.0)), vivid: 1.0, ..Finish::plain(dark, line) },
                    ..p
                }
            }
            Design::Chameleon => {
                let [(h1, s1, _), (h2, s2, _)] = wall.map(|c| c.hsl());
                let at = |h: f32, s: f32, l: f32| Color::from_hsl(h, s.min(0.62), l);
                let (tint, shine, line) = if dark {
                    (tint(at(h1, s1, 0.19), 0.56 + 0.36 * t, at(h2, s2, 0.11), 0.66 + 0.30 * t), 0.20, 0.62)
                } else {
                    (tint(at(h1, s1, 0.92), 0.70 + 0.26 * t, at(h2, s2, 0.84), 0.74 + 0.23 * t), 0.30, 0.75)
                };
                let (one, two) = (at(h1, s1, 0.66), at(h2, s2, 0.62));
                Palette {
                    tint,
                    solid: if dark { at(h1, s1 * 0.8, 0.14) } else { at(h1, s1 * 0.8, 0.93) },
                    finish: Finish {
                        sheen: Slope::new([(0.0, one.alpha(shine)), (0.25, one.alpha(shine * 0.45)), (0.5, one.alpha(0.0)), (0.5, two.alpha(0.0)), (0.75, two.alpha(shine * 0.45)), (1.0, two.alpha(shine))], ACROSS),
                        rim: Slope::new([(0.0, one.alpha(line)), (0.35, w(0.14)), (0.65, w(0.10)), (1.0, two.alpha(line))], ACROSS),
                        bevel: None,
                        drift: None,
                        vivid: 1.6,
                    },
                    ..p
                }
            }
        };
        p.legible()
    }

    /// Colour the glass itself. Keep each design's opacity curve, reflections and edge geometry.
    pub fn coloured(design: Design, dark: bool, accent: Color, strength: f32) -> Palette {
        let dark = design.dark(dark);
        let t = (strength.clamp(0.3, 0.95) - 0.3) / 0.65;
        let (h, s, _) = accent.hsl();
        let sat = (s * 1.1).min(0.68);
        let shade = |offset, lightness| Color::from_hsl(h + offset, sat, lightness);
        // Chameleon's existing sheen and rim follow this pair instead of the wallpaper.
        let mut p = Self::of(design, dark, accent, [shade(0.0, 0.5), shade(26.0, 0.5)], strength);
        if let Some(lights) = &mut p.finish.drift {
            // Softer in the dark theme where two lights can meet behind white text.
            for (light, offset) in lights.iter_mut().zip([-36.0, 0.0, 36.0]) {
                let c = shade(offset, if dark { 0.39 } else { 0.72 });
                *light = c.alpha(light.a * if dark { 0.75 } else { 1.0 });
            }
            for ((_, line), c) in p.finish.rim.stops.iter_mut().zip([lights[0], lights[1], lights[2], lights[0]]) {
                *line = c.alpha(line.a);
            }
        }

        // Lightness at the top, bottom and on solid backgrounds, then how much colour to keep.
        let (top, bottom, solid, colour) = match (design, dark) {
            (Design::Standard, true) => (0.21, 0.14, 0.17, 0.88),
            (Design::Standard, false) => (0.85, 0.77, 0.82, 0.88),
            (Design::Liquid, true) => (0.19, 0.11, 0.15, 1.0),
            (Design::Liquid, false) => (0.89, 0.76, 0.84, 1.0),
            (Design::Silver, true) => (0.26, 0.14, 0.20, 0.56),
            (Design::Silver, false) => (0.91, 0.69, 0.81, 0.56),
            (Design::Obsidian, _) => (0.13, 0.05, 0.09, 1.0),
            (Design::Aurora, true) => (0.16, 0.09, 0.13, 0.90),
            (Design::Aurora, false) => (0.90, 0.81, 0.86, 0.90),
            (Design::Matte, true) => (0.19, 0.19, 0.19, 0.47),
            (Design::Matte, false) => (0.84, 0.84, 0.84, 0.47),
            (Design::Chameleon, true) => (0.19, 0.11, 0.15, 0.95),
            (Design::Chameleon, false) => (0.88, 0.76, 0.83, 0.95),
        };
        let neighbour = if design == Design::Chameleon { 26.0 } else { 0.0 };
        // The tint slider also deepens the colour where opacity is limited by readability.
        let face = |offset, l| {
            let depth = 0.8 + 0.2 * t;
            let lightness = if dark { l * depth } else { 1.0 - (1.0 - l) * depth };
            Color::from_hsl(h + offset, sat * colour, lightness)
        };
        p.tint = (face(0.0, top).alpha(p.tint.0.a), face(neighbour, bottom).alpha(p.tint.1.a));
        p.solid = face(0.0, solid);

        // Only cover more of the backdrop if the text needs it. Search for the smallest
        // correction at text positions, leaving the bright reflections at the edges alone.
        let behind = rgb(if dark { 0xe6e6e6 } else { 0x101010 });
        let readable = |p: &Palette| p.contrast_over(&[behind], &[0.2, 0.35, 0.5, 0.65, 0.8]) >= 4.05;
        if !readable(&p) {
            let (a, b) = (p.tint.0.a, p.tint.1.a);
            let cover = |p: &mut Palette, k: f32| {
                p.tint.0.a = a + (1.0 - a) * k;
                p.tint.1.a = b + (1.0 - b) * k;
            };
            let (mut low, mut high) = (0.0, 1.0);
            for _ in 0..9 {
                let mid = (low + high) * 0.5;
                cover(&mut p, mid);
                if readable(&p) { high = mid; } else { low = mid; }
            }
            cover(&mut p, high);
        }
        p.legible()
    }

    /// The accent is made for the usual glass. On glass that is lighter or darker it gives way as far as it must.
    fn legible(mut self) -> Palette {
        let mut face = rgb(if self.dark { 0x505050 } else { 0xa8a8a8 }).mix(self.tint.0.mix(self.tint.1, 0.5).alpha(1.0), (self.tint.0.a + self.tint.1.a) / 2.0);
        for l in self.finish.drift.iter().flatten() {
            face = face.mix(l.alpha(1.0), l.a * 0.35);
        }
        let to = if self.dark { Color::WHITE } else { Color::BLACK };
        for _ in 0..12 {
            if self.accent.contrast(face) >= 2.6 {
                break;
            }
            self.accent = self.accent.mix(to, 0.06);
        }
        let ink = rgb(0x101014);
        self.on_accent = if self.dark && self.accent.contrast(ink) >= self.accent.contrast(Color::WHITE) { ink } else { Color::WHITE };
        self
    }

    /// Minimum WCAG contrast ratio of `self.text` across the glass face over both pure white and
    /// pure black backgrounds, as well as the opaque fallback.
    pub fn worst_text_contrast(&self) -> f32 {
        self.contrast_over(&[Color::WHITE, Color::BLACK], &[0.0, 0.2, 0.35, 0.5, 0.65, 0.8, 1.0])
    }

    fn contrast_over(&self, backgrounds: &[Color], positions: &[f32]) -> f32 {
        let over = |top: Color, below: Color| below.mix(top, top.a).alpha(1.0);
        let at = |s: &Slope<6>, u: f32| {
            let i = s.stops.iter().rposition(|x| x.0 <= u).unwrap_or(0).min(4);
            let (a, b) = (s.stops[i], s.stops[i + 1]);
            a.1.mix(b.1, ((u - a.0) / (b.0 - a.0).max(1e-4)).clamp(0.0, 1.0))
        };
        let mut worst = self.text.contrast(self.solid);
        for &behind in backgrounds {
            for &u in positions {
                let mut face = over(self.tint.0.mix(self.tint.1, u), behind);
                for l in self.finish.drift.iter().flatten().take(2) {
                    face = over(l.alpha(l.a * 0.6), face);
                }
                face = over(at(&self.finish.sheen, u), face);
                worst = worst.min(self.text.contrast(face));
            }
        }
        worst
    }

    /// A dark glass tinted with an album cover's colour, preserving the chosen design's finish
    /// and tint strength while guaranteeing at least 4.5:1 text contrast over any background.
    /// Always switches text and icons to the light-on-dark set so the island stays legible in both themes.
    pub fn album_glass(design: Design, accent: Color, wall: [Color; 2], strength: f32, cover: Color) -> Palette {
        let s = strength.clamp(0.3, 0.95);
        let t = (s - 0.3) / 0.65;
        let mut p = Palette::of(design, true, accent, wall, s);
        let (h, sat_raw, _) = cover.hsl();
        let chromatic = sat_raw >= 0.08;
        let sat = if chromatic { sat_raw.clamp(0.42, 0.72) } else { 0.0 };
        let shade = |sat_k: f32, l: f32| Color::from_hsl(h, (sat * sat_k).min(0.75), l);

        let (top_c, bot_c, solid_c, a_top, a_bot) = match design {
            Design::Standard => (shade(1.0, 0.22), shade(1.05, 0.14), shade(0.85, 0.16), 0.74 + 0.20 * t, 0.80 + 0.16 * t),
            Design::Liquid => (shade(1.05, 0.23), shade(1.10, 0.14), shade(0.85, 0.16), 0.70 + 0.22 * t, 0.76 + 0.19 * t),
            Design::Silver => (shade(0.70, 0.24), shade(0.75, 0.15), shade(0.65, 0.18), 0.78 + 0.18 * t, 0.84 + 0.14 * t),
            Design::Obsidian => (shade(0.95, 0.16), shade(1.00, 0.09), shade(0.85, 0.11), 0.78 + 0.18 * t, 0.86 + 0.12 * t),
            Design::Aurora => (shade(1.00, 0.20), shade(1.05, 0.12), shade(0.85, 0.15), 0.76 + 0.18 * t, 0.82 + 0.15 * t),
            Design::Matte => (shade(0.80, 0.20), shade(0.80, 0.18), shade(0.80, 0.19), 0.92 + 0.07 * t, 0.92 + 0.07 * t),
            Design::Chameleon => (shade(1.05, 0.23), shade(1.10, 0.14), shade(0.90, 0.17), 0.74 + 0.20 * t, 0.80 + 0.16 * t),
        };
        p.tint = (top_c.alpha(a_top.min(0.97)), bot_c.alpha(a_bot.min(0.98)));
        p.solid = solid_c;

        if chromatic {
            let rim_hi = Color::from_hsl(h, (sat * 0.85).min(0.65), 0.68);
            match design {
                Design::Standard => {
                    let rim = rim_hi.alpha(0.32);
                    p.rim = rim;
                    p.finish = Finish::plain(true, rim);
                }
                Design::Matte => {
                    let line = rim_hi.alpha(0.16);
                    p.rim = line;
                    p.finish.rim = Slope::new([0.0, 0.33, 0.66, 1.0].map(|u| (u, line)), (0.0, 1.0));
                }
                Design::Chameleon => {
                    let two = Color::from_hsl(h + 24.0, (sat * 0.85).min(0.65), 0.62);
                    let (shine, line) = (0.18, 0.56);
                    p.finish.sheen = Slope::new(
                        [(0.0, rim_hi.alpha(shine)), (0.25, rim_hi.alpha(shine * 0.45)), (0.5, rim_hi.alpha(0.0)), (0.5, two.alpha(0.0)), (0.75, two.alpha(shine * 0.45)), (1.0, two.alpha(shine))],
                        ACROSS,
                    );
                    p.finish.rim = Slope::new([(0.0, rim_hi.alpha(line)), (0.35, w(0.14)), (0.65, w(0.10)), (1.0, two.alpha(line))], ACROSS);
                }
                _ => {}
            }
        }

        // Compute contrast over the worst-case bright/dark background and adjust until >= 4.5:1 (with margin).
        for _ in 0..24 {
            if p.worst_text_contrast() >= 4.65 && p.text.contrast(p.solid) >= 7.0 {
                break;
            }
            p.tint.0 = p.tint.0.mix(Color::BLACK, 0.08).alpha((p.tint.0.a + 0.03).min(0.97));
            p.tint.1 = p.tint.1.mix(Color::BLACK, 0.08).alpha((p.tint.1.a + 0.03).min(0.98));
            if p.text.contrast(p.solid) < 7.0 {
                p.solid = p.solid.mix(Color::BLACK, 0.12);
            }
            if let Some(d) = &mut p.finish.drift {
                for l in d.iter_mut() {
                    l.a *= 0.88;
                }
            }
            for (_, col) in &mut p.finish.sheen.stops {
                col.a *= 0.90;
            }
        }
        p.legible()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::vivid;

    fn over(top: Color, below: Color) -> Color {
        below.mix(top, top.a).alpha(1.0)
    }
    fn at<const N: usize>(s: &Slope<N>, t: f32) -> Color {
        let i = s.stops.iter().rposition(|x| x.0 <= t).unwrap_or(0).min(N - 2);
        let (a, b) = (s.stops[i], s.stops[i + 1]);
        a.1.mix(b.1, ((t - a.0) / (b.0 - a.0).max(1e-4)).clamp(0.0, 1.0))
    }

    #[test]
    fn text_is_readable_in_every_design() {
        for design in Design::ALL {
            for dark in [true, false] {
                for h in (0..360).step_by(30) {
                    let c = vivid(Color::from_hsl(h as f32, 0.9, 0.5));
                    let two = vivid(Color::from_hsl(h as f32 + 90.0, 0.9, 0.5));
                    let p = Palette::of(design, dark, c, [c, two], 0.62);
                    assert_eq!(p.dark, design.dark(dark));
                    assert!(p.text.contrast(p.solid) > 7.0, "{design:?} {dark} on solid");
                    assert!(p.on_accent.contrast(p.accent) > 3.0, "{design:?} {dark} hue {h}");
                    // The worst that can be behind it, where text can be.
                    let behind = if p.dark { rgb(0xe6e6e6) } else { rgb(0x101010) };
                    for t in [0.2, 0.35, 0.5, 0.65, 0.8] {
                        let mut face = over(p.tint.0.mix(p.tint.1, t), behind);
                        // Two of the lights can meet.
                        for l in p.finish.drift.iter().flatten().take(2) {
                            face = over(l.alpha(l.a * 0.6), face);
                        }
                        let face = over(at(&p.finish.sheen, t), face);
                        assert!(p.text.contrast(face) > 4.0, "{design:?} dark {} hue {h} at {t}: {}", p.dark, p.text.contrast(face));
                    }
                }
            }
        }
    }
    #[test]
    fn coloured_glass_keeps_text_readable_across_the_tint_range() {
        for design in Design::ALL {
            for dark in [false, true] {
                for h in (0..360).step_by(30) {
                    let c = vivid(Color::from_hsl(h as f32, 0.9, 0.5));
                    for strength in [0.3, 0.62, 0.95] {
                        let p = Palette::coloured(design, dark, c, strength);
                        assert_eq!(p.dark, design.dark(dark));
                        assert!(p.text.contrast(p.solid) > 7.0);
                        assert!(p.on_accent.contrast(p.accent) > 3.0);
                        let behind = if p.dark { rgb(0xe6e6e6) } else { rgb(0x101010) };
                        for t in [0.2, 0.35, 0.5, 0.65, 0.8] {
                            let mut face = over(p.tint.0.mix(p.tint.1, t), behind);
                            for l in p.finish.drift.iter().flatten().take(2) {
                                face = over(l.alpha(l.a * 0.6), face);
                            }
                            let contrast = p.text.contrast(over(at(&p.finish.sheen, t), face));
                            assert!(contrast > 4.0, "{design:?} dark {dark} hue {h} strength {strength} at {t}: {contrast}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn coloured_finishes_keep_their_character_and_grey_stays_neutral() {
        let accent = rgb(0xf472b6);
        for dark in [false, true] {
            let clear = Design::ALL.map(|d| Palette::coloured(d, dark, accent, 0.3));
            for (i, d) in Design::ALL.into_iter().enumerate() {
                let p = clear[i];
                assert!(clear[..i].iter().all(|other| other.finish != p.finish && other.tint != p.tint));
                assert!(p.tint.0.a < Palette::coloured(d, dark, accent, 0.95).tint.0.a);
                assert_eq!(p.finish.bevel.is_some(), d == Design::Liquid);
                assert_eq!(p.finish.drift.is_some(), d == Design::Aurora);
                for c in [p.tint.0, p.tint.1, p.solid] {
                    assert!(c.hsl().1 > 0.25, "{d:?} at minimum tint");
                }
                let grey = Palette::coloured(d, dark, rgb(0x808080), 0.62);
                for c in [grey.tint.0, grey.tint.1, grey.solid].iter()
                    .chain(grey.finish.drift.iter().flatten())
                    .chain(grey.finish.rim.stops.iter().map(|s| &s.1))
                    .chain(grey.finish.sheen.stops.iter().map(|s| &s.1))
                {
                    assert!(c.hsl().1 < 0.001, "{d:?} {c:?}");
                }
            }
        }
    }

    #[test]
    fn the_usual_look_is_what_it_was() {
        let c = rgb(0x7aa2f7);
        for dark in [true, false] {
            let p = Palette::of(Design::Standard, dark, c, [c, c], 0.62);
            assert_eq!(p, Palette::new(dark, c, 0.62));
            assert!(p.finish.sheen.clear() && p.finish.bevel.is_none() && p.finish.drift.is_none());
            assert_eq!((p.finish.rim.stops[0].1, p.finish.rim.to), (p.rim, (0.0, 1.0)));
            assert!((p.finish.rim.stops[3].1.a - p.rim.a * 0.3).abs() < 1e-6);
        }
    }
    #[test]
    fn stops_are_in_order_and_designs_differ() {
        let c = rgb(0x7aa2f7);
        let all = Design::ALL.map(|d| Palette::of(d, true, c, [c, rgb(0xd05070)], 0.62));
        for (i, p) in all.iter().enumerate() {
            assert!(p.finish.sheen.stops.windows(2).all(|s| s[0].0 <= s[1].0) && p.finish.rim.stops.windows(2).all(|s| s[0].0 < s[1].0));
            assert!(all[..i].iter().all(|o| o.finish != p.finish && o.tint != p.tint));
        }
    }

    #[test]
    fn album_glass_keeps_contrast_above_4_5_for_light_dark_grey_and_saturated_covers() {
        let covers = [
            ("pure white", Color::WHITE),
            ("very light cream", rgb(0xfff6d6)),
            ("very light sky", rgb(0xe4f4ff)),
            ("pure black", Color::BLACK),
            ("very dark indigo", rgb(0x09061a)),
            ("very dark forest", rgb(0x04140a)),
            ("mid grey", rgb(0x808080)),
            ("light grey", rgb(0xd4d4d4)),
            ("dark grey", rgb(0x282828)),
            ("saturated red", rgb(0xff1e27)),
            ("saturated yellow", rgb(0xffee00)),
            ("saturated lime", rgb(0x22ff44)),
            ("saturated cyan", rgb(0x00f0ff)),
            ("saturated blue", rgb(0x1a4dff)),
            ("saturated magenta", rgb(0xff14cc)),
        ];
        let accent = rgb(0x7aa2f7);
        let wall = [rgb(0x4060a0), rgb(0xc06080)];
        for design in Design::ALL {
            for strength in [0.3, 0.62, 0.95] {
                for (name, cov) in covers {
                    let p = Palette::album_glass(design, accent, wall, strength, cov);
                    assert!(p.dark, "{design:?} {name} must switch to light text/icons");
                    assert!(p.text.luminance() > 0.7, "{design:?} {name} text must be light");
                    let c = p.worst_text_contrast();
                    assert!(c >= 4.5, "{design:?} strength {strength} {name}: worst contrast {c} < 4.5");
                    assert!(p.text.contrast(p.solid) >= 7.0, "{design:?} {strength} {name}: solid contrast {}", p.text.contrast(p.solid));
                    assert!(p.on_accent.contrast(p.accent) > 3.0, "{design:?} {strength} {name}: on_accent");
                    // Chromatic covers keep a visible album tint; grey covers stay neutral.
                    let (_, s, _) = p.tint.0.hsl();
                    if cov.hsl().1 >= 0.08 {
                        assert!(s >= 0.25, "{design:?} {name}: album colour too washed out (s={s})");
                    } else {
                        assert!(s < 0.02, "{design:?} {name}: grey cover gained colour (s={s})");
                    }
                }
            }
            // Own tint strength still varies glass opacity.
            let clear = Palette::album_glass(design, accent, wall, 0.3, rgb(0xd04060));
            let dense = Palette::album_glass(design, accent, wall, 0.95, rgb(0xd04060));
            assert!(dense.tint.0.a > clear.tint.0.a, "{design:?}: tint slider must affect opacity");
            assert_eq!(clear.finish.bevel.is_some(), design == Design::Liquid);
            assert_eq!(clear.finish.drift.is_some(), design == Design::Aurora);
        }
    }
}
