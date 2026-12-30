//! Notification-area icons. Programs send them to whatever window is called `Shell_TrayWnd`;
//! this one stands in front of Explorer's, keeps a copy, and passes every message on.
use crate::image::{self, Pixels};
use crate::util::{hwnd, id, text};
use crate::Post;
use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiscordKind {
    Classic,
    /// The Rust client (Phoenix), development or official build.
    Development,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Icon {
    pub hwnd: isize,
    pub uid: u32,
    guid: u128,
    /// Receipt of an actual Discord image, including a resend of the same pixels.
    pub discord: Option<(u32, std::time::Instant, DiscordKind)>,
    /// Window handles, list positions and tooltips can all change during a session.
    pub pin_key: String,
    pub tip: String,
    pub image: Option<std::sync::Arc<Pixels>>,
    pub hidden: bool,
    callback: u32,
    version: u32,
}

fn discord_guid(guid: u128) -> Option<DiscordKind> {
    if guid == 0 {
        return None;
    }
    // NOTIFYICONDATA travels as raw GUID bytes, read by parse as a little-endian u128.
    let actual = GUID::from_values(
        guid as u32,
        (guid >> 32) as u16,
        (guid >> 48) as u16,
        ((guid >> 64) as u64).to_le_bytes(),
    );
    if GUID::from_u128(0x38ab0780_3d94_4c5a_bfce_32d2f0311417) == actual {
        return Some(DiscordKind::Development);
    }
    let classic = [
        0x699e423d_73da_42ba_b94e_881ff8672467,
        0x8bdf397e_37fc_440a_ac55_ec80cc585152,
        0xd9c5e1da_d4ab_424f_97cf_00c2ce9bec67,
    ]
    .into_iter()
    .any(|v| GUID::from_u128(v) == actual);
    classic.then_some(DiscordKind::Classic)
}

/// Which Discord client an executable belongs to.
/// `Discord.exe`, `DiscordPTB.exe`, and `DiscordCanary.exe` directly inside a folder
/// whose name starts with `phoenix-` (any case) are `Development` (the Rust client
/// (Phoenix), development or official build); elsewhere they are `Classic`.
/// `DiscordDevelopment.exe` is always `Development`.
pub fn discord_kind(path: &str) -> Option<DiscordKind> {
    let p = std::path::Path::new(path);
    let name = p.file_name()?.to_str()?.to_ascii_lowercase();
    let phoenix = p
        .parent()
        .and_then(|d| d.file_name())
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.to_ascii_lowercase().starts_with("phoenix-"));
    match name.as_str() {
        "discord.exe" | "discordptb.exe" | "discordcanary.exe" => Some(if phoenix { DiscordKind::Development } else { DiscordKind::Classic }),
        "discorddevelopment.exe" => Some(DiscordKind::Development),
        _ => None,
    }
}

impl Icon {
    fn discord_owner(&self) -> Option<(u32, DiscordKind)> {
        self.discord_owner_with(owner_pid, crate::util::process_path, |pid| crate::wins::has_visible_class(pid, "Zed::Window"))
    }

    fn discord_owner_with(
        &self,
        pid_of: impl FnOnce(&Icon) -> u32,
        path_of: impl FnOnce(u32) -> Option<String>,
        has_zed: impl FnOnce(u32) -> bool,
    ) -> Option<(u32, DiscordKind)> {
        let known = discord_guid(self.guid);
        let fallback = if self.guid == 0 {
            match self.pin_key.split(':').nth(1) {
                Some("discord" | "discordptb" | "discordcanary") => Some(DiscordKind::Classic),
                Some("discorddevelopment") => Some(DiscordKind::Development),
                _ => None,
            }
        } else {
            None
        };
        if known.is_none() && fallback.is_none() {
            return None;
        }
        let pid = pid_of(self);
        if let Some(path) = path_of(pid) {
            return match discord_kind(&path) {
                Some(DiscordKind::Classic) if has_zed(pid) => Some(DiscordKind::Development),
                other => other,
            }
            .map(|kind| (pid, kind));
        }
        known.filter(|_| pid != 0).map(|kind| (pid, kind))
    }

    pub fn available(&self) -> bool {
        !self.hidden && !self.of_windows() && self.image.is_some()
    }

    /// Volume, network, battery and notifications, which Windows itself puts there.
    pub fn of_windows(&self) -> bool {
        (0x7820_AE73..=0x7820_AE76).contains(&(self.guid as u32))
    }
}

