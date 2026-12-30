//! Audio toggles and UIA tree probes for the Rust client (Phoenix), development or official build.
//! Never invoke `rtc-disconnect`.
use super::signs::Sign;
use smooth_platform::tray::DiscordKind;
use smooth_platform::{util, wins};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{BOOL, Result};
use windows::Win32::Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, GetLastError, HWND, LPARAM, STILL_ACTIVE, WPARAM};
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button { Mic, Audio }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TreeState {
    /// No visible Development window was found, or UIA failed.
    #[default]
    Unknown,
    /// The Development window is minimised (`IsIconic`); its tree is stale.
    Minimized,
    /// A non-minimised Development window was read cleanly via UIA.
    Visible { in_call: bool, sign: Option<Sign> },
}

pub struct PressOutcome {
    pub sent: Option<Instant>,
    pub tree: Option<TreeState>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForegroundStep {
    Wait,
    Restore,
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ForegroundCheck {
    pub dev_pid: u32,
    pub previous: isize,
    pub previous_pid: u32,
    pub previous_exists: bool,
    pub previous_visible: bool,
    pub current: isize,
    pub current_pid: u32,
}

/// Pure rule for giving the foreground back after a Development toggle:
/// only restore `previous` once if Development itself took the foreground and `previous`
/// still exists, is visible, and does not belong to Development.
pub fn foreground_step(c: ForegroundCheck) -> ForegroundStep {
    if c.previous == 0 || !c.previous_exists || !c.previous_visible || c.previous_pid == c.dev_pid {
        return ForegroundStep::Stop;
    }
    if c.current == c.previous || c.current == 0 {
        return ForegroundStep::Wait;
    }
    if c.current_pid == c.dev_pid {
        return ForegroundStep::Restore;
    }
    ForegroundStep::Stop
}

fn window_class(kind: DiscordKind) -> &'static str {
    match kind {
        DiscordKind::Classic => "Chrome_WidgetWin_1",
        DiscordKind::Development => "Zed::Window",
    }
}

fn eligible(h: HWND, pid: u32, kind: DiscordKind) -> bool {
    unsafe {
        let mut class = [0; 128];
        wins::pid(h) == pid
            && IsWindowVisible(h).as_bool()
            && GetClassNameW(h, &mut class) > 0
            && util::text(&class) == window_class(kind)
            && !wins::title(util::id(h)).trim().is_empty()
    }
}

pub fn windows(pid: u32, kind: DiscordKind) -> Vec<isize> {
    struct Search { pid: u32, kind: DiscordKind, hits: Vec<isize> }
    unsafe extern "system" fn visit(h: HWND, data: LPARAM) -> BOOL {
        let s = unsafe { &mut *(data.0 as *mut Search) };
        if eligible(h, s.pid, s.kind) {
            s.hits.push(util::id(h));
        }
        BOOL(1)
    }
    let mut s = Search { pid, kind, hits: Vec::new() };
    unsafe { let _ = EnumWindows(Some(visit), LPARAM(&mut s as *mut _ as isize)); }
    s.hits
}

pub fn process_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    unsafe {
        match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(handle) => {
                let mut code = 0u32;
                let alive = GetExitCodeProcess(handle, &mut code).is_err() || code == STILL_ACTIVE.0 as u32;
                let _ = CloseHandle(handle);
                alive
            }
            Err(_) => GetLastError() != ERROR_INVALID_PARAMETER,
        }
    }
}

fn choose<T>(mut found: Vec<(i32, T)>, button: Button) -> Option<T> {
    if found.len() != 2 || found[0].0 == found[1].0 { return None; }
    found.sort_by_key(|v| v.0);
    Some(found.swap_remove(matches!(button, Button::Audio) as usize).1)
}

