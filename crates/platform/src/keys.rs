//! The keys the shell answers instead of Windows. The hook has a thread to itself: whatever the
//! rest of the program does, typing stays immediate.
use crate::Post;
use smooth_core::sets::Hotkey;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use windows::Win32::Foundation::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    /// The Windows key on its own.
    Win,
    /// Ctrl+Esc: open Start.
    Start,
    /// Win+1…9, counted from 0; with Shift: a new window.
    App(usize, bool),
    Quick,
    Tray,
    Search,
    /// Win+N: notifications.
    Notes,
    /// Win+Ctrl+V: per-app volume mixer.
    Sound,
    /// Win+V: what was copied.
    Clips,
    NewNote,
    /// Alt+Tab pressed; true goes backwards.
    Switch(bool),
    /// Alt released: go to the chosen window.
    SwitchDone,
    /// A key pressed while the switcher is open.
    SwitchKey(u16),
    VolumeUp,
    VolumeDown,
    Mute,
    /// Windows is about to change the language of the keyboard: Alt+Shift, Ctrl+Shift or Win+Space.
    Language,
    /// A custom hotkey assigned by the user (e.g. an app set).
    Hotkey(Hotkey),
    /// Captured while the user is recording a custom shortcut with Win held.
    Record(Hotkey),
}

static WIN: AtomicBool = AtomicBool::new(false);
static ALT_TAB: AtomicBool = AtomicBool::new(false);
static VOLUME: AtomicBool = AtomicBool::new(false);
static CLIPS: AtomicBool = AtomicBool::new(false);
// Low bit: active. One atomic transition keeps an old acknowledgement from clearing a new Tab.
static SWITCH: AtomicU64 = AtomicU64::new(0);

pub fn switching() -> bool { SWITCH.load(Relaxed) & 1 != 0 }
pub(crate) fn generation() -> u64 { SWITCH.load(Relaxed) >> 1 }
pub(crate) fn mirror(generation: u64) { SWITCH.store(generation << 1 | 1, Relaxed); }
pub(crate) fn finish(generation: u64) {
    let _ = SWITCH.compare_exchange(generation << 1 | 1, generation << 1, Relaxed, Relaxed);
}
pub fn end_switch(generation: u64) {
    if generation == 0 { SWITCH.fetch_and(!1, Relaxed); }
    else { finish(generation); crate::helper::switch_end(generation); }
}
/// Set while the user is recording a new custom hotkey in Settings.
static RECORDING: AtomicBool = AtomicBool::new(false);
const HANDOFF: u32 = WM_APP + 1;
static YIELDING: Mutex<Option<std::sync::mpsc::Sender<bool>>> = Mutex::new(None);
static THREAD: AtomicU32 = AtomicU32::new(0);
/// When keys for a screenshot were pressed last, in milliseconds since the start of Windows; 0 for never.
static SNIP: AtomicU64 = AtomicU64::new(0);
static HOTKEYS_GEN: AtomicU64 = AtomicU64::new(0);
static HOTKEYS: Mutex<Vec<Hotkey>> = Mutex::new(Vec::new());

/// Replace the active list of custom global hotkeys.
pub fn set_hotkeys(list: Vec<Hotkey>) {
    if let Ok(mut g) = HOTKEYS.lock() {
        if *g == list { return; }
        *g = list;
        HOTKEYS_GEN.fetch_add(1, Relaxed);
        drop(g);
        crate::helper::sync();
    }
}

pub fn configure(win: bool, alt_tab: bool, volume: bool, clips: bool) {
    WIN.store(win, Relaxed);
    ALT_TAB.store(alt_tab, Relaxed);
    VOLUME.store(volume, Relaxed);
    CLIPS.store(clips, Relaxed);
    // start/stop publishes these flags together with the new enabled state.
}

pub fn recording(on: bool) {
    if RECORDING.swap(on, Relaxed) != on { crate::helper::sync(); }
}

pub(crate) fn snapshot(enabled: bool) -> crate::helper::State {
    crate::helper::State {
        enabled, win: WIN.load(Relaxed), alt_tab: ALT_TAB.load(Relaxed), volume: VOLUME.load(Relaxed),
        clips: CLIPS.load(Relaxed), recording: RECORDING.load(Relaxed),
        hotkeys: HOTKEYS.lock().unwrap().iter().copied().take(64).collect(),
    }
}

