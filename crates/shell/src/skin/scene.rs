//! A single illustration in 1040 × 706 design coordinates. The two glass
//! surfaces sample this same bitmap, including the space between them.
use super::{BackdropKind, Skin};
use crate::views::settings::{narrow, nav_bottom, nav_width, H, W};
use smooth_compose::{Bitmap, Gfx, Painter, TextStyle};
use smooth_core::color::{rgb, Color};
use smooth_core::{rect, Rect};
use std::cell::RefCell;
use std::rc::Rc;
use windows::core::Result;

#[cfg(test)]
thread_local! { static RENDERS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SceneKey {
    kind: BackdropKind,
    dark: bool,
    w: f32,
    h: f32,
    scale: f32,
}

impl Skin {
    pub fn scene(&self, w: f32, h: f32, scale: f32) -> Option<SceneKey> {
        matches!(self.backdrop, BackdropKind::SkyScene | BackdropKind::SeaScene | BackdropKind::TopGlow | BackdropKind::ConsoleScene)
            .then_some(SceneKey { kind: self.backdrop, dark: self.window.dark, w, h, scale })
    }

    pub fn body_halo(&self) -> Option<Color> {
        Some(match (self.backdrop, self.window.dark) {
            (BackdropKind::SkyScene, false) => rgb(0x336a9e).alpha(0.90),
            (BackdropKind::SkyScene, true) => rgb(0x2a3c62).alpha(0.58),
            (BackdropKind::SeaScene, false) => rgb(0xecebdd).alpha(0.78),
            (BackdropKind::SeaScene, true) => rgb(0x203e4a).alpha(0.76),
            _ => return None,
        })
    }

    pub fn header_halo(&self) -> Option<Color> {
        (self.backdrop == BackdropKind::SkyScene).then(|| sky_gradient(self.window.dark)[0].alpha(0.46))
    }

    pub fn scene_text(&self, p: &Painter, text: &str, a: Rect, style: TextStyle) {
        halo_text(p, text, a, style, self.body_halo());
    }

    pub fn section_text(&self, p: &Painter, text: &str, a: Rect, style: TextStyle, compact: bool) {
        let halo = if self.backdrop == BackdropKind::ConsoleScene && !compact {
            Some(if self.window.dark { rgb(0x0a1b4d) } else { rgb(0xeef1f6) }.alpha(0.55))
        } else {
            self.body_halo()
        };
        halo_text(p, text, a, style, halo);
    }
}

impl SceneKey {
    #[cfg(test)]
    pub fn renders() -> usize { RENDERS.get() }

    fn crop(self) -> (f32, f32, f32) {
        let k = (self.w / W).max(self.h / H);
        // Keep the celestial body clear of the buttons and tabs even on a short screen.
        let compact = narrow(self.w, self.h);
        let dx = (W * k - self.w).max(0.0);
        let dx = (dx * 0.5).max(dx - (100.0 * k - 65.0).max(0.0));
        let dy = (112.0 * k - if compact { 78.0 } else { 112.0 }).clamp(0.0, (H * k - self.h).max(0.0));
        (k, dx, dy)
    }

    fn show_lighthouse(self) -> bool {
        let (k, _, dy) = self.crop();
        LIGHTHOUSE_TOP * k - dy >= nav_bottom(self.w, self.h)
    }

    pub fn menu_halo(self, y: f32, selected: bool) -> Option<Color> {
        if !matches!(self.kind, BackdropKind::SkyScene | BackdropKind::SeaScene) { return None; }
        let (k, _, dy) = self.crop();
        let y = (y + dy) / k;
        if self.kind == BackdropKind::SkyScene {
            let [top, mid, bottom] = sky_gradient(self.dark);
            let t = (y / H).clamp(0.0, 1.0);
            let plain = if t < 0.6 { top.mix(mid, t / 0.6) } else { mid.mix(bottom, (t - 0.6) / 0.4) };
            let ink = if self.dark { rgb(0x223353) } else { rgb(0x3371ae) };
            let haze = smoothstep((t - 0.18) / 0.57);
            Some(plain.mix(ink, haze).alpha(0.54 + 0.28 * haze))
        } else if selected || y <= 532.0 {
            None
        } else {
            let tone = if self.dark { rgb(0x203e4a) } else { rgb(0xecebdd) };
            Some(tone.alpha(0.78 * smoothstep((y - 532.0) / 42.0)))
        }
    }

    pub fn in_sidebar(self) -> bool {
        self.kind != BackdropKind::TopGlow
    }

    pub fn image(self, gfx: &Gfx) -> Result<Rc<Bitmap>> {
        #[cfg(test)]
        RENDERS.set(RENDERS.get() + 1);
        let (w, h) = ((self.w * self.scale).ceil() as u32, (self.h * self.scale).ceil() as u32);
        let pixels = gfx.offscreen(w, h, self.scale, |p| match self.kind {
            BackdropKind::TopGlow => top_glow(p, self.dark),
            BackdropKind::ConsoleScene => console_art(p, self),
            _ => {
                let (k, dx, dy) = self.crop();
                p.zoomed(rect(-dx, -dy, W * k, H * k), k, |p| {
                    if self.kind == BackdropKind::SkyScene {
                        sky_art(p, self.dark);
                    } else {
                        sea(p, self.dark, self.show_lighthouse());
                    }
                });
            }
        })?;
        Ok(Bitmap::new(w, h, pixels))
    }
}

pub fn halo_text(p: &Painter, text: &str, a: Rect, style: TextStyle, halo: Option<Color>) {
    if let Some(tone) = halo.filter(|tone| tone.a > 0.0) {
        p.text_with_background(text, a, style, |bounds| draw_halo(p, text, a, bounds, style, tone));
    } else {
        p.text(text, a, style);
    }
}

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(PartialEq)]
struct HaloKey {
    family: String,
    text: String,
    size: (f32, f32),
    scale: f32,
    style: TextStyle,
    tone: Color,
}