fn locate_classic(uia: &IUIAutomation, pid: u32, button: Button) -> Result<Option<(isize, IUIAutomationTogglePattern)>> {
    unsafe {
        let buttons = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ButtonControlTypeId.0))?;
        let toggles = uia.CreatePropertyCondition(UIA_IsTogglePatternAvailablePropertyId, &VARIANT::from(true))?;
        let condition = uia.CreateAndCondition(&buttons, &toggles)?;
        let mut found = Vec::new();
        for window in windows(pid, DiscordKind::Classic) {
            let root = uia.ElementFromHandle(util::hwnd(window))?;
            let list = root.FindAll(TreeScope_Descendants, &condition)?;
            for i in 0..list.Length()? {
                let b = list.GetElement(i)?;
                if !b.CurrentClassName()?.to_string().contains("audioButtonWithMenu") { continue; }
                let rect = b.CurrentBoundingRectangle()?;
                if rect.left >= rect.right || rect.top >= rect.bottom || !b.CurrentIsEnabled()?.as_bool() {
                    return Ok(None);
                }
                let toggle = b.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)?;
                found.push((rect.left, (window, toggle)));
            }
        }
        if found.len() == 2 && found[0].1.0 != found[1].1.0 { return Ok(None); }
        Ok(choose(found, button))
    }
}

fn dev_button_id(button: Button) -> &'static str {
    match button {
        Button::Mic => "user-panel-mute",
        Button::Audio => "user-panel-deafen",
    }
}

fn toggle_on(state: ToggleState) -> Option<bool> {
    if state == ToggleState_On {
        Some(true)
    } else if state == ToggleState_Off {
        Some(false)
    } else {
        None
    }
}

pub fn dev_audio_sign(muted: Option<bool>, deafened: Option<bool>) -> Option<Sign> {
    match (muted, deafened) {
        (Some(_), Some(true)) => Some(Sign::Deafened),
        (Some(true), Some(false)) => Some(Sign::Muted),
        (Some(false), Some(false)) => Some(Sign::Connected),
        _ => None,
    }
}

fn locate_dev(uia: &IUIAutomation, pid: u32, button: Button) -> Result<Option<(isize, IUIAutomationTogglePattern)>> {
    let id = dev_button_id(button);
    unsafe {
        let by_id = uia.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from(id))?;
        let toggles = uia.CreatePropertyCondition(UIA_IsTogglePatternAvailablePropertyId, &VARIANT::from(true))?;
        let condition = uia.CreateAndCondition(&by_id, &toggles)?;
        let mut found = Vec::new();
        for window in windows(pid, DiscordKind::Development) {
            let root = uia.ElementFromHandle(util::hwnd(window))?;
            let list = root.FindAll(TreeScope_Descendants, &condition)?;
            for i in 0..list.Length()? {
                let b = list.GetElement(i)?;
                if b.CurrentAutomationId()?.to_string() != id { continue; }
                if !b.CurrentIsEnabled()?.as_bool() { return Ok(None); }
                let toggle = b.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)?;
                found.push((window, toggle));
            }
        }
        if found.len() != 1 { return Ok(None); }
        Ok(found.pop())
    }
}