pub(crate) fn snip() { SNIP.store(unsafe { GetTickCount64() }, Relaxed); }

/// Seconds since keys for a screenshot were pressed: Print Screen or Win+Shift+S.
pub fn since_snip() -> Option<u64> {
    let t = SNIP.load(Relaxed);
    (t != 0).then(|| unsafe { GetTickCount64() }.saturating_sub(t) / 1000)
}

/// What to do with one key event. No system calls, so it can be tested.
#[derive(Debug)]
struct Machine {
    win: bool,
    /// Something else was pressed while Win was down, and Windows saw it.
    used: bool,
    /// Something was pressed and we kept it, so Windows thinks Win was pressed alone.
    kept: bool,
    alt: bool,
    shift: bool,
    alt_kept: bool,
    ctrl_kept: bool,
    down: [bool; 256],
    /// Keys whose press never got to Windows.
    eaten: [bool; 256],
}
impl Default for Machine {
    fn default() -> Self {
        Self { win: false, used: false, kept: false, alt: false, shift: false, alt_kept: false, ctrl_kept: false, down: [false; 256], eaten: [false; 256] }
    }
}
#[derive(Debug, PartialEq, Default)]
struct Verdict {
    swallow: bool,
    /// Slip a meaningless key in, so that releasing Win or Alt does not count as pressing it alone.
    mask: bool,
    key: Option<Key>,
}
struct On {
    win: bool,
    alt_tab: bool,
    volume: bool,
    clips: bool,
    switching: bool,
    recording: bool,
}

/// The modifiers as Windows sees them.
struct Held {
    win: bool,
    alt: bool,
    shift: bool,
    ctrl: bool,
}

