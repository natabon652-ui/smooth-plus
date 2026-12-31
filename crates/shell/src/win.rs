//! Windows and their messages. A window procedure only writes down what happened; the program
//! reads it later, so nothing is ever called back in the middle of something else.
use smooth_platform::util::{hwnd, id};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

/// What happened, in the order it happened. The first number is the window, points are its pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum Ev {
    CloseSettings(isize),
    BackSettings(isize),
    Move(isize, i32, i32),
    Leave(isize),
    Press(isize, Button, i32, i32),
    Release(isize, Button, i32, i32),
    /// The mouse was taken away in the middle of a drag.
    Lost,
    Wheel(isize, i32, i32, i32),
    Key(u16),
    Char(char),
    Active(isize, bool),
    /// The shell hook: code and window.
    Shell(u32, isize),
    Clipboard,
    Settings(u32),
    Display,
    /// The clock or the time zone was set.
    ClockChanged,
    /// Woke up from sleep.
    Resumed,
    /// The screen went on or off, or the session was locked or unlocked.
    Visible(bool),
    Power,
    Explorer,
    StripChanged(isize),
    StripPlaced(isize),
    /// The session ends; keep what must be kept.
    Ending,
    /// Something kept Windows from ending the session after all.
    Staying,
    /// Another instance was started with this request.
    Call(Call),
    /// External files or text in desktop pixels; `None` when the drag ends.
    Drag(isize, Option<(i32, i32)>),
    Keep(smooth_core::stash::StashKind),
    Drop(crate::drops::Action, Vec<String>),
    /// A screen reader or another tool wants something from the place with this number.
    Ask(isize, usize, crate::uia::Ask),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    Show = 1,
    Quit = 2,
}

thread_local! {
    static QUEUE: RefCell<VecDeque<Ev>> = const { RefCell::new(VecDeque::new()) };
    static TEXT_CURSOR: Cell<bool> = const { Cell::new(false) };
    static HIGH: Cell<u16> = const { Cell::new(0) };
    static CALLED: Cell<bool> = const { Cell::new(false) };
    static WATCHED: Cell<isize> = const { Cell::new(0) };
    static IDS: Cell<[u32; 3]> = const { Cell::new([0; 3]) };
    static HOST_ID: Cell<isize> = const { Cell::new(0) };
    static LOCKED: Cell<bool> = const { Cell::new(false) };
}

// A display can come back on while the lock screen still owns the input desktop.
pub fn session_locked() -> bool { LOCKED.get() }

pub const WAKE: u32 = WM_APP + 1;
/// Callback of the reserved strips.
pub const STRIP: u32 = WM_APP + 2;

pub fn push(e: Ev) {
    QUEUE.with_borrow_mut(|q| {
        if let (Ev::Move(a, ..), Some(Ev::Move(b, ..))) = (&e, q.back()) {
            if a == b {
                q.pop_back();
            }
        }
        q.push_back(e);
    });
    // Many messages are sent, not posted, and `GetMessageW` handles those without returning. A
    // posted one makes it return, so that the event is not left until something else happens.
    if !CALLED.replace(true) {
        unsafe {
            let _ = PostThreadMessageW(GetCurrentThreadId(), WM_NULL, WPARAM(0), LPARAM(0));
        }
    }
}
pub fn next() -> Option<Ev> {
    let e = QUEUE.with_borrow_mut(|q| q.pop_front());
    if e.is_none() {
        CALLED.set(false);
    }
    e
}
/// The pointer over text: a text cursor.
pub fn text_cursor(on: bool) {
    if TEXT_CURSOR.replace(on) != on {
        unsafe {
            if let Ok(c) = LoadCursorW(None, if on { IDC_IBEAM } else { IDC_ARROW }) {
                SetCursor(Some(c));
            }
        }
    }
}