thread_local! {
    // Never dropped: the thread ends after the graphics device, and letting go of its bitmaps then crashes.
    static HALOS: RefCell<std::mem::ManuallyDrop<std::collections::VecDeque<(HaloKey, Rc<Bitmap>)>>> =
        const { RefCell::new(std::mem::ManuallyDrop::new(std::collections::VecDeque::new())) };
}

fn draw_halo(p: &Painter, text: &str, layout: Rect, bounds: Rect, style: TextStyle, tone: Color) {
    if bounds.w <= 0.0 || bounds.h <= 0.0 { return; }
    let style = TextStyle { color: Color::WHITE, ..style };
    let key = HaloKey { family: p.text_family(), text: text.into(), size: (layout.w, layout.h), scale: p.scale, style, tone };
    let canvas = bounds.inset(-9.0, -9.0);
    HALOS.with_borrow_mut(|cache| {
        let pair = if let Some(i) = cache.iter().position(|(k, _)| *k == key) {
            cache.remove(i).unwrap()
        } else {
            let (w, h) = ((canvas.w * p.scale).ceil() as u32, (canvas.h * p.scale).ceil() as u32);
            let local = layout.offset(-canvas.x, -canvas.y);
            let Ok(mut pixels) = p.gfx().offscreen(w, h, p.scale, |q| q.text(text, local, style)) else { return };
            soften_glyphs(&mut pixels, w as usize, p.scale, tone);
            (key, Bitmap::new(w, h, pixels))
        };
        let b = &pair.1;
        let dst = rect(canvas.x, canvas.y, b.w as f32 / p.scale, b.h as f32 / p.scale);
        p.image_pane(b, dst, dst, 0.0);
        if cache.len() >= 128 { cache.pop_back(); }
        cache.push_front(pair);
    });
}

