//! Recognition uses only premultiplied BGRA, including the alpha channel.
use smooth_platform::image::{self, Pixels};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sign {
    Idle,
    Unread,
    Connected,
    Speaking,
    Muted,
    Deafened,
}
use Sign::*;

const SIGNS: [Sign; 6] = [Idle, Unread, Connected, Speaking, Muted, Deafened];

#[derive(Default)]
pub struct Samples(Vec<(Sign, Pixels)>);

impl Samples {
    pub fn load(app: &Path) -> Self {
        let mut samples = Vec::new();
        for module in std::fs::read_dir(app.join("modules")).into_iter().flatten().flatten() {
            if !module.file_name().to_string_lossy().starts_with("discord_desktop_core-") {
                continue;
            }
            let dir = module.path().join(r"discord_desktop_core\app\images\systemtray\win32");
            for file in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let name = file.file_name();
                let Some(stem) = name.to_str().and_then(|n| n.strip_suffix(".png")) else { continue };
                let sign = match stem.split('@').next().unwrap() {
                    "tray" => Idle,
                    "tray-unread" => Unread,
                    "tray-connected" => Connected,
                    "tray-speaking" => Speaking,
                    "tray-muted" => Muted,
                    "tray-deafened" => Deafened,
                    _ => continue,
                };
                if let Ok(p) = image::load(&file.path().to_string_lossy(), 128) {
                    if valid(&p) {
                        samples.push((sign, p));
                    }
                }
            }
        }
        Self(samples)
    }

    pub fn read(&self, icon: &Pixels) -> Option<Sign> {
        if !valid(icon) {
            return None;
        }
        let mut scores = Vec::with_capacity(SIGNS.len());
        for sign in SIGNS {
            let Some((_, sample)) = self.0.iter().filter(|(s, _)| *s == sign).min_by_key(|(_, p)| p.w.abs_diff(icon.w)) else {
                return features(icon);
            };
            let n = sample.w.min(icon.w);
            let a = icon.shrink(n, n);
            let b = sample.shrink(n, n);
            let mse = a.bgra.iter().zip(&b.bgra).map(|(&x, &y)| (x as f32 - y as f32).powi(2)).sum::<f32>() / a.bgra.len() as f32;
            scores.push((mse, sign));
        }
        scores.sort_by(|a,b| a.0.total_cmp(&b.0));
        let (best, sign) = scores[0];
        // Never try the heuristic to break a tie between real samples.
        (best < 36.0 * 36.0 && best + 4.0 < scores[1].0 * 0.75).then_some(sign)
    }
}

fn valid(p: &Pixels) -> bool {
    (12..=256).contains(&p.w) && p.w == p.h && p.bgra.len() == (p.w * p.h * 4) as usize
}

