//! The accent editor keeps continuous HSV coordinates until it closes.
use smooth_core::color::{readable, rgb, Color, Palette};
use smooth_core::config::Look;
use smooth_core::Rect;

/// Keep the glass, reflections and wallpaper colours intact. The original
/// palette has already applied the design's own legibility adjustment.
pub fn controls(look: &Look, mut p: Palette) -> Palette {
    let Some(source) = look.custom_accent().filter(|_| !look.accent_locked()) else { return p };
    let base = if p.dark { Color::BLACK } else { Color::WHITE };
    // A neutral also needs to stand apart from the unfilled grey track.
    if source.contrast(base) < 4.5 || source.hsl().1 < 0.2 {
        let track = p.solid.mix(p.track, p.track.a);
        p.accent = control_colour(p.accent, p.dark, track);
        p.on_accent = if p.dark { rgb(0x101014) } else { Color::WHITE };
    }
    p
}

pub fn control_colour(mut c: Color, dark: bool, face: Color) -> Color {
    let (ink, towards) = if dark {
        c = readable(c);
        (rgb(0x14161a), Color::WHITE)
    } else {
        (Color::WHITE, Color::BLACK)
    };
    for _ in 0..24 {
        if c.contrast(face) >= 3.2 && c.contrast(ink) >= 4.5 {
            break;
        }
        c = c.mix(towards, 0.08);
    }
    c
}

