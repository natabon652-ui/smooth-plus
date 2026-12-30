//! Classic Discord uses tray icons as the sole source of truth and UIA only for clicks.
//! `DiscordKind::Development` (the Rust client (Phoenix), development or official build)
//! adds a lightweight background UIA poller when its process is present.
mod controls;
mod signs;

pub use controls::{windows, Button, TreeState};
pub use signs::Sign;
use crate::jobs::{Link, Msg};
use signs::Samples;
use smooth_platform::{image::Pixels, tray::{discord_kind, DiscordKind, Icon}, util, wins};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, Condvar, Mutex,
};
use std::time::{Duration, Instant};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};

const GRACE: Duration = Duration::from_millis(1500);
const ACK: Duration = Duration::from_secs(2);
const DEV_POLL: Duration = Duration::from_secs(3);
const DEV_POLL_GAME: Duration = Duration::from_secs(10);

struct Frame {
    pid: u32,
    kind: DiscordKind,
    at: Instant,
    image: Option<Arc<Pixels>>,
}

pub enum Event {
    Icon(u32, DiscordKind, Instant, Option<Sign>),
    Tree(u32, Instant, TreeState),
    ProcessGone(u32, Instant),
    Pressed(Arc<AtomicBool>, Option<Instant>, Option<TreeState>),
}

/// The program in pictures made by `--render`.
pub const PREVIEW: &str = r"C:\Discord\Discord.exe";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub changed: bool,
    pub failed_click: bool,
    /// Another click waits: call `next`.
    pub more: bool,
}

#[derive(Default)]
pub struct Discord {
    reader: Option<mpsc::Sender<Frame>>,
    poller: Option<DevPoller>,
    calls: Vec<Call>,
    dev: HashMap<u32, DevTrack>,
    /// Classic-path Discord processes already observed with a visible `Zed::Window`.
    zed: HashSet<u32>,
    // Discard late replies from before tray::stop.
    stopped: Option<Instant>,
}

struct Call {
    pid: u32,
    kind: DiscordKind,
    since: Instant,
    last: Instant,
    sign: Option<Sign>,
    missing: Option<Instant>,
    live: Arc<AtomicBool>,
    busy: bool,
    waiting: Option<Instant>,
    exe: String,
    /// What was known before the clicks that are still on their way, for when one of them fails.
    before: Option<Sign>,
    /// Whether the microphone was off by itself: turning the sound on again leaves it so.
    muted: bool,
    /// Clicks made while an earlier one is on its way.
    queue: VecDeque<Button>,
    /// What an icon said meanwhile, and when.
    seen: Option<(Instant, Option<Sign>)>,
    /// What the last click makes of it, and until when anything else is taken for news from before that click.
    hold: Option<(Instant, Sign)>,
}

/// Whether both mean the same for the microphone and the sound.
fn same(a: Sign, b: Sign) -> bool {
    let quiet = |s| if s == Sign::Speaking { Sign::Connected } else { s };
    quiet(a) == quiet(b)
}

impl Call {
    fn new(pid: u32, kind: DiscordKind, at: Instant, sign: Option<Sign>) -> Call {
        let live = Arc::new(AtomicBool::new(true));
        let exe = util::process_path(pid).unwrap_or_default();
        Call { pid, kind, since: at, last: at, sign, missing: None, live, busy: false, waiting: None, exe, before: sign, muted: sign == Some(Sign::Muted), queue: VecDeque::new(), seen: None, hold: None }
    }
    /// It is there again. Clicks sent to the earlier one count no more.
    fn back(&mut self) {
        self.live = Arc::new(AtomicBool::new(true));
        self.busy = false;
        self.waiting = None;
        self.queue.clear();
        self.seen = None;
        self.hold = None;
    }
    /// Keep what may be from before a click for later, instead of going back and forth.
    fn defer(&mut self, at: Instant, sign: Option<Sign>) -> bool {
        let early = self.busy || self.hold.is_some_and(|(until, want)| at < until && !sign.is_some_and(|s| same(s, want)));
        if early {
            self.seen = Some((at, sign));
        } else {
            self.hold = None;
            self.seen = None;
        }
        early
    }
    fn learn(&mut self, sign: Option<Sign>) {
        self.sign = sign;
        match sign {
            Some(Sign::Muted) => self.muted = true,
            Some(Sign::Connected | Sign::Speaking) => self.muted = false,
            _ => {}
        }
    }
}

/// What Discord makes of a click. `muted`: whether the microphone was off before the sound was.
fn after(sign: Sign, button: Button, muted: bool) -> Sign {
    match (button, sign) {
        (Button::Mic, Sign::Muted | Sign::Deafened) => Sign::Connected,
        (Button::Mic, _) => Sign::Muted,
        (Button::Audio, Sign::Deafened) if muted => Sign::Muted,
        (Button::Audio, Sign::Deafened) => Sign::Connected,
        (Button::Audio, _) => Sign::Deafened,
    }
}

#[derive(Default)]
struct DevTrack {
    tray: Option<(Instant, Option<Sign>)>,
    tree: TreeState,
    no_disconnects: u8,
    had_tray: bool,
}

struct PollShared {
    stop: bool,
    pids: Vec<u32>,
    /// Windows that are minimised. One that comes back is read at once.
    away: Vec<isize>,
    interval: Duration,
    revision: u64,
}

struct DevPoller {
    shared: Arc<(Mutex<PollShared>, Condvar)>,
}

impl Drop for DevPoller {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.shared;
        if let Ok(mut s) = lock.lock() {
            s.stop = true;
            cvar.notify_all();
        }
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        self.live.store(false, Ordering::Release);
    }
}

pub fn is_dev_exe(path: &str) -> bool {
    discord_kind(path) == Some(DiscordKind::Development)
}

fn is_dev_win(w: &wins::Win) -> bool {
    is_dev_exe(&w.exe) || (w.class == "Zed::Window" && discord_kind(&w.exe).is_some())
}