fn call_message() -> u32 {
    unsafe { RegisterWindowMessageW(w!("SmoothShellCall")) }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let me = id(h);
        let (x, y) = ((l.0 & 0xffff) as i16 as i32, (l.0 >> 16 & 0xffff) as i16 as i32);
        let [shell, explorer, call] = IDS.get();
        match m {
            WM_MOUSEMOVE => {
                if WATCHED.replace(me) != me {
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut t);
                }
                push(Ev::Move(me, x, y));
            }
            // WM_MOUSELEAVE
            0x02A3 => {
                WATCHED.set(0);
                push(Ev::Leave(me));
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => push(Ev::Press(me, Button::Left, x, y)),
            WM_RBUTTONDOWN => push(Ev::Press(me, Button::Right, x, y)),
            WM_MBUTTONDOWN => push(Ev::Press(me, Button::Middle, x, y)),
            WM_LBUTTONUP => push(Ev::Release(me, Button::Left, x, y)),
            WM_RBUTTONUP => push(Ev::Release(me, Button::Right, x, y)),
            WM_MBUTTONUP => push(Ev::Release(me, Button::Middle, x, y)),
            WM_XBUTTONDOWN if (w.0 >> 16) as u16 == XBUTTON1
                && GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_APPWINDOW.0 != 0 => {
                push(Ev::BackSettings(me));
                return LRESULT(1);
            }
            WM_SYSKEYDOWN if w.0 as u16 == VK_LEFT.0 && l.0 & (1 << 29) != 0
                && GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_APPWINDOW.0 != 0 => {
                push(Ev::BackSettings(me));
                return LRESULT(0);
            }
            WM_CAPTURECHANGED => push(Ev::Lost),
            WM_MOUSEWHEEL => {
                let mut p = POINT { x, y };
                let _ = ScreenToClient(h, &mut p);
                push(Ev::Wheel(me, (w.0 >> 16) as i16 as i32, p.x, p.y));
            }
            WM_SETCURSOR => {
                if let Ok(c) = LoadCursorW(None, if TEXT_CURSOR.get() { IDC_IBEAM } else { IDC_ARROW }) {
                    SetCursor(Some(c));
                }
                return LRESULT(1);
            }
            WM_MOUSEACTIVATE | WM_SYSCOMMAND | WM_CLOSE if GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_APPWINDOW.0 != 0 => {
                if m == WM_CLOSE {
                    push(Ev::CloseSettings(me));
                    return LRESULT(0);
                }
                return DefWindowProcW(h, m, w, l);
            }
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                push(Ev::Key(w.0 as u16));
                // Alt+F4 must reach nobody, F10 must not open a menu.
                if m == WM_KEYDOWN {
                    return LRESULT(0);
                }
            }
            WM_SYSCOMMAND | WM_CLOSE => return LRESULT(0),
            WM_CHAR => {
                let u = w.0 as u16;
                if (0xD800..0xDC00).contains(&u) {
                    HIGH.set(u);
                } else {
                    let pair = [HIGH.take(), u];
                    let s = if (0xDC00..0xE000).contains(&u) { &pair[..] } else { &pair[1..] };
                    if let Some(Ok(c)) = char::decode_utf16(s.iter().copied()).next() {
                        push(Ev::Char(c));
                    }
                }
            }
            WM_ACTIVATE => {
                push(Ev::Active(me, w.0 & 0xffff != WA_INACTIVE as usize));
                // This is what gives the window the keyboard.
                return DefWindowProcW(h, m, w, l);
            }
            WM_CLIPBOARDUPDATE => push(Ev::Clipboard),
            WM_SETTINGCHANGE if w.0 == SPI_SETWORKAREA.0 as usize => {
                if me == HOST_ID.get() { push(Ev::StripChanged(0)); }
            }
            WM_SETTINGCHANGE => push(Ev::Settings(w.0 as u32)),
            // A settings drag across a DPI boundary does not change the display topology.
            WM_DPICHANGED if GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_APPWINDOW.0 != 0 => return LRESULT(0),
            WM_DISPLAYCHANGE | WM_DPICHANGED => push(Ev::Display),
            WM_TIMECHANGE if me == HOST_ID.get() => push(Ev::ClockChanged),
            WM_POWERBROADCAST => match w.0 as u32 {
                PBT_APMRESUMEAUTOMATIC => push(Ev::Resumed),
                PBT_POWERSETTINGCHANGE => {
                    let s = &*(l.0 as *const POWERBROADCAST_SETTING);
                    if s.PowerSetting == windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE {
                        push(Ev::Visible(s.Data[0] != 0));
                    } else if s.PowerSetting == windows::Win32::System::SystemServices::GUID_ACDC_POWER_SOURCE {
                        push(Ev::Power);
                    }
                }
                _ => push(Ev::Power),
            },
            WM_WTSSESSION_CHANGE => match w.0 as u32 {
                WTS_SESSION_LOCK => {
                    LOCKED.set(true);
                    push(Ev::Visible(false));
                }
                WTS_SESSION_UNLOCK => {
                    LOCKED.set(false);
                    push(Ev::Visible(true));
                }
                _ => {}
            },
            WM_QUERYENDSESSION => {
                push(Ev::Ending);
                return LRESULT(1);
            }
            WM_ENDSESSION if w.0 == 0 => push(Ev::Staying),
            WM_ENDSESSION if w.0 != 0 && me == HOST_ID.get() => smooth_platform::taskbar::give_back(std::time::Duration::from_secs(2)),
            WM_GETOBJECT => {
                if let Some(r) = crate::uia::answer(h, w, l) {
                    return r;
                }
                return DefWindowProcW(h, m, w, l);
            }
            _ if m == shell && shell != 0 => push(Ev::Shell(w.0 as u32, l.0)),
            _ if m == explorer && explorer != 0 && me == HOST_ID.get() => push(Ev::Explorer),
            _ if m == call && call != 0 => push(Ev::Call(if w.0 == Call::Quit as usize { Call::Quit } else { Call::Show })),
            _ => return DefWindowProcW(h, m, w, l),
        }
        LRESULT(0)
    }
}