fn pin_key(r: &Request, by_guid: bool) -> String {
    if by_guid {
        return format!("guid:{:032x}", r.guid);
    }
    let h = hwnd(r.hwnd);
    if let Some(path) = crate::util::process_path(crate::wins::pid(h)) {
        return format!("app:{}:{}", crate::util::file_stem(&path).to_lowercase(), r.uid);
    }
    // A higher-integrity process may not allow a query for its executable.
    let mut name = [0u16; 256];
    let len = unsafe { GetClassNameW(h, &mut name) };
    format!("class:{}:{}", String::from_utf16_lossy(&name[..len as usize]), r.uid)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Icons(Vec<Icon>),
    /// An old-style balloon: icon owner, title, text.
    Balloon {
        hwnd: isize,
        title: String,
        body: String,
    },
    /// What programs show on their taskbar buttons, all of it.
    Marks(Vec<Mark>),
}

/// What a program put on the taskbar button of one of its windows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mark {
    pub hwnd: isize,
    pub progress: Option<Progress>,
    /// A small picture for the corner, usually the number of unread messages.
    pub badge: Option<std::sync::Arc<Pixels>>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Progress {
    /// At work, nobody knows for how long.
    Busy,
    /// 0-1.
    Going(f32),
    Paused(f32),
    Failed(f32),
}
impl Progress {
    /// Whether there is anything to show yet.
    pub fn started(self) -> bool {
        matches!(self, Progress::Busy) || self.part() > 0.0
    }
    fn part(self) -> f32 {
        match self {
            Progress::Busy => 0.0,
            Progress::Going(v) | Progress::Paused(v) | Progress::Failed(v) => v,
        }
    }
}

/// `ITaskbarList3` turns its calls into these messages for the list of tasks.
const TASK_VALUE: u32 = WM_USER + 64;
const TASK_STATE: u32 = WM_USER + 65;
const TASK_OVERLAY: u32 = WM_USER + 79;

/// Take in one of them. True when there is something new to show.
fn mark(list: &mut Vec<Mark>, m: u32, h: isize, l: isize, picture: impl Fn(isize) -> Option<Pixels>) -> bool {
    let at = list.iter().position(|o| o.hwnd == h);
    let mut now = at.map_or_else(|| Mark { hwnd: h, ..Default::default() }, |i| list[i].clone());
    let part = now.progress.map_or(0.0, Progress::part);
    match m {
        TASK_VALUE => {
            // Half a percent is as fine as a small bar can show.
            let v = ((l.clamp(0, 0xFFFF) as f32 / 65535.0) * 200.0).round() / 200.0;
            now.progress = Some(match now.progress {
                Some(Progress::Paused(_)) => Progress::Paused(v),
                Some(Progress::Failed(_)) => Progress::Failed(v),
                _ => Progress::Going(v),
            });
        }
        TASK_STATE => {
            now.progress = match TBPFLAG(l as i32) {
                TBPF_INDETERMINATE => Some(Progress::Busy),
                TBPF_NORMAL => Some(Progress::Going(part)),
                TBPF_ERROR => Some(Progress::Failed(part)),
                TBPF_PAUSED => Some(Progress::Paused(part)),
                _ => None,
            };
        }
        TASK_OVERLAY => now.badge = if l == 0 { None } else { picture(l).map(Into::into) },
        _ => return false,
    }
    let empty = now.progress.is_none() && now.badge.is_none();
    match at {
        Some(i) if empty => {
            list.remove(i);
            true
        }
        Some(i) if list[i] != now => {
            list[i] = now;
            true
        }
        None if !empty => {
            list.push(now);
            true
        }
        _ => false,
    }
}

/// One request to add, change or remove an icon, as it travels between processes.
#[derive(Debug, PartialEq)]
struct Request {
    what: u32,
    hwnd: isize,
    uid: u32,
    flags: u32,
    callback: u32,
    hicon: isize,
    tip: String,
    state: u32,
    mask: u32,
    info: String,
    version: u32,
    title: String,
    guid: u128,
}
fn parse(b: &[u8]) -> Option<Request> {
    let u = |at: usize| b.get(at..at + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()));
    let s = |at: usize, n: usize| b.get(at..at + n * 2).map(|x| text(&x.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>())).unwrap_or_default();
    if u(0)? != 0x3475_3423 {
        return None;
    }
    const N: usize = 8;
    Some(Request {
        what: u(4)?,
        // Handles travel as 32 bits and are sign-extended.
        hwnd: u(N + 4)? as i32 as isize,
        uid: u(N + 8)?,
        flags: u(N + 12)?,
        callback: u(N + 16)?,
        hicon: u(N + 20)? as i32 as isize,
        tip: s(N + 24, 128),
        state: u(N + 280).unwrap_or(0),
        mask: u(N + 284).unwrap_or(0),
        info: s(N + 288, 256),
        version: u(N + 800).unwrap_or(0),
        title: s(N + 804, 64),
        guid: b.get(N + 936..N + 952).map_or(0, |x| u128::from_le_bytes(x.try_into().unwrap())),
    })
}