fn kind_for(zed: &HashSet<u32>, pid: u32, kind: DiscordKind) -> DiscordKind {
    if zed.contains(&pid) { DiscordKind::Development } else { kind }
}

/// Pure rule for which active call the island shows: the one noticed most recently.
pub fn choose_call<T: Copy>(calls: &[(T, Instant)]) -> Option<usize> {
    calls.iter().enumerate().max_by_key(|&(i, &(_, since))| (since, i)).map(|(i, _)| i)
}

fn call_sign(sign: Option<Sign>) -> Option<Sign> {
    sign.filter(|s| !matches!(s, Sign::Idle | Sign::Unread))
}

fn next_misses(prev: u8, was_in_call: bool, tree: TreeState) -> u8 {
    match tree {
        TreeState::Visible { in_call: false, .. } if was_in_call => prev.saturating_add(1),
        _ => 0,
    }
}

/// Pure rule for `DiscordKind::Development` (the Rust client (Phoenix), development or official build)
/// call & mic/audio state from tray sign, UIA tree, and minimised status.
/// - Recognised call tray sign (`Connected`/`Speaking`/`Muted`/`Deafened`) takes priority over the tree.
/// - `Idle`/`Unread` from fallback tray recognition never ends a call while a visible tree shows `rtc-disconnect`
///   nor while the window is minimised.
/// - A visible (non-minimised) window's tree wins over a doubtful tray sign about whether a call is active;
///   an ongoing call ends when a visible tree reports no `rtc-disconnect` twice in a row.
/// - A minimised window's tree is stale: it neither starts nor ends a call and provides no mic/audio state.
pub fn dev_state(was_in_call: bool, tray: Option<Sign>, tree: TreeState, no_disconnects: u8) -> (bool, Option<Sign>) {
    let tray_call = call_sign(tray);
    match tree {
        TreeState::Visible { in_call: true, sign } => (true, tray_call.or(sign)),
        TreeState::Visible { in_call: false, sign } => {
            if !was_in_call || no_disconnects >= 2 {
                (false, None)
            } else {
                (true, tray_call.or(sign))
            }
        }
        TreeState::Minimized | TreeState::Unknown => {
            let in_call = was_in_call || tray_call.is_some();
            (in_call, if in_call { tray_call } else { None })
        }
    }
}

fn poll_dev(shared: Arc<(Mutex<PollShared>, Condvar)>, link: Link) {
    let mut uia: Option<IUIAutomation> = None;
    let mut last: HashMap<u32, (TreeState, u8)> = HashMap::new();
    let mut last_rev = 0u64;
    let mut last_poll: Option<Instant> = None;

    loop {
        let pids = {
            let (lock, cvar) = &*shared;
            let Ok(mut s) = lock.lock() else { return };
            loop {
                if s.stop {
                    return;
                }
                let now = Instant::now();
                let due = last_poll.is_none_or(|t| now.saturating_duration_since(t) >= s.interval);
                if s.revision != last_rev || due {
                    last_rev = s.revision;
                    last_poll = Some(now);
                    break s.pids.clone();
                }
                let wait = s.interval.saturating_sub(now.saturating_duration_since(last_poll.unwrap()));
                let Ok((guard, _)) = cvar.wait_timeout(s, wait) else { return };
                s = guard;
            }
        };

        last.retain(|pid, _| pids.contains(pid));
        if uia.is_none() {
            uia = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok() };
        }

        for pid in pids {
            if shared.0.lock().map_or(true, |s| s.stop) {
                return;
            }
            if !controls::process_alive(pid) {
                let gone = (TreeState::Unknown, u8::MAX);
                if last.insert(pid, gone) != Some(gone) && !shared.0.lock().map_or(true, |s| s.stop) {
                    link.send(Msg::Discord(Event::ProcessGone(pid, Instant::now())));
                }
                continue;
            }
            let tree = match &uia {
                Some(u) => controls::read_dev_tree(u, pid),
                None => TreeState::Unknown,
            };
            let prev = last.get(&pid).copied();
            // A window that has just come back shows its old state for a moment.
            let tree = match (&uia, prev, tree) {
                (Some(u), Some((TreeState::Minimized, _)), TreeState::Visible { .. }) => {
                    std::thread::sleep(Duration::from_millis(300));
                    controls::read_dev_tree(u, pid)
                }
                _ => tree,
            };
            // The first question to a program takes far longer than the next, so it is not left to a click.
            if let (Some(u), TreeState::Minimized, true) = (&uia, tree, prev.is_none_or(|p| p.0 != TreeState::Minimized)) {
                controls::warm(u, pid);
            }
            let prev_misses = prev.map_or(0, |(_, m)| if m == u8::MAX { 0 } else { m });
            let misses = match tree {
                TreeState::Visible { in_call: false, .. } => prev_misses.saturating_add(1).min(2),
                _ => 0,
            };
            let reported = match tree {
                TreeState::Visible { in_call: false, .. } if misses >= 2 => TreeState::Visible { in_call: false, sign: None },
                other => other,
            };
            let entry = (reported, misses);
            if prev != Some(entry) {
                last.insert(pid, entry);
                if !shared.0.lock().map_or(true, |s| s.stop) {
                    link.send(Msg::Discord(Event::Tree(pid, Instant::now(), reported)));
                }
            }
        }
    }
}

impl Discord {
    fn shown_index(&self) -> Option<usize> {
        let pairs: Vec<(u32, Instant)> = self.calls.iter().map(|c| (c.pid, c.since)).collect();
        choose_call(&pairs)
    }

    fn shown(&self) -> Option<&Call> {
        self.shown_index().map(|i| &self.calls[i])
    }

    fn shown_mut(&mut self) -> Option<&mut Call> {
        self.shown_index().map(|i| &mut self.calls[i])
    }

    pub fn active(&self) -> bool {
        !self.calls.is_empty()
    }

    pub fn target(&self) -> Option<(u32, DiscordKind)> {
        self.shown().filter(|c| c.missing.is_none()).map(|c| (c.pid, c.kind))
    }