// Fallback for installs without readable artwork. Require positive evidence for
// each shape. In particular a red blob or a diagonal alone is not a muted mic.
fn features(p: &Pixels) -> Option<Sign> {
    let n = p.w as usize;
    let area = n * n;
    let (mut green, mut level, mut ring, mut corners, mut veil) = (0, 0, 0, 0, 0);
    let (mut white, mut middle, mut sides, mut logo) = (0, 0, 0, 0);
    let (mut red, mut diagonal, mut ends, mut dots) = (0, [0; 2], [0u8; 2], [0; 4]);
    for (i, &[b,g,r,a]) in p.bgra.as_chunks::<4>().0.iter().enumerate() {
        // Development draws a quiet call as a green ring around a see-through green disc.
        if (60..120).contains(&a) && g > r.saturating_add(12) && g > b.saturating_add(6) { veil += 1; }
        if a < 120 { continue }
        let x = (i % n) as f32 + 0.5;
        let y = (i / n) as f32 + 0.5;
        let (x,y) = (x / n as f32, y / n as f32);
        let (dx,dy) = ((x-0.5).abs(), (y-0.5).abs());
        let d = dx*dx + dy*dy;
        if g > r.saturating_add(32) && g > b.saturating_add(15) {
            green += 1;
            level += g as usize * 255 / a as usize;
            ring += (d > 0.11 && d < 0.25) as usize;
            corners += (d > 0.30) as usize;
        } else if r > 120 && r > g.saturating_add(65) && r > b.saturating_add(45) {
            red += 1;
            if dx > 0.11 && dy > 0.11 {
                dots[(x > 0.5) as usize + 2 * (y > 0.5) as usize] += 1;
            }
            for (j,v) in [y,1.0-y].into_iter().enumerate() {
                if (x-v).abs() < 0.21 {
                    diagonal[j] += 1;
                    if x < 0.32 { ends[j] |= 1; }
                    if x > 0.68 { ends[j] |= 2; }
                }
            }
        } else if r.min(g).min(b) > a.saturating_sub(42) {
            white += 1;
            middle += (dx < 0.145 && y > 0.26 && y < 0.68) as usize;
            sides += (dx > 0.22 && y > 0.50 && y < 0.90) as usize;
        } else if b > r.saturating_add(45) && b > g.saturating_add(35) {
            logo += 1;
        }
    }
    if green > area / 4 && ring > area / 10 && corners < area / 40 && red == 0 {
        return Some(if level / green >= 165 { Speaking } else { Connected });
    }
    if veil > area / 5 && ring > area / 10 && corners < area / 40 && red == 0 {
        return Some(Connected);
    }
    let body = white + logo;
    if green == 0 && body > area / 6 && body < area * 9 / 10 {
        if red == 0 && (logo > area / 12 || (sides > area/30 && middle > area/25)) {
            return Some(Idle);
        }
        if red >= area / 50 && red < area / 5 && dots.iter().any(|d| d * 5 >= red * 4) {
            return Some(Unread);
        }
    }
    if red >= area / 36 && red < area / 4 && white > area / 14 && white < area / 2
        && (0..2).any(|j| ends[j] == 3 && diagonal[j] * 10 >= red * 7) {
        if middle > area / 35 && middle * 2 > sides { return Some(Muted); }
        if sides > area / 20 && middle < area / 60 { return Some(Deafened); }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(sign: Sign, n: u32) -> Pixels {
        let mut bgra = Vec::new();
        for i in 0..n*n {
            let x = ((i%n) as f32 + 0.5)/n as f32;
            let y = ((i/n) as f32 + 0.5)/n as f32;
            let (dx,dy) = ((x-0.5).abs(), y-0.5);
            let d = dx.hypot(dy);
            let white = [255;4];
            let pixel = match sign {
                Unread if (x-0.81).hypot(y-0.81) < 0.14 => [70,55,225,255],
                Idle | Unread if d < 0.44 => [233,101,88,255],
                Connected | Speaking if d < 0.47 => [65,if sign == Speaking {222} else {145},27,255],
                Muted | Deafened if (x+y-1.0).abs()<0.11 && d<0.56 => [70,55,225,255],
                Muted if dx<0.13 && y>0.08 && y<0.9 || (d-0.30).abs()<0.05 && dy>0.0 => white,
                Deafened if (d-0.38).abs()<0.06 && dy<0.0 || dx>0.25 && dx<0.44 && (0.45..0.84).contains(&y) => white,
                _ => [0;4],
            };
            bgra.extend(pixel);
        }
        Pixels { w:n, h:n, bgra }
    }

    #[test]
    fn all_sizes_with_and_without_samples() {
        for n in [16,20,24,32] {
            let mut book = Samples(SIGNS.map(|s| (s,draw(s,n))).into());
            for sign in SIGNS {
                let p = draw(sign,n);
                assert_eq!(book.read(&p), Some(sign));
                assert_eq!(Samples::default().read(&p), Some(sign), "{sign:?} {n}");
            }
            for fill in [0,127,255] {
                let unknown = Pixels {w:n,h:n,bgra:vec![fill;(n*n*4) as usize]};
                assert_eq!(book.read(&unknown),None);
                assert_eq!(Samples::default().read(&unknown),None);
            }
            book.0[5].1 = draw(Muted,n);
            assert_eq!(book.read(&draw(Muted,n)), None);
        }
    }

    #[test]
    fn a_quiet_call_in_development() {
        for n in [16,20,22,24,32,48] {
            let mut p = draw(Connected,n);
            for (i,px) in p.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (x,y) = (((i as u32%n) as f32+0.5)/n as f32-0.5, ((i as u32/n) as f32+0.5)/n as f32-0.5);
                let d = x.hypot(y);
                // Premultiplied: a solid ring, and a disc of the same green at 40 %.
                *px = if d >= 0.45 { [0;4] } else if d > 0.36 { [66,99,38,180] } else { [52,72,27,102] };
            }
            assert_eq!(Samples::default().read(&p),Some(Connected),"{n}");
        }
    }

    /// Pictures taken out of an installed program: `SMOOTH_DISCORD_ICONS` is a folder of `<sign>-<n>.png`.
    #[test]
    #[ignore = "needs pictures of an installed Discord"]
    fn development_pictures() {
        use windows::Win32::System::Com::*;
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap(); }
        let mut wrong = vec![];
        let mut n = 0;
        for f in std::fs::read_dir(std::env::var_os("SMOOTH_DISCORD_ICONS").unwrap()).unwrap().flatten() {
            let name = f.file_name().to_string_lossy().to_lowercase();
            let Some(want) = SIGNS.into_iter().find(|s| name.starts_with(&format!("{s:?}-").to_lowercase())) else { continue };
            let got = features(&image::load(&f.path().to_string_lossy(), 256).unwrap());
            n += 1;
            if got != Some(want) { wrong.push(format!("{name}: {got:?}")); }
        }
        assert!(n > 0 && wrong.is_empty(), "{n} {wrong:?}");
    }

    #[test]
    fn installed_tray_pngs() {
        use windows::Win32::System::Com::*;
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap(); }
        let root = std::env::var_os("LOCALAPPDATA").unwrap();
        let mut tested = 0;
        for client in ["Discord","DiscordPTB","DiscordCanary"] {
            for dir in std::fs::read_dir(Path::new(&root).join(client)).into_iter().flatten().flatten() {
                if !dir.file_name().to_string_lossy().starts_with("app-") { continue; }
                let book = Samples::load(&dir.path());
                if book.0.is_empty() { continue; }
                for sign in SIGNS {
                    assert!(book.0.iter().any(|(s,_)| *s == sign));
                }
                for (s,p) in &book.0 {
                    assert_eq!(book.read(p),Some(*s),"{s:?} {}px",p.w);
                    tested += 1;
                }
            }
        }
        eprintln!("Discord tray PNGs checked: {tested}");
        unsafe { CoUninitialize(); }
    }
}