pub const CLASS: PCWSTR = w!("SmoothShell");
const HOST: PCWSTR = w!("SmoothShellHost");
const RESERVATION: PCWSTR = w!("SmoothPlusReservation");

// A registered AppBar must describe the reserved strip, never the full
// screen-sized transparent window used to draw menus and islands.
unsafe extern "system" fn strip_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            STRIP if w.0 == windows::Win32::UI::Shell::ABN_POSCHANGED as usize => push(Ev::StripChanged(id(h))),
            STRIP => push(Ev::Shell(4, 0)),
            WM_WINDOWPOSCHANGED => push(Ev::StripPlaced(id(h))),
            _ => return DefWindowProcW(h, m, w, l),
        }
        LRESULT(0)
    }
}

pub fn strip(m: &smooth_platform::util::Monitor) -> Result<isize> {
    unsafe {
        let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, RESERVATION, None,
            WS_POPUP, m.x, m.y, 1, 1, None, None, Some(GetModuleHandleW(None)?.into()), None)?;
        Ok(id(h))
    }
}

pub fn register() -> Result<()> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        IDS.set([RegisterWindowMessageW(w!("SHELLHOOK")), RegisterWindowMessageW(w!("TaskbarCreated")), call_message()]);
        let reservation = WNDCLASSW { lpfnWndProc: Some(strip_proc), hInstance: hi.into(), lpszClassName: RESERVATION, ..Default::default() };
        if RegisterClassW(&reservation) == 0 {
            return Err(Error::from_thread());
        }
        for name in [CLASS, HOST] {
            let wc = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: name, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
            if RegisterClassW(&wc) == 0 {
                return Err(Error::from_thread());
            }
        }
        Ok(())
    }
}