impl Machine {
    /// Some releases never arrive: after Win+L they go to the lock screen, and a program
    /// running as administrator keeps its keys to itself. Without this the letters typed next
    /// would be taken for shortcuts.
    fn agree(&mut self, vk: u16, h: Held) {
        if matches!(VIRTUAL_KEY(vk), VK_LWIN | VK_RWIN | VK_LMENU | VK_RMENU | VK_MENU | VK_LSHIFT | VK_RSHIFT | VK_SHIFT | VK_LCONTROL | VK_RCONTROL) {
            // These change with this very event.
            return;
        }
        self.win &= h.win;
        self.alt &= h.alt;
        self.shift &= h.shift;
        if !h.ctrl {
            self.down[VK_LCONTROL.0 as usize] = false;
            self.down[VK_RCONTROL.0 as usize] = false;
            self.down[VK_CONTROL.0 as usize] = false;
        }
        if !h.win {
            self.down[VK_LWIN.0 as usize] = false;
            self.down[VK_RWIN.0 as usize] = false;
        }
    }
    /// A release has to go where the press went. If Windows saw one and not the other, the key
    /// would stay down for every program.
    fn step(&mut self, vk: u16, down: bool, on: &On, hotkeys: &[Hotkey]) -> Verdict {
        let i = vk as usize & 255;
        let was = std::mem::replace(&mut self.down[i], down);
        let mut out = self.decide(vk, down, was, on, hotkeys);
        if !down {
            out.swallow = std::mem::take(&mut self.eaten[i]);
        } else if !out.swallow {
            self.eaten[i] = false;
        } else if !was {
            self.eaten[i] = true;
        }
        out
    }
    fn decide(&mut self, vk: u16, down: bool, was: bool, on: &On, hotkeys: &[Hotkey]) -> Verdict {
        let v = VIRTUAL_KEY(vk);
        let mut out = Verdict::default();
        match v {
            VK_LWIN | VK_RWIN => {
                if down {
                    if !was {
                        let chord = self.win || self.shift || self.alt || [VK_LCONTROL, VK_RCONTROL, VK_CONTROL].iter().any(|k| self.down[k.0 as usize]);
                        (self.win, self.used, self.kept) = (true, chord, false);
                    }
                } else {
                    self.win = false;
                    if was && (on.win && !self.used || self.kept) {
                        out.mask = true;
                        if !self.used && !self.kept {
                            out.key = Some(Key::Win);
                        }
                    }
                }
                return out;
            }
            VK_LMENU | VK_RMENU | VK_MENU => {
                if !down {
                    if on.switching {
                        out.key = Some(Key::SwitchDone);
                    }
                    if !on.switching && !self.alt_kept && self.shift {
                        out.key = Some(Key::Language);
                    }
                    out.mask = std::mem::take(&mut self.alt_kept);
                }
                self.alt = down;
                if self.win {
                    self.used = true;
                }
                return out;
            }
            VK_LSHIFT | VK_RSHIFT | VK_SHIFT => {
                let ctrl = self.down[VK_LCONTROL.0 as usize] || self.down[VK_RCONTROL.0 as usize];
                if !down && !on.switching && !self.alt_kept && !self.ctrl_kept && (self.alt || ctrl) {
                    out.key = Some(Key::Language);
                }
                self.used |= self.win && down;
                self.shift = down;
                return out;
            }
            VK_LCONTROL | VK_RCONTROL | VK_CONTROL => {
                if !down {
                    self.ctrl_kept = false;
                }
                self.used |= self.win && down;
                return out;
            }
            _ => {}
        }
        if on.volume && !self.win {
            let k = match v {
                VK_VOLUME_UP => Some(Key::VolumeUp),
                VK_VOLUME_DOWN => Some(Key::VolumeDown),
                VK_VOLUME_MUTE => Some(Key::Mute),
                _ => None,
            };
            if let Some(k) = k {
                return Verdict { swallow: true, mask: false, key: (down && !(was && k == Key::Mute)).then_some(k) };
            }
        }
        if v == VK_TAB && self.alt && !self.win && on.alt_tab {
            self.alt_kept = true;
            return Verdict { swallow: true, mask: false, key: down.then_some(Key::Switch(self.shift)) };
        }
        if on.switching && self.alt {
            self.alt_kept = true;
            return Verdict { swallow: true, mask: false, key: down.then_some(Key::SwitchKey(vk)) };
        }
        let ctrl = self.down[VK_LCONTROL.0 as usize] || self.down[VK_RCONTROL.0 as usize] || self.down[VK_CONTROL.0 as usize];
        if on.recording {
            // While recording a custom shortcut, capture Win+... combos here so Windows does not steal them.
            if self.win && !Hotkey::is_modifier(vk) && v != VK_ESCAPE {
                self.kept = true;
                if self.alt {
                    self.alt_kept = true;
                }
                if ctrl {
                    self.ctrl_kept = true;
                }
                let hk = Hotkey::new(ctrl, self.alt, self.shift, true, vk);
                return Verdict { swallow: true, mask: false, key: (down && !was).then_some(Key::Record(hk)) };
            }
            return out;
        }
        if let Some(hk) = hotkeys.iter().find(|h| h.matches(ctrl, self.alt, self.shift, self.win, vk)) {
            if self.win {
                self.kept = true;
            }
            if self.alt {
                self.alt_kept = true;
            }
            if ctrl {
                self.ctrl_kept = true;
            }
            return Verdict { swallow: true, mask: false, key: (down && !was).then_some(Key::Hotkey(*hk)) };
        }
        if v == VK_ESCAPE && ctrl && !self.alt && !self.shift && !self.win && on.win {
            return Verdict { swallow: true, mask: false, key: (down && !was).then_some(Key::Start) };
        }
        if self.win {
            if on.win && self.alt && !ctrl && !self.shift && vk == 0x4E {
                self.kept = true;
                self.alt_kept = true;
                return Verdict { swallow: true, mask: false, key: (down && !was).then_some(Key::NewNote) };
            }
            if !self.alt {
                let k = if ctrl {
                    match vk {
                        0x56 if on.win && !self.shift => Some(Key::Sound),
                        _ => None,
                    }
                } else {
                    match vk {
                        0x56 if on.clips && !self.shift => Some(Key::Clips),
                        _ if !on.win => None,
                        0x31..=0x39 => Some(Key::App(vk as usize - 0x31, self.shift)),
                        0x41 if !self.shift => Some(Key::Quick),
                        0x42 if !self.shift => Some(Key::Tray),
                        0x4E if !self.shift => Some(Key::Notes),
                        // Win+Shift+S is a screenshot and stays with Windows.
                        0x53 | 0x51 if !self.shift => Some(Key::Search),
                        _ => None,
                    }
                };
                if let Some(k) = k {
                    self.kept = true;
                    return Verdict { swallow: true, mask: false, key: (down && !was).then_some(k) };
                }
            }
            if down {
                self.used = true;
            } else if v == VK_SPACE {
                out.key = Some(Key::Language);
            }
        }
        out
    }
}