const ADD: u32 = 0;
const MODIFY: u32 = 1;
const DELETE: u32 = 2;
const SETVERSION: u32 = 4;

/// Apply a request. Returns whether the list changed, or `None` if there was no such icon.
fn apply(list: &mut Vec<Icon>, r: &Request, image: impl Fn(isize) -> Option<Pixels>) -> Option<bool> {
    let by_guid = r.flags & NIF_GUID.0 != 0 && r.guid != 0;
    let at = list.iter().position(|i| if by_guid { i.guid == r.guid } else { i.hwnd == r.hwnd && i.uid == r.uid });
    match r.what {
        DELETE => at.map(|i| {
            list.remove(i);
            true
        }),
        SETVERSION => at.map(|i| {
            list[i].version = r.version;
            false
        }),
        ADD | MODIFY => {
            if r.what == MODIFY && at.is_none() {
                return None;
            }
            let i = at.unwrap_or_else(|| {
                list.push(Icon { hwnd: r.hwnd, uid: r.uid, guid: if by_guid { r.guid } else { 0 }, pin_key: pin_key(r, by_guid), ..Default::default() });
                list.len() - 1
            });
            let before = list[i].clone();
            let o = &mut list[i];
            // A program that names its icon by GUID may leave its window out of later requests.
            // Keep the one we know, or the icon is taken for dead and removed.
            if r.hwnd != 0 {
                (o.hwnd, o.uid) = (r.hwnd, r.uid);
            }
            if r.flags & NIF_MESSAGE.0 != 0 {
                o.callback = r.callback;
            }
            if r.flags & NIF_TIP.0 != 0 {
                o.tip = r.tip.clone();
            }
            if r.flags & NIF_ICON.0 != 0 {
                if at.is_none() || before.hwnd != o.hwnd || o.discord.is_some() || before.image.is_none() {
                    let owner = o.discord.filter(|_| before.hwnd == o.hwnd).map(|d| (d.0, d.2)).or_else(|| o.discord_owner());
                    o.discord = owner.map(|(pid, kind)| (pid, std::time::Instant::now(), kind));
                }
                if let Some(p) = image(r.hicon) {
                    if o.image.as_deref() != Some(&p) {
                        o.image = Some(p.into());
                    }
                } else if o.discord.is_some() {
                    o.image = None;
                }
            }
            if r.flags & NIF_STATE.0 != 0 && r.mask & NIS_HIDDEN.0 != 0 {
                o.hidden = r.state & NIS_HIDDEN.0 != 0;
            }
            Some(before != list[i] || at.is_none())
        }
        _ => Some(false),
    }
}

/// Programs tell of a badge only when it changes, so the bar hands them on to itself when it starts again.
fn badges_file() -> std::path::PathBuf {
    crate::util::data_dir().join("badges.bin")
}
fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
/// The time, then for each badge: window, process, size and picture. Progress is out of date at once, so it is left out.
fn pack_badges(marks: &[Mark], now: u64, pid: impl Fn(isize) -> u32) -> Vec<u8> {
    let mut out = now.to_le_bytes().to_vec();
    for (m, b) in marks.iter().filter_map(|m| Some((m, m.badge.as_ref()?))) {
        out.extend((m.hwnd as i64).to_le_bytes());
        [pid(m.hwnd), b.w, b.h].iter().for_each(|v| out.extend(v.to_le_bytes()));
        out.extend(&b.bgra);
    }
    out
}
/// Only from a moment ago, and only for windows that are still there and of the same process.
fn unpack_badges(data: &[u8], now: u64, pid: impl Fn(isize) -> u32) -> Vec<Mark> {
    fn take<const N: usize>(d: &mut &[u8]) -> Option<[u8; N]> {
        let (a, rest) = d.split_first_chunk::<N>()?;
        *d = rest;
        Some(*a)
    }
    let (mut d, mut out) = (data, vec![]);
    let Some(then) = take::<8>(&mut d).map(u64::from_le_bytes) else { return out };
    if now.abs_diff(then) > 60 {
        return out;
    }
    while let Some(h) = take::<8>(&mut d) {
        let hwnd = i64::from_le_bytes(h) as isize;
        let Some([p, w, h]) = (|| Some([take::<4>(&mut d)?, take::<4>(&mut d)?, take::<4>(&mut d)?].map(u32::from_le_bytes)))() else { break };
        let size = w as usize * h as usize * 4;
        if !(1..=256).contains(&w) || !(1..=256).contains(&h) || d.len() < size {
            break;
        }
        let (bgra, rest) = d.split_at(size);
        d = rest;
        if p != 0 && pid(hwnd) == p {
            out.push(Mark { hwnd, progress: None, badge: Some(std::sync::Arc::new(Pixels { w, h, bgra: bgra.to_vec() })) });
        }
    }
    out
}

