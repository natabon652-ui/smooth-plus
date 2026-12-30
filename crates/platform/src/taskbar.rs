//! Hiding the Windows taskbar, and always being able to bring it back.
//!
//! Before anything is hidden the original state is written to a file. As long as that file
//! exists the taskbar is ours to restore: on exit, by the guard process, or on the next start.
use crate::util::data_dir;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::{GetCurrentProcessId, CREATE_NO_WINDOW};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn note() -> PathBuf {
    data_dir().join("taskbar.txt")
}

/// Explorer's taskbars. The tray host of this app has the same class name and must not be touched.
pub fn explorer_bars() -> Vec<HWND> {
    let mut out = vec![];
    unsafe {
        for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
            let mut after = None;
            while let Ok(h) = FindWindowExW(None, after, class, None) {
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid != GetCurrentProcessId() && crate::util::process_path(pid).is_some_and(|p| p.to_lowercase().ends_with("\\explorer.exe")) {
                    out.push(h);
                }
                after = Some(h);
            }
        }
    }
    out
}

fn data(h: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, ..Default::default() }
}
fn set_state(state: u32) {
    if let Some(h) = explorer_bars().first() {
        let mut d = data(*h);
        d.lParam = LPARAM(state as isize);
        unsafe { SHAppBarMessage(ABM_SETSTATE, &mut d) };
    }
}

/// Whoever asks Explorer for something waits for its answer, and on some computers that takes very long. So a thread
/// of its own does the asking, one thing after the other, and the interface never stands still for it.
fn ask(what: impl FnOnce() + Send + 'static) {
    type Job = Box<dyn FnOnce() + Send>;
    static ASKER: OnceLock<Sender<Job>> = OnceLock::new();
    let asker = ASKER.get_or_init(|| {
        let (tx, rx) = channel::<Job>();
        crate::util::thread("taskbar", move || rx.into_iter().for_each(|job| job()));
        tx
    });
    let _ = asker.send(Box::new(what));
}

/// Read the work areas on the taskbar worker, after any queued reservation changes.
pub fn read_hidden_gap(strips: Vec<isize>, reply: impl FnOnce(bool) + Send + 'static) {
    ask(move || unsafe {
        let strips: Vec<_> = strips.into_iter().filter_map(|id| {
            let mut r = RECT::default();
            (GetWindowRect(crate::util::hwnd(id), &mut r).is_ok() && r.left < r.right && r.top < r.bottom).then_some(r)
        }).collect();
        reply(explorer_bars().into_iter().any(|h| {
            let mut bar = RECT::default();
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            !IsWindowVisible(h).as_bool() && GetWindowRect(h, &mut bar).is_ok()
                && GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONULL), &mut info).as_bool()
                && keeps_gap(info.rcMonitor, info.rcWork, bar, &strips)
        }));
    });
}

fn edge_gap(s: RECT, r: RECT, edge: u32) -> Option<(RECT, i32)> {
    Some(match edge {
        ABE_TOP => (RECT { bottom: r.top, ..s }, r.top - s.top),
        ABE_BOTTOM => (RECT { top: r.bottom, ..s }, s.bottom - r.bottom),
        ABE_LEFT => (RECT { right: r.left, ..s }, r.left - s.left),
        ABE_RIGHT => (RECT { left: r.right, ..s }, s.right - r.right),
        _ => return None,
    })
}