thread_local! {
    static SHOT: RefCell<Option<Post<()>>> = const { RefCell::new(None) };
    static STATE: RefCell<(Machine, Option<Post<Key>>, u64, Vec<Hotkey>)> = RefCell::new((Machine::default(), None, u64::MAX, Vec::new()));
}

const OURS: usize = 0x534d_4f4f;

fn mask_key() {
    const NOTHING: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
    unsafe {
        SendInput(&[press(NOTHING, false), press(NOTHING, true)], size_of::<INPUT>() as i32);
    }
}

fn press(v: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: v, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, dwExtraInfo: OURS, ..Default::default() } } }
}
/// Press Ctrl+V for the user.
pub fn paste() {
    unsafe {
        SendInput(&[press(VK_CONTROL, false), press(VK_V, false), press(VK_V, true), press(VK_CONTROL, true)], size_of::<INPUT>() as i32);
    }
}
/// Is something held down that would turn Ctrl+V into something else, or Enter, which would repeat?
pub fn busy() -> bool {
    [VK_LWIN, VK_RWIN, VK_SHIFT, VK_CONTROL, VK_MENU, VK_RETURN, VK_V].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0)
}

unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
            if k.dwExtraInfo != OURS {
                let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                let on = On {
                    win: WIN.load(Relaxed),
                    alt_tab: ALT_TAB.load(Relaxed),
                    volume: VOLUME.load(Relaxed),
                    clips: CLIPS.load(Relaxed),
                    switching: switching(),
                    recording: RECORDING.load(Relaxed),
                };
                let v = STATE.with_borrow_mut(|(m, post, gen, hotkeys)| {
                    let latest = HOTKEYS_GEN.load(Relaxed);
                    if *gen != latest {
                        if let Ok(list) = HOTKEYS.try_lock() {
                            *hotkeys = list.clone();
                            *gen = latest;
                        }
                    }
                    let held = |v: VIRTUAL_KEY| GetAsyncKeyState(v.0 as i32) < 0;
                    let v = VIRTUAL_KEY(k.vkCode as u16);
                    if v == VK_SNAPSHOT || down && v == VK_S && held(VK_SHIFT) && (held(VK_LWIN) || held(VK_RWIN)) {
                        snip();
                        SHOT.with_borrow(|p| { if let Some(p) = p { p(()); } });
                    }
                    m.agree(k.vkCode as u16, Held { win: held(VK_LWIN) || held(VK_RWIN), alt: held(VK_MENU), shift: held(VK_SHIFT), ctrl: held(VK_CONTROL) });
                    if on.switching && !m.alt && !held(VK_MENU) {
                        // Alt was released where we could not see it.
                        SWITCH.fetch_and(!1, Relaxed);
                        if let Some(p) = post.as_ref() {
                            p(Key::SwitchDone);
                        }
                    }
                    let v = m.step(k.vkCode as u16, down, &on, hotkeys);
                    if let (Some(key), Some(p)) = (v.key, post.as_ref()) {
                        // Before the shell gets to it, so the next key already goes to the switcher.
                        if matches!(key, Key::Switch(_)) {
                            let _ = SWITCH.try_update(Relaxed, Relaxed, |n| Some(n.wrapping_add(2) | 1));
                        }
                        p(key);
                    }
                    v
                });
                // Queue the mask on key-down too, before a busy system can process Win-up.
                // Keep forwarding both physical events so other Win shortcuts still work.
                if down && on.win && matches!(VIRTUAL_KEY(k.vkCode as u16), VK_LWIN | VK_RWIN) {
                    mask_key();
                }
                if v.mask {
                    mask_key();
                }
                if v.swallow {
                    return LRESULT(1);
                }
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

/// Install the hook. Does nothing if it is already there.
pub fn start(post: Post<Key>) {
    crate::helper::route(Some(post));
}
pub fn stop() {
    crate::helper::route(None);
}

pub(crate) fn idle() -> bool {
    !switching() && [VK_LWIN, VK_RWIN, VK_MENU, VK_CONTROL, VK_SHIFT].iter().all(|k| unsafe { GetAsyncKeyState(k.0 as i32) } >= 0)
}

pub(crate) fn install(post: Post<Key>, shot: Option<Post<()>>) -> bool {
    if THREAD.load(Relaxed) != 0 { return true; }
    let (tx, rx) = std::sync::mpsc::channel();
    crate::util::thread("keys", move || unsafe {
        let Ok(_lease) = crate::helper::lease() else { return };
        SHOT.set(shot);
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        STATE.set((Machine::default(), Some(post), u64::MAX, Vec::new()));
        let mut m = MSG::default();
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
        let Ok(h) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0) else { return };
        THREAD.store(GetCurrentThreadId(), Relaxed);
        if tx.send(()).is_err() {
            let _ = UnhookWindowsHookEx(h);
            THREAD.store(0, Relaxed);
            return;
        }
        let mut reply = None;
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            if m.message == HANDOFF {
                // Check on this thread too: a modifier may have arrived after the panel checked.
                if let Some(tx) = YIELDING.lock().unwrap().take() {
                    if idle() {
                        reply = Some(tx);
                        break;
                    }
                    let _ = tx.send(false);
                }
            }
        }
        let _ = UnhookWindowsHookEx(h);
        THREAD.store(0, Relaxed);
        if let Some(tx) = reply { let _ = tx.send(true); }
    });
    rx.recv_timeout(std::time::Duration::from_secs(2)).is_ok()
}
pub(crate) fn handoff() -> bool {
    if !idle() { return false; }
    let thread = THREAD.load(Relaxed);
    if thread == 0 { return true; }
    let (tx, rx) = std::sync::mpsc::channel();
    *YIELDING.lock().unwrap() = Some(tx);
    if unsafe { PostThreadMessageW(thread, HANDOFF, WPARAM(0), LPARAM(0)) }.is_ok() {
        if let Ok(ok) = rx.recv_timeout(std::time::Duration::from_millis(100)) { return ok; }
    }
    YIELDING.lock().unwrap().take();
    false
}