/// Instances with different data are different programs.
fn home() -> HSTRING {
    smooth_platform::util::data_dir().as_os_str().into()
}
/// The window that hears about the system. Never shown.
pub fn host() -> Result<isize> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, HOST, &home(), WS_POPUP, 0, 0, 0, 0, None, None, Some(hi.into()), None)?;
        HOST_ID.set(id(h));
        let _ = RegisterShellHookWindow(h);
        let _ = RegisterPowerSettingNotification(h.into(), &windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE);
        let _ = RegisterPowerSettingNotification(h.into(), &windows::Win32::System::SystemServices::GUID_ACDC_POWER_SOURCE, DEVICE_NOTIFY_WINDOW_HANDLE);
        let _ = WTSRegisterSessionNotification(h, NOTIFY_FOR_THIS_SESSION);
        // Another instance may run without our rights, or with more.
        let _ = ChangeWindowMessageFilterEx(h, call_message(), MSGFLT_ALLOW, None);
        smooth_platform::clipboard::watch(id(h));
        Ok(id(h))
    }
}

/// Settings have their own movable, minimisable window below the overlay.
pub fn settings_window(x: i32, y: i32, w: i32, h: i32) -> Result<isize> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let window = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW, CLASS,
            &HSTRING::from(smooth_core::APP), WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU,
            x, y, w, h, None, None, Some(hi.into()), None)?;
        let _ = SetPropW(window, w!("NonRudeHWND"), Some(HANDLE(1usize as _)));
        use windows::Win32::Graphics::Dwm::*;
        let on = BOOL(1);
        let _ = DwmSetWindowAttribute(window, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const _ as _, 4);
        region(id(window), &[]);
        Ok(id(window))
    }
}
pub fn place_settings(h: isize, bounds: (i32, i32, i32, i32)) -> Result<()> {
    let (x, y, w, height) = bounds;
    unsafe {
        if !IsIconic(hwnd(h)).as_bool() {
            SetWindowPos(hwnd(h), None, x, y, w, height, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER)?;
        }
    }
    Ok(())
}

pub fn minimize(h: isize) {
    unsafe { let _ = ShowWindow(hwnd(h), SW_MINIMIZE); }
}
pub fn reveal_settings(h: isize) {
    unsafe {
        if IsIconic(hwnd(h)).as_bool() {
            let _ = ShowWindow(hwnd(h), SW_RESTORE);
        } else if !IsWindowVisible(hwnd(h)).as_bool() {
            visible(h, true);
        }
    }
}

/// Display and input windows covering one screen, ordered bottom to top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layers {
    pub show: isize,
    pub popup: isize,
    pub over: isize,
    pub input: isize,
}

struct CreatedWindows(Vec<isize>);
impl CreatedWindows {
    fn push(&mut self, h: isize) {
        self.0.push(h);
    }
    fn keep(mut self) {
        self.0.clear();
    }
}
impl Drop for CreatedWindows {
    fn drop(&mut self) {
        for h in self.0.drain(..).rev() {
            destroy(h);
        }
    }
}

unsafe fn create_layer(hi: HMODULE, ex: WINDOW_EX_STYLE, title: Option<&HSTRING>, x: i32, y: i32, w: i32, h: i32) -> Result<isize> {
    let win = match title {
        Some(t) => CreateWindowExW(ex, CLASS, t, WS_POPUP, x, y, w, h, None, None, Some(hi.into()), None)?,
        None => CreateWindowExW(ex, CLASS, w!(""), WS_POPUP, x, y, w, h, None, None, Some(hi.into()), None)?,
    };
    if ex.contains(WS_EX_LAYERED) {
        let _ = SetLayeredWindowAttributes(win, COLORREF(0), 255, LWA_ALPHA);
    }
    // The transparent monitor-sized surfaces must not trigger full-screen quiet mode.
    let _ = SetPropW(win, w!("NonRudeHWND"), Some(HANDLE(1usize as _)));
    let on = BOOL(1);
    use windows::Win32::Graphics::Dwm::*;
    let _ = DwmSetWindowAttribute(win, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const _ as _, 4);
    // Keep every layer out of Win+Tab and leave it alone on "show desktop".
    let _ = DwmSetWindowAttribute(win, DWMWA_EXCLUDED_FROM_PEEK, &on as *const _ as _, 4);
    Ok(id(win))
}

