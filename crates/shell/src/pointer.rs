//! Some games still warp the cursor to the centre every frame after losing focus.
//! Observe first. Only if that actually happens, move a one-pixel clip with the mouse.
use smooth_platform::util;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::OnceLock;
use windows::core::HSTRING;
use windows::Win32::Foundation::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

type Point = (i32, i32);
type Bounds = (i32, i32, i32, i32);

// Remember the game when our own window takes focus. Zero is transient during
// a switch: suspend the hook then, but keep the identity for the next activation.
pub fn source(previous: isize, front: isize, ours: bool, game: impl FnOnce() -> bool) -> isize {
    if front == 0 || ours { previous } else if game() { front } else { 0 }
}

// A revealed bar or a tooltip alone does not count. A window being dragged
// out of a preview still needs the pointer after the preview folds away.
pub fn needed(shown: &crate::overlay::Shown, desk_left: bool) -> bool {
    shown.panel.is_some() || shown.menu.is_some() || shown.cargo.is_some()
        || shown.desk.is_some() && !shown.desk_off && !desk_left
}

fn inside((x, y): Point, (l, t, r, b): Bounds) -> Point {
    (x.clamp(l, r - 1), y.clamp(t, b - 1))
}

fn nearest(p: Point, screens: &[Bounds]) -> Point {
    screens.iter().map(|&r| inside(p, r)).min_by_key(|&(x, y)| {
        let dx = x as i128 - p.0 as i128;
        let dy = y as i128 - p.1 as i128;
        dx * dx + dy * dy
    }).unwrap_or(p)
}

#[derive(Default)]
struct Motion {
    expected: Option<Point>,
    target: Point,
    last: [Option<u32>; 2],
    held: Option<Point>,
}

impl Motion {
    fn pulled(&mut self, p: Point, time: u32) -> bool {
        if self.target.0.abs_diff(p.0) > 2 || self.target.1.abs_diff(p.1) > 2 {
            self.last = [None; 2];
        }
        if self.last[1].is_none_or(|t| time.wrapping_sub(t) > 300) {
            self.target = p;
        }
        let repeated = self.last[0].is_some_and(|t| time.wrapping_sub(t) <= 300);
        self.last = [self.last[1], Some(time)];
        repeated
    }

    // The hook runs BEFORE Windows applies this step. Between two steps the cursor
    // should be exactly where we passed it on, except at a screen or clip edge.
    fn step(&mut self, now: Point, next: Point, time: u32, screens: &[Bounds], clip: impl FnOnce() -> Option<Bounds>) -> Option<Point> {
        let at = match self.held {
            Some(p) => p,
            None => {
                let expected = self.expected.replace(nearest(next, screens))?;
                if now == expected || clip().is_some_and(|r| r.0 < r.2 && r.1 < r.3 && inside(expected, r) == now) || !self.pulled(now, time) {
                    return None;
                }
                now
            }
        };
        // Even if the game replaced the clip, only this event's delta belongs to
        // the user. Accumulate every event here, independent of the UI frame rate.
        let add = |a: i32, n: i32, q: i32| a.saturating_add(n.saturating_sub(q));
        let p = nearest((add(at.0, next.0, now.0), add(at.1, next.1, now.1)), screens);
        self.held = Some(p);
        Some(p)
    }
}

// Keep the last clip visible to the existing crash watcher, even after a hard
// process exit. Zero means no clip. A valid left coordinate cannot be i32::MAX.
fn pixel((x, y): Point) -> u64 {
    (((x ^ i32::MAX) as u64) << 32) | y as u32 as u64
}

#[derive(Default)]
#[repr(C)]
struct Clip {
    current: AtomicU64,
    // If killed inside ClipCursor, Windows may have either rectangle.
    pending: AtomicU64,
}

static CLIP: OnceLock<&Clip> = OnceLock::new();
static STOP: AtomicBool = AtomicBool::new(true);

fn shared(pid: u32) -> Option<&'static Clip> {
    let name = HSTRING::from(format!("Local\\SmoothPointer-{pid}"));
    unsafe {
        let file = CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, size_of::<Clip>() as u32, &name).ok()?;
        let view = MapViewOfFile(file, FILE_MAP_WRITE, 0, 0, size_of::<Clip>());
        let _ = CloseHandle(file);
        // One zero-initialised, page-aligned view per process, kept until exit.
        view.Value.cast::<Clip>().as_ref()
    }
}

fn single((l, t, r, b): Bounds) -> Option<Point> {
    (l.checked_add(1) == Some(r) && t.checked_add(1) == Some(b)).then_some((l, t))
}

impl Clip {
    fn owns(&self, bounds: Bounds) -> bool {
        single(bounds).is_some_and(|p| [self.current.load(SeqCst), self.pending.load(SeqCst)].contains(&pixel(p)))
    }