/// Remove the hook entirely, for example while a game runs.
pub(crate) fn uninstall() -> bool {
    let t = THREAD.load(Relaxed);
    if t != 0 {
        unsafe {
            let _ = PostThreadMessageW(t, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        for _ in 0..50 {
            if THREAD.load(Relaxed) == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        SWITCH.fetch_and(!1, Relaxed);
    }
    THREAD.load(Relaxed) == 0
}

#[cfg(test)]
pub(crate) fn synthetic_win() -> Key {
    let mut machine = Machine::default();
    let on = On { win: true, alt_tab: false, volume: false, clips: false, switching: false, recording: false };
    machine.step(VK_LWIN.0, true, &on, &[]);
    machine.step(VK_LWIN.0, false, &on, &[]).key.unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALL: On = On { win: true, alt_tab: true, volume: true, clips: true, switching: false, recording: false };
    fn run(m: &mut Machine, on: &On, keys: &[(u16, bool)]) -> Vec<Verdict> {
        run_with(m, on, keys, &[])
    }
    fn run_with(m: &mut Machine, on: &On, keys: &[(u16, bool)], hotkeys: &[Hotkey]) -> Vec<Verdict> {
        keys.iter().map(|k| m.step(k.0, k.1, on, hotkeys)).collect()
    }
    const LWIN: u16 = VK_LWIN.0;
    const ALT: u16 = VK_LMENU.0;
    const TAB: u16 = VK_TAB.0;

    #[test]
    fn win_alone_opens_start_and_hides_it_from_windows() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (LWIN, true), (LWIN, false)]);
        assert_eq!(v[2], Verdict { swallow: false, mask: true, key: Some(Key::Win) });
        assert!(v.iter().all(|v| !v.swallow));
    }
    #[test]
    fn windows_shortcuts_stay_with_windows() {
        // Win+E, Win+Shift+S
        for keys in [&[(LWIN, true), (0x45, true), (0x45, false), (LWIN, false)][..], &[(LWIN, true), (VK_LSHIFT.0, true), (0x53, true), (0x53, false), (VK_LSHIFT.0, false), (LWIN, false)]] {
            assert!(run(&mut Machine::default(), &ALL, keys).iter().all(|v| *v == Verdict::default()));
        }
    }
    #[test]
    fn win_release_needs_a_single_press() {
        for modifier in [VK_LSHIFT.0, VK_LCONTROL.0, VK_LMENU.0] {
            for (a, b) in [(modifier, LWIN), (LWIN, modifier)] {
                let v = run(&mut Machine::default(), &ALL, &[(a, true), (b, true), (b, false), (a, false), (LWIN, false)]);
                assert!(v.iter().all(|e| e.key != Some(Key::Win)));
            }
        }
    }
    #[test]
    fn numbered_apps() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (0x33, true), (0x33, true), (0x33, false), (LWIN, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::App(2, false)) });
        assert_eq!(v[2], Verdict { swallow: true, ..Default::default() }, "holding the key does not repeat");
        assert_eq!(v[4], Verdict { swallow: false, mask: true, key: None }, "start must not open afterwards");
    }
    #[test]
    fn what_was_copied() {
        const V: u16 = 0x56;
        let press = [(LWIN, true), (V, true), (V, true), (V, false), (LWIN, false)];
        // With and without the Windows key itself; neither opens the Start menu of Windows afterwards.
        for on in [ALL, On { win: false, ..ALL }] {
            let v = run(&mut Machine::default(), &on, &press);
            assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::Clips) });
            assert_eq!((v[2].key, v[2].swallow, v[3].swallow), (None, true, true));
            assert_eq!(v[4], Verdict { swallow: false, mask: true, key: None });
        }
        // Otherwise the list of Windows opens, and Win+Shift+V is somebody else's.
        for (on, keys) in [(On { clips: false, ..ALL }, &press[..]), (ALL, &[(LWIN, true), (VK_LSHIFT.0, true), (V, true), (V, false)])] {
            assert!(run(&mut Machine::default(), &on, keys).iter().all(|v| *v == Verdict::default()));
        }
        // Nothing else is touched when only this is on.
        let v = run(&mut Machine::default(), &On { win: false, ..ALL }, &[(LWIN, true), (0x33, true), (0x33, false), (LWIN, false)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn the_language_is_changed_by_windows() {
        const SHIFT: u16 = VK_LSHIFT.0;
        // Whichever goes down or up first: nothing is kept from Windows, nothing slipped in, and the shell hears of it.
        for (a, b) in [(ALT, SHIFT), (SHIFT, ALT), (VK_LCONTROL.0, SHIFT)] {
            for (first, last) in [(a, b), (b, a)] {
                let mut m = Machine::default();
                let v = run(&mut m, &ALL, &[(a, true), (b, true), (first, false), (last, false)]);
                assert!(v.iter().all(|v| !v.swallow && !v.mask));
                let told = v.iter().filter(|v| v.key.is_some()).count();
                assert!(v.iter().all(|v| v.key.is_none() || v.key == Some(Key::Language)) && told <= 1);
                assert!(told == 1 || a == VK_LCONTROL.0 && first == a, "{a:x} {first:x}");
            }
        }
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (VK_SPACE.0, true), (VK_SPACE.0, false), (LWIN, false)]);
        assert_eq!((v[2].key, v.iter().any(|v| v.swallow || v.mask)), (Some(Key::Language), false));
        // A capital letter is none of this.
        assert!(run(&mut Machine::default(), &ALL, &[(SHIFT, true), (0x41, true), (0x41, false), (SHIFT, false)]).iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn stale_switch_end_does_not_close_the_next_switch() {
        mirror(2);
        finish(1);
        assert!(switching());
        finish(2);
        assert!(!switching());
    }
    #[test]
    fn alt_tab() {
        let mut m = Machine::default();
        let v = run(&mut m, &ALL, &[(ALT, true), (TAB, true)]);
        assert_eq!(v[1].key, Some(Key::Switch(false)));
        let on = On { switching: true, ..ALL };
        let v = run(&mut m, &on, &[(TAB, false), (0x31, true), (ALT, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::SwitchKey(0x31)) });
        assert_eq!(v[2], Verdict { swallow: false, mask: true, key: Some(Key::SwitchDone) });
    }
    #[test]
    fn releases_follow_their_presses() {
        const CTRL: u16 = VK_LCONTROL.0;
        const W: u16 = 0x57;
        let mut m = Machine::default();
        // AltGr is Ctrl and Alt together; W was held before.
        run(&mut m, &ALL, &[(W, true), (CTRL, true), (VK_RMENU.0, true), (TAB, true)]);
        let on = On { switching: true, ..ALL };
        let v = run(&mut m, &on, &[(W, true), (W, false), (CTRL, false), (TAB, false), (0x31, true), (VK_RMENU.0, false)]);
        assert!(v[0].swallow, "repeats belong to the switcher");
        assert!(!v[1].swallow && !v[2].swallow, "Windows saw these go down");
        assert!(v[3].swallow, "and this one it did not");
        assert!(run(&mut m, &ALL, &[(0x31, false)])[0].swallow, "even when the switcher is gone");
        // Win+3, and Win is let go first: what repeats now is typed.
        let v = run(&mut m, &ALL, &[(LWIN, true), (0x33, true), (LWIN, false), (0x33, true), (0x33, false)]);
        assert!(v[1].swallow && !v[3].swallow && !v[4].swallow);
    }
    #[test]
    fn a_release_that_never_came() {
        let mut m = Machine::default();
        // Win+L; Win is let go on the lock screen.
        run(&mut m, &ALL, &[(LWIN, true), (0x4C, true)]);
        m.agree(0x41, Held { win: false, alt: false, shift: false, ctrl: false });
        assert_eq!(m.step(0x41, true, &ALL, &[]), Verdict::default(), "just the letter a");
    }
    #[test]
    fn everything_off_changes_nothing() {
        let off = On { win: false, alt_tab: false, volume: false, clips: false, switching: false, recording: false };
        let v = run(&mut Machine::default(), &off, &[(LWIN, true), (0x31, true), (0x56, true), (LWIN, false), (ALT, true), (TAB, true), (ALT, false), (VK_VOLUME_UP.0, true)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn notifications_volume_mixer_and_ctrl_esc() {
        const CTRL: u16 = VK_LCONTROL.0;
        const SHIFT: u16 = VK_LSHIFT.0;
        const ESC: u16 = VK_ESCAPE.0;
        const N: u16 = 0x4E;
        const V: u16 = 0x56;
        let keys = [(LWIN, true), (VK_LMENU.0, true), (N, true), (N, true), (N, false), (VK_LMENU.0, false), (LWIN, false)];
        let v = run(&mut Machine::default(), &ALL, &keys);
        assert_eq!(v.iter().filter_map(|x| x.key).collect::<Vec<_>>(), [Key::NewNote]);
        // Win+N opens notifications without triggering Start on release.
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (N, true), (N, true), (N, false), (LWIN, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::Notes) });
        assert_eq!((v[2].key, v[2].swallow, v[3].swallow), (None, true, true));
        assert_eq!(v[4], Verdict { swallow: false, mask: true, key: None });
        // Win+Ctrl+V opens app volume in either modifier order, without opening Start or clipboard.
        for seq in [
            [(LWIN, true), (CTRL, true), (V, true), (V, true), (V, false), (CTRL, false), (LWIN, false)],
            [(CTRL, true), (LWIN, true), (V, true), (V, true), (V, false), (LWIN, false), (CTRL, false)],
        ] {
            let v = run(&mut Machine::default(), &ALL, &seq);
            assert_eq!(v[2], Verdict { swallow: true, mask: false, key: Some(Key::Sound) });
            assert_eq!((v[3].key, v[3].swallow, v[4].swallow), (None, true, true));
            assert!(v.iter().all(|x| !matches!(x.key, Some(Key::Win | Key::Clips))));
        }
        // Ctrl+Esc opens Start; releasing Ctrl first still swallows Esc up.
        let v = run(&mut Machine::default(), &ALL, &[(CTRL, true), (ESC, true), (ESC, true), (CTRL, false), (ESC, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::Start) });
        assert_eq!((v[2].key, v[2].swallow, v[4].swallow), (None, true, true));
        // Ctrl+Shift+Esc (Task Manager) is never swallowed and never opens Start.
        let tm = run(&mut Machine::default(), &ALL, &[(CTRL, true), (SHIFT, true), (ESC, true), (ESC, false), (SHIFT, false), (CTRL, false)]);
        assert!(tm.iter().all(|v| !v.swallow && !v.mask && v.key != Some(Key::Start)));
        // With Win key handling off, all three stay completely with Windows.
        for keys in [
            &[(LWIN, true), (N, true), (N, false), (LWIN, false)][..],
            &[(LWIN, true), (CTRL, true), (V, true), (V, false), (CTRL, false), (LWIN, false)][..],
            &[(CTRL, true), (ESC, true), (ESC, false), (CTRL, false)][..],
        ] {
            assert!(run(&mut Machine::default(), &On { win: false, ..ALL }, keys).iter().all(|v| *v == Verdict::default()));
        }
    }
    #[test]
    fn custom_set_hotkeys_fire_once_and_mask_modifiers() {
        const CTRL: u16 = VK_LCONTROL.0;
        const SHIFT: u16 = VK_LSHIFT.0;
        let hk1 = Hotkey::parse("Ctrl+Alt+1").unwrap();
        let hk2 = Hotkey::parse("Win+Alt+G").unwrap();
        let hk3 = Hotkey::parse("Alt+Shift+G").unwrap();
        let list = [hk1, hk2, hk3];

        // Ctrl+Alt+1 fires once even when held, swallows key-up, masks Alt on release.
        let v = run_with(&mut Machine::default(), &ALL, &[(CTRL, true), (ALT, true), (0x31, true), (0x31, true), (0x31, false), (ALT, false), (CTRL, false)], &list);
        assert_eq!(v[2], Verdict { swallow: true, mask: false, key: Some(Key::Hotkey(hk1)) });
        assert_eq!((v[3].key, v[3].swallow, v[4].swallow), (None, true, true));
        assert!(v[5].mask && v[5].key.is_none());

        // Win+Alt+G fires and masks both Alt and Win so Start does not open.
        let v = run_with(&mut Machine::default(), &ALL, &[(LWIN, true), (ALT, true), (0x47, true), (0x47, false), (ALT, false), (LWIN, false)], &list);
        assert_eq!(v[2], Verdict { swallow: true, mask: false, key: Some(Key::Hotkey(hk2)) });
        assert!(v[4].mask && v[5].mask && v.iter().all(|x| x.key != Some(Key::Win)));

        // Alt+Shift+G does not trigger a fake language switch when released.
        let v = run_with(&mut Machine::default(), &ALL, &[(ALT, true), (SHIFT, true), (0x47, true), (0x47, false), (SHIFT, false), (ALT, false)], &list);
        assert_eq!(v[2].key, Some(Key::Hotkey(hk3)));
        assert!(v.iter().all(|x| x.key != Some(Key::Language)));

        // Recording mode suppresses firing custom hotkeys and captures Win+... chords.
        let rec = On { recording: true, ..ALL };
        let v = run_with(&mut Machine::default(), &rec, &[(CTRL, true), (ALT, true), (0x31, true), (0x31, false), (ALT, false), (CTRL, false)], &list);
        assert!(v.iter().all(|x| x.key.is_none() && !x.swallow));
        let v = run_with(&mut Machine::default(), &rec, &[(LWIN, true), (ALT, true), (0x47, true), (0x47, false), (ALT, false), (LWIN, false)], &list);
        assert_eq!(v[2], Verdict { swallow: true, mask: false, key: Some(Key::Record(hk2)) });
        assert!(v[5].mask && v.iter().all(|x| x.key != Some(Key::Win)));
    }
}