pub fn pair(x: i32, y: i32, w: i32, h: i32) -> Result<Layers> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let common = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        let display = common | WS_EX_TRANSPARENT | WS_EX_LAYERED;
        let mut created = CreatedWindows(Vec::with_capacity(4));
        let show = create_layer(hi, display, None, x, y, w, h)?;
        created.push(show);
        // Click-through popup layer above `show` so its host backdrop never mixes dark windows into the bar's live glass.
        let popup = create_layer(hi, display, None, x, y, w, h)?;
        created.push(popup);
        // Third click-through display layer above `popup` and its DWM thumbnails for tooltips and context menus.
        let over = create_layer(hi, display, None, x, y, w, h)?;
        created.push(over);
        let title = HSTRING::from(smooth_core::APP);
        let input = create_layer(hi, common, Some(&title), x, y, w, h)?;
        created.push(input);
        // Never expose a monitor-sized input window if the empty mask failed.
        let empty = CreateRectRgn(0, 0, 0, 0);
        if empty.is_invalid() { return Err(E_OUTOFMEMORY.into()); }
        if SetWindowRgn(hwnd(input), Some(empty), false) == 0 {
            let _ = DeleteObject(empty.into());
            return Err(E_FAIL.into());
        }
        created.keep();
        Ok(Layers { show, popup, over, input })
    }
}
/// Let the window take clicks in these rounded boxes (`left, top, right, bottom, radius`) only.
pub fn region(input: isize, boxes: &[(i32, i32, i32, i32, i32)]) {
    unsafe {
        let all = CreateRectRgn(0, 0, 0, 0);
        if all.is_invalid() { return; }
        for (l, t, r, b, q) in boxes {
            let one = CreateRoundRectRgn(*l, *t, *r + 1, *b + 1, *q * 2, *q * 2);
            CombineRgn(Some(all), Some(all), Some(one), RGN_OR);
            let _ = DeleteObject(one.into());
        }
        if SetWindowRgn(hwnd(input), Some(all), false) == 0 {
            // Windows takes ownership only on success.
            let _ = DeleteObject(all.into());
        }
    }
}
pub fn is_visible(h: isize) -> bool {
    unsafe { IsWindowVisible(hwnd(h)).as_bool() }
}
/// Showing a hint must preserve its position below input and any menus above it.
pub fn display_layer(h: isize, on: bool) {
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    unsafe {
        let _ = SetWindowPos(hwnd(h), None, 0, 0, 0, 0, flags | if on { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW });
    }
}
pub fn visible(h: isize, on: bool) {
    unsafe {
        if IsWindowVisible(hwnd(h)).as_bool() != on || on && IsIconic(hwnd(h)).as_bool() {
            let _ = ShowWindow(hwnd(h), if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }
}

enum Above {
    Layer(isize),
    Hidden,
    Other { bounds: RECT, cloaked: bool },
    Unknown,
}

fn overlaps(a: RECT, b: RECT) -> bool {
    a.left.max(b.left) < a.right.min(b.right) && a.top.max(b.top) < a.bottom.min(b.bottom)
}

fn walk_above<'a>(screen: RECT, layers: &'a [isize], mut current: HWND) -> impl Iterator<Item = Above> + 'a {
    std::iter::from_fn(move || unsafe {
        let Ok(w) = GetWindow(current, GW_HWNDPREV) else {
            // A disappearing window can also end the walk early.
            return (!GetTopWindow(None).is_ok_and(|top| top == current)).then_some(Above::Unknown);
        };
        current = w;
        if layers.contains(&id(w)) {
            return Some(Above::Layer(id(w)));
        }
        if !IsWindowVisible(w).as_bool() || IsIconic(w).as_bool() {
            return Some(Above::Hidden);
        }
        let mut bounds = RECT::default();
        if GetWindowRect(w, &mut bounds).is_err() {
            return Some(Above::Unknown);
        }
        let cloaked = overlaps(screen, bounds) && smooth_platform::wins::cloaked(w);
        Some(Above::Other { bounds, cloaked })
    })
}

