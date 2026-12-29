//! The language of the keyboard: which one is on, and how to change it.
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::UI::Input::Ime::ImmGetDefaultIMEWnd;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Language {
    pub layout: isize,
    /// Three letters, as the taskbar has them.
    pub short: String,
    pub name: String,
}
impl Language {
    pub fn new(layout: isize) -> Self {
        // The lower half of a layout is its language.
        let name = native(layout as u32 & 0xffff);
        let mut rest = name.chars();
        let first = rest.next().into_iter().flat_map(char::to_uppercase);
        Self { layout, short: name.chars().take(3).flat_map(char::to_uppercase).collect(), name: first.chain(rest).collect() }
    }
}

/// What a language calls itself.
fn native(id: u32) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetLocaleInfoW(id, LOCALE_SNATIVELANGUAGENAME, Some(&mut b)) };
    String::from_utf16_lossy(&b[..(n - 1).max(0) as usize])
}

/// Every layout that can be switched to, in the order Windows goes through them.
pub fn layouts() -> Vec<isize> {
    unsafe {
        let mut list = vec![HKL::default(); GetKeyboardLayoutList(None).max(0) as usize];
        let n = GetKeyboardLayoutList(Some(&mut list)).max(0) as usize;
        list.truncate(n);
        list.into_iter().map(|h| h.0 as isize).collect()
    }
}

/// The window that is being typed into. The one in front may only be the frame around it.
fn typing() -> Option<HWND> {
    unsafe {
        let front = GetForegroundWindow();
        if front.is_invalid() {
            return None;
        }
        let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let known = GetGUIThreadInfo(GetWindowThreadProcessId(front, None), &mut g).is_ok();
        Some(if known && !g.hwndFocus.is_invalid() { g.hwndFocus } else { front })
    }
}

/// The layout that is on where the user is typing.
pub fn now() -> Option<isize> {
    unsafe {
        let h = typing()?;
        // A console names the program in it as its owner, but the keys go to somebody else, who also has this window.
        let ime = ImmGetDefaultIMEWnd(h);
        let layout = |h: HWND| GetKeyboardLayout(GetWindowThreadProcessId(h, None)).0 as isize;
        let of = if ime.is_invalid() { 0 } else { layout(ime) };
        Some(if of != 0 { of } else { layout(h) }).filter(|l| *l != 0)
    }
}

/// Ask the window that is being typed into to change to this layout. Windows does the same when
/// Alt+Shift is pressed, and with that every other window gets it too.
pub fn switch(layout: isize) -> bool {
    typing().is_some_and(|h| unsafe { PostMessageW(Some(h), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(layout)) }.is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn languages_by_name() {
        for (id, short, name) in [(0x0419_0419, "РУС", "Русский"), (0x0409_0409, "ENG", "English"), (0x0422_0422, "УКР", "Українська")] {
            let l = Language::new(id);
            assert_eq!((l.short.as_str(), l.name.as_str()), (short, name));
        }
        // Whatever comes back, it must not fail.
        assert_eq!(Language::new(0xfffe).short.chars().count(), Language::new(0xfffe).name.chars().count().min(3));
        assert!(!layouts().is_empty());
    }
}