fn read_dev_window(uia: &IUIAutomation, h: HWND) -> Result<TreeState> {
    unsafe {
        if !IsWindow(Some(h)).as_bool() || !IsWindowVisible(h).as_bool() {
            return Ok(TreeState::Unknown);
        }
        if IsIconic(h).as_bool() {
            return Ok(TreeState::Minimized);
        }
        let root = uia.ElementFromHandle(h)?;
        let c_disc = uia.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from("rtc-disconnect"))?;
        let c_mute = uia.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from("user-panel-mute"))?;
        let c_deaf = uia.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from("user-panel-deafen"))?;
        let c_audio = uia.CreateOrCondition(&c_mute, &c_deaf)?;
        let condition = uia.CreateOrCondition(&c_disc, &c_audio)?;
        let list = root.FindAll(TreeScope_Descendants, &condition)?;
        let mut in_call = false;
        let (mut muted, mut mute_hits) = (None, 0u32);
        let (mut deafened, mut deaf_hits) = (None, 0u32);
        for i in 0..list.Length()? {
            let el = list.GetElement(i)?;
            let id = el.CurrentAutomationId()?.to_string();
            match id.as_str() {
                // Only check presence; never retrieve InvokePattern or activate disconnect.
                "rtc-disconnect" => in_call = true,
                "user-panel-mute" => {
                    mute_hits += 1;
                    if mute_hits == 1 {
                        muted = el
                            .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                            .ok()
                            .and_then(|t| t.CurrentToggleState().ok())
                            .and_then(toggle_on);
                    } else {
                        muted = None;
                    }
                }
                "user-panel-deafen" => {
                    deaf_hits += 1;
                    if deaf_hits == 1 {
                        deafened = el
                            .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                            .ok()
                            .and_then(|t| t.CurrentToggleState().ok())
                            .and_then(toggle_on);
                    } else {
                        deafened = None;
                    }
                }
                _ => {}
            }
        }
        if IsIconic(h).as_bool() {
            return Ok(TreeState::Minimized);
        }
        Ok(TreeState::Visible { in_call, sign: dev_audio_sign(muted, deafened) })
    }
}

/// Probe a `DiscordKind::Development` (the Rust client (Phoenix), development or official build)
/// process without holding any locks. Any UIA error yields `Unknown`.
pub fn read_dev_tree(uia: &IUIAutomation, pid: u32) -> TreeState {
    let wins = windows(pid, DiscordKind::Development);
    if wins.is_empty() {
        return TreeState::Unknown;
    }
    let Some(&open) = wins.iter().find(|&&w| unsafe { !IsIconic(util::hwnd(w)).as_bool() }) else {
        return TreeState::Minimized;
    };
    read_dev_window(uia, util::hwnd(open)).unwrap_or(TreeState::Unknown)
}

fn check_foreground(dev_pid: u32, previous: isize, previous_pid: u32) -> ForegroundStep {
    let prev_hwnd = util::hwnd(previous);
    let previous_exists = previous != 0 && unsafe { IsWindow(Some(prev_hwnd)).as_bool() };
    let previous_visible = previous_exists && unsafe { IsWindowVisible(prev_hwnd).as_bool() };
    let actual_prev_pid = if previous_exists { wins::pid(prev_hwnd) } else { 0 };
    let current = wins::foreground();
    let current_pid = if current != 0 { wins::pid(util::hwnd(current)) } else { 0 };
    foreground_step(ForegroundCheck {
        dev_pid,
        previous,
        previous_pid: if actual_prev_pid != 0 { actual_prev_pid } else { previous_pid },
        previous_exists: previous_exists && actual_prev_pid == previous_pid,
        previous_visible,
        current,
        current_pid,
    })
}

fn confirmed_flip(before: Option<bool>, button: Button, sign: Option<Sign>) -> bool {
    let (Some(was_on), Some(sign)) = (before, sign) else { return false };
    let now_on = match button {
        Button::Mic => matches!(sign, Sign::Muted | Sign::Deafened),
        Button::Audio => sign == Sign::Deafened,
    };
    now_on != was_on
}

fn press_classic(uia: &IUIAutomation, pid: u32, button: Button, live: &AtomicBool) -> PressOutcome {
    let start = Instant::now();
    for delay in [0, 1100, 2300] {
        std::thread::sleep(Duration::from_millis(delay).saturating_sub(start.elapsed()));
        if !live.load(Ordering::Acquire) || start.elapsed() > Duration::from_millis(2600) { break; }
        if let Ok(Some((window, toggle))) = locate_classic(uia, pid, button) {
            if !eligible(util::hwnd(window), pid, DiscordKind::Classic)
                || !live.load(Ordering::Acquire)
                || start.elapsed() > Duration::from_millis(2700)
            {
                break;
            }
            let sent = Instant::now();
            return PressOutcome { sent: unsafe { toggle.Toggle().ok().map(|_| sent) }, tree: None };
        }
    }
    PressOutcome { sent: None, tree: None }
}