pub fn code(text: &str) -> Option<Color> {
    let text = text.trim();
    let digits = text.strip_prefix('#').unwrap_or(text);
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match digits.len() {
        3 => Color::parse(&digits.chars().flat_map(|c| [c, c]).collect::<String>()),
        6 => Color::parse(digits),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel { Field, Hue }

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hsv {
    pub hue: f32,
    pub saturation: f32,
    pub value: f32,
}

impl Hsv {
    pub fn open(look: &Look, current: Color) -> Self {
        let mut hsv = Self::default().from_colour(look.own_colour(current));
        if look.custom_accent().is_none() && look.own_accent.is_empty() && hsv.faint() {
            if hsv.saturation == 0.0 { hsv.hue = 210.0 / 360.0; }
            hsv.saturation = 0.7;
            hsv.value = 0.95;
        }
        hsv
    }

    fn faint(self) -> bool {
        self.saturation < 0.15 || self.value < 0.15
    }

    /// Black has no defined saturation, and neutrals have no defined hue.
    pub fn from_colour(self, c: Color) -> Self {
        let value = c.r.max(c.g).max(c.b);
        let chroma = value - c.r.min(c.g).min(c.b);
        Self {
            hue: if chroma == 0.0 { self.hue } else { c.hsl().0 / 360.0 },
            saturation: if value == 0.0 { self.saturation } else { chroma / value },
            value,
        }
    }

    pub fn pure(self) -> Color {
        Color::from_hsl(self.hue * 360.0, 1.0, 0.5)
    }

    pub fn colour(self) -> Color {
        Color::BLACK.mix(Color::WHITE.mix(self.pure(), self.saturation), self.value)
    }

    pub fn point(self, channel: Channel, r: Rect) -> (f32, f32) {
        match channel {
            Channel::Field => (r.x + self.saturation * r.w, r.y + (1.0 - self.value) * r.h),
            Channel::Hue => (r.x + self.hue * r.w, r.cy()),
        }
    }

    pub fn at(self, channel: Channel, r: Rect, x: f32, y: f32, begin: bool) -> Self {
        let x = ((x - r.x) / r.w).clamp(0.0, 1.0);
        match channel {
            Channel::Field => Self { saturation: x, value: (1.0 - (y - r.y) / r.h).clamp(0.0, 1.0), ..self },
            Channel::Hue => self.with_hue(x, begin),
        }
    }

    pub fn with_hue(mut self, hue: f32, begin: bool) -> Self {
        if begin && self.faint() {
            self.saturation = 0.7;
            self.value = self.value.max(0.9);
        }
        self.hue = hue.clamp(0.0, 1.0);
        self
    }

    pub fn rainbow() -> [(f32, Color); 7] {
        std::array::from_fn(|i| {
            let t = i as f32 / 6.0;
            (t, Color::from_hsl(t * 360.0, 1.0, 0.5))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_codes() {
        for s in ["#aAbBCc", "aabbcc", "#AbC", " abc "] {
            assert_eq!(code(s).unwrap().hex(), "#aabbcc");
        }
        for s in ["", "#", "#a", "##abc", "#abcdef0", "#12x", "+12345", "ééé"] {
            assert_eq!(code(s), None);
        }
    }

    #[test]
    fn hsv_round_trip_and_neutrals() {
        for hex in ["#000000", "#ffffff", "#808080", "#209431", "#de028a", "#7800ff", "#010203"] {
            assert_eq!(Hsv::default().from_colour(code(hex).unwrap()).colour().hex(), hex);
        }
        let hsv = Hsv::default().from_colour(code("#369").unwrap());
        for grey in [Color::WHITE, code("#555").unwrap()] {
            assert_eq!(hsv.from_colour(grey).hue, hsv.hue);
        }
        assert_eq!(Hsv { value: hsv.value, ..hsv.from_colour(Color::BLACK) }, hsv);
        let r = smooth_core::rect(0., 0., 1., 1.);
        let (x, y) = hsv.point(Channel::Field, r);
        let grey = hsv.at(Channel::Field, r, 0., y, true);
        assert_eq!(grey.saturation, 0.0);
        assert_eq!(grey.at(Channel::Field, r, x, y, false), hsv);
        let red = hsv.with_hue(1.0, false).at(Channel::Field, r, 1., 0., true);
        assert_eq!(red.colour().hex(), "#ff0000");
        assert_eq!(red.hue, 1.0);
    }

    #[test]
    fn field_and_hue_map_back_to_the_pointer_and_clamp() {
        use Channel::*;
        let r = smooth_core::rect(30.0, 50.0, 300.0, 190.0);
        let hsv = Hsv::default().from_colour(rgb(0x00ff00));
        for (x, y, s, v, hex) in [
            (30., 50., 0., 1., "#ffffff"), (330., 50., 1., 1., "#00ff00"),
            (30., 240., 0., 0., "#000000"), (330., 240., 1., 0., "#000000"),
            (180., 145., 0.5, 0.5, "#408040"),
        ] {
            let h = hsv.at(Field, r, x, y, true);
            assert_eq!((h.saturation, h.value, h.hue), (s, v, hsv.hue));
            assert_eq!(h.point(Field, r), (x, y));
            assert_eq!(h.colour().hex(), hex);
        }
        for (x, y, edge) in [(-50., 400., (30., 240.)), (450., -30., (330., 50.))] {
            assert_eq!(hsv.at(Field, r, x, y, false).point(Field, r), edge);
            assert_eq!(hsv.at(Hue, r, x, y, false).point(Hue, r), (edge.0, r.cy()));
        }
    }

    #[test]
    fn vivid_start_only_for_new_faint_colours() {
        let mut look = Look::default();
        look.accent.clear();
        for (c, hue) in [(0x555555, 210.), (0xf0ffff, 180.), (0x001100, 120.), (0, 210.)] {
            let h = Hsv::open(&look, rgb(c));
            assert_eq!(h, Hsv { hue: hue / 360., saturation: 0.7, value: 0.95 });
        }
        let c = rgb(0x356789);
        assert_eq!(Hsv::open(&look, c).colour().hex(), c.hex());
        look.accent = "#555555".into();
        assert_eq!(Hsv::open(&look, c).colour().hex(), "#555555");
        look.use_preset("windows");
        assert_eq!(Hsv::open(&look, c).colour().hex(), "#555555");
    }

    #[test]
    fn hue_is_always_pure_but_only_lifts_faint_colours_on_press() {
        let grey = Hsv::default().from_colour(rgb(0x888888));
        for ((t, c), hex) in Hsv::rainbow().into_iter().zip(["#ff0000", "#ffff00", "#00ff00", "#00ffff", "#0000ff", "#ff00ff", "#ff0000"]) {
            let h = grey.with_hue(t, false);
            assert_eq!(c.hex(), hex);
            assert_eq!(h.pure().hex(), hex);
            assert_eq!(h.colour().hex(), "#888888");
        }
        for (c, v) in [(0x888888, 0.9), (0xffffee, 1.0), (0x120000, 0.9), (0, 0.9)] {
            let h = grey.from_colour(rgb(c)).with_hue(0.5, true);
            assert_eq!(h, Hsv { hue: 0.5, saturation: 0.7, value: v });
        }
        let edge = Hsv { hue: 0.5, saturation: 0.15, value: 0.15 };
        assert_eq!(edge.with_hue(0.5, true), edge);
    }
}