fn keeps_gap(screen: RECT, work: RECT, bar: RECT, strips: &[RECT]) -> bool {
    [ABE_TOP, ABE_BOTTOM, ABE_LEFT, ABE_RIGHT].into_iter().any(|edge| {
        let matches = |r| edge_gap(screen, r, edge).is_some_and(|(gap, depth)| depth > 0 && gap == bar);
        matches(work) || strips.iter().copied().any(|strip| {
            // A strip of ours may extend the gap as far as the work area on this edge.
            let touches_work = match edge {
                ABE_TOP => strip.bottom == work.top && strip.top < work.top,
                ABE_BOTTOM => strip.top == work.bottom && strip.bottom > work.bottom,
                ABE_LEFT => strip.right == work.left && strip.left < work.left,
                ABE_RIGHT => strip.left == work.right && strip.right > work.right,
                _ => false,
            };
            let spans_work = if edge == ABE_TOP || edge == ABE_BOTTOM {
                strip.left <= work.left && strip.right >= work.right
            } else {
                strip.top <= work.top && strip.bottom >= work.bottom
            };
            touches_work && spans_work && matches(strip)
        })
    })
}
/// Wait until all that was asked so far is done, but not for longer than that.
pub fn finish(time: Duration) -> bool {
    let (tx, rx) = channel();
    ask(move || {
        let _ = tx.send(());
    });
    let since = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(5)) {
            Ok(()) => return true,
            Err(RecvTimeoutError::Timeout) if since.elapsed() < time => unsafe {
                // Explorer may be waiting for one of our windows itself. This lets them answer, and nothing else.
                let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE);
            },
            Err(_) => return false,
        }
    }
}

/// It is being given back, so nobody may hide it again.
static RETURNED: AtomicBool = AtomicBool::new(false);

pub fn hidden() -> bool {
    note().exists()
}
pub fn hide() {
    ask(|| {
        if explorer_bars().is_empty() {
            return;
        }
        let state = (!hidden()).then(|| unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data(HWND::default())) } as u32);
        if state.is_some_and(|s| smooth_core::store::write_atomic(&note(), s.to_string().as_bytes()).is_err()) {
            return;
        }
        RETURNED.store(false, SeqCst);
        // Out of sight first: that needs no answer.
        cover();
        if state.is_some_and(|s| s & ABS_AUTOHIDE == 0) {
            set_state(ABS_AUTOHIDE);
            cover();
        }
    });
}
/// Hide what Explorer has shown again.
pub fn cover() {
    if RETURNED.load(SeqCst) || !hidden() {
        return;
    }
    for h in explorer_bars() {
        unsafe {
            if IsWindowVisible(h).as_bool() {
                // Not waiting: if Explorer hangs, the bar must not hang with it.
                let _ = ShowWindowAsync(h, SW_HIDE);
            }
        }
    }
}
/// After Explorer restarted: its new taskbar knows nothing of the old one.
pub fn cover_again() {
    if !hidden() {
        return hide();
    }
    cover();
    ask(|| {
        if !RETURNED.load(SeqCst) && hidden() {
            set_state(ABS_AUTOHIDE);
            cover();
        }
    });
}
/// Put everything back, without waiting for Explorer longer than that. The guard does what is not done by then.
pub fn give_back(time: Duration) {
    ask(restore);
    if !time.is_zero() {
        finish(time);
    }
}
/// Put everything back. Safe to call at any time, from any process, but it waits for Explorer.
pub fn restore() {
    let Ok(t) = std::fs::read_to_string(note()) else { return };
    let bars = explorer_bars();
    if bars.is_empty() {
        // Explorer is not running; it will start with a visible taskbar and the note stays for later.
        return;
    }
    RETURNED.store(true, SeqCst);
    let show = || {
        for h in &bars {
            unsafe {
                let _ = ShowWindowAsync(*h, SW_SHOWNA);
            }
        }
    };
    show();
    let saved = t.trim().parse().unwrap_or(ABS_ALWAYSONTOP);
    let current = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data(HWND::default())) } as u32;
    if current != saved {
        set_state(saved);
    }
    // Not before Explorer has answered. If it never does, there still is something for the guard to go by.
    let _ = std::fs::remove_file(note());
    // Another copy that is still running may have hidden it in the meantime.
    show();
}