    fn release(&self) {
        let current = self.current.load(SeqCst);
        let pending = self.pending.load(SeqCst);
        if current == 0 && pending == 0 { return; }
        let Some(bounds) = util::cursor_clip() else { return };
        if self.owns(bounds) && unsafe { ClipCursor(None).is_err() } {
            return;
        }
        // A panic on another thread can race an in-flight call to ClipCursor.
        // Never erase a newer position, or one the hook hasn't committed yet.
        let _ = self.current.compare_exchange(current, 0, SeqCst, SeqCst);
    }

    fn place(&self, (x, y): Point) -> bool {
        let rect = RECT { left: x, top: y, right: x + 1, bottom: y + 1 };
        let id = pixel((x, y));
        self.pending.store(id, SeqCst);
        let ok = unsafe { ClipCursor(Some(&rect)).is_ok() };
        if ok {
            self.current.store(id, SeqCst);
        }
        self.pending.store(0, SeqCst);
        if !ok || STOP.load(SeqCst) {
            self.release();
            return false;
        }
        unsafe { let _ = SetCursorPos(x, y); }
        true
    }
}

pub fn start() {
    if cfg!(test) { return; }
    CLIP.get_or_init(|| shared(std::process::id()).unwrap_or_else(|| Box::leak(Box::default())));
    if util::cursor_clip().and_then(single).is_some() {
        unsafe { let _ = ClipCursor(None); }
    }
}

pub fn watch_exit(pid: u32) -> impl FnOnce() {
    let clip = shared(pid);
    move || {
        if let Some(c) = clip { c.release(); }
    }
}

pub fn emergency_release() {
    STOP.store(true, SeqCst);
    if let Some(c) = CLIP.get() { c.release(); }
}

thread_local! {
    static MOUSE: RefCell<(Motion, Vec<Bounds>)> = RefCell::default();
}

unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 && w.0 as u32 == WM_MOUSEMOVE && !STOP.load(SeqCst) {
            let m = &*(l.0 as *const MSLLHOOKSTRUCT);
            let mut q = POINT::default();
            if GetCursorPos(&mut q).is_ok() && MOUSE.with(|state| {
                let Ok(mut state) = state.try_borrow_mut() else { return false };
                let (motion, screens) = &mut *state;
                let Some(p) = motion.step((q.x, q.y), (m.pt.x, m.pt.y), m.time, screens, util::cursor_clip) else { return false };
                if CLIP.get().is_some_and(|c| c.place(p)) { return true; }
                *motion = Motion::default();
                false
            }) {
                return LRESULT(1);
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

struct Hook(HHOOK);
impl Drop for Hook {
    fn drop(&mut self) {
        emergency_release();
        unsafe { let _ = UnhookWindowsHookEx(self.0); }
    }
}

fn run(stop: isize, screens: Vec<Bounds>) {
    if STOP.load(SeqCst) { return; }
    MOUSE.with_borrow_mut(|s| s.1 = screens);
    unsafe {
        let Ok(h) = SetWindowsHookExW(WH_MOUSE_LL, Some(hook), None, 0) else { return };
        let _hook = Hook(h);
        let mut msg = MSG::default();
        while MsgWaitForMultipleObjectsEx(Some(&[HANDLE(stop as _)]), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE).0 == WAIT_OBJECT_0.0 + 1 {
            if PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT { break; }
                DispatchMessageW(&msg);
            }
        }
    }
}

#[derive(Default)]
pub struct Watch(Option<(HANDLE, std::thread::JoinHandle<()>)>);

impl Watch {
    // ClipCursor can fail after Windows has already switched to the secure desktop.
    // Retry once on return, still checking ownership and never moving the cursor.
    pub fn resume(&self) {
        if self.0.is_none() {
            if let Some(c) = CLIP.get() { c.release(); }
        }
    }

    pub fn listen(&mut self, on: bool, monitors: &[util::Monitor]) {
        if !on { return self.stop(); }
        if self.0.is_some() || CLIP.get().is_none() || cfg!(test) { return; }
        let screens: Vec<_> = monitors.iter().filter(|m| m.w > 0 && m.h > 0).map(|m| (m.x, m.y, m.x + m.w, m.y + m.h)).collect();
        if screens.is_empty() { return; }
        let Ok(stop) = (unsafe { CreateEventW(None, true, false, None) }) else { return };
        let id = stop.0 as isize;
        STOP.store(false, SeqCst);
        match std::thread::Builder::new().name("pointer".into()).spawn(move || run(id, screens)) {
            Ok(thread) => self.0 = Some((stop, thread)),
            Err(_) => unsafe { let _ = CloseHandle(stop); }
        }
    }

    // Wait for the hook's Drop before giving the keyboard to another window.
    pub fn stop(&mut self) {
        if let Some((stop, thread)) = self.0.take() {
            STOP.store(true, SeqCst);
            unsafe { let _ = SetEvent(stop); }
            let _ = thread.join();
            unsafe { let _ = CloseHandle(stop); }
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) { self.stop(); }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SCREEN: &[Bounds] = &[(0, 0, 1920, 1080)];

    #[test]
    fn focus_on_our_window_keeps_the_game_but_another_app_ends_it() {
        let game = source(0, 42, false, || true);
        assert_eq!(game, 42);
        assert_eq!(source(game, 0, false, || false), game);
        assert_eq!(source(game, 11, true, || false), game);
        assert_eq!(source(game, 99, false, || false), 0);
        assert_eq!(source(0, 11, true, || true), 0);
    }

    #[test]
    fn only_open_surfaces_need_the_pointer() {
        use crate::overlay::{Panel, Shown};
        use crate::state::{Page, Quick, What};
        let mut shown = Shown::default();
        let panel = |w| Some(Panel::new(w, 1, Default::default()));
        assert!(!needed(&shown, false));
        for what in [What::Start, What::Switcher, What::Clips, What::Home, What::Quick(Quick::Main), What::Windows(String::new())] {
            shown.panel = panel(what);
            assert!(needed(&shown, true));
        }
        shown.menu = shown.panel.take();
        assert!(needed(&shown, true));
        shown.menu = None;
        shown.desk = panel(What::Settings(Page::General));
        assert!(needed(&shown, false));
        assert!(!needed(&shown, true));
        shown.desk_off = true;
        assert!(!needed(&shown, false));
    }

    #[test]
    fn ordinary_steps_reversals_and_clip_edges_pass_through() {
        let mut m = Motion::default();
        for i in 0..50 {
            let (x, y) = if i % 2 == 0 { (500, 510) } else { (510, 500) };
            assert_eq!(m.step((x, 20), (y, 20), i, SCREEN, || None), None);
        }
        for i in 0..10 {
            assert_eq!(m.step((500, 20), (520, 20), i, SCREEN, || Some((0, 0, 501, 500))), None);
        }
        let mut m = Motion::default();
        for i in 0..10 {
            assert_eq!(m.step((0, 0), (-6, -1), i, SCREEN, || None), None);
        }
    }

    #[test]
    fn three_returns_in_a_sliding_window_then_keep_every_delta() {
        let mut m = Motion::default();
        let q = (900, 500);
        for time in [0, 10, 200, 320] {
            assert_eq!(m.step(q, (911, 501), time, SCREEN, || None), None);
        }
        assert_eq!(m.step((901, 499), (911, 504), 500, SCREEN, || None), Some((911, 504)));
        // A replacement clip put the physical cursor back at q.
        assert_eq!(m.step(q, (889, 496), 501, SCREEN, || None), Some((900, 500)));
        for x in 900..1700 {
            assert_eq!(m.step((x, 500), (x + 1, 500), 502, SCREEN, || None), Some((x + 1, 500)));
        }
    }

    #[test]
    fn different_targets_do_not_add_up_and_timestamps_can_wrap() {
        let mut m = Motion::default();
        for i in 0..30 {
            assert!(!m.pulled((i * 10, 40), i as u32));
        }
        assert!(!m.pulled((5, 6), u32::MAX - 60));
        assert!(!m.pulled((6, 6), u32::MAX - 5));
        assert!(m.pulled((5, 6), 20));
    }

    #[test]
    fn negative_monitors_gaps_and_fast_crossings() {
        let screens = &[(-1200, -400, 0, 700), (0, 0, 1920, 1080), (2000, 100, 2800, 600)];
        assert_eq!(nearest((-1600, -800), screens), (-1200, -400));
        assert_eq!(nearest((20, -200), screens), (-1, -200));
        assert_eq!(nearest((190, -20), screens), (190, 0));
        assert_eq!(nearest((1980, 300), screens), (2000, 300));
        let mut m = Motion { held: Some((-100, 200)), ..Default::default() };
        assert_eq!(m.step((0, 0), (2200, 50), 0, screens, || None), Some((2100, 250)));
        assert_eq!(m.step((0, 0), (900, 900), 0, screens, || None), Some((2799, 599)));
    }

    #[test]
    fn release_only_our_pixel_even_on_a_negative_screen() {
        let c = Clip::default();
        assert!(!c.owns((0, 0, 1, 1)));
        c.current.store(pixel((-10, -5)), SeqCst);
        assert!(c.owns((-10, -5, -9, -4)));
        assert!(!c.owns((-10, -5, -8, -4)));
        assert!(!c.owns((0, 0, 1, 1)));
        c.pending.store(pixel((0, 0)), SeqCst);
        assert!(c.owns((0, 0, 1, 1)));
    }
}