#[test]
fn badges_outlive_a_restart_of_the_bar() {
    let badge = |v: u8| Some(std::sync::Arc::new(Pixels { w: 2, h: 3, bgra: vec![v; 24] }));
    let marks = [
        Mark { hwnd: 5, progress: Some(Progress::Busy), badge: badge(7) },
        Mark { hwnd: 6, progress: Some(Progress::Going(0.5)), badge: None },
        Mark { hwnd: 8, progress: None, badge: badge(9) },
    ];
    let data = pack_badges(&marks, 1000, |h| h as u32 * 10);
    let same = |h: isize| h as u32 * 10;
    assert_eq!(unpack_badges(&data, 1003, same), [Mark { hwnd: 5, progress: None, badge: badge(7) }, Mark { hwnd: 8, progress: None, badge: badge(9) }]);
    // The window went, or its number belongs to another program now.
    assert_eq!(unpack_badges(&data, 1003, |h| if h == 5 { 0 } else { 80 }).len(), 1);
    assert_eq!(unpack_badges(&data, 1003, |_| 1).len(), 0);
    // Too old to be believed, cut off, or empty.
    assert!(unpack_badges(&data, 1100, same).is_empty());
    assert_eq!(unpack_badges(&data[..data.len() - 1], 1003, same).len(), 1);
    assert!(unpack_badges(&[], 1003, same).is_empty());
}

struct Host {
    icons: Vec<Icon>,
    marks: Vec<Mark>,
    post: Post<Event>,
}
thread_local!(static HOST: RefCell<Option<Host>> = const { RefCell::new(None) });
static WINDOW: AtomicIsize = AtomicIsize::new(0);

fn explorer() -> Option<HWND> {
    crate::taskbar::explorer_bars().into_iter().next()
}
fn forward(m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(h) = explorer() else { return LRESULT(0) };
    let mut out = 0usize;
    unsafe {
        SendMessageTimeoutW(h, m, w, l, SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT, 350, Some(&mut out));
    }
    LRESULT(out as isize)
}

const TASKS: PCWSTR = w!("TaskbandHWND");

/// Programs look on the first taskbar for the window that keeps the list of tasks. Without it `ITaskbarList` refuses to
/// work at all, which some programs do not survive. Ours keeps a copy and passes everything on to the one of Explorer.
unsafe extern "system" fn tasks(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if !(WM_USER..0xC000).contains(&m) {
            return DefWindowProcW(h, m, w, l);
        }
        if matches!(m, TASK_VALUE | TASK_STATE | TASK_OVERLAY) {
            let news = HOST.with_borrow_mut(|host| {
                let host = host.as_mut()?;
                let owner = w.0 as isize;
                let changed = IsWindow(Some(hwnd(owner))).as_bool() && mark(&mut host.marks, m, owner, l.0, |i| image::from_hicon(HICON(i as _)));
                changed.then(|| (host.post.clone(), host.marks.clone()))
            });
            if let Some((p, v)) = news {
                p(Event::Marks(v));
            }
        }
        let real = explorer().map(|e| GetPropW(e, TASKS)).unwrap_or_default();
        if real.is_invalid() {
            return LRESULT(0);
        }
        if matches!(m, TASK_VALUE | TASK_STATE) {
            let _ = SendNotifyMessageW(HWND(real.0), m, w, l);
            return LRESULT(0);
        }
        let mut out = 0usize;
        SendMessageTimeoutW(HWND(real.0), m, w, l, SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT, 350, Some(&mut out));
        LRESULT(out as isize)
    }
}