/// Who had the keyboard before the last click, while Development may still be giving it back.
static BEFORE: Mutex<Option<(Instant, isize, u32)>> = Mutex::new(None);

/// Which click is the last one: an earlier one leaves the foreground to it.
static CLICK: AtomicU64 = AtomicU64::new(0);
/// How long Development stays in front to take a click, and how long it may still come forward on its own.
const HOLD: Duration = Duration::from_millis(60);
const LATE: Duration = Duration::from_millis(600);
const VERY_LATE: Duration = Duration::from_millis(3000);

/// What to do about Development in front after a click on it while it was minimised.
/// It comes forward by itself but stays minimised; when it is open, somebody wanted to see it.
pub fn after_away(step: ForegroundStep, minimised: bool) -> ForegroundStep {
    match step {
        ForegroundStep::Restore if !minimised => ForegroundStep::Stop,
        s => s,
    }
}

/// Behind other windows a minimised Development leaves a click lying for up to several seconds, in front it takes it
/// at once (by its own log). It comes forward after every click anyway, so it is let in front for a moment first.
fn press_away(
    window: HWND,
    pid: u32,
    toggle: &IUIAutomationTogglePattern,
    (previous, previous_pid): (isize, u32),
    live: &AtomicBool,
    report: &mut dyn FnMut(PressOutcome),
) {
    let click = CLICK.fetch_add(1, Ordering::AcqRel) + 1;
    let give_back = previous != 0 && previous_pid != pid;
    let is_front = || wins::foreground() == util::id(window);
    if !is_front() {
        unsafe { let _ = SetForegroundWindow(window); }
        let asked = Instant::now();
        while !is_front() && asked.elapsed() < Duration::from_millis(40) {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    let front = is_front();
    let sent = Instant::now();
    let done = unsafe { toggle.Toggle() }.is_ok();
    if done && front {
        // It answers once it is through with what came before.
        unsafe { SendMessageTimeoutW(window, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 150, None) };
        std::thread::sleep(HOLD.saturating_sub(sent.elapsed()));
    }
    let look = || after_away(check_foreground(pid, previous, previous_pid), unsafe { IsIconic(window).as_bool() });
    let back = || unsafe { let _ = SetForegroundWindow(util::hwnd(previous)); };
    if give_back && look() == ForegroundStep::Restore {
        back();
    }
    report(PressOutcome { sent: done.then_some(sent), tree: done.then_some(TreeState::Minimized) });
    if !done || !give_back {
        return;
    }
    let until = sent + if front { LATE } else { VERY_LATE };
    while Instant::now() < until && live.load(Ordering::Acquire) && CLICK.load(Ordering::Acquire) == click {
        match look() {
            ForegroundStep::Restore => back(),
            ForegroundStep::Stop => return,
            ForegroundStep::Wait => {}
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Look for a button, only so that the next time is quick.
pub fn warm(uia: &IUIAutomation, pid: u32) {
    let _ = locate_dev(uia, pid, Button::Mic);
}

fn press_dev(uia: &IUIAutomation, pid: u32, button: Button, live: &AtomicBool, report: &mut dyn FnMut(PressOutcome)) {
    let start = Instant::now();
    for delay in [0, 450, 1100] {
        std::thread::sleep(Duration::from_millis(delay).saturating_sub(start.elapsed()));
        if !live.load(Ordering::Acquire) || start.elapsed() > Duration::from_millis(2600) { break; }
        if let Ok(Some((window, toggle))) = locate_dev(uia, pid, button) {
            if !eligible(util::hwnd(window), pid, DiscordKind::Development)
                || !live.load(Ordering::Acquire)
                || start.elapsed() > Duration::from_millis(2700)
            {
                break;
            }
            let mut previous = wins::foreground();
            let mut previous_pid = if previous != 0 { wins::pid(util::hwnd(previous)) } else { 0 };
            let away = unsafe { IsIconic(util::hwnd(window)).as_bool() };
            // Minimised and still in front: nobody but a click brought it there.
            let recent = if away { VERY_LATE } else { Duration::from_millis(500) };
            if let Ok(mut b) = BEFORE.lock() {
                if previous_pid != pid {
                    *b = Some((Instant::now(), previous, previous_pid));
                } else if let Some((_, h, p)) = b.filter(|b| b.0.elapsed() < recent) {
                    // The click before has just brought Development forward.
                    (previous, previous_pid) = (h, p);
                }
            }
            if away {
                return press_away(util::hwnd(window), pid, &toggle, (previous, previous_pid), live, report);
            }
            CLICK.fetch_add(1, Ordering::AcqRel);
            let before = unsafe { toggle.CurrentToggleState().ok().and_then(toggle_on) };
            let sent = Instant::now();
            if unsafe { toggle.Toggle() }.is_err() {
                return report(PressOutcome { sent: None, tree: None });
            }
            let mut watching_fg = previous != 0 && previous_pid != pid;
            let mut confirmed = None;
            let mut checked = [false; 2];
            let fg_deadline = sent + Duration::from_millis(300);
            while live.load(Ordering::Acquire) {
                if watching_fg {
                    match check_foreground(pid, previous, previous_pid) {
                        ForegroundStep::Restore => {
                            unsafe { let _ = SetForegroundWindow(util::hwnd(previous)); }
                            watching_fg = false;
                        }
                        ForegroundStep::Stop => watching_fg = false,
                        ForegroundStep::Wait => {
                            if Instant::now() >= fg_deadline {
                                watching_fg = false;
                            }
                        }
                    }
                }
                let elapsed = sent.elapsed();
                let probe_now = if confirmed.is_none() && !checked[0] && elapsed >= Duration::from_millis(75) {
                    checked[0] = true;
                    true
                } else if confirmed.is_none() && !checked[1] && elapsed >= Duration::from_millis(210) {
                    checked[1] = true;
                    true
                } else {
                    false
                };
                if probe_now {
                    let reading = read_dev_tree(uia, pid);
                    match reading {
                        TreeState::Minimized => confirmed = Some(TreeState::Minimized),
                        TreeState::Visible { in_call, sign } => {
                            if confirmed_flip(before, button, sign) || checked[1] {
                                confirmed = Some(TreeState::Visible { in_call, sign });
                            }
                        }
                        TreeState::Unknown => {
                            if checked[1] {
                                confirmed = Some(TreeState::Unknown);
                            }
                        }
                    }
                    if watching_fg {
                        match check_foreground(pid, previous, previous_pid) {
                            ForegroundStep::Restore => {
                                unsafe { let _ = SetForegroundWindow(util::hwnd(previous)); }
                                watching_fg = false;
                            }
                            ForegroundStep::Stop => watching_fg = false,
                            ForegroundStep::Wait => {}
                        }
                    }
                }
                if !watching_fg && (confirmed.is_some() || checked[1]) {
                    break;
                }
                if Instant::now() >= fg_deadline && checked[1] {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            return report(PressOutcome { sent: Some(sent), tree: confirmed });
        }
    }
    report(PressOutcome { sent: None, tree: None });
}

/// Retry discovery while the accessibility tree is built. A failed
/// Toggle may already have reached Discord, so never retry the action itself.
pub fn press(pid: u32, kind: DiscordKind, button: Button, live: &AtomicBool, report: &mut dyn FnMut(PressOutcome)) {
    let Ok(uia): Result<IUIAutomation> = (unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }) else {
        return report(PressOutcome { sent: None, tree: None });
    };
    match kind {
        DiscordKind::Classic => report(press_classic(&uia, pid, button, live)),
        DiscordKind::Development => press_dev(&uia, pid, button, live, report),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_unique_left_right_pair() {
        for button in [Button::Mic, Button::Audio] {
            for xs in [vec![], vec![3], vec![8, 8], vec![1, 3, 7]] {
                assert!(choose(xs.into_iter().map(|x| (x, x)).collect(), button).is_none());
            }
        }
        assert_eq!(choose(vec![(6, 1), (-4, 2)], Button::Mic), Some(2));
        assert_eq!(choose(vec![(6, 1), (-4, 2)], Button::Audio), Some(1));
    }

    /// Only looks, presses nothing: `SMOOTH_DISCORD_PID` is a running Development.
    #[test]
    #[ignore = "needs a running Discord"]
    fn how_long_a_button_takes_to_find() {
        let pid = std::env::var("SMOOTH_DISCORD_PID").unwrap().parse().unwrap();
        for n in 0..5 {
            util::thread("look", move || {
                let t = Instant::now();
                let uia: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.unwrap();
                let made = t.elapsed();
                let hit = matches!(locate_dev(&uia, pid, Button::Mic), Ok(Some(_)));
                println!("{n}: {hit} made {made:?}, all {:?}", t.elapsed());
            });
            std::thread::sleep(Duration::from_millis(700));
        }
    }

    #[test]
    fn foreground_restore_rule() {
        let base = ForegroundCheck {
            dev_pid: 200,
            previous: 10,
            previous_pid: 100,
            previous_exists: true,
            previous_visible: true,
            current: 10,
            current_pid: 100,
        };
        // Still on the previous window: keep waiting.
        assert_eq!(foreground_step(base), ForegroundStep::Wait);
        // Transient null foreground during switch: wait.
        assert_eq!(foreground_step(ForegroundCheck { current: 0, current_pid: 0, ..base }), ForegroundStep::Wait);
        // Development took the foreground: restore once.
        assert_eq!(foreground_step(ForegroundCheck { current: 20, current_pid: 200, ..base }), ForegroundStep::Restore);
        // User switched to a third window: do not interfere.
        assert_eq!(foreground_step(ForegroundCheck { current: 30, current_pid: 300, ..base }), ForegroundStep::Stop);
        // Development was already in front: do nothing.
        assert_eq!(foreground_step(ForegroundCheck { previous_pid: 200, current: 20, current_pid: 200, ..base }), ForegroundStep::Stop);
        // Previous window closed or hidden: do not restore.
        assert_eq!(foreground_step(ForegroundCheck { previous_exists: false, current: 20, current_pid: 200, ..base }), ForegroundStep::Stop);
        assert_eq!(foreground_step(ForegroundCheck { previous_visible: false, current: 20, current_pid: 200, ..base }), ForegroundStep::Stop);
        assert_eq!(foreground_step(ForegroundCheck { previous: 0, current: 20, current_pid: 200, ..base }), ForegroundStep::Stop);
    }

    #[test]
    fn minimised_development_is_sent_back_but_an_opened_one_stays() {
        use ForegroundStep::*;
        assert_eq!(after_away(Restore, true), Restore);
        assert_eq!(after_away(Restore, false), Stop);
        for minimised in [false, true] {
            assert_eq!(after_away(Wait, minimised), Wait);
            assert_eq!(after_away(Stop, minimised), Stop);
        }
    }

    #[test]
    fn dev_audio_sign_combines_mute_and_deafen() {
        assert_eq!(dev_audio_sign(Some(false), Some(false)), Some(Sign::Connected));
        assert_eq!(dev_audio_sign(Some(true), Some(false)), Some(Sign::Muted));
        assert_eq!(dev_audio_sign(Some(false), Some(true)), Some(Sign::Deafened));
        assert_eq!(dev_audio_sign(Some(true), Some(true)), Some(Sign::Deafened));
        assert_eq!(dev_audio_sign(None, Some(false)), None);
        assert_eq!(dev_audio_sign(Some(true), None), None);
        assert_eq!(dev_audio_sign(None, Some(true)), None);
        assert_eq!(dev_audio_sign(None, None), None);
    }
}