fn soften_glyphs(pixels: &mut [u8], w: usize, scale: f32, tone: Color) {
    let radius = (6.0 * scale).ceil() as isize;
    let sigma = (2.1 * scale).max(0.5);
    let mut weights: Vec<_> = (-radius..=radius).map(|d| {
        let x = d as f32 / sigma;
        (-0.5 * x * x).exp()
    }).collect();
    let sum: f32 = weights.iter().sum();
    weights.iter_mut().for_each(|v| *v /= sum);
    let h = pixels.len() / (w * 4);
    let blur = |at: usize, limit: usize, sample: &dyn Fn(usize) -> f32| {
        weights.iter().enumerate().filter_map(|(i, weight)| {
            let n = (at + i).checked_sub(radius as usize)?;
            (n < limit).then(|| weight * sample(n))
        }).sum::<f32>()
    };
    let horizontal: Vec<_> = (0..w * h).map(|i| {
        let row = i / w * w;
        blur(i % w, w, &|x| pixels[(row + x) * 4 + 3] as f32 / 255.0)
    }).collect();
    for (i, glyph) in pixels.chunks_exact_mut(4).enumerate() {
        let x = i % w;
        let soft = blur(i / w, h, &|y| horizontal[y * w + x]);
        let core = glyph[3] as f32 / 255.0;
        let a = (soft * 2.4 + core * 0.75).min(1.0) * tone.a * 255.0;
        glyph.copy_from_slice(&[(tone.b * a).round() as u8, (tone.g * a).round() as u8, (tone.r * a).round() as u8, a.round() as u8]);
    }
}

fn stars(p: &Painter, sky: bool) {
    let mut seed = if sky { 5_u64 } else { 23 };
    let mut rnd = || {
        seed = (seed * 16807) % 2147483647;
        seed as f32 / 2147483647.0
    };
    let color = if sky { Color::WHITE } else { rgb(0xf4ecd8) };
    for _ in 0..if sky { 110 } else { 40 } {
        let (x, y) = if sky { (rnd() * W, rnd() * 400.0) } else { (780.0 + rnd() * 260.0, 70.0 + rnd() * 85.0) };
        let r = if sky { 0.3 } else { 0.4 } + rnd() * 0.8;
        p.circle(x.floor(), y.floor(), r, color.alpha(0.2 + rnd() * if sky { 0.6 } else { 0.5 }));
    }
}

fn sky_gradient(dark: bool) -> [Color; 3] {
    if dark { [0x0a1226, 0x1c2f55, 0x42557f] } else { [0x2468ae, 0x5395d0, 0x97c2e6] }.map(rgb)
}

fn top_glow(p: &Painter, dark: bool) {
    let (top, bg) = if dark { (0x1f6b4a, 0x121212) } else { (0x8fe0b0, 0xffffff) };
    let a = p.area();
    p.fill_gradient_along(a, 0.0, &[(0.0, rgb(top)), (1.0, rgb(bg))], (0.0, 0.0), (0.0, 300.0));
}

fn console_art(p: &Painter, key: SceneKey) {
    let [top, mid, bottom] = if key.dark { [0x12399a, 0x0a1b4d, 0x050d2b] } else { [0xffffff, 0xeef1f6, 0xdbe1ec] }.map(rgb);
    let a = p.area();
    let (dx, dy) = 20.0_f32.to_radians().sin_cos();
    let half = (dx * a.w + dy * a.h) * 0.5;
    p.fill_gradient_along(a, 0.0, &[(0.0, top), (0.45, mid), (1.0, bottom)],
        (a.cx() + dx * half, a.cy() - dy * half), (a.cx() - dx * half, a.cy() + dy * half));
    if narrow(key.w, key.h) { return; }
    let mut seed = 77_u64;
    let mut rnd = || {
        seed = (seed * 16807) % 2147483647;
        seed as f32 / 2147483647.0
    };
    let k = key.w / W;
    let ink = if key.dark { Color::WHITE } else { rgb(0x0070d1) };
    for i in 0..26 {
        let x = (20.0 + (i % 13) as f32 * 82.0 + rnd() * 30.0).floor() * k;
        let y = key.h + ((if i < 13 { 618.0 } else { 664.0 } + rnd() * 26.0).floor() - H) * k;
        let r = (7.0 + rnd() * 7.0) * k;
        // Pale enough for text that scrolls over crossing outlines.
        let alpha = ((0.10 + rnd() * 0.20) * 100.0).round() / 100.0 * 0.6;
        let angle = (rnd() * 50.0 - 25.0).trunc().to_radians();
        if x - r * 1.5 < nav_width(key.w, key.h)
            && y - r * 1.5 < nav_bottom(key.w, key.h) + 4.0 { continue; }
        let (sin, cos) = angle.sin_cos();
        let color = ink.alpha(alpha);
        let line = |points: &[(f32, f32)]| {
            let path: Vec<_> = points.iter().map(|&(u, v)| (x + u * cos - v * sin, y + u * sin + v * cos)).collect();
            p.polyline(&path, color, Some(2.0 * k));
        };
        match i * 7 % 4 {
            0 => p.stroke(rect(x - r, y - r, 2.0 * r, 2.0 * r), r, 2.0 * k, color),
            1 => line(&[(-r, -r), (r, -r), (r, r), (-r, r), (-r, -r)]),
            2 => line(&[(0.0, -r), (r, r * 0.8), (-r, r * 0.8), (0.0, -r)]),
            _ => {
                line(&[(-r, -r), (r, r)]);
                line(&[(r, -r), (-r, r)]);
            }
        }
    }
}