/// Check whether `layers` sit in bottom-to-top order on `screen` without any visible,
/// uncloaked window overlapping `screen` interleaved between them. Windows above `layers.last()`
/// are ignored so reordering never disturbs legitimately topmost windows above the overlay.
fn needs_order(screen: RECT, layers: &[isize], above: impl IntoIterator<Item = Above>) -> bool {
    if layers.len() <= 1 { return false; }
    let mut next = 1;
    for (n, window) in above.into_iter().enumerate() {
        // The list can change under GetWindow, even looping back on itself.
        if n >= 256 { return true; }
        match window {
            Above::Layer(h) => {
                if layers.get(next) != Some(&h) { return true; }
                next += 1;
                if next == layers.len() { return false; }
            }
            Above::Other { bounds, cloaked } if !cloaked && overlaps(screen, bounds) => return true,
            Above::Unknown => return true,
            _ => {}
        }
    }
    true
}

/// Ensure relative bottom-to-top order of `layers` beneath their top window without disturbing anything above it.
pub fn ensure_order(m: &smooth_platform::util::Monitor, layers: &[isize]) {
    if layers.len() <= 1 { return; }
    let screen = RECT { left: m.x, top: m.y, right: m.x + m.w, bottom: m.y + m.h };
    if !needs_order(screen, layers, walk_above(screen, layers, hwnd(layers[0]))) { return; }
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    let Some((&top, below)) = layers.split_last() else { return; };
    if place_under(below, hwnd(top), flags).is_ok() { return; }
    let mut after = hwnd(top);
    for &h in below.iter().rev() {
        unsafe {
            let _ = SetWindowPos(hwnd(h), Some(after), 0, 0, 0, 0, flags);
        }
        after = hwnd(h);
    }
}

/// Walk upwards from the lowest requested layer. Layers of another screen are
/// just like any other windows outside this rectangle, even when interleaved.
fn needs_raise(screen: RECT, layers: &[isize], above: impl IntoIterator<Item = Above>) -> bool {
    let mut next = 1;
    for (n, window) in above.into_iter().enumerate() {
        // The list can change under GetWindow, even looping back on itself.
        if n >= 64 { return true; }
        match window {
            Above::Layer(h) => {
                if layers.get(next) != Some(&h) { return true; }
                next += 1;
            }
            Above::Other { bounds, cloaked } if !cloaked && overlaps(screen, bounds) => return true,
            Above::Unknown => return true,
            _ => {}
        }
    }
    next != layers.len()
}