    /// The program the call is in.
    pub fn program(&self) -> Option<&str> {
        self.shown().map(|c| c.exe.as_str()).filter(|e| !e.is_empty())
    }

    pub fn view(&self) -> Option<(u64, Option<Sign>)> {
        let c = self.shown()?;
        Some((c.since.elapsed().as_secs(), c.sign))
    }

    /// For pictures only.
    pub fn preview(&mut self, mode: &str, long: bool) {
        let at = Instant::now() - Duration::from_secs(if long { 4356 } else { 756 });
        let sign = match mode {
            "on" | "unknown" => Sign::Connected,
            "speaking" => Sign::Speaking,
            "muted" => Sign::Muted,
            "deaf" => Sign::Deafened,
            _ => return,
        };
        self.observe_classic(1, at, Some(sign));
        if mode == "unknown" {
            self.observe_classic(1, at, None);
        }
        self.calls[0].exe = PREVIEW.into();
    }

    fn effective_kind(&self, pid: u32, kind: DiscordKind) -> DiscordKind {
        kind_for(&self.zed, pid, kind)
    }

    pub fn is_zed(&self, pid: u32) -> bool {
        self.zed.contains(&pid)
    }

    pub fn stop(&mut self) {
        self.stopped = Some(Instant::now());
        self.poller = None;
        self.calls.clear();
        self.dev.clear();
        self.zed.clear();
    }

    // One ordered worker, created only when the first Discord icon arrives.
    // Repaints, balloons, tooltips and other programs' icons do not count as acknowledgments.
    pub fn icons(&mut self, link: &Link, old: &[Icon], new: &[Icon]) {
        let now = Instant::now();
        let zed = &self.zed;
        for c in &mut self.calls {
            let in_tray = new.iter().any(|i| i.discord.is_some_and(|d| d.0 == c.pid && kind_for(zed, d.0, d.2) == c.kind));
            if c.kind == DiscordKind::Classic && !in_tray {
                c.missing.get_or_insert(now + GRACE);
                c.live.store(false, Ordering::Release);
            } else if c.kind == DiscordKind::Development {
                let had_tray = self.dev.get(&c.pid).is_some_and(|d| d.had_tray);
                if had_tray && !in_tray {
                    c.missing.get_or_insert(now + GRACE);
                    c.live.store(false, Ordering::Release);
                } else if in_tray && c.missing.take().is_some() {
                    c.back();
                }
            }
        }
        for i in new {
            let Some((pid, at, raw_kind)) = i.discord else { continue };
            let kind = self.effective_kind(pid, raw_kind);
            if kind == DiscordKind::Development {
                self.dev.entry(pid).or_default().had_tray = true;
            }
            if old.iter().any(|o| o.discord == i.discord) {
                continue;
            }
            let tx = self.reader.get_or_insert_with(|| {
                let (tx, rx) = mpsc::channel::<Frame>();
                let link = link.clone();
                util::thread("Discord icons", move || {
                    let mut books = HashMap::new();
                    for f in rx {
                        let sign = match f.kind {
                            DiscordKind::Classic => {
                                let book = books.entry(f.pid).or_insert_with(|| {
                                    util::process_path(f.pid)
                                        .and_then(|path| Path::new(&path).parent().map(Samples::load))
                                        .unwrap_or_default()
                                });
                                f.image.as_deref().and_then(|p| book.read(p))
                            }
                            DiscordKind::Development => {
                                f.image.as_deref().and_then(|p| Samples::default().read(p))
                            }
                        };
                        link.send(Msg::Discord(Event::Icon(f.pid, f.kind, f.at, sign)));
                    }
                });
                tx
            });
            let _ = tx.send(Frame { pid, kind, at, image: i.image.clone() });
        }
    }

    /// Keep the `DiscordKind::Development` (Phoenix) background poller and process presence
    /// in sync with tray, windows, display and games.
    pub fn sync_dev(
        &mut self,
        link: &Link,
        poll_allowed: bool,
        display_on: bool,
        game: bool,
        tray: &[Icon],
        wins: &[wins::Win],
    ) {
        let now = Instant::now();
        for w in wins {
            if w.pid != 0 && w.class == "Zed::Window" && discord_kind(&w.exe).is_some() && self.zed.insert(w.pid) {
                // Never keep a Classic and a Development call for one pid.
                self.calls.retain(|c| !(c.pid == w.pid && c.kind == DiscordKind::Classic));
            }
        }
        self.zed.retain(|pid| {
            tray.iter().any(|i| i.discord.is_some_and(|d| d.0 == *pid))
                || wins.iter().any(|w| w.pid == *pid)
                || self.calls.iter().any(|c| c.pid == *pid)
        });

        let mut dev_pids: Vec<u32> = Vec::new();
        for i in tray {
            if let Some((pid, _, kind)) = i.discord {
                if self.effective_kind(pid, kind) == DiscordKind::Development {
                    self.dev.entry(pid).or_default().had_tray = true;
                    dev_pids.push(pid);
                }
            }
        }
        for w in wins {
            if w.pid != 0 && is_dev_win(w) {
                dev_pids.push(w.pid);
            }
        }
        dev_pids.sort_unstable();
        dev_pids.dedup();

        let zed = &self.zed;
        for c in &mut self.calls {
            if c.kind != DiscordKind::Development {
                continue;
            }
            let in_tray = tray.iter().any(|i| i.discord.is_some_and(|d| d.0 == c.pid && kind_for(zed, d.0, d.2) == DiscordKind::Development));
            let in_wins = wins.iter().any(|w| w.pid == c.pid && is_dev_win(w));
            let had_tray = self.dev.get(&c.pid).is_some_and(|d| d.had_tray);
            let present = if had_tray { in_tray } else { in_tray || in_wins };
            if !present {
                c.missing.get_or_insert(now + GRACE);
                c.live.store(false, Ordering::Release);
            } else if c.missing.take().is_some() {
                c.back();
            }
        }

        self.dev.retain(|pid, _| {
            dev_pids.contains(pid) || self.calls.iter().any(|c| c.pid == *pid && c.kind == DiscordKind::Development)
        });

        if !poll_allowed || !display_on || dev_pids.is_empty() {
            self.poller = None;
            return;
        }

        let mut away: Vec<isize> = wins.iter().filter(|w| w.minimized && dev_pids.contains(&w.pid)).map(|w| w.hwnd).collect();
        away.sort_unstable();
        let interval = if game { DEV_POLL_GAME } else { DEV_POLL };
        if let Some(poller) = &self.poller {
            let (lock, cvar) = &*poller.shared;
            if let Ok(mut s) = lock.lock() {
                let pids_changed = s.pids != dev_pids || s.away != away;
                if pids_changed || s.interval != interval {
                    s.pids = dev_pids;
                    s.away = away;
                    s.interval = interval;
                    if pids_changed {
                        s.revision = s.revision.wrapping_add(1);
                    }
                    cvar.notify_all();
                }
            }
        } else {
            let shared = Arc::new((
                Mutex::new(PollShared { stop: false, pids: dev_pids, away, interval, revision: 1 }),
                Condvar::new(),
            ));
            let worker = shared.clone();
            let link = link.clone();
            util::thread("Discord Dev", move || poll_dev(worker, link));
            self.poller = Some(DevPoller { shared });
        }
    }

