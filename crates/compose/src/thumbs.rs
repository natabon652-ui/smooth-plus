//! Live pictures of other windows, drawn by the window manager on top of everything else in ours.
use smooth_motion::{Animated, Spring};
use smooth_shapes::{rect, Rect};
use std::ffi::c_void;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::*;
use windows_numerics::Matrix3x2;

type Shared = unsafe extern "system" fn(HWND, HWND, u32, *const DWM_THUMBNAIL_PROPERTIES, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;

/// Not in the documentation, but what the system's own window switcher is made of. Without it
/// the pictures still work, only their corners are square.
fn shared() -> Option<Shared> {
    unsafe {
        let f = GetProcAddress(GetModuleHandleW(w!("dwmapi.dll")).ok()?, PCSTR(147 as _))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, Shared>(f))
    }
}

struct Tree {
    dev: IDCompositionDesktopDevice,
    root: IDCompositionVisual2,
    _target: IDCompositionTarget,
}

/// What we hand to the window manager ourselves is seen about this much earlier, in seconds, than what the compositor
/// of our glass hands over. The pictures wait for their card.
const EARLY: f32 = 0.015;

/// The pictures of one card. They move and fade with it as a whole.
struct Group {
    host: IDCompositionVisual2,
    pics: Vec<Pic>,
}

/// Where the pictures of a new card come from: a point it grows out of, or a card that was `(x, y)` further on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    Point(f32, f32),
    Shift(f32, f32),
}

pub struct Thumbs {
    win: HWND,
    tree: Option<Tree>,
    host: Option<IDCompositionVisual2>,
    scale: Animated,
    shown: Vec<Pic>,
    leaving: Vec<(Group, Instant)>,
}

struct Pic {
    source: isize,
    /// The place it was given, and the part of it that it fills.
    at: Rect,
    fills: Rect,
    k: f32,
    id: isize,
    /// Only with rounded corners.
    page: Option<IDCompositionVisual2>,
}