fn sky_art(p: &Painter, dark: bool) {
    let [a, b, c] = sky_gradient(dark);
    p.fill_gradient(p.area(), 0.0, &[(0.0, a), (0.6, b), (1.0, c)], false);
    if dark {
        stars(p, true);
        p.circle(940.0, 112.0, 25.0, rgb(0xeceae2));
        for (x, y, rx, ry) in [(931.0,104.0,8.0,6.0), (946.0,116.0,9.0,7.0), (948.0,99.0,4.0,4.0), (932.0,122.0,4.0,4.0)] {
            let spot = rect(x-rx, y-ry, rx*2.0, ry*2.0);
            p.fill_light(spot, 0.0, spot, &[(0.98, rgb(0xc3c2bd)), (1.0, rgb(0xc3c2bd).alpha(0.0))]);
        }
    } else {
        let gold = rgb(0xffe9a8);
        let sun = rect(840.0, 12.0, 200.0, 200.0);
        p.fill_light(sun, 0.0, sun, &[(0.0, Color::WHITE), (0.24, rgb(0xfff6d8)), (0.30, gold.alpha(0.5)), (1.0, gold.alpha(0.0))]);
    }
    let clouds = clouds(dark);
    p.image_pane(&clouds, p.area(), p.area(), 0.0);
}

// Six octaves of gradient noise. Two design pixels per sample are enough
// even for the last octave, independent of the display scale.
fn clouds(dark: bool) -> Rc<Bitmap> {
    let mut seed = if dark { 4_u64 } else { 8 };
    let gradients: [(f32, f32); 256] = std::array::from_fn(|_| {
        seed = seed * 16807 % 2147483647;
        (seed as f32 * std::f32::consts::TAU / 2147483647.0).sin_cos()
    });
    let smooth = |v: f32| v*v*(3.0-2.0*v);
    let noise = |x: f32, y: f32| {
        let (i, j) = (x as usize, y as usize);
        let (u, v) = (x.fract(), y.fract());
        let dot = |dx: usize, dy: usize| {
            let (gx, gy) = gradients[((i+dx)*37 + (j+dy)*113) & 255];
            gx*(u-dx as f32) + gy*(v-dy as f32)
        };
        let row = |dy| dot(0, dy)*(1.0-smooth(u)) + dot(1, dy)*smooth(u);
        row(0)*(1.0-smooth(v)) + row(1)*smooth(v)
    };
    let mut data = Vec::with_capacity(520 * 353 * 4);
    for j in 0..353 {
        let t = j as f32 / 353.0;
        let mask = if t < 0.5 { 0.25 + 0.3*t } else { 0.4 + (t-0.5)*1.2 };
        for i in 0..520 {
            let mut n = 0.5;
            for k in 0..6 {
                let f = (1 << k) as f32;
                n += noise(i as f32*0.0084*f, j as f32*0.021*f) * 0.5 / f;
            }
            let a = (2.9*n - 1.32).clamp(0.0, 1.0) * mask * if dark { 0.3 } else { 0.82 };
            data.extend_from_slice(&[(a * 255.0) as u8; 4]);
        }
    }
    Bitmap::new(520, 353, data)
}