    fn observe_classic(&mut self, pid: u32, at: Instant, sign: Option<Sign>) -> bool {
        if self.stopped.is_some_and(|s| at <= s) || self.zed.contains(&pid) {
            return false;
        }
        if matches!(sign, Some(Sign::Idle | Sign::Unread)) {
            let before = self.calls.len();
            self.calls.retain(|c| !(c.pid == pid && c.kind == DiscordKind::Classic));
            before != self.calls.len()
        } else if let Some(c) = self.calls.iter_mut().find(|c| c.pid == pid && c.kind == DiscordKind::Classic) {
            let back = c.missing.take().is_some();
            if back {
                c.back();
            }
            c.last = at;
            if c.defer(at, sign) {
                return back;
            }
            let changed = back || c.sign != sign;
            c.learn(sign);
            if c.waiting.is_some_and(|deadline| at >= deadline - ACK) {
                c.waiting = None;
            }
            changed
        } else if sign.is_some() {
            // InvokePattern is also used by unrelated controls in the voice panel.
            // Treat a first muted/deafened tray icon as joining an existing call.
            self.calls.push(Call::new(pid, DiscordKind::Classic, at, sign));
            true
        } else {
            false
        }
    }

    fn apply_dev(&mut self, pid: u32, at: Instant, in_call: bool, sign: Option<Sign>) -> bool {
        if !in_call {
            let before = self.calls.len();
            self.calls.retain(|c| !(c.pid == pid && c.kind == DiscordKind::Development));
            return before != self.calls.len();
        }
        if let Some(c) = self.calls.iter_mut().find(|c| c.pid == pid && c.kind == DiscordKind::Development) {
            c.last = c.last.max(at);
            // Nothing new is no reason to forget what is known: a minimised window says nothing.
            if sign.is_none() || c.defer(at, sign) {
                return false;
            }
            let changed = c.sign != sign;
            c.learn(sign);
            if sign.is_some() && c.waiting.is_some_and(|deadline| at >= deadline - ACK) {
                c.waiting = None;
            }
            changed
        } else {
            self.calls.retain(|c| !(c.pid == pid && c.kind == DiscordKind::Classic));
            self.calls.push(Call::new(pid, DiscordKind::Development, at, sign));
            true
        }
    }

    fn observe_dev_icon(&mut self, pid: u32, at: Instant, sign: Option<Sign>) -> bool {
        if self.stopped.is_some_and(|s| at <= s) {
            return false;
        }
        let was_in_call = self.calls.iter().any(|c| c.pid == pid && c.kind == DiscordKind::Development);
        let track = self.dev.entry(pid).or_default();
        track.had_tray = true;
        track.tray = Some((at, sign));
        let (in_call, resolved) = dev_state(was_in_call, sign, track.tree, track.no_disconnects);
        let mut recovered = false;
        if let Some(c) = self.calls.iter_mut().find(|c| c.pid == pid && c.kind == DiscordKind::Development) {
            if c.missing.take().is_some() {
                c.back();
                recovered = true;
            }
        }
        self.apply_dev(pid, at, in_call, resolved) || recovered
    }

    fn observe_dev_tree(&mut self, pid: u32, at: Instant, tree: TreeState) -> bool {
        if self.stopped.is_some_and(|s| at <= s) {
            return false;
        }
        let was_in_call = self.calls.iter().any(|c| c.pid == pid && c.kind == DiscordKind::Development);
        let track = self.dev.entry(pid).or_default();
        track.tree = tree;
        track.no_disconnects = next_misses(track.no_disconnects, was_in_call, tree);
        let tray_sign = track.tray.and_then(|(_, s)| s);
        let (in_call, resolved) = dev_state(was_in_call, tray_sign, track.tree, track.no_disconnects);
        self.apply_dev(pid, at, in_call, resolved)
    }

    pub fn toggle(&mut self, link: &Link, button: Button) {
        if self.click(button) {
            self.next(link);
        }
    }

    /// Show at once what the click will do. The rest follows in `next`.
    fn click(&mut self, button: Button) -> bool {
        let Some(c) = self.shown_mut().filter(|c| c.missing.is_none() && c.queue.len() < 4) else { return false };
        if !c.busy && c.queue.is_empty() {
            c.before = c.sign;
        }
        if let Some(s) = c.sign {
            // What sound being off hides stays remembered.
            let now = after(s, button, c.muted);
            c.learn(Some(now));
        }
        c.queue.push_back(button);
        true
    }