impl Thumbs {
    pub fn new(win: isize) -> Thumbs {
        Thumbs { win: HWND(win as _), tree: None, host: None, scale: Animated::new(1.0), shown: vec![], leaving: vec![] }
    }
    fn tree(&mut self) -> Option<&Tree> {
        if self.tree.is_none() {
            self.tree = unsafe {
                (|| -> Result<Tree> {
                    let dev: IDCompositionDesktopDevice = DCompositionCreateDevice2(None)?;
                    let _target = dev.CreateTargetForHwnd(self.win, true)?;
                    let root = dev.CreateVisual()?;
                    _target.SetRoot(&root)?;
                    Ok(Tree { dev, root, _target })
                })()
                .ok()
            };
        }
        self.tree.as_ref()
    }
    fn host(&mut self) -> Option<IDCompositionVisual2> {
        if self.host.is_none() {
            let t = self.tree()?;
            let host = unsafe {
                let host = t.dev.CreateVisual().ok()?;
                t.root.AddVisual(&host, false, None).ok()?;
                host
            };
            self.host = Some(host);
            self.scale = Animated::new(1.0);
        }
        self.host.clone()
    }
    pub fn is_empty(&self) -> bool {
        self.shown.is_empty()
    }
    pub fn active(&self) -> bool {
        !self.shown.is_empty() || !self.leaving.is_empty()
    }
    /// Show the pictures of a card that has just opened, or has just gone over to another program, moving with it.
    /// `false`: that cannot be done here, so they had better wait until the card has come to rest.
    pub fn enter(&mut self, list: &[(isize, Rect)], radius: f32, way: Way, on: Option<Spring>, time: Duration, delay: Duration) -> bool {
        let Some(on) = on.filter(|_| !time.is_zero()) else { return false };
        if !self.shown.is_empty()
            || shared().is_none()
            || list.iter().any(|(src, _)| unsafe { windows::Win32::UI::WindowsAndMessaging::IsIconic(HWND(*src as _)).as_bool() })
        {
            return false;
        }
        if let (Some(old), Some(t)) = (self.host.take(), &self.tree) {
            unsafe {
                let _ = t.root.RemoveVisual(&old);
            }
        }
        let Some(host) = self.host() else { return false };
        let now = Instant::now();
        let mut go = Animated::new(if matches!(way, Way::Point(..)) { 0.0 } else { 1.0 });
        go.go(now, 1.0, Some(on));
        self.scale = go;
        let span = on.settle(0.0005);
        let place = move |t: f32| match way {
            Way::Point(x, y) => {
                let s = if t >= span { 1.0 } else { go.value(now + Duration::from_secs_f32(t)) };
                (s, x * (1.0 - s), y * (1.0 - s))
            }
            Way::Shift(x, y) => {
                let left = if t >= span { 0.0 } else { on.sample(1.0, 0.0, 0.0, t).0 };
                (1.0, x * left, y * left)
            }
        };
        let (time, wait) = (time.as_secs_f32(), delay.as_secs_f32());
        let ok = self.tree.as_ref().is_some_and(|t| t.ride(&host, span + EARLY, |t| place((t - EARLY).max(0.0)), wait + time + EARLY, |t| ease((t - EARLY - wait) / time)).is_ok());
        if !ok {
            self.drop_shown();
            return false;
        }
        // What stays without a visual of its own would lie there at full size at once.
        self.show(list, radius);
        if (!list.is_empty() && self.shown.is_empty()) || self.shown.iter().any(|p| p.page.is_none()) {
            self.drop_shown();
            return false;
        }
        true
    }
    /// The card goes: back into the point it came out of, or only what was on it. Its pictures go with it.
    pub fn leave(&mut self, to: Option<(f32, f32)>, on: Option<Spring>, time: Duration) {
        if self.shown.is_empty() {
            return;
        }
        let smooth = !time.is_zero() && (to.is_none() || on.is_some()) && self.shown.iter().all(|p| p.page.is_some());
        let (Some(host), Some(t), true) = (self.host.clone(), &self.tree, smooth) else { return self.drop_shown() };
        let now = Instant::now();
        let mut go = self.scale;
        if to.is_some() {
            go.go(now, 0.0, on);
        }
        let (x, y) = to.unwrap_or_default();
        let still = to.is_none();
        let time = time.as_secs_f32();
        // As `Glass::shrink_to` fades.
        let wait = if still { 0.0 } else { time / 3.0 };
        let place = |t: f32| {
            let s = if still { 1.0 } else { go.value(now + Duration::from_secs_f32(t)) };
            (s, x * (1.0 - s), y * (1.0 - s))
        };
        if t.ride(&host, time, place, time, |t| 1.0 - ease((t - wait) / (time - wait))).is_err() {
            return self.drop_shown();
        }
        self.host = None;
        let pics = std::mem::take(&mut self.shown);
        self.leaving.push((Group { host, pics }, now + Duration::from_secs_f32(time)));
        self.commit();
    }
    /// Let go of what has faded away. Returns when to call again.
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let (gone, stay): (Vec<_>, Vec<_>) = std::mem::take(&mut self.leaving).into_iter().partition(|(_, t)| now >= *t);
        self.leaving = stay;
        if !gone.is_empty() {
            gone.into_iter().for_each(|(g, _)| self.drop_group(g));
            self.commit();
        }
        self.leaving.iter().map(|(_, t)| *t).min()
    }
    fn commit(&self) {
        if let Some(t) = &self.tree {
            unsafe {
                let _ = t.dev.Commit();
            }
        }
    }
    fn drop_group(&self, g: Group) {
        for p in g.pics {
            self.drop_pic(p, Some(&g.host));
        }
        if let Some(t) = &self.tree {
            unsafe {
                let _ = t.root.RemoveVisual(&g.host);
            }
        }
    }
    /// Stop any movement on the open card's pictures without recreating them.
    pub fn still(&mut self) {
        if let Some(host) = &self.host {
            unsafe {
                let _ = host.SetTransform(None);
                let _ = host.SetEffect(None);
            }
            self.scale = Animated::new(1.0);
            self.commit();
        }
    }
    /// The pictures of the open card, and with them how it moved.
    pub fn drop_shown(&mut self) {
        if self.shown.is_empty() && self.host.is_none() {
            return;
        }
        let pics = std::mem::take(&mut self.shown);
        match self.host.take() {
            Some(host) => self.drop_group(Group { host, pics }),
            None => pics.into_iter().for_each(|p| self.drop_pic(p, None)),
        }
        self.commit();
    }
    /// Show exactly these windows at these places, in pixels of our window. Each is fitted inside its place.
    pub fn show(&mut self, list: &[(isize, Rect)], radius: f32) {
        if self.shown.len() == list.len() && self.shown.iter().zip(list).all(|(a, b)| a.source == b.0 && a.at == b.1) {
            return;
        }
        let mut old = std::mem::take(&mut self.shown);
        for (source, at) in list {
            // Starting over makes it blink, so one that has only moved is moved. Rounding to whole
            // pixels may have changed its size by one.
            let same = |p: &Pic| p.source == *source && (p.at.w - at.w).abs() < 1.5 && (p.at.h - at.h).abs() < 1.5;
            let pic = match old.iter().position(same) {
                Some(i) => Some(old.remove(i).moved(*at)),
                None => self.add(*source, *at, radius),
            };
            self.shown.extend(pic);
        }
        for p in old {
            self.drop_pic(p, self.host.as_ref());
        }
        self.commit();
    }
    pub fn clear(&mut self) {
        for (g, _) in std::mem::take(&mut self.leaving) {
            self.drop_group(g);
        }
        self.drop_shown();
    }
    fn drop_pic(&self, p: Pic, host: Option<&IDCompositionVisual2>) {
        unsafe {
            let _ = DwmUnregisterThumbnail(p.id);
            if let (Some(v), Some(host)) = (p.page, host) {
                let _ = host.RemoveVisual(&v);
            }
        }
    }
    fn add(&mut self, src: isize, at: Rect, radius: f32) -> Option<Pic> {
        let win = self.win;
        let source = HWND(src as _);
        unsafe {
            let plain = DwmRegisterThumbnail(win, source).ok()?;
            let size = DwmQueryThumbnailSourceSize(plain).unwrap_or_default();
            if size.cx <= 0 || size.cy <= 0 {
                let _ = DwmUnregisterThumbnail(plain);
                return None;
            }
            let (w, h) = (size.cx as f32, size.cy as f32);
            let k = (at.w / w).min(at.h / h).min(1.0);
            let q = at.center((w * k).round(), (h * k).round());
            let q = rect(q.x.round(), q.y.round(), q.w, q.h);
            let whole = RECT { left: 0, top: 0, right: size.cx, bottom: size.cy };
            // The live shared visual can be empty for an iconic window.
            // Use the ordinary DWM thumbnail with its retained frame instead.
            if windows::Win32::UI::WindowsAndMessaging::IsIconic(source).as_bool() {
                let pic = Pic { source: src, at, fills: q, k, id: plain, page: None };
                pic.put();
                return Some(pic);
            }
            if let (Some(f), Some(host), Some(t)) = (shared(), self.host(), &self.tree) {
                const ENABLE_3D: u32 = 0x400_0000;
                let p = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | ENABLE_3D,
                    rcDestination: whole,
                    rcSource: whole,
                    opacity: 255,
                    fVisible: true.into(),
                    ..Default::default()
                };
                let (mut v, mut id) = (std::ptr::null_mut(), 0isize);
                if f(win, source, 2, &p, t.dev.as_raw(), &mut v, &mut id).is_ok() && !v.is_null() {
                    let v = IUnknown::from_raw(v);
                    if let Ok(page) = place(t, &host, &v, q, k, (w, h), radius) {
                        let _ = DwmUnregisterThumbnail(plain);
                        return Some(Pic { source: src, at, fills: q, k, id, page: Some(page) });
                    }
                    let _ = DwmUnregisterThumbnail(id);
                }
            }
            let p = Pic { source: src, at, fills: q, k, id: plain, page: None };
            p.put();
            Some(p)
        }
    }
}