const RAISE: usize = 1;
static LAST_BAR: AtomicIsize = AtomicIsize::new(0);
// This is an icon refresh, not an Explorer restart. A dock can rebuild all
// of its monitor bindings on TaskbarCreated. Leave genuine broadcasts alone.
fn dock(path: &str) -> bool {
    let exe = path.rsplit(['\\', '/']).next().unwrap_or(path);
    ["Nexus.exe", "Nexus-Ultimate.exe", "Nexus Ultimate.exe", "WorkShelf.exe"]
        .iter().any(|name| exe.eq_ignore_ascii_case(name))
}
unsafe fn announce() {
    struct Refresh {
        message: u32,
        recipients: std::collections::HashMap<u32, bool>,
    }
    unsafe extern "system" fn notify(h: HWND, p: LPARAM) -> BOOL {
        unsafe {
            let refresh = &mut *(p.0 as *mut Refresh);
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let send = refresh.recipients.entry(pid).or_insert_with(|| {
                pid != std::process::id() && !crate::util::process_path(pid).is_some_and(|s| dock(&s))
            });
            if *send {
                let _ = SendNotifyMessageW(h, refresh.message, WPARAM(0), LPARAM(0));
            }
        }
        BOOL(1)
    }
    unsafe {
        let mut refresh = Refresh { message: RegisterWindowMessageW(w!("TaskbarCreated")), recipients: Default::default() };
        if refresh.message != 0 {
            let _ = EnumWindows(Some(notify), LPARAM(&mut refresh as *mut _ as isize));
        }
    }
}