    /// Send the click that waits longest, one at a time.
    pub fn next(&mut self, link: &Link) {
        let Some(c) = self.calls.iter_mut().find(|c| !c.busy && c.missing.is_none() && !c.queue.is_empty()) else { return };
        let Some(button) = c.queue.pop_front() else { return };
        c.busy = true;
        c.waiting = None;
        c.seen = None;
        c.hold = None;
        let (pid, kind, live, link) = (c.pid, c.kind, c.live.clone(), link.clone());
        util::thread("Discord controls", move || {
            controls::press(pid, kind, button, &live, &mut |outcome| {
                link.send(Msg::Discord(Event::Pressed(live.clone(), outcome.sent, outcome.tree)));
            });
        });
    }

    /// Process a background Discord event.
    pub fn event(&mut self, e: Event, tray: &[Icon], wins: &[wins::Win]) -> Outcome {
        match e {
            Event::Icon(pid, kind, at, sign) => {
                let effective = self.effective_kind(pid, kind);
                let present = tray.iter().any(|i| i.discord.is_some_and(|d| d.0 == pid && self.effective_kind(d.0, d.2) == effective));
                if !present {
                    return Outcome::default();
                }
                let changed = match effective {
                    DiscordKind::Classic => self.observe_classic(pid, at, sign),
                    DiscordKind::Development => self.observe_dev_icon(pid, at, sign),
                };
                Outcome { changed, ..Default::default() }
            }
            Event::Tree(pid, at, tree) => {
                let present = tray.iter().any(|i| i.discord.is_some_and(|d| d.0 == pid && self.effective_kind(d.0, d.2) == DiscordKind::Development))
                    || wins.iter().any(|w| w.pid == pid && is_dev_win(w));
                if !present {
                    return Outcome::default();
                }
                let changed = self.observe_dev_tree(pid, at, tree);
                Outcome { changed, ..Default::default() }
            }
            Event::ProcessGone(pid, at) => {
                if self.stopped.is_some_and(|s| at <= s) {
                    return Outcome::default();
                }
                let before = self.calls.len();
                self.calls.retain(|c| !(c.pid == pid && c.kind == DiscordKind::Development));
                self.dev.remove(&pid);
                self.zed.remove(&pid);
                Outcome { changed: before != self.calls.len(), ..Default::default() }
            }
            Event::Pressed(live, sent, post_tree) => {
                let Some(idx) = self.calls.iter().position(|c| Arc::ptr_eq(&live, &c.live) && c.missing.is_none()) else {
                    return Outcome::default();
                };
                let (pid, kind) = (self.calls[idx].pid, self.calls[idx].kind);
                self.calls[idx].busy = false;
                let Some(at) = sent else {
                    // Nobody knows what became of the clicks before it, except when there were none.
                    let c = &mut self.calls[idx];
                    c.queue.clear();
                    let was = c.before;
                    let changed = c.sign != was;
                    c.learn(was);
                    return Outcome { changed, failed_click: true, more: false };
                };
                if !self.calls[idx].queue.is_empty() {
                    if let Some(tree) = post_tree {
                        self.dev.entry(pid).or_default().tree = tree;
                    }
                    let c = &mut self.calls[idx];
                    // This one went through: a later failure leads back to here.
                    c.before = None;
                    return Outcome { more: true, ..Default::default() };
                }
                let c = &mut self.calls[idx];
                c.hold = c.sign.map(|s| (at + ACK, s));
                match kind {
                    DiscordKind::Classic => {
                        // The icon can arrive before Toggle returns.
                        match c.seen.take().filter(|s| s.0 >= at) {
                            Some((_, sign)) => {
                                let changed = !c.defer(at, sign) && c.sign != sign;
                                if changed {
                                    c.learn(sign);
                                }
                                return Outcome { changed, ..Default::default() };
                            }
                            None if c.last < at => c.waiting = Some(at + ACK),
                            None => {}
                        }
                        Outcome::default()
                    }
                    DiscordKind::Development => {
                        c.seen = None;
                        let track = self.dev.entry(pid).or_default();
                        if track.tray.is_some_and(|(t, _)| t < at) {
                            track.tray = None;
                        }
                        if let Some(tree) = post_tree {
                            track.tree = tree;
                            track.no_disconnects = next_misses(track.no_disconnects, true, tree);
                        }
                        let tray_sign = track.tray.and_then(|(_, s)| s);
                        let (in_call, resolved) = dev_state(true, tray_sign, track.tree, track.no_disconnects);
                        let changed = self.apply_dev(pid, Instant::now().max(at), in_call, resolved);
                        Outcome { changed, ..Default::default() }
                    }
                }
            }
        }
    }

    pub fn deadline(&self, visible: bool, now: Instant) -> Option<Instant> {
        let second = self.shown().filter(|_| visible).map(|c| c.since + Duration::from_secs((now - c.since).as_secs() + 1));
        self.calls.iter().flat_map(|c| [c.missing, c.waiting, c.hold.map(|h| h.0)]).flatten().chain(second).min()
    }