/// The curve of `glass::ease`: how far it is after a part of the time.
fn ease(x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let at = |t: f32, a: f32, b: f32| 3.0 * (1.0 - t) * (1.0 - t) * t * a + 3.0 * (1.0 - t) * t * t * b + t * t * t;
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..24 {
        let t = (lo + hi) / 2.0;
        if at(t, 0.16, 0.3) < x { lo = t } else { hi = t }
    }
    at((lo + hi) / 2.0, 1.0, 1.0)
}

impl Tree {
    /// The window manager moves it by itself, as it does our glass: straight pieces of 4 ms.
    fn curve(&self, length: f32, f: impl Fn(f32) -> f32) -> Result<IDCompositionAnimation> {
        const STEP: f32 = 0.004;
        unsafe {
            let a = self.dev.CreateAnimation()?;
            let n = (length / STEP).ceil().max(1.0) as usize;
            let mut from = f(0.0);
            for i in 0..n {
                let to = f((i + 1) as f32 * STEP);
                a.AddCubic(i as f64 * STEP as f64, from, (to - from) / STEP, 0.0, 0.0)?;
                from = to;
            }
            a.End(n as f64 * STEP as f64, from)?;
            Ok(a)
        }
    }
    /// `place`: scale and offset after so many seconds, `light`: opacity.
    fn ride(&self, v: &IDCompositionVisual2, length: f32, place: impl Fn(f32) -> (f32, f32, f32), fades: f32, light: impl Fn(f32) -> f32) -> Result<()> {
        unsafe {
            let m = self.dev.CreateMatrixTransform()?;
            m.SetMatrix(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 })?;
            let k = self.curve(length, |t| place(t).0)?;
            m.SetMatrixElement(0, 0, &k)?;
            m.SetMatrixElement(1, 1, &k)?;
            m.SetMatrixElement(2, 0, &self.curve(length, |t| place(t).1)?)?;
            m.SetMatrixElement(2, 1, &self.curve(length, |t| place(t).2)?)?;
            v.SetTransform(&m)?;
            let e = self.dev.CreateEffectGroup()?;
            e.SetOpacity(&self.curve(fades, light)?)?;
            v.SetEffect(&e)
        }
    }
}