/// Bottom to top. When only the strip at the edge is active, raise input alone.
pub fn raise(m: &smooth_platform::util::Monitor, layers: &[isize]) {
    if layers.is_empty() { return; }
    let screen = RECT { left: m.x, top: m.y, right: m.x + m.w, bottom: m.y + m.h };
    if !needs_raise(screen, layers, walk_above(screen, layers, hwnd(layers[0]))) { return; }
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    if layers.len() > 1 && place_under(layers, HWND_TOPMOST, flags).is_ok() { return; }
    for &h in layers {
        unsafe {
            let _ = SetWindowPos(hwnd(h), Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
        }
    }
}

fn place_under(layers: &[isize], mut after: HWND, flags: SET_WINDOW_POS_FLAGS) -> Result<()> {
    unsafe {
        let mut batch = BeginDeferWindowPos(layers.len() as i32)?;
        for &h in layers.iter().rev() {
            batch = DeferWindowPos(batch, hwnd(h), Some(after), 0, 0, 0, 0, flags)?;
            after = hwnd(h);
        }
        EndDeferWindowPos(batch)
    }
}
pub fn destroy(h: isize) {
    unsafe {
        let _ = DestroyWindow(hwnd(h));
    }
}
/// Make the thread that owns a window look at the list of events.
pub fn nudge(h: isize) {
    unsafe {
        let _ = PostMessageW(Some(hwnd(h)), WM_NULL, WPARAM(0), LPARAM(0));
    }
}
/// Does one of our windows hold the mouse?
pub fn captured() -> bool {
    unsafe { !GetCapture().is_invalid() }
}
/// Top-level window directly under desktop point `(x, y)`, ignoring hit-test transparent layers.
pub fn window_at(x: i32, y: i32) -> Option<isize> {
    unsafe {
        let w = WindowFromPoint(POINT { x, y });
        if w.is_invalid() {
            return None;
        }
        let root = GetAncestor(w, GA_ROOT);
        Some(id(if root.is_invalid() { w } else { root }))
    }
}
pub fn is_topmost(h: isize) -> bool {
    h != 0 && unsafe { GetWindowLongW(hwnd(h), GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 }
}
pub fn capture(h: Option<isize>) {
    unsafe {
        match h {
            Some(h) => {
                SetCapture(hwnd(h));
            }
            None => {
                let _ = ReleaseCapture();
            }
        }
    }
}
/// Take the keyboard.
pub fn focus(h: isize) {
    unsafe {
        if GetForegroundWindow() != hwnd(h) {
            smooth_platform::wins::focus(h, false);
        }
        let _ = SetFocus(Some(hwnd(h)));
    }
}
pub fn held(k: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(k.0 as i32) < 0 }
}
/// Tell the input method where the caret is, so its window opens next to it.
pub fn caret(h: isize, x: i32, y: i32, height: i32) {
    use windows::Win32::UI::Input::Ime::*;
    unsafe {
        let c = ImmGetContext(hwnd(h));
        if !c.is_invalid() {
            let p = POINT { x, y };
            let _ = ImmSetCompositionWindow(c, &COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: p, rcArea: Default::default() });
            let _ = ImmSetCandidateWindow(c, &CANDIDATEFORM { dwIndex: 0, dwStyle: CFS_EXCLUDE, ptCurrentPos: p, rcArea: RECT { left: x, top: y, right: x + 1, bottom: y + height } });
            let _ = ImmReleaseContext(hwnd(h), c);
        }
    }
}

/// Whether an instance is running and has come far enough to be spoken to.
pub fn there() -> bool {
    unsafe { FindWindowW(HOST, &home()).is_ok() }
}
/// Send a request to the instance that is already running.
pub fn call(c: Call) -> Option<u32> {
    call_if(c, |_| true)
}

pub fn call_if(c: Call, accept: impl FnOnce(u32) -> bool) -> Option<u32> {
    unsafe {
        let h = FindWindowW(HOST, &home()).ok()?;
        smooth_platform::wins::let_forward();
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if !accept(pid) { return None; }
        PostMessageW(Some(h), call_message(), WPARAM(c as usize), LPARAM(0)).ok().map(|_| pid)
    }
}

#[cfg(test)]
mod tests {
    use super::{needs_order, needs_raise, Above::*, RECT};

    const SCREEN: RECT = RECT { left: -1920, top: 0, right: 0, bottom: 1080 };
    const NEXT: RECT = RECT { left: 0, right: 1920, ..SCREEN };
    const LAYERS: &[isize] = &[1, 2, 3, 4]; // show, popup, over, input