    pub fn expire(&mut self, now: Instant) -> bool {
        let before = self.calls.len();
        self.calls.retain(|c| c.missing.is_none_or(|t| t > now));
        let mut changed = self.calls.len() != before;
        for c in &mut self.calls {
            if c.hold.is_some_and(|h| h.0 <= now) {
                c.hold = None;
                // Nothing agreed with the click: what was said last is true.
                if let Some((_, sign)) = c.seen.take() {
                    changed |= c.sign != sign;
                    c.learn(sign);
                }
            }
            if c.waiting.is_some_and(|t| t <= now) {
                c.waiting = None;
                c.learn(None);
                changed = true;
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Sign::*;

    #[test]
    fn tray_transitions() {
        let t = Instant::now();
        for first in [Idle, Unread, Connected, Speaking, Muted, Deafened] {
            for next in [None, Some(Idle), Some(Unread), Some(Connected), Some(Speaking), Some(Muted), Some(Deafened)] {
                let mut d = Discord::default();
                d.observe_classic(1, t, Some(first));
                let ongoing = !matches!(first, Idle | Unread);
                assert_eq!(d.active(), ongoing);
                let later = t + ACK;
                d.observe_classic(1, later, next);
                let active = match next {
                    None => ongoing,
                    Some(Idle | Unread) => false,
                    _ => true,
                };
                assert_eq!(d.active(), active);
                if active {
                    assert_eq!(d.calls[0].since, if ongoing { t } else { later });
                    assert_eq!(d.calls[0].sign, next);
                }
            }
        }
    }

    #[test]
    fn loss_return_exit_and_stop() {
        let mut d = Discord::default();
        let t = Instant::now();
        d.observe_classic(1, t, None);
        assert!(!d.active());
        d.observe_classic(1, t, Muted.into());
        d.observe_classic(1, t, Deafened.into());
        d.observe_classic(1, t, Muted.into());
        assert_eq!(d.deadline(false, t), None);
        assert_eq!(d.deadline(true, t), Some(t + Duration::from_secs(1)));
        let (link, _) = Link::new(0);
        d.icons(&link, &[], &[]);
        let end = d.deadline(false, t).unwrap();
        assert!(!d.expire(end - Duration::from_millis(1)));
        d.observe_classic(1, end, Connected.into());
        assert_eq!(d.calls[0].since, t);
        assert!(!d.expire(end));
        d.icons(&link, &[], &[]);
        assert!(d.expire(d.deadline(false, t).unwrap()));
        assert!(!d.active());
        d.observe_classic(2, t, Speaking.into());
        d.stop();
        d.observe_classic(2, t, Muted.into());
        assert!(!d.active());
    }

    #[test]
    fn timeout_and_early_ack() {
        let t = Instant::now();
        let mut d = Discord::default();
        d.observe_classic(1, t, Connected.into());
        let reply = Event::Pressed(d.calls[0].live.clone(), Some(t + ACK), None);
        d.event(reply, &[], &[]);
        assert!(!d.expire(t + ACK));
        assert!(d.expire(t + ACK + ACK));
        assert_eq!(d.calls[0].sign, None);
        let reply = Event::Pressed(d.calls[0].live.clone(), Some(t + ACK + ACK), None);
        d.observe_classic(1, t + ACK + ACK, Deafened.into());
        d.event(reply, &[], &[]);
        assert!(!d.expire(t + ACK * 4));
        assert_eq!(d.calls[0].sign, Some(Deafened));
    }

    #[test]
    fn client_choice_picks_most_recently_noticed_call() {
        let t0 = Instant::now();
        let t1 = t0 + Duration::from_secs(5);
        assert_eq!(choose_call::<u32>(&[]), None);
        assert_eq!(choose_call(&[(DiscordKind::Classic, t0)]), Some(0));
        assert_eq!(choose_call(&[(DiscordKind::Development, t0)]), Some(0));
        assert_eq!(choose_call(&[(DiscordKind::Classic, t0), (DiscordKind::Development, t1)]), Some(1));
        assert_eq!(choose_call(&[(DiscordKind::Classic, t1), (DiscordKind::Development, t0)]), Some(0));
        // Ties favour the entry added later.
        assert_eq!(choose_call(&[(DiscordKind::Classic, t0), (DiscordKind::Development, t0)]), Some(1));

        let mut d = Discord::default();
        d.observe_classic(10, t0, Some(Connected));
        assert_eq!(d.target(), Some((10, DiscordKind::Classic)));
        d.observe_dev_tree(20, t1, TreeState::Visible { in_call: true, sign: Some(Muted) });
        assert_eq!(d.target(), Some((20, DiscordKind::Development)));
        assert_eq!(d.view().map(|v| v.1), Some(Some(Muted)));
        // When Development ends (two visible misses), island falls back to Classic.
        d.observe_dev_tree(20, t1 + Duration::from_secs(3), TreeState::Visible { in_call: false, sign: Some(Muted) });
        assert_eq!(d.target(), Some((20, DiscordKind::Development)));
        d.observe_dev_tree(20, t1 + Duration::from_secs(6), TreeState::Visible { in_call: false, sign: None });
        assert_eq!(d.target(), Some((10, DiscordKind::Classic)));
        assert_eq!(d.view().map(|v| v.1), Some(Some(Connected)));
    }

    #[test]
    fn dev_state_rule_covers_tray_tree_and_minimized() {
        // Tray call sign takes priority over visible tree sign.
        assert_eq!(
            dev_state(true, Some(Speaking), TreeState::Visible { in_call: true, sign: Some(Connected) }, 0),
            (true, Some(Speaking)),
        );
        // Unrecognised tray sign falls back to visible tree sign.
        assert_eq!(
            dev_state(false, None, TreeState::Visible { in_call: true, sign: Some(Muted) }, 0),
            (true, Some(Muted)),
        );
        // Idle/Unread fallback tray sign does NOT end call while visible tree has rtc-disconnect,
        // and does NOT override the tree's mic/audio state.
        for doubtful in [Some(Idle), Some(Unread), None] {
            assert_eq!(
                dev_state(true, doubtful, TreeState::Visible { in_call: true, sign: Some(Deafened) }, 0),
                (true, Some(Deafened)),
            );
        }
        // Visible tree with rtc-disconnect but unreadable buttons -> in call, neutral.
        assert_eq!(
            dev_state(false, Some(Idle), TreeState::Visible { in_call: true, sign: None }, 0),
            (true, None),
        );
        // Visible tree without rtc-disconnect wins over a doubtful tray sign when not in a call.
        assert_eq!(
            dev_state(false, Some(Connected), TreeState::Visible { in_call: false, sign: Some(Connected) }, 0),
            (false, None),
        );
        // Active call survives one visible miss, ends on the second consecutive miss.
        assert_eq!(
            dev_state(true, None, TreeState::Visible { in_call: false, sign: Some(Muted) }, 1),
            (true, Some(Muted)),
        );
        assert_eq!(
            dev_state(true, Some(Connected), TreeState::Visible { in_call: false, sign: Some(Connected) }, 2),
            (false, None),
        );
        // Minimised tree never starts a call, never ends an ongoing call, and never supplies mic/audio state.
        assert_eq!(dev_state(false, None, TreeState::Minimized, 0), (false, None));
        assert_eq!(dev_state(false, Some(Idle), TreeState::Minimized, 0), (false, None));
        assert_eq!(dev_state(false, Some(Connected), TreeState::Minimized, 0), (true, Some(Connected)));
        assert_eq!(dev_state(true, None, TreeState::Minimized, 0), (true, None));
        assert_eq!(dev_state(true, Some(Idle), TreeState::Minimized, 0), (true, None));
        assert_eq!(dev_state(true, Some(Unread), TreeState::Minimized, 0), (true, None));
        assert_eq!(dev_state(true, Some(Deafened), TreeState::Minimized, 0), (true, Some(Deafened)));
        // UIA failure / unknown keeps an ongoing call alive without guessing muted.
        assert_eq!(dev_state(true, None, TreeState::Unknown, 0), (true, None));
        assert_eq!(dev_state(true, Some(Muted), TreeState::Unknown, 0), (true, Some(Muted)));
        assert_eq!(dev_state(false, None, TreeState::Unknown, 0), (false, None));
    }

    #[test]
    fn dev_click_confirms_from_visible_tree_or_goes_neutral_when_minimized() {
        let t = Instant::now();
        let mut d = Discord::default();
        // Start call from visible tree + old tray icon.
        d.observe_dev_icon(42, t, Some(Connected));
        d.observe_dev_tree(42, t, TreeState::Visible { in_call: true, sign: Some(Connected) });
        assert_eq!(d.view().map(|v| v.1), Some(Some(Connected)));

        // Click while visible: pre-click tray icon is discarded and new visible tree confirms Muted.
        let live = d.calls[0].live.clone();
        let click_at = t + Duration::from_secs(1);
        assert!(d.click(Button::Mic));
        d.calls[0].queue.clear();
        d.calls[0].busy = true;
        let out = d.event(
            Event::Pressed(live, Some(click_at), Some(TreeState::Visible { in_call: true, sign: Some(Muted) })),
            &[],
            &[],
        );
        assert!(!out.changed && !out.failed_click);
        assert_eq!(d.calls[0].hold, None);
        assert_eq!(d.view().map(|v| v.1), Some(Some(Muted)));

        // Click while minimised: shown at once, and kept, although the window says nothing.
        let live = d.calls[0].live.clone();
        let click2 = click_at + Duration::from_secs(1);
        assert!(d.click(Button::Mic));
        assert_eq!(d.view().map(|v| v.1), Some(Some(Connected)));
        d.calls[0].queue.clear();
        d.calls[0].busy = true;
        // An icon that is still about the time before.
        d.observe_dev_icon(42, click2 - Duration::from_millis(5), Some(Muted));
        assert_eq!(d.view().map(|v| v.1), Some(Some(Connected)));
        let out = d.event(Event::Pressed(live, Some(click2), Some(TreeState::Minimized)), &[], &[]);
        assert!(!out.changed && !out.failed_click);
        assert_eq!(d.view().map(|v| v.1), Some(Some(Connected)));

        // Recognised tray sign later restores exact state even while minimised.
        d.observe_dev_icon(42, click2 + ACK, Some(Deafened));
        assert_eq!(d.view().map(|v| v.1), Some(Some(Deafened)));

        // Idle tray icon while minimised must NOT end the ongoing Development call, nor what is known.
        d.observe_dev_icon(42, click2 + ACK, Some(Idle));
        assert!(d.active());
        assert_eq!(d.view().map(|v| v.1), Some(Some(Deafened)));

        // Process gone ends the call immediately.
        let out = d.event(Event::ProcessGone(42, click2 + Duration::from_secs(2)), &[], &[]);
        assert!(out.changed);
        assert!(!d.active());
    }

    #[test]
    fn quick_clicks_wait_their_turn_and_a_failed_one_goes_back() {
        let t = Instant::now();
        let mut d = Discord::default();
        d.observe_classic(1, t, Some(Speaking));
        let sign = |d: &Discord| d.view().unwrap().1;
        assert!(d.click(Button::Mic));
        d.calls[0].queue.pop_front();
        d.calls[0].busy = true;
        assert_eq!(sign(&d), Some(Muted));
        // Sound off and on again leaves the microphone off.
        assert!(d.click(Button::Audio) && d.click(Button::Audio));
        assert_eq!(sign(&d), Some(Muted));
        let live = d.calls[0].live.clone();
        let out = d.event(Event::Pressed(live.clone(), Some(t + ACK), None), &[], &[]);
        assert!(out.more && !out.changed && d.calls[0].queue.len() == 2);
        d.calls[0].queue.clear();
        d.calls[0].busy = true;
        // The answer that came while the click was on its way counts.
        d.observe_classic(1, t + ACK * 3, Some(Deafened));
        assert_eq!(sign(&d), Some(Muted));
        // It does not agree with the click, so it may be late news. If nothing else comes, it is the truth.
        assert!(!d.event(Event::Pressed(live.clone(), Some(t + ACK * 2), None), &[], &[]).changed);
        assert_eq!(sign(&d), Some(Muted));
        assert!(d.expire(d.deadline(false, t).unwrap()));
        assert_eq!(sign(&d), Some(Deafened));
        assert_eq!(after(Deafened, Button::Mic, true), Connected);
        assert!(d.click(Button::Mic));
        assert_eq!(sign(&d), Some(Connected));
        let out = d.event(Event::Pressed(live, None, None), &[], &[]);
        assert!(out.failed_click && out.changed && d.calls[0].queue.is_empty());
        assert_eq!(sign(&d), Some(Deafened));
    }

    #[test]
    fn late_news_does_not_undo_a_click() {
        let t = Instant::now();
        let ms = Duration::from_millis;
        let mut d = Discord::default();
        d.observe_dev_icon(5, t, Some(Speaking));
        d.observe_dev_tree(5, t, TreeState::Minimized);
        let sign = |d: &Discord| d.view().unwrap().1;
        assert!(d.click(Button::Mic));
        d.calls[0].queue.clear();
        d.calls[0].busy = true;
        // You stopped speaking just then.
        d.observe_dev_icon(5, t + ms(20), Some(Connected));
        let live = d.calls[0].live.clone();
        d.event(Event::Pressed(live.clone(), Some(t + ms(5)), Some(TreeState::Minimized)), &[], &[]);
        assert_eq!(sign(&d), Some(Muted));
        for (at, s) in [(400, Speaking), (700, Connected)] {
            d.observe_dev_icon(5, t + ms(at), Some(s));
            assert_eq!(sign(&d), Some(Muted));
        }
        d.observe_dev_icon(5, t + ms(900), Some(Muted));
        assert_eq!(d.deadline(false, t), None);
        // Confirmed, so the next news counts at once.
        d.observe_dev_icon(5, t + ms(1000), Some(Speaking));
        assert_eq!(sign(&d), Some(Speaking));
        // A click that Discord never carried out.
        assert!(d.click(Button::Mic));
        d.calls[0].queue.clear();
        d.event(Event::Pressed(live, Some(t + ms(1100)), Some(TreeState::Minimized)), &[], &[]);
        d.observe_dev_icon(5, t + ms(1500), Some(Connected));
        assert_eq!(sign(&d), Some(Muted));
        assert!(d.expire(t + ms(1100) + ACK));
        assert_eq!(sign(&d), Some(Connected));
    }

    #[test]
    fn dev_tray_icon_between_visible_misses_does_not_double_count() {
        let t = Instant::now();
        let mut d = Discord::default();
        d.observe_dev_tree(7, t, TreeState::Visible { in_call: true, sign: Some(Connected) });
        // First visible miss: call stays active.
        d.observe_dev_tree(7, t + Duration::from_secs(3), TreeState::Visible { in_call: false, sign: Some(Connected) });
        assert!(d.active());
        // An intervening tray icon must NOT count as a second visible tree miss.
        d.observe_dev_icon(7, t + Duration::from_secs(4), Some(Unread));
        assert!(d.active());
        // Second visible miss ends the call.
        d.observe_dev_tree(7, t + Duration::from_secs(6), TreeState::Visible { in_call: false, sign: None });
        assert!(!d.active());
    }

    #[test]
    fn phoenix_exe_and_late_zed_window_promotion() {
        assert!(is_dev_exe(r"C:\Users\u\AppData\Local\Discord\phoenix-2.0.102170\Discord.exe"));
        assert!(is_dev_exe(r"C:\DiscordPhoenix\DiscordDevelopment.exe"));
        assert!(!is_dev_exe(r"C:\Users\u\AppData\Local\Discord\app-1.0.9275\Discord.exe"));

        let t = Instant::now();
        let (link, _) = Link::new(0);
        let mut d = Discord::default();
        let pid = 77;
        // Icon arrived first with Classic (no window existed yet).
        let mut icon = Icon::default();
        icon.discord = Some((pid, t, DiscordKind::Classic));
        let tray = vec![icon];
        assert!(d.event(Event::Icon(pid, DiscordKind::Classic, t, Some(Connected)), &tray, &[]).changed);
        assert_eq!(d.target(), Some((pid, DiscordKind::Classic)));

        // Non-Discord Zed::Window must NOT promote anything.
        let zed_editor = wins::Win {
            hwnd: 1,
            title: "Zed".into(),
            aumid: String::new(),
            exe: r"C:\Program Files\Zed\Zed.exe".into(),
            pid: 88,
            class: "Zed::Window".into(),
            minimized: false,
            monitor: 1,
        };
        d.sync_dev(&link, false, true, false, &tray, &[zed_editor]);
        assert!(!d.is_zed(88));
        assert_eq!(d.target(), Some((pid, DiscordKind::Classic)));

        // Now Discord's Zed::Window appears under a Classic path: pid promotes to Development
        // and its Classic call is cleared so one pid never has both Classic and Development calls.
        let discord_win = wins::Win {
            hwnd: 2,
            title: "Discord".into(),
            aumid: String::new(),
            exe: r"C:\Discord\custom\Discord.exe".into(),
            pid,
            class: "Zed::Window".into(),
            minimized: false,
            monitor: 1,
        };
        d.sync_dev(&link, false, true, false, &tray, &[discord_win.clone()]);
        assert!(d.is_zed(pid));
        assert!(d.dev.get(&pid).is_some_and(|track| track.had_tray));
        assert!(!d.calls.iter().any(|c| c.pid == pid && c.kind == DiscordKind::Classic));

        // Tree event and subsequent Classic-tagged tray icon both route to the single Development call.
        assert!(d.event(Event::Tree(pid, t + Duration::from_secs(1), TreeState::Visible { in_call: true, sign: Some(Muted) }), &tray, &[discord_win]).changed);
        assert_eq!(d.target(), Some((pid, DiscordKind::Development)));
        assert_eq!(d.calls.iter().filter(|c| c.pid == pid).count(), 1);
        assert!(d.event(Event::Icon(pid, DiscordKind::Classic, t + Duration::from_secs(2), Some(Deafened)), &tray, &[]).changed);
        assert_eq!(d.calls.iter().filter(|c| c.pid == pid).count(), 1);
        assert_eq!(d.target(), Some((pid, DiscordKind::Development)));
        assert_eq!(d.view().map(|v| v.1), Some(Some(Deafened)));

        // Closing the window to tray keeps the pid promoted while the tray icon remains.
        d.sync_dev(&link, false, true, false, &tray, &[]);
        assert!(d.is_zed(pid));
        assert_eq!(d.target(), Some((pid, DiscordKind::Development)));
    }
}