impl Pic {
    fn moved(mut self, at: Rect) -> Pic {
        self.fills = self.fills.offset(at.x - self.at.x, at.y - self.at.y);
        self.at = at;
        self.put();
        self
    }
    fn put(&self) {
        let q = self.fills;
        unsafe {
            let _ = match &self.page {
                Some(v) => v.SetTransform2(&Matrix3x2 { M11: self.k, M12: 0.0, M21: 0.0, M22: self.k, M31: q.x, M32: q.y }),
                None => {
                    let to = RECT { left: q.x as i32, top: q.y as i32, right: q.right() as i32, bottom: q.bottom() as i32 };
                    let p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION, rcDestination: to, fVisible: true.into(), ..Default::default() };
                    DwmUpdateThumbnailProperties(self.id, &p)
                }
            };
        }
    }
}

fn place(t: &Tree, host: &IDCompositionVisual2, v: &IUnknown, at: Rect, k: f32, size: (f32, f32), radius: f32) -> Result<IDCompositionVisual2> {
    unsafe {
        let v: IDCompositionVisual2 = v.cast()?;
        let clip = t.dev.CreateRectangleClip()?;
        clip.SetLeft2(0.0)?;
        clip.SetTop2(0.0)?;
        clip.SetRight2(size.0)?;
        clip.SetBottom2(size.1)?;
        let q = radius / k;
        clip.SetTopLeftRadiusX2(q)?;
        clip.SetTopLeftRadiusY2(q)?;
        clip.SetTopRightRadiusX2(q)?;
        clip.SetTopRightRadiusY2(q)?;
        clip.SetBottomLeftRadiusX2(q)?;
        clip.SetBottomLeftRadiusY2(q)?;
        clip.SetBottomRightRadiusX2(q)?;
        clip.SetBottomRightRadiusY2(q)?;
        let page = t.dev.CreateVisual()?;
        page.SetTransform2(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: at.x, M32: at.y })?;
        page.SetClip(&clip)?;
        page.AddVisual(&v, false, None)?;
        host.AddVisual(&page, false, None)?;
        Ok(page)
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_matches_the_cubic_bezier() {
        assert_eq!(ease(-0.5), 0.0);
        assert_eq!(ease(0.0), 0.0);
        assert_eq!(ease(1.0), 1.0);
        assert_eq!(ease(1.5), 1.0);
        let bezier = |t: f32, a: f32, b: f32| 3.0 * (1.0 - t) * (1.0 - t) * t * a + 3.0 * (1.0 - t) * t * t * b + t * t * t;
        let mut prev = -1.0f32;
        for i in 0..=100 {
            let t = i as f32 / 100.0;
            let x = bezier(t, 0.16, 0.3);
            let y = bezier(t, 1.0, 1.0);
            let got = ease(x);
            assert!((got - y).abs() < 1e-5, "t={t} x={x} got={got} want={y}");
            assert!(got >= prev, "not monotone at x={x}: {got} < {prev}");
            prev = got;
        }
        let mut prev = 0.0f32;
        for i in 1..=100 {
            let x = i as f32 / 100.0;
            let got = ease(x);
            assert!(got > prev, "did not grow at x={x}: {got} <= {prev}");
            prev = got;
        }
    }
}
