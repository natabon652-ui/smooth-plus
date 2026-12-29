//! Clicks anywhere on any screen while something of ours is open, so that it closes even when the keyboard was never
//! ours to lose: in a game, or on a part of a bar that takes no keyboard.
//! Nothing is held up by this, unlike by a mouse hook, and nothing listens while nothing is open.
use crate::jobs::{Link, Msg};
use smooth_platform::util::{hwnd, id, text, thread};
use smooth_platform::wins;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// What was clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Click {
    pub monitor: isize,
    /// One of our own windows: it hears about the click itself.
    pub ours: bool,
    /// It does not take the keyboard, like other docks and what suggests words while typing.
    pub passive: bool,
    /// A keyboard on the screen.
    pub keys: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Away {
    No,
    /// The keyboard goes where the click went.
    Yes,
    /// Nobody takes the keyboard, so it goes back to who had it.
    AndBack,
}

/// Whether a click leaves what is open on `monitor`.
pub fn away(c: Click, monitor: isize) -> Away {
    match c {
        Click { ours: true, .. } | Click { keys: true, .. } => Away::No,
        // Suggestions for what is being typed are next to it.
        Click { passive: true, .. } if c.monitor == monitor => Away::No,
        Click { passive: true, .. } => Away::AndBack,
        _ => Away::Yes,
    }
}

const LISTEN: u32 = WM_APP + 1;

#[derive(Default)]
pub struct Clicks {
    /// The window that hears them; there from the first time on.
    window: Option<isize>,
    on: bool,
}

impl Clicks {
    pub fn listen(&mut self, on: bool, link: &Link) {
        if on == self.on {
            return;
        }
        self.on = on;
        if self.window.is_none() {
            let (tx, rx) = std::sync::mpsc::channel();
            let link = link.clone();
            thread("clicks", move || run(link, tx));
            self.window = rx.recv().ok();
        }
        if let Some(h) = self.window {
            unsafe {
                let _ = PostMessageW(Some(hwnd(h)), LISTEN, WPARAM(on as usize), LPARAM(0));
            }
        }
    }
}

fn run(link: Link, ready: std::sync::mpsc::Sender<isize>) {
    unsafe {
        let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("Static"), None, WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None) else { return };
        let _ = ready.send(id(h));
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            match m.message {
                LISTEN => register(h, m.wParam.0 != 0),
                WM_INPUT if pressed(HRAWINPUT(m.lParam.0 as _)) => {
                    if let Some(c) = under_pointer() {
                        link.send(Msg::Click(c));
                    }
                }
                _ => {}
            }
            DispatchMessageW(&m);
        }
    }
}

fn register(h: HWND, on: bool) {
    let mouse = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 2,
        dwFlags: if on { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
        hwndTarget: if on { h } else { HWND::default() },
    };
    unsafe {
        let _ = RegisterRawInputDevices(&[mouse], size_of::<RAWINPUTDEVICE>() as u32);
    }
}

/// Whether this is a button going down.
fn pressed(input: HRAWINPUT) -> bool {
    let mut r = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    unsafe {
        let n = GetRawInputData(input, RID_INPUT, Some(&mut r as *mut _ as _), &mut size, size_of::<RAWINPUTHEADER>() as u32);
        n != u32::MAX && n > 0 && r.header.dwType == RIM_TYPEMOUSE.0 && {
            let flags = r.data.mouse.Anonymous.Anonymous.usButtonFlags as u32;
            flags & (RI_MOUSE_LEFT_BUTTON_DOWN | RI_MOUSE_RIGHT_BUTTON_DOWN | RI_MOUSE_MIDDLE_BUTTON_DOWN) != 0
        }
    }
}

fn under_pointer() -> Option<Click> {
    unsafe {
        let mut p = POINT::default();
        GetCursorPos(&mut p).ok()?;
        let h = GetAncestor(WindowFromPoint(p), GA_ROOT);
        if h.is_invalid() {
            return None;
        }
        let mut name = [0; 64];
        GetClassNameW(h, &mut name);
        Some(Click {
            monitor: MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST).0 as isize,
            ours: wins::pid(h) == std::process::id(),
            passive: GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE.0 != 0,
            keys: matches!(text(&name).as_str(), "OSKMainClass" | "IPTip_Main_Window"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_elsewhere_closes_and_one_that_belongs_here_does_not() {
        let desktop = Click { monitor: 2, ours: false, passive: false, keys: false };
        // Another window or the desktop, on this screen or another one.
        assert_eq!(away(desktop, 1), Away::Yes);
        assert_eq!(away(desktop, 2), Away::Yes);
        // Our own windows know what to do.
        assert_eq!(away(Click { ours: true, ..desktop }, 1), Away::No);
        assert_eq!(away(Click { ours: true, passive: true, ..desktop }, 1), Away::No);
        // Suggestions beside the text stay usable; another dock on another screen is somewhere else.
        assert_eq!(away(Click { passive: true, ..desktop }, 2), Away::No);
        assert_eq!(away(Click { passive: true, ..desktop }, 1), Away::AndBack);
        // The keyboard on the screen types into what is open, wherever it is.
        assert_eq!(away(Click { keys: true, passive: true, ..desktop }, 1), Away::No);
    }
    /// Only listens, presses nothing: click around while it runs.
    #[test]
    #[ignore = "needs somebody who clicks"]
    fn hears_clicks_on_every_screen() {
        let (link, rx) = Link::new(0);
        let mut c = Clicks::default();
        let hear = |ms| {
            std::thread::sleep(std::time::Duration::from_millis(ms));
            rx.try_iter().filter_map(|m| if let Msg::Click(c) = m { Some(c) } else { None }).collect::<Vec<_>>()
        };
        c.listen(true, &link);
        println!("on: {:?}", hear(15_000));
        c.listen(false, &link);
        hear(200);
        println!("off: {}", hear(4000).len());
        c.listen(true, &link);
        println!("on again: {}", hear(6000).len());
    }
}