#[test]
fn icon_refresh_leaves_docks_alone() {
    assert!(dock(r"C:\Program Files\Winstep\NeXuS.exe"));
    assert!(dock("WorkShelf.exe"));
    assert!(!dock(r"C:\Nexus.exe\another.exe"));
    assert!(!dock("MyNexus.exe"));
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_COPYDATA => {
                let c = &*(l.0 as *const COPYDATASTRUCT);
                let through = forward(m, w, l);
                if c.dwData != 1 || c.lpData.is_null() {
                    return through;
                }
                let bytes = std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize);
                let Some(r) = parse(bytes) else { return through };
                let mut ok = through;
                let mut events = vec![];
                HOST.with_borrow_mut(|host| {
                    let Some(host) = host else { return };
                    match apply(&mut host.icons, &r, |i| image::from_hicon(HICON(i as _))) {
                        Some(changed) => {
                            ok = LRESULT(1);
                            if changed {
                                events.push((host.post.clone(), Event::Icons(host.icons.clone())));
                            }
                        }
                        None => ok = LRESULT(0),
                    }
                    if r.what <= MODIFY && r.flags & NIF_INFO.0 != 0 && !r.info.is_empty() {
                        events.push((host.post.clone(), Event::Balloon { hwnd: r.hwnd, title: r.title.clone(), body: r.info.clone() }));
                    }
                });
                for (p, e) in events {
                    p(e);
                }
                ok
            }
            WM_TIMER => {
                // Explorer raises its own window now and then; whoever is in front gets the icons.
                if FindWindowW(w!("Shell_TrayWnd"), None).is_ok_and(|f| f != h) {
                    let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
                let bar = explorer().map_or(0, id);
                if LAST_BAR.swap(bar, Relaxed) != bar && bar != 0 {
                    announce();
                }
                let dead = HOST.with_borrow_mut(|host| {
                    let host = host.as_mut()?;
                    let n = host.icons.len();
                    host.icons.retain(|i| IsWindow(Some(hwnd(i.hwnd))).as_bool());
                    (n != host.icons.len()).then(|| (host.post.clone(), host.icons.clone()))
                });
                if let Some((p, i)) = dead {
                    p(Event::Icons(i));
                }
                let gone = HOST.with_borrow_mut(|host| {
                    let host = host.as_mut()?;
                    let n = host.marks.len();
                    host.marks.retain(|i| IsWindow(Some(hwnd(i.hwnd))).as_bool());
                    (n != host.marks.len()).then(|| (host.post.clone(), host.marks.clone()))
                });
                if let Some((p, v)) = gone {
                    p(Event::Marks(v));
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(h);
                LRESULT(0)
            }
            WM_DESTROY => {
                let _ = RemovePropW(h, TASKS);
                PostQuitMessage(0);
                LRESULT(0)
            }
            // Everything else that programs ask of the taskbar goes to the real one.
            // Registered broadcasts (including TaskbarCreated) already reach Explorer directly.
            _ if (WM_USER..0xC000).contains(&m) => forward(m, w, l),
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}

/// Start collecting icons. Programs are asked to send theirs again.
pub fn start(post: Post<Event>) {
    if WINDOW.load(Relaxed) != 0 {
        return;
    }
    crate::util::thread("tray", move || unsafe {
        let Ok(hi) = GetModuleHandleW(None) else { return };
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: w!("Shell_TrayWnd"), ..Default::default() };
        RegisterClassW(&wc);
        let kept = std::fs::read(badges_file()).map(|d| unpack_badges(&d, unix_now(), |h| crate::wins::pid(hwnd(h)))).unwrap_or_default();
        if !kept.is_empty() {
            post(Event::Marks(kept.clone()));
        }
        HOST.set(Some(Host { icons: vec![], marks: kept, post }));
        let Ok(h) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("Shell_TrayWnd"), None, WS_POPUP, 0, 0, 0, 0, None, None, Some(hi.into()), None) else { return };
        // Programs look for the notification area inside.
        let _ = CreateWindowExW(Default::default(), w!("Static"), None, WS_CHILD, 0, 0, 0, 0, Some(h), None, Some(hi.into()), None);
        // Programs running as administrator are allowed to talk to us, and so are the ones below.
        let _ = ChangeWindowMessageFilterEx(h, WM_COPYDATA, MSGFLT_ALLOW, None);
        let wc = WNDCLASSW { lpfnWndProc: Some(tasks), hInstance: hi.into(), lpszClassName: w!("SmoothTasks"), ..Default::default() };
        RegisterClassW(&wc);
        if let Ok(list) = CreateWindowExW(Default::default(), w!("SmoothTasks"), None, WS_CHILD, 0, 0, 0, 0, Some(h), None, Some(hi.into()), None) {
            let _ = SetPropW(h, TASKS, Some(HANDLE(list.0)));
        }
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        WINDOW.store(id(h), Relaxed);
        LAST_BAR.store(explorer().map_or(0, id), Relaxed);
        SetTimer(Some(h), RAISE, 2000, None);
        announce();
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
        HOST.with_borrow(|host| {
            if let Some(host) = host {
                let _ = std::fs::write(badges_file(), pack_badges(&host.marks, unix_now(), |h| crate::wins::pid(hwnd(h))));
            }
        });
        WINDOW.store(0, Relaxed);
        HOST.with_borrow(|host| {
            if let Some(host) = host {
                (host.post)(Event::Icons(Vec::new()));
                (host.post)(Event::Marks(Vec::new()));
            }
        });
        let _ = UnregisterClassW(w!("Shell_TrayWnd"), Some(hi.into()));
        let _ = UnregisterClassW(w!("SmoothTasks"), Some(hi.into()));
    });
}
pub fn running() -> bool {
    WINDOW.load(Relaxed) != 0
}
pub fn stop() {
    let h = WINDOW.load(Relaxed);
    if h != 0 {
        unsafe {
            let _ = PostMessageW(Some(hwnd(h)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        for _ in 0..100 {
            if WINDOW.load(Relaxed) == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Click {
    Left,
    /// The second click; the first was already sent.
    Double,
    Right,
    Middle,
}

/// Tell the icon's owner it was clicked at a point on screen.
pub fn click(i: &Icon, c: Click, x: i32, y: i32) {
    unsafe {
        if i.callback == 0 || !IsWindow(Some(hwnd(i.hwnd))).as_bool() {
            return;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd(i.hwnd), Some(&mut pid));
        crate::wins::allow_forward(pid);
        let modern = i.version >= 4;
        let send = |msg: u32| {
            let (w, l) = if modern { (((y as u16 as usize) << 16) | x as u16 as usize, ((i.uid << 16) | msg) as isize) } else { (i.uid as usize, msg as isize) };
            let _ = SendNotifyMessageW(hwnd(i.hwnd), i.callback, WPARAM(w), LPARAM(l));
        };
        send(WM_MOUSEMOVE);
        match c {
            Click::Left => {
                send(WM_LBUTTONDOWN);
                send(WM_LBUTTONUP);
                if i.version >= 3 {
                    send(NIN_SELECT);
                }
            }
            Click::Double => {
                send(WM_LBUTTONDBLCLK);
                send(WM_LBUTTONUP);
            }
            Click::Right => {
                send(WM_RBUTTONDOWN);
                send(WM_RBUTTONUP);
                if i.version >= 3 {
                    send(WM_CONTEXTMENU);
                }
            }
            Click::Middle => {
                send(WM_MBUTTONDOWN);
                send(WM_MBUTTONUP);
            }
        }
    }
}
pub fn owner_pid(i: &Icon) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd(i.hwnd), Some(&mut pid)) };
    pid
}
pub fn double_click_time() -> std::time::Duration {
    std::time::Duration::from_millis(unsafe { GetDoubleClickTime() } as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wire(what: u32, uid: u32, flags: u32, tip: &str) -> Vec<u8> {
        let mut b = vec![0u8; 8 + 956];
        let mut put = |at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put(0, 0x3475_3423);
        put(4, what);
        put(8 + 4, 0xFFFF_FF00);
        put(8 + 8, uid);
        put(8 + 12, flags);
        put(8 + 16, 1234);
        for (i, u) in tip.encode_utf16().enumerate() {
            b[8 + 24 + i * 2..][..2].copy_from_slice(&u.to_le_bytes());
        }
        b
    }
    #[test]
    fn life_of_an_icon() {
        let mut l = vec![];
        let go = |l: &mut Vec<Icon>, b: Vec<u8>| apply(l, &parse(&b).unwrap(), |_| None);
        assert_eq!(go(&mut l, wire(MODIFY, 7, 5, "x")), None, "changing an unknown icon fails");
        assert_eq!(go(&mut l, wire(ADD, 7, 5, "Zażółć")), Some(true));
        assert_eq!((l[0].tip.as_str(), l[0].hwnd, l[0].callback), ("Zażółć", -256, 1234));
        assert_eq!(go(&mut l, wire(MODIFY, 7, 4, "Zażółć")), Some(false), "same tip, nothing to redraw");
        assert_eq!(go(&mut l, wire(DELETE, 7, 0, "")), Some(true));
        assert!(l.is_empty());
    }
    /// As Proton VPN does it: the window comes with the icon and is left out afterwards.
    #[test]
    fn an_icon_named_by_guid_keeps_its_window() {
        let named = |what: u32, window: u32, state: u32| {
            let mut b = wire(what, 0, NIF_GUID.0 | NIF_STATE.0, "");
            let mut put = |at: usize, v: u32| b[8 + at..][..4].copy_from_slice(&v.to_le_bytes());
            put(4, window);
            put(280, state);
            put(284, NIS_HIDDEN.0);
            put(936, 0x5048_7227);
            b
        };
        let mut l = vec![];
        let go = |l: &mut Vec<Icon>, b: Vec<u8>| apply(l, &parse(&b).unwrap(), |_| None);
        assert_eq!(go(&mut l, named(ADD, 67296, NIS_HIDDEN.0)), Some(true));
        let key = l[0].pin_key.clone();
        assert_eq!(go(&mut l, named(MODIFY, 0, 0)), Some(true), "it comes out of hiding");
        assert_eq!((l.len(), l[0].hwnd, l[0].hidden), (1, 67296, false));
        go(&mut l, named(DELETE, 67296, 0));
        go(&mut l, named(ADD, 72951, 0));
        assert_eq!(l[0].pin_key, key);
    }
    #[test]
    fn marks_come_change_and_go() {
        let mut l = vec![];
        let none = |_| None;
        assert!(!mark(&mut l, TASK_STATE, 5, 0, none), "nothing before, nothing now");
        assert!(mark(&mut l, TASK_VALUE, 5, 0x7FFF, none));
        assert_eq!(l[0].progress, Some(Progress::Going(0.5)));
        assert!(!mark(&mut l, TASK_VALUE, 5, 0x7FF0, none), "too little to see");
        assert!(mark(&mut l, TASK_STATE, 5, TBPF_PAUSED.0 as isize, none));
        assert_eq!(l[0].progress, Some(Progress::Paused(0.5)), "it stops where it was");
        assert!(mark(&mut l, TASK_STATE, 5, TBPF_ERROR.0 as isize, none));
        assert!(mark(&mut l, TASK_VALUE, 5, 0xFFFF, none));
        assert_eq!(l[0].progress, Some(Progress::Failed(1.0)));
        assert!(mark(&mut l, TASK_OVERLAY, 5, 9, |_| Some(Pixels { w: 1, h: 1, bgra: vec![255; 4] })));
        assert!(mark(&mut l, TASK_STATE, 5, 0, none));
        assert!(l[0].progress.is_none() && l[0].badge.is_some());
        assert!(mark(&mut l, TASK_OVERLAY, 5, 0, none));
        assert!(l.is_empty());
        assert!(!mark(&mut l, WM_USER + 85, 5, 1, none));
    }
    #[test]
    fn rubbish_is_refused() {
        assert_eq!(parse(&[]), None);
        assert_eq!(parse(&[1; 40]), None);
        assert!(parse(&wire(ADD, 1, 0, "a")[..40]).is_some_and(|r| r.tip.is_empty()));
    }
    #[test]
    fn discord_guids_and_exes_distinguish_classic_and_development() {
        let raw = |g: u128| {
            let v = GUID::from_u128(g);
            let mut b = [0u8; 16];
            b[0..4].copy_from_slice(&v.data1.to_le_bytes());
            b[4..6].copy_from_slice(&v.data2.to_le_bytes());
            b[6..8].copy_from_slice(&v.data3.to_le_bytes());
            b[8..16].copy_from_slice(&v.data4);
            u128::from_le_bytes(b)
        };
        assert_eq!(discord_guid(0), None);
        assert_eq!(discord_guid(raw(0x699e423d_73da_42ba_b94e_881ff8672467)), Some(DiscordKind::Classic));
        assert_eq!(discord_guid(raw(0x8bdf397e_37fc_440a_ac55_ec80cc585152)), Some(DiscordKind::Classic));
        assert_eq!(discord_guid(raw(0xd9c5e1da_d4ab_424f_97cf_00c2ce9bec67)), Some(DiscordKind::Classic));
        assert_eq!(discord_guid(raw(0x38ab0780_3d94_4c5a_bfce_32d2f0311417)), Some(DiscordKind::Development));
        assert_eq!(discord_guid(raw(0x11111111_2222_3333_4444_555555555555)), None);
        assert_eq!(discord_kind(r"C:\Discord\app-1.0\Discord.exe"), Some(DiscordKind::Classic));
        assert_eq!(discord_kind(r"C:\DiscordPTB\DiscordPTB.exe"), Some(DiscordKind::Classic));
        assert_eq!(discord_kind(r"C:\DiscordCanary\DiscordCanary.exe"), Some(DiscordKind::Classic));
        assert_eq!(discord_kind(r"C:\Users\u\AppData\Local\Discord\phoenix-2.0.102170\Discord.exe"), Some(DiscordKind::Development));
        assert_eq!(discord_kind(r"C:\DiscordPTB\Phoenix-2.0\DiscordPTB.exe"), Some(DiscordKind::Development));
        assert_eq!(discord_kind(r"C:\DiscordCanary\PHOENIX-2.0\DiscordCanary.exe"), Some(DiscordKind::Development));
        assert_eq!(discord_kind(r"C:\Discord\phoenix-2.0\sub\Discord.exe"), Some(DiscordKind::Classic));
        assert_eq!(discord_kind(r"C:\Discord\phoenix_2.0\Discord.exe"), Some(DiscordKind::Classic));
        assert_eq!(discord_kind(r"C:\DiscordPhoenix\DiscordDevelopment.exe"), Some(DiscordKind::Development));
        assert_eq!(discord_kind(r"C:\Other\NotDiscord.exe"), None);
        assert_eq!(discord_kind(r"C:\Discord\phoenix-2.0\NotDiscord.exe"), None);

        // Path wins over Classic GUID, and a visible Zed::Window promotes Classic paths.
        let classic_guid = raw(0x699e423d_73da_42ba_b94e_881ff8672467);
        let icon = Icon { guid: classic_guid, ..Default::default() };
        assert_eq!(
            icon.discord_owner_with(|_| 42, |_| Some(r"C:\Discord\phoenix-2.0.102170\Discord.exe".into()), |_| false),
            Some((42, DiscordKind::Development)),
        );
        assert_eq!(
            icon.discord_owner_with(|_| 42, |_| Some(r"C:\Discord\app-1.0.9275\Discord.exe".into()), |_| false),
            Some((42, DiscordKind::Classic)),
        );
        assert_eq!(
            icon.discord_owner_with(|_| 42, |_| Some(r"C:\Discord\app-1.0.9275\Discord.exe".into()), |_| true),
            Some((42, DiscordKind::Development)),
        );
        assert_eq!(
            icon.discord_owner_with(|_| 42, |_| Some(r"C:\Program Files\Zed\Zed.exe".into()), |_| true),
            None,
        );
        assert_eq!(
            icon.discord_owner_with(|_| 42, |_| None, |_| false),
            Some((42, DiscordKind::Classic)),
        );
        let by_pin = Icon { guid: 0, pin_key: "app:discord:1".into(), ..Default::default() };
        assert_eq!(
            by_pin.discord_owner_with(|_| 42, |_| Some(r"C:\Discord\phoenix-2.0.102170\Discord.exe".into()), |_| false),
            Some((42, DiscordKind::Development)),
        );
    }
}