/// Start point followed by pairs of quadratic control and end points.
fn curve(p: &Painter, color: Color, stroke: Option<f32>, points: &[(f32, f32)]) {
    let mut path = vec![points[0]];
    for pair in points[1..].chunks_exact(2) {
        let (x, y) = *path.last().unwrap();
        let [(u, v), (a, b)] = [pair[0], pair[1]];
        for i in 1..=16 {
            let t = i as f32 / 16.0;
            let f = |x, u, a| (1.0-t)*(1.0-t)*x + 2.0*t*(1.0-t)*u + t*t*a;
            path.push((f(x,u,a), f(y,v,b)));
        }
    }
    p.polyline(&path, color, stroke);
}

const LIGHTHOUSE_TOP: f32 = 652.0 - 93.0;

fn sea(p: &mut Painter, dark: bool, lighthouse: bool) {
    let tone = |a, b| rgb(if dark { a } else { b });
    let waves = if dark { [0x2a5463,0x1f4656,0x163847,0x0d2633] } else { [0x8ccad0,0x5fb0bb,0x3c93a4,0x22708a] }.map(rgb);
    let [far, green, leaf] = if dark { [0x2b4e5a,0x173946,0x0a1c26] } else { [0xa9c9c6,0x5b9a86,0x2f6f62] }.map(rgb);
    let sand = tone(0x3c5a5e, 0xf0d9a6);
    let sun = tone(0xf9e2ad, 0xf6b545);
    p.fill_gradient(p.area(), 0.0, &[(0.0, tone(0x0d2130,0xbfe0e6)), (0.86, tone(0x3a5f69,0xfbeed6))], false);
    if dark { stars(p, false); }
    p.circle(940.0,112.0,26.0,sun);
    if dark {
        for (x,y,r) in [(931.0,105.0,4.0),(948.0,120.0,6.0),(946.0,100.0,3.0)] {
            p.circle(x,y,r,rgb(0xe2c385));
        }
    } else {
        curve(p, rgb(0x17394a), Some(2.0), &[(826.,96.),(835.,87.),(843.,96.),(852.,87.),(860.,96.)]);
        curve(p, rgb(0x17394a), Some(2.0), &[(868.,120.),(875.,113.),(881.,120.),(888.,113.),(894.,120.)]);
    }
    curve(p, far, None, &[(560.,584.),(630.,538.),(688.,564.),(732.,534.),(784.,570.),(797.,577.),(810.,584.)]);
    curve(p, far, None, &[(0.,584.),(40.,554.),(84.,572.),(114.,574.),(128.,584.)]);
    for (i, y) in [580.,606.,634.,664.].into_iter().enumerate() {
        let k = i as f32;
        let mut path = vec![(0.,H)];
        for x in (0..=1044).step_by(4) {
            let x = x as f32;
            path.push((x, y + if i == 0 { 0.0 } else { (x/(20.+k*7.)+k*2.).sin()*(1.+k) }));
        }
        path.push((1044.,H));
        p.polyline(&path, waves[i], None);
        if i != 2 { continue; }
        p.zoomed(rect(560.,672.,1.,1.), 0.62, |p| {
            curve(p, sand, None, &[(-104.,6.),(-60.,-20.),(0.,-22.),(60.,-24.),(110.,6.)]);
            curve(p, green, None, &[(-78.,2.),(-40.,-28.),(4.,-28.),(48.,-28.),(80.,2.)]);
            curve(p, leaf, None, &[(-20.,-22.),(-16.,-52.),(-2.,-70.),(0.,-70.),(2.,-69.),(-9.,-48.),(-13.,-22.)]);
            curve(p, leaf, None, &[(0.,-70.),(-22.,-82.),(-36.,-62.),(-18.,-71.),(0.,-68.),
                (-22.,-65.),(-24.,-46.),(-14.,-60.),(1.,-66.),(-2.,-54.),(7.,-44.),
                (11.,-56.),(5.,-66.),(22.,-64.),(29.,-52.),(29.,-70.),(3.,-70.),
                (19.,-78.),(35.,-68.),(25.,-88.),(0.,-72.)]);
        });
        p.zoomed(rect(760.,664.,1.,1.), 0.9, |p| {
            p.polyline(&[(-15.,0.),(17.,0.),(10.,8.),(-9.,8.)], tone(0x0a1c26,0xc94f38), None);
            p.polyline(&[(0.,-2.),(0.,-40.),(20.,-4.)], tone(0xf4ecd8,0xffffff), None);
            p.polyline(&[(-3.,-4.),(-3.,-32.),(-15.,-4.)], tone(0xb2c4c4,0xffe3c4), None);
        });
        if lighthouse {
            p.inner(rect(108.,652.,1.,1.), |p| {
                curve(p, sand, None, &[(-76.,8.),(-30.,-22.),(8.,-22.),(46.,-22.),(84.,8.)]);
                curve(p, green, None, &[(-50.,4.),(-20.,-30.),(10.,-30.),(40.,-30.),(56.,4.)]);
                p.polyline(&[(8.,-28.),(23.,-28.),(20.,-74.),(11.,-74.)], tone(0xc9d3cd,0xffffff), None);
                let red = rgb(0xd6523c);
                p.polyline(&[(9.6,-46.),(20.6,-46.),(19.8,-57.),(10.4,-57.)], red, None);
                p.fill(rect(10.,-84.,11.,10.), 0., tone(0xffe08a,0xf6b545));
                p.polyline(&[(7.,-83.),(15.5,-93.),(24.,-83.)], red, None);
            });
        }
    }
    for i in 0..6 {
        let w = 44.0 - i as f32 * 5.0;
        let x = 940.0 - w/2.0 + if i%2 == 1 { 7.0 } else { -5.0 };
        p.fill(rect(x,628.0+i as f32*8.0,w,2.6), 1.3, sun.alpha(0.75));
    }
}