/// A taskbar that hides itself can come back stuck in view, until the pointer passes over it.
/// Called once things have calmed down after `restore`.
pub fn settle() {
    let stuck = || unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        explorer_bars().into_iter().any(|h| {
            let mut r = RECT::default();
            let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let ok = IsWindowVisible(h).as_bool() && GetWindowRect(h, &mut r).is_ok() && GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m).as_bool();
            let s = m.rcMonitor;
            let inside = (r.right.min(s.right) - r.left.max(s.left)).max(0) * (r.bottom.min(s.bottom) - r.top.max(s.top)).max(0);
            // In use, or meant to be there: not stuck.
            ok && inside * 2 > (r.right - r.left) * (r.bottom - r.top) && !PtInRect(&r, p).as_bool()
        })
    };
    let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data(HWND::default())) } as u32;
    if state & ABS_AUTOHIDE != 0 && !hidden() && stuck() {
        set_state(ABS_ALWAYSONTOP);
        set_state(state);
    }
}

/// Reserves a strip along the screen edge, so maximised windows do not go under the bar.
pub struct Strip {
    hwnd: isize,
    message: u32,
    requested: Option<Request>,
    registered: std::sync::Arc<AtomicBool>,
    generation: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    // Accessed only by the serial taskbar worker. Never lock the UI.
    checked: std::sync::Arc<std::sync::Mutex<Option<Checked>>>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Checked {
    request: Request,
    work: RECT,
    placed: RECT,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Request {
    screen: RECT,
    edge: u32,
    depth: i32,
    /// The bar lies where the hidden taskbar of Windows is.
    over: bool,
}
impl Request {
    fn from(m: &crate::util::Monitor, side: smooth_core::config::Edge, depth: i32, over: bool) -> Self {
        use smooth_core::config::Edge;
        let edge = match side {
            Edge::Top => ABE_TOP,
            Edge::Bottom => ABE_BOTTOM,
            Edge::Left => ABE_LEFT,
            Edge::Right => ABE_RIGHT,
        };
        let screen = RECT { left: m.x, top: m.y, right: m.x + m.w, bottom: m.y + m.h };
        Self { screen, edge, depth, over }
    }
    fn contains(self, r: RECT) -> bool {
        let s = self.screen;
        r.left >= s.left && r.top >= s.top && r.right <= s.right && r.bottom <= s.bottom
            && r.left < r.right && r.top < r.bottom
    }
    // Restore only the thickness. Preserve the space granted to other
    // appbars at both ends, including on monitors left of or above (0,0).
    fn fit(self, mut r: RECT) -> Option<RECT> {
        if self.depth <= 0 { return None; }
        match self.edge {
            ABE_TOP => r.bottom = r.top.checked_add(self.depth)?,
            ABE_BOTTOM => r.top = r.bottom.checked_sub(self.depth)?,
            ABE_LEFT => r.right = r.left.checked_add(self.depth)?,
            ABE_RIGHT => r.left = r.right.checked_sub(self.depth)?,
            _ => return None,
        }
        self.contains(r).then_some(r)
    }
    /// Explorer goes on keeping room for its taskbar while that is hidden, and hiding it "automatically" is not
    /// always granted. The bar uses that room itself, so only what it needs beyond it is asked for. Without this,
    /// windows would begin a whole taskbar too far away. The room of any other dock stays its own.
    fn beyond(self, r: RECT, taskbars: &[RECT]) -> RECT {
        let Some((gap, room)) = edge_gap(self.screen, r, self.edge) else { return r };
        if !self.over || room <= 0 || !taskbars.contains(&gap) {
            return r;
        }
        // Not nothing: where the strip lies tells the bar where the edge is.
        Request { depth: (self.depth - room).max(2), ..self }.fit(r).unwrap_or(r)
    }
    fn work(self, h: HWND) -> Option<RECT> {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe {
            let m = MonitorFromWindow(h, MONITOR_DEFAULTTONULL);
            (GetMonitorInfoW(m, &mut info).as_bool() && info.rcMonitor == self.screen).then_some(info.rcWork)
        }
    }
}

impl Strip {
    pub fn new(hwnd: isize, message: u32) -> Strip {
        Strip { hwnd, message, requested: None, registered: Default::default(), generation: Default::default(), checked: Default::default() }
    }
    pub fn hwnd(&self) -> isize { self.hwnd }
    pub fn set(&mut self, m: &crate::util::Monitor, side: smooth_core::config::Edge, thickness: i32, over: bool) {
        let next = Request::from(m, side, thickness, over);
        if self.requested != Some(next) || !self.registered.load(SeqCst) {
            self.requested = Some(next);
            self.requery();
        }
    }
    pub fn requery(&self) {
        let Some(request) = self.requested else { return };
        let (id, message) = (self.hwnd, self.message);
        let registered = self.registered.clone();
        let checked = self.checked.clone();
        let generation = self.generation.clone();
        let ticket = generation.fetch_add(1, SeqCst) + 1;
        ask(move || unsafe {
            let h = crate::util::hwnd(id);
            if ticket != generation.load(SeqCst) { return; }
            let Some(work) = request.work(h) else { return };
            let mut placed = RECT::default();
            if GetWindowRect(h, &mut placed).is_err() { return; }
            // Both ABN_POSCHANGED and SPI_SETWORKAREA can describe the same
            // resize, including those from our other monitor. Query once.
            if checked.lock().ok().is_some_and(|last| *last == Some(Checked { request, work, placed })) { return; }
            if !registered.load(SeqCst) {
                let mut d = data(h);
                d.uCallbackMessage = message;
                if SHAppBarMessage(ABM_NEW, &mut d) == 0 { return; }
                registered.store(true, SeqCst);
            }
            let Some(r) = send_out(id, request) else { return };
            if !request.contains(r) || request.work(h).is_none() { return; }
            // No synchronous cross-thread MoveWindow: Explorer can be waiting
            // for the UI thread, especially during shutdown.
            let mut old = RECT::default();
            if GetWindowRect(h, &mut old).is_err() { return; }
            if old != r && SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS).is_err() { return; }
            if let Ok(mut last) = checked.lock() {
                *last = Some(Checked { request, work, placed: r });
            }
        });
    }
}
impl Drop for Strip {
    fn drop(&mut self) {
        let id = self.hwnd;
        self.generation.fetch_add(1, SeqCst);
        let registered = self.registered.clone();
        ask(move || unsafe {
            let h = crate::util::hwnd(id);
            if registered.load(SeqCst) {
                SHAppBarMessage(ABM_REMOVE, &mut data(h));
            }
            // Keep the reservation window alive until Explorer is done.
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        });
    }
}

/// How a second copy of the program is told to place a strip, see `place`.
pub const PLACE: &str = "--strip";

/// When our tray is in front, Explorer needs shared memory from a separate
/// process. Return its final position through a private, short pipe.
fn send_out(hwnd: isize, req: Request) -> Option<RECT> {
    let s = req.screen;
    let mut child = Command::new(std::env::current_exe().ok()?).arg(PLACE).arg(hwnd.to_string())
        .arg(req.edge.to_string()).args([s.left, s.top, s.right, s.bottom, req.depth, req.over as i32].map(|n| n.to_string()))
        .stdout(std::process::Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0).spawn().ok()?;
    let since = Instant::now();
    while child.try_wait().ok()?.is_none() {
        if since.elapsed() > Duration::from_secs(3) {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let bytes = child.wait_with_output().ok()?.stdout;
    let values: Vec<i32> = std::str::from_utf8(&bytes).ok()?.split_whitespace().map(str::parse).collect::<std::result::Result<_, _>>().ok()?;
    let [left, top, right, bottom] = values[..] else { return None };
    Some(RECT { left, top, right, bottom })
}

pub fn place(args: &[String]) {
    use std::io::Write;
    let [h, edge, left, top, right, bottom, depth, over] = args else { return };
    let (Ok(h), Ok(edge), Ok(left), Ok(top), Ok(right), Ok(bottom), Ok(depth)) =
        (h.parse(), edge.parse(), left.parse(), top.parse(), right.parse(), bottom.parse(), depth.parse()) else { return };
    let req = Request { screen: RECT { left, top, right, bottom }, edge, depth, over: over == "1" };
    let mut d = data(crate::util::hwnd(h));
    if req.work(d.hWnd).is_none() { return; }
    d.uEdge = edge;
    let Some(initial) = req.fit(req.screen) else { return };
    d.rc = initial;
    if unsafe { SHAppBarMessage(ABM_QUERYPOS, &mut d) } == 0 || d.uEdge != edge { return; }
    let Some(approved) = req.fit(d.rc) else { return };
    let taskbars: Vec<RECT> = explorer_bars().into_iter().filter_map(|h| {
        let mut r = RECT::default();
        unsafe { GetWindowRect(h, &mut r) }.is_ok().then_some(r)
    }).collect();
    let approved = req.beyond(approved, &taskbars);
    d.rc = approved;
    let mut previous = RECT::default();
    if unsafe { GetWindowRect(d.hWnd, &mut previous) }.is_err() || req.work(d.hWnd).is_none() { return; }
    // ABM_SETPOS itself may trigger ABN_POSCHANGED. An unchanged proposal
    // must not send another notification to every dock on the desktop.
    if previous != approved && unsafe { SHAppBarMessage(ABM_SETPOS, &mut d) } == 0 { return; }
    let r = d.rc;
    if req.contains(r) && d.uEdge == edge {
        let _ = writeln!(std::io::stdout(), "{} {} {} {}", r.left, r.top, r.right, r.bottom);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn work_notifications_only_match_the_same_reservation() {
        let screen = RECT { left: -1920, top: 0, right: 0, bottom: 1080 };
        let request = Request { screen, edge: ABE_TOP, depth: 58, over: true };
        let work = RECT { top: 58, ..screen };
        let state = Checked { request, work, placed: request.fit(screen).unwrap() };
        assert_eq!(state, Checked { request, work, placed: RECT { bottom: 58, ..screen } });
        assert_ne!(state, Checked { work: RECT { bottom: 990, ..work }, ..state });
        assert_ne!(state, Checked { request: Request { depth: 87, ..request }, ..state });
        assert_ne!(state, Checked { request: Request { edge: ABE_BOTTOM, ..request }, ..state });
        assert_ne!(state, Checked { placed: RECT { top: 42, bottom: 100, ..screen }, ..state });
    }

    #[test]
    fn appbars_keep_their_own_monitor_and_physical_depth() {
        use smooth_core::config::Edge;
        for (x, y, w, h, dpi) in [(0, 0, 1920, 1080, 96), (-2560, -180, 2560, 1440, 120),
            (1920, 120, 1440, 2560, 144), (0, -2160, 3840, 2160, 192)] {
            let m = crate::util::Monitor { x, y, w, h, id: 1, name: String::new(), key: String::new(),
                label: String::new(), primary: x == 0 && y == 0, scale: dpi as f32 / 96.0 };
            for side in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
                for zoom in [0.6, 0.95, 1.0, 1.5] {
                    let depth = (58.0 * zoom * m.scale).round() as i32;
                    let req = Request::from(&m, side, depth, true);
                    let screen = req.screen;
                    let original = req.fit(screen).unwrap();
                    let q = RECT { left: x + 37, top: y + 62, right: x + w - 51, bottom: y + h - 89 };
                    let r = req.fit(q).unwrap();
                    assert_eq!(req.fit(r), Some(r));
                    assert_ne!(original, r);
                    match side {
                        Edge::Top => assert_eq!(r, RECT { bottom: q.top + depth, ..q }),
                        Edge::Bottom => assert_eq!(r, RECT { top: q.bottom - depth, ..q }),
                        Edge::Left => assert_eq!(r, RECT { right: q.left + depth, ..q }),
                        Edge::Right => assert_eq!(r, RECT { left: q.right - depth, ..q }),
                    }
                    let other = RECT { left: x + w, right: x + 2 * w, ..screen };
                    assert!(req.fit(other).is_none());
                    assert!(req.fit(RECT::default()).is_none());
                    assert!(Request { depth: 0, ..req }.fit(screen).is_none());
                }
            }
        }
    }

    #[test]
    fn a_hidden_taskbar_is_not_counted_twice() {
        for (x, y, w, h) in [(0, 0, 1920, 1080), (1920, 0, 1920, 1080), (-2560, -180, 2560, 1440)] {
            let screen = RECT { left: x, top: y, right: x + w, bottom: y + h };
            for (edge, taskbar) in [(ABE_TOP, RECT { bottom: y + 48, ..screen }), (ABE_BOTTOM, RECT { top: y + h - 48, ..screen }),
                (ABE_LEFT, RECT { right: x + 48, ..screen }), (ABE_RIGHT, RECT { left: x + w - 48, ..screen })] {
                let req = Request { screen, edge, depth: 55, over: true };
                // What Explorer grants next to its own room, and how far windows stay away from the edge then.
                let free = match edge {
                    ABE_TOP => RECT { top: taskbar.bottom, ..screen },
                    ABE_BOTTOM => RECT { bottom: taskbar.top, ..screen },
                    ABE_LEFT => RECT { left: taskbar.right, ..screen },
                    _ => RECT { right: taskbar.left, ..screen },
                };
                let away = |r: RECT| match edge {
                    ABE_TOP => r.bottom - y,
                    ABE_BOTTOM => y + h - r.top,
                    ABE_LEFT => r.right - x,
                    _ => x + w - r.left,
                };
                let granted = req.fit(free).unwrap();
                assert_eq!(away(granted), 103);
                assert_eq!(away(req.beyond(granted, &[taskbar])), 55);
                // Not hidden by us, another dock, or two of them: nobody's room is taken.
                assert_eq!(Request { over: false, ..req }.beyond(granted, &[taskbar]), granted);
                assert_eq!(req.beyond(granted, &[]), granted);
                assert_eq!(req.beyond(granted, &[RECT { right: taskbar.right + 9, ..taskbar }]), granted);
                // Nothing in the way.
                let first = req.fit(screen).unwrap();
                assert_eq!(req.beyond(first, &[taskbar]), first);
                // A small bar over a large taskbar still has a strip.
                let small = Request { depth: 30, ..req };
                assert_eq!(away(small.beyond(small.fit(free).unwrap(), &[taskbar])), 50);
            }
        }
    }

    #[test]
    fn hidden_taskbar_gap_matches_the_work_area_or_an_adjacent_smooth_strip() {
        for (x, y) in [(0, 0), (-1920, -1080)] {
            let s = RECT { left: x, top: y, right: x + 1920, bottom: y + 1080 };
            for (bar, work, strip, reduced) in [
                (RECT { bottom: y + 48, ..s }, RECT { top: y + 48, ..s },
                    RECT { top: y + 48, bottom: y + 55, ..s }, RECT { top: y + 55, ..s }),
                (RECT { top: s.bottom - 48, ..s }, RECT { bottom: s.bottom - 48, ..s },
                    RECT { top: s.bottom - 55, bottom: s.bottom - 48, ..s }, RECT { bottom: s.bottom - 55, ..s }),
                (RECT { right: x + 48, ..s }, RECT { left: x + 48, ..s },
                    RECT { left: x + 48, right: x + 55, ..s }, RECT { left: x + 55, ..s }),
                (RECT { left: s.right - 48, ..s }, RECT { right: s.right - 48, ..s },
                    RECT { left: s.right - 55, right: s.right - 48, ..s }, RECT { right: s.right - 55, ..s }),
            ] {
                assert!(keeps_gap(s, work, bar, &[]));
                assert!(keeps_gap(s, reduced, bar, &[strip]));
                assert!(!keeps_gap(s, reduced, bar, &[])); // Another dock.
                assert!(!keeps_gap(s, s, bar, &[strip])); // Auto-hide left the full work area.
            }
        }
    }

    #[test]
    fn nobody_waits_for_an_explorer_that_does_not_answer() {
        let (tx, rx) = channel::<()>();
        let (done, order) = channel();
        let first = done.clone();
        ask(move || {
            let _ = rx.recv();
            let _ = first.send(1);
        });
        ask(move || {
            let _ = done.send(2);
        });
        assert!(!finish(Duration::from_millis(30)), "it is still busy, and we go on");
        drop(tx);
        assert!(finish(Duration::from_secs(5)));
        assert_eq!(order.iter().collect::<Vec<_>>(), [1, 2]);
    }
}