    #[test]
    fn layers_already_on_top_stay_put() {
        assert!(!needs_raise(SCREEN, LAYERS, [Layer(2), Layer(3), Layer(4)]));
        assert!(!needs_raise(SCREEN, &[1, 4], [Layer(4)]));
        assert!(!needs_raise(SCREEN, &[4], []));
    }

    #[test]
    fn wrong_order_or_missing_layer_needs_repair() {
        assert!(needs_raise(SCREEN, LAYERS, [Layer(3), Layer(2), Layer(4)]));
        assert!(needs_raise(SCREEN, LAYERS, [Layer(2), Layer(4), Layer(3)]));
        assert!(needs_raise(SCREEN, LAYERS, [Layer(2), Layer(3)]));
        assert!(needs_raise(SCREEN, LAYERS, [Layer(2), Layer(3), Layer(4), Unknown]));
        assert!(needs_raise(SCREEN, &[4], std::iter::repeat_with(|| Hidden)));
    }

    #[test]
    fn even_one_pixel_over_any_layer_counts() {
        let popup = || Other { bounds: RECT { left: -1, ..NEXT }, cloaked: false };
        assert!(needs_raise(SCREEN, LAYERS, [popup(), Layer(2), Layer(3), Layer(4)]));
        assert!(needs_raise(SCREEN, LAYERS, [Layer(2), popup(), Layer(3), Layer(4)]));
        assert!(needs_raise(SCREEN, LAYERS, [Layer(2), Layer(3), popup(), Layer(4)]));
        assert!(needs_raise(SCREEN, LAYERS, [Layer(2), Layer(3), Layer(4), popup()]));
        assert!(needs_raise(SCREEN, &[4], [popup()]));
    }

    #[test]
    fn hidden_cloaked_empty_and_off_screen_windows_do_not_count() {
        assert!(!needs_raise(SCREEN, LAYERS, [
            Layer(2), Hidden, Other { bounds: SCREEN, cloaked: true }, Layer(3),
            Other { bounds: RECT { left: -50, right: -50, ..SCREEN }, cloaked: false },
            Other { bounds: RECT { top: 50, bottom: 50, ..SCREEN }, cloaked: false },
            Layer(4), Other { bounds: NEXT, cloaked: false },
        ]));
    }

    #[test]
    fn another_screens_four_layers_can_be_above_or_between_ours() {
        let other = || Other { bounds: NEXT, cloaked: false };
        assert!(!needs_raise(SCREEN, LAYERS, [Layer(2), Layer(3), Layer(4), other(), other(), other(), other()]));
        assert!(!needs_raise(SCREEN, LAYERS, [other(), Layer(2), other(), Layer(3), other(), Layer(4), other()]));
    }

    #[test]
    fn ensure_order_ignores_windows_above_top_and_repairs_gaps() {
        let on = || Other { bounds: SCREEN, cloaked: false };
        let off = || Other { bounds: NEXT, cloaked: false };
        assert!(!needs_order(SCREEN, LAYERS, [Layer(2), Layer(3), Layer(4), on()]));
        assert!(!needs_order(SCREEN, LAYERS, [Hidden, Layer(2), off(), Other { bounds: SCREEN, cloaked: true }, Layer(3), Layer(4)]));
        assert!(needs_order(SCREEN, LAYERS, [Layer(3), Layer(2), Layer(4)]));
        assert!(needs_order(SCREEN, LAYERS, [Layer(2), Layer(4), Layer(3)]));
        assert!(needs_order(SCREEN, LAYERS, [Layer(2), Layer(3)]));
        assert!(needs_order(SCREEN, LAYERS, [Layer(2), on(), Layer(3), Layer(4)]));
        assert!(needs_order(SCREEN, LAYERS, [Layer(2), Layer(3), Unknown, Layer(4)]));
        assert!(needs_order(SCREEN, LAYERS, std::iter::repeat_with(|| Hidden)));
    }
}