/// Small illustrations keep the full horizon and both edges of the scene.
#[derive(Default)]
pub struct Previews(RefCell<Vec<(SceneKey, Rc<Bitmap>)>>);

impl Previews {
    pub fn draw(&self, p: &Painter, s: &Skin, side: Rect, win: Rect, radius: f32) -> bool {
        let Some(key) = s.scene(W, H, (win.h * p.scale / H).max(0.2)) else { return false };
        let mut cache = self.0.borrow_mut();
        let pic = if let Some((_, b)) = cache.iter().find(|(k, _)| *k == key) {
            b
        } else {
            let Ok(b) = key.image(p.gfx()) else { return false };
            if cache.len() >= 4 { cache.remove(0); }
            cache.push((key, b));
            &cache.last().unwrap().1
        };
        let canvas = rect(side.x, side.y, win.right() - side.x, win.h);
        if key.in_sidebar() {
            p.image_pane(pic, canvas, side, radius);
        } else {
            p.fill(side, radius, s.sidebar.tint.0);
        }
        p.image_pane(pic, canvas, win, radius);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::config::SettingsSkin;
    use crate::views::settings::{head_height, inset};

    #[test]
    fn lighthouse_only_when_the_island_clears_the_menu() {
        for dark in [false, true] {
            let key = SceneKey { kind: BackdropKind::SeaScene, dark, w: W, h: H, scale: 1.0 };
            assert!(key.show_lighthouse());
            assert!(!SceneKey { w: 776.0, h: 510.0, ..key }.show_lighthouse());
            assert!(!SceneKey { w: 800.0, h: 600.0, ..key }.show_lighthouse());
        }
    }

    #[test]
    fn shadow_falls_away_from_glyphs_and_leaves_spaces_clear() {
        let w = 48;
        let mut pixels = vec![0; w * 24 * 4];
        for y in 6..18 {
            for x in [9, 10, 11, 34, 35, 36] {
                pixels[(y * w + x) * 4 + 3] = 255;
            }
        }
        let tone = rgb(0xecebdd).alpha(0.78);
        soften_glyphs(&mut pixels, w, 1.0, tone);
        let alpha = |x: usize, y: usize| pixels[(y * w + x) * 4 + 3];
        assert!(alpha(10, 12) >= 190);
        assert!(alpha(7, 12) > alpha(4, 12));
        assert_eq!(alpha(23, 12), 0);
        assert_eq!(alpha(1, 12), 0);
        let wave = rgb(0x22708a);
        let shadow = super::super::over(tone.alpha(f32::from(alpha(10, 12)) / 255.0), wave);
        assert!(rgb(0x456372).contrast(shadow) >= 3.0);
    }

    #[test]
    fn bare_rows_and_sidebars_remain_readable_over_the_scene() -> Result<()> {
        use windows::Win32::System::WinRT::*;
        let _queue = unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let gfx = Gfx::new()?;
        use super::super::{of, over};
        for kind in [SettingsSkin::Green, SettingsSkin::Console] {
            for dark in [false, true] {
                let skin = of(kind, dark, rgb(0xff00ff), [Color::BLACK; 2], 0.62, true, 1.0, true);
                for (w, h) in [(W, H), (776.0, 510.0)] {
                    let key = skin.scene(w, h, 1.0).unwrap();
                    let b = key.image(&gfx)?;
                    let check = |ink: Color, bg: Color, ratio: f32, x, y| {
                        assert!(over(ink, bg).contrast(bg) >= ratio, "{kind:?} dark={dark} ({x},{y}) {ink:?} over {bg:?}");
                    };
                    for y in (0..b.h as usize).step_by(2) {
                        for x in (0..b.w as usize).step_by(3) {
                            let i = (y * b.w as usize + x) * 4;
                            let bg = rgb(u32::from_le_bytes([b.bgra[i], b.bgra[i + 1], b.bgra[i + 2], 0]));
                            if x < nav_width(w, h) as usize && y < nav_bottom(w, h) as usize {
                                let bg = if key.in_sidebar() { bg } else { skin.sidebar.solid };
                                check(skin.nav_ink(false), bg, 4.5, x, y);
                                check(skin.nav_ink(true), over(skin.nav_plate, bg), 4.5, x, y);
                            } else if x >= inset(w, h) as usize {
                                check(skin.window.text, bg, 4.5, x, y);
                                check(skin.window.dim, bg, 3.0, x, y);
                                check(skin.section, bg, 3.0, x, y);
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn scenes_have_no_seams_at_settings_layout_borders() -> Result<()> {
        use windows::Win32::System::WinRT::*;
        let _queue = unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let gfx = Gfx::new()?;
        let pixel = |b: &Bitmap, x: usize, y: usize| {
            let i = (y * b.w as usize + x) * 4;
            [b.bgra[i], b.bgra[i + 1], b.bgra[i + 2]]
        };
        let distance = |a: [u8; 3], b: [u8; 3]| (0..3).map(|i| a[i].abs_diff(b[i])).max().unwrap();
        for kind in [BackdropKind::SkyScene, BackdropKind::SeaScene] {
            let key = SceneKey { kind, dark: false, w: W, h: H, scale: 1.0 };
            let full = key.image(&gfx)?;
            // The compact layout has a different menu, margins and tabs. The
            // art scale is the same, so compare a patch with just its crop moved.
            let short_key = SceneKey { h: 579.0, ..key };
            let short = short_key.image(&gfx)?;
            let (_, _, dy) = short_key.crop();
            let dy = dy as usize;
            let check = |x, y, dx, step_y| {
                let a = pixel(&full, x, y + dy);
                let b = pixel(&short, x, y);
                let expected = distance(a, pixel(&full, x - dx, y + dy - step_y));
                let actual = distance(b, pixel(&short, x - dx, y - step_y));
                assert!(actual <= expected.saturating_add(1), "{kind:?} seam at ({x}, {y})");
                assert!(distance(a, b) <= 1, "{kind:?} layout tint at ({x}, {y})");
            };
            for x in [inset(W, H) as usize, inset(W, short_key.h) as usize, W as usize - 18] {
                for y in (70..short.h as usize-6).step_by(5) {
                    check(x, y, 1, 0);
                }
            }
            let menu = nav_bottom(W, H) as usize - dy;
            let tabs = head_height(W, short_key.h) as usize + 102 - 11;
            for (start, end, boundary) in [(32, 108, menu), (265, 810, tabs), (265, 810, 154 - dy)] {
                for y in boundary - 5..=boundary + 16 {
                    for x in (start..end).step_by(7) {
                        check(x, y, 0, 1);
                    }
                }
            }
        }
        Ok(())
    }
}
