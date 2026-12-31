//! The program: one thread that waits, hears what happened, changes the state and repaints
//! what the change touched. Between events it sleeps.
use crate::icons::{FACE, TILE};
use crate::jobs::{self, Link, Loader, Msg};
use crate::overlay::{in_the_middle, Overlay, Panel, Scene, Shown, Side, Slot};
use crate::state::*;
use crate::surface::{Place, Poke, LEAP};
use crate::update::Answer;
use crate::views::topic;
use crate::win::{self, Call, Ev};
use smooth_compose::{Bitmap, Gfx};
use smooth_core::agents::{Agent, Phase};
use smooth_core::config::{Agents, Config, Edge, FullscreenBar, Glass, Hide, Island, Lang, Seat};
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::release::{Memory, News, Version};
use smooth_core::stash::StashKind;
use smooth_core::store::{self, KeptTimer};
use smooth_core::tray_menu::{self, Foreground, MenuFocus};
use smooth_core::usage::{self, Turn};
use smooth_core::{rect, Rect};
use smooth_motion::Motion;
use smooth_platform as os;
use smooth_platform::{audio, keys, media, net, notify, power, taskbar, tray, util, wins};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Things that happen at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    NoteScroll,
    NoteSave,
    NoteUndo,
    Minute,
    Second,
    Discord,
    Stats,
    Downloads,
    Devices,
    /// Something the pill shows has run out.
    Pill,
    Windows,
    /// Is anything covering a screen?
    Look,
    /// Is the pointer held at the edge of a screen covered by a full-screen window?
    GameEdge,
    Cover,
    Tip,
    Peek,
    FileHover,
    PinBack,
    /// Holding a dragged Start app over the centre of another app shows the folder backdrop.
    PinFolder,
    /// The pointer left a preview.
    Unhover,
    /// Nothing has come of what was started.
    Passing,
    /// Put what was chosen where the user was writing.
    Paste,
    /// Clear the brief feedback after copying text from a picture.
    OcrCopy,
    /// The picture of a screenshot reaches the pill.
    Land,
    /// What is being dragged hangs straight again.
    Level,
    Reveal,
    /// Is the window on the pointer still wanted there?
    Haul,
    /// Icons of what is being started hop again.
    Hop,
    Switcher,
    Apps,
    Files,
    Towns,
    Places,
    Rescan,
    Weather,
    Calendars,
    EventReminder,
    Github,
    Limits,
    Agents,
    /// Is there a new version?
    Update,
    /// What an update has left behind can go.
    Clean,
    Save,
    Restyle,
    /// Apply a dragged accent to all screens after a short pause.
    Colour,
    /// The bar has another size: it needs more or less of the screen.
    Room,
    TaskbarGap,
    Display,
    Trim,
    /// The second click of a double click on a tray icon did not come.
    TrayClick,
    /// Give a tray app time to take focus or finish exiting.
    TrayMenu,
    /// Has the language of the keyboard changed?
    Language,
    /// Place windows of newly launched apps from an app set.
    Place,
    /// Stop waiting for the results of moving already open windows.
    PlaceReport,
    /// Snapshot open windows for the next restart.
    Session,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PeekHover {
    Idle,
    Rest(isize, Instant),
    Show(isize),
    Failed(isize),
    Gap(isize, Instant),
}

impl PeekHover {
    /// Crossing the space between pictures ends the effect right away, but a
    /// short crossing to a different picture doesn't require a second rest.
    fn next(self, picture: Option<isize>, now: Instant) -> Self {
        use PeekHover::*;
        match (self, picture) {
            (Show(h), None) => Gap(h, now + Duration::from_millis(180)),
            (Gap(_, until), None) if now < until => self,
            (_, None) => Idle,
            (Rest(h, until), Some(w)) if h == w => if now >= until { Show(w) } else { self },
            (Show(_), Some(w)) => Show(w),
            (Gap(h, until), Some(w)) if h != w && now < until => Show(w),
            (Failed(h), Some(w)) if h == w => self,
            (_, Some(w)) => Rest(w, now + Duration::from_millis(400)),
        }
    }
}

// Round to milliseconds so 0.3 f32 expires at 300 ms exactly.
fn game_hold(seconds: f32) -> Duration {
    Duration::from_millis((seconds * 1000.0).round() as u64)
}

/// Polling interval while waiting for an edge hold on a covered screen.
const GAME_EDGE_POLL_MS: u64 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct EdgeScreen {
    id: isize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    edge: Edge,
    covered: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PointerProbe {
    pos: (i32, i32),
    visible: bool,
    clip: Option<(i32, i32, i32, i32)>,
    button_down: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum EdgeHold {
    #[default]
    Idle,
    Holding { monitor: isize, since: Instant },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EdgeHoldResult {
    Idle,
    Holding,
    Reveal(isize),
}

/// Outermost 2 physical pixels along `screen.edge` as `(left, top, right, bottom)`.
fn edge_strip(screen: EdgeScreen) -> Option<(i32, i32, i32, i32)> {
    if screen.w <= 0 || screen.h <= 0 {
        return None;
    }
    let (l, t, r, b) = (screen.x, screen.y, screen.x + screen.w, screen.y + screen.h);
    Some(match screen.edge {
        Edge::Top => (l, t, r, (t + 2).min(b)),
        Edge::Bottom => (l, (b - 2).max(t), r, b),
        Edge::Left => (l, t, (l + 2).min(r), b),
        Edge::Right => ((r - 2).max(l), t, r, b),
    })
}

fn in_edge_strip(pos: (i32, i32), screen: EdgeScreen) -> bool {
    let Some((l, t, r, b)) = edge_strip(screen) else { return false };
    pos.0 >= l && pos.0 < r && pos.1 >= t && pos.1 < b
}

/// Whether `clip` reaches into the outermost 2 pixels of `screen`'s bar edge.
fn clip_reaches_edge(clip: (i32, i32, i32, i32), screen: EdgeScreen) -> bool {
    let (cl, ct, cr, cb) = clip;
    if cl >= cr || ct >= cb {
        return false;
    }
    let Some((l, t, r, b)) = edge_strip(screen) else { return false };
    cl < r && cr > l && ct < b && cb > t
}

impl EdgeHold {
    fn next_poll(self, now: Instant, duration: Duration) -> Instant {
        let next = now + Duration::from_millis(GAME_EDGE_POLL_MS);
        match self {
            Self::Holding { since, .. } => next.min(since + duration),
            Self::Idle => next,
        }
    }

    fn step(&mut self, enabled: bool, duration: Duration, screens: &[EdgeScreen], revealed: Option<isize>, probe: PointerProbe, now: Instant) -> EdgeHoldResult {
        if !enabled || !probe.visible || probe.button_down {
            *self = Self::Idle;
            return EdgeHoldResult::Idle;
        }
        let target = screens
            .iter()
            .copied()
            .find(|s| {
                s.covered
                    && revealed != Some(s.id)
                    && in_edge_strip(probe.pos, *s)
                    && probe.clip.is_none_or(|c| clip_reaches_edge(c, *s))
            })
            .map(|s| s.id);
        match (*self, target) {
            (_, None) => {
                *self = Self::Idle;
                EdgeHoldResult::Idle
            }
            (Self::Holding { monitor, since }, Some(m)) if monitor == m => {
                if now.saturating_duration_since(since) >= duration {
                    *self = Self::Idle;
                    EdgeHoldResult::Reveal(m)
                } else {
                    EdgeHoldResult::Holding
                }
            }
            (_, Some(m)) => {
                *self = Self::Holding { monitor: m, since: now };
                EdgeHoldResult::Holding
            }
        }
    }
}

fn should_vanish(game: bool, covered: bool, mode: FullscreenBar, revealed_here: bool) -> bool {
    game && covered && !(mode == FullscreenBar::HoldEdge && revealed_here)
}

fn keep_revealed(mode: FullscreenBar, was_covered: bool, now_covered: bool, near: bool, busy: bool) -> bool {
    match mode {
        FullscreenBar::AsNow => (!now_covered && near) || busy,
        FullscreenBar::HoldEdge => {
            if now_covered && !was_covered {
                return false;
            }
            near || busy
        }
    }
}

struct TrayMenu {
    window: isize,
    pid: u32,
    input: isize,
    focus: MenuFocus,
}

/// After this many failures the taskbar comes back while we keep trying.
const GIVE_BACK: u32 = 3;
/// How long a login code is offered.
const CODE: Duration = Duration::from_secs(45);
/// How often to look for a new version, in milliseconds.
const LOOK: u64 = 6 * 60 * 60_000;
/// Minimum interval between peripheral battery polls on the worker thread.
const DEVICE_POLL: Duration = Duration::from_secs(60);

/// What must be written to disk.
#[derive(Default)]
pub struct Unsaved {
    pub config: bool,
    pub todos: bool,
    pub notebook: bool,
    pub own: bool,
    pub reminders: bool,
    pub stash: bool,
    pub emoji: bool,
    pub alarms: bool,
    pub screen: bool,
    pub windows: bool,
    pub search_history: bool,
}

/// Something is being started. Until its window comes, the keyboard stays where it was, and that may be
/// with us. Windows lets the new window have it only sometimes: not after the next key, and that is
/// already the release of Enter; and not if a program hands the work to a copy that is running, as browsers do.
struct Passing {
    /// Who had the keyboard at the start, and who gets it back if nothing comes.
    holder: isize,
    before: isize,
    /// The windows that were open then.
    known: Vec<isize>,
}

/// A newly launched app can show a splash first, or have a fixed-size main window.
struct PendingPlace {
    app_id: String,
    place: smooth_core::sets::Place,
    before: HashSet<isize>,
    started: Instant,
    poll: Instant,
    // Some, even if the splash has gone, extends the deadline from the original start.
    doubtful: Option<HashMap<isize, Instant>>,
    placed_fixed: bool,
}

#[derive(Debug, PartialEq)]
enum PlaceStep {
    Wait,
    Place { hwnd: isize, keep: bool },
    Drop,
}

impl PendingPlace {
    fn new(app_id: String, place: smooth_core::sets::Place, before: HashSet<isize>, started: Instant) -> Self {
        Self { app_id, place, before, started, poll: started, doubtful: None, placed_fixed: false }
    }

    fn deadline(&self) -> Instant {
        self.started + Duration::from_secs(if self.doubtful.is_some() { 45 } else { 12 })
    }

    /// Candidates are (HWND, resizable or maximisable), front to back.
    fn decide(&mut self, now: Instant, new: &[(isize, bool)]) -> PlaceStep {
        if now >= self.deadline() {
            return PlaceStep::Drop;
        }
        if let Some(&(hwnd, _)) = new.iter().find(|(_, sure)| *sure) {
            return PlaceStep::Place { hwnd, keep: false };
        }
        if !self.placed_fixed && (!new.is_empty() || self.doubtful.is_some()) {
            let seen = self.doubtful.get_or_insert_with(HashMap::new);
            seen.retain(|h, _| new.iter().any(|(w, _)| w == h));
            for &(hwnd, _) in new {
                let first = *seen.entry(hwnd).or_insert(now);
                if now.duration_since(first) >= Duration::from_secs(3) {
                    self.placed_fixed = true;
                    return PlaceStep::Place { hwnd, keep: true };
                }
            }
        }
        PlaceStep::Wait
    }
}

fn pending_moves(
    pending: &mut Vec<PendingPlace>,
    now: Instant,
    candidates: impl Fn(&PendingPlace) -> Vec<(isize, bool)>,
) -> Vec<(isize, smooth_core::sets::Place)> {
    let mut moves = Vec::new();
    let mut claimed = HashSet::new();
    pending.retain_mut(|p| {
        if now >= p.deadline() {
            return false;
        }
        if now.duration_since(p.started) >= Duration::from_secs(12) && now < p.poll {
            return true;
        }
        let fast = Duration::from_millis(500);
        p.poll = now + if now + fast < p.started + Duration::from_secs(12) { fast } else { Duration::from_secs(1) };
        let mut new = candidates(p);
        new.retain(|(h, _)| !p.before.contains(h) && !claimed.contains(h));
        match p.decide(now, &new) {
            PlaceStep::Drop => false,
            PlaceStep::Wait => true,
            PlaceStep::Place { hwnd, keep } => {
                claimed.insert(hwnd);
                moves.push((hwnd, p.place.clone()));
                keep
            }
        }
    });
    // A second entry for the same program must not take it on a later poll either.
    for p in pending {
        p.before.extend(&claimed);
    }
    moves
}

struct PlaceRun {
    id: u64,
    heading: String,
    opening: usize,
    deadline: Instant,
    /// The window in front; none yet while the command came from the panel itself, whose closing
    /// gives the keyboard to whatever was there before.
    foreground: Option<isize>,
    /// The user went to another window in the meantime.
    left: bool,
    /// Keep set order, independent of the order in which the workers reply.
    windows: Vec<(isize, Option<bool>)>,
}

impl PlaceRun {
    fn answer(&mut self, now: Instant, hwnd: isize, result: bool) {
        if now < self.deadline {
            if let Some((_, answer)) = self.windows.iter_mut().find(|(h, _)| *h == hwnd) {
                *answer = Some(result);
            }
        }
    }

    fn ready(&self, now: Instant) -> bool {
        now >= self.deadline || self.windows.iter().all(|(_, r)| r.is_some())
    }

    /// `h` is in front now. The panel, nothing at all and the windows being placed don't count.
    fn fronted(&mut self, h: isize, ours: bool) {
        if h == 0 || ours || self.windows.iter().any(|(w, _)| *w == h) {
            return;
        }
        self.left |= *self.foreground.get_or_insert(h) != h;
    }

    fn first(&self) -> Option<isize> {
        if self.left {
            return None;
        }
        self.windows.iter().find(|(_, r)| *r == Some(true)).map(|(h, _)| *h)
    }
}

pub struct Services {
    pub audio: Sender<audio::Cmd>,
    pub media: Sender<media::Cmd>,
    pub net: Sender<net::Cmd>,
    pub notes: Sender<notify::Cmd>,
    pub light: Sender<power::Cmd>,
    pub stats: Sender<jobs::StatsAsk>,
    downloads: Sender<()>,
    devices: Sender<()>,
    pub clips: Sender<()>,
    pub ocr: jobs::ocr::Queue,
    pub text_copy: jobs::ocr::CopySlot,
    pub loader: Loader,
}

/// How it was started.
#[derive(Clone, Copy, Default)]
pub struct Run {
    /// Beside the Windows taskbar: no keys taken, nothing hidden.
    pub trial: bool,
    /// Genuine first launch (no `config.toml` existed yet).
    pub first_launch: bool,
    /// Never take the keyboard; for automatic checks.
    pub hands_off: bool,
    /// Only on these screens: the first is bit 0. None of them means whatever the settings say.
    pub screens: u32,
}

/// First launch enters safe "Try first" mode only when no `config.toml` exists yet.
/// Existing users updating already have `config.toml`, so this returns `false` for them.
pub fn is_first_launch(cfg_path: &std::path::Path, explicit_try: bool, hands_off: bool) -> bool {
    !explicit_try && !hands_off && !cfg_path.exists()
}

pub struct App {
    pub gfx: Rc<Gfx>,
    pub st: State,
    pub controller: crate::helper::Controller,
    pub motion: Motion,
    pub run: Run,
    pub link: Link,
    rx: Receiver<Msg>,
    host: isize,
    pub to: Services,
    pub screens: Vec<Overlay>,
    pub shown: Shown,
    pub dirty: u32,
    taskbar_gap_changed: bool,
    timers: Vec<(Tick, Instant)>,
    pub unsaved: Unsaved,
    pub clipboard_history: crate::history::History,
    lister: wins::Lister,
    walls: HashMap<isize, Rc<Bitmap>>,
    /// How full each limit was at the last look: account, limit, length.
    used_up: HashMap<(String, String, i64), f32>,
    /// When T3 Code last wrote something.
    agents_at: Option<(u64, std::time::SystemTime)>,
    // The pointer and the keyboard.
    pub hover: Option<(isize, Slot, Option<Place>)>,
    pub file_hover: crate::drops::Hover,
    peek_hover: PeekHover,
    peek: wins::Peek,
    /// Where it is, on which input window.
    pub pointer: Option<(isize, f32, f32)>,
    /// Where the last event had it, on the desktop.
    pub last: (i32, i32),
    /// Cursor position when the switcher opened; hover selection waits until it moves.
    pub switch_cursor: Option<(i32, i32)>,
    /// Parts of a wheel step not used yet, and which bar app they belong to (`None`: master volume).
    pub turned: i32,
    pub turned_for: Option<String>,
    /// Sequence number and anchor of the app whose volume is being turned on the bar.
    pub app_vol_seq: u64,
    pub app_volume_at: Option<(u64, String, isize, Rect)>,
    pub grab: crate::input::Grab,
    pub focus_tray: bool,
    pub space_button: bool,
    pub focus: Option<(isize, Slot, Place)>,
    /// What the place with the focus is called.
    pub focus_name: String,
    /// The panel was opened by pointing, so it leaves with the pointer and never takes the keyboard.
    pub soft: bool,
    /// Whose keyboard it was before a panel took it.
    before: isize,
    active: bool,
    /// What is open was opened from the settings, and the keyboard goes back to them.
    over_desk: bool,
    /// Another program has had the keyboard since the settings were last used.
    pub desk_left: bool,
    /// A file is being chosen for the settings.
    choosing: bool,
    tray_menu: Option<TrayMenu>,
    clicks: crate::clicks::Clicks,
    pub mouse_watch: crate::pointer::Watch,
    /// Full-screen window or game behind our input window, even if it minimises on focus loss.
    mouse_source: isize,
    pub switch_focused: bool,
    passing: Option<Passing>,
    // The world outside.
    /// Screens covered by something that is full screen, and those where a window reaches the bar.
    pub covered: Vec<isize>,
    reached: Vec<isize>,
    /// The screen where the pointer called the bar back.
    pub revealed: Option<isize>,
    edge_hold: EdgeHold,
    pub game: bool,
    visible: bool,
    reading_downloads: bool,
    reading_devices: bool,
    devices_at: Option<Instant>,
    bt_devices: Vec<smooth_core::devices::Device>,
    other_devices: Vec<smooth_core::devices::Device>,
    device_notices: smooth_core::devices::Notices,
    listening: bool,
    used: (String, i64),
    /// Events that were already announced, and whether one waits for a free island.
    event_seen: smooth_core::event_reminders::Seen,
    event_pending: bool,
    /// Answers to older questions about the calendars are thrown away.
    calendar_generation: u64,
    local_offset: i64,
    /// The last notification shown, and when.
    said: (String, Instant),
    /// How many times in a row the screens could not be set up.
    failed: u32,
    pub tray_click: Option<((isize, u32), Instant)>,
    /// Apps being started, how many windows each had before, and how many hops are left.
    starting: Vec<(String, usize, u32)>,
    /// Newly launched apps from a set waiting to be placed.
    pending_places: Vec<PendingPlace>,
    placing: HashSet<isize>,
    place_id: u64,
    place_runs: Vec<PlaceRun>,
    /// Current Windows logon session id, used to detect restarts without auto-opening anything.
    session_id: u64,
    /// Windows is shutting down or signing out; stop overwriting the window snapshot.
    ending: bool,
    /// How often to look again for another language of the keyboard.
    asking: u32,
    pub switch_generation: u64,
    pub switch_all: Vec<isize>,
    /// Window activations, newest first.
    pub(crate) activation_history: Vec<isize>,
    /// When something was last chosen or switched.
    pub acted: Option<Instant>,
    /// When "Show desktop" last minimised windows, so transient focus hops do not clear it.
    desktop_at: Option<Instant>,
    // What was copied; see `clips`.
    pub pasting: Option<crate::clips::Pasting>,
    pub flight: Option<crate::clips::Flight>,
    pub shots: smooth_core::stash::ShotOffers,
    /// The last version of a screenshot that is being drawn on.
    pub sketch: Option<u64>,
    /// What is being dragged into another program.
    pub taking: Option<crate::clips::Taking>,
    /// Bring what is selected into view after the next painting.
    pub reveal: bool,
    /// After removing a recent search row, keep settling selection onto the row arriving under the pointer.
    pub sync_recents_pointer: bool,
    apps_at: Option<Instant>,
    /// How long to wait before each further look at them, the next one last.
    apps_again: Vec<u64>,
    /// About updates, from one run to the next.
    memory: Memory,
    /// The pins the order of the apps was made for.
    pins_were: Vec<String>,
    quit: bool,
}

pub fn file(name: &str) -> PathBuf {
    util::data_dir().join(name)
}

/// Remember when each app was first seen, and tell which are new.
fn note_apps(apps: &[os::apps::App]) -> Vec<(String, u64)> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let at = file("apps-seen.txt");
    let text = match std::fs::read_to_string(&at) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        // Better to show nothing than to forget what was there.
        Err(_) => return vec![],
    };
    let mut seen = smooth_core::newapps::Seen::parse(&text);
    if seen.update(&apps.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), now) {
        let _ = std::fs::write(&at, seen.save());
    }
    seen.fresh(now)
}

fn remember_activation(history: &mut Vec<isize>, h: isize) {
    if history.first() != Some(&h) {
        history.retain(|&window| window != h);
        history.insert(0, h);
    }
}

impl App {
    pub fn new(run: Run) -> Result<App> {
        let _ = std::fs::create_dir_all(util::data_dir());
        let path = file("config.toml");
        let cfg = if path.exists() { Config::load(&path) } else { crate::first_settings() };
        let look = util::system_look();
        win::register()?;
        let host = win::host()?;
        let (link, rx) = Link::new(host);
        let gfx = Gfx::new()?;
        gfx.shared.set_family(&cfg.look.font);
        let mut st = State::new(cfg, look);
        st.trial = run.trial;
        if !cfg!(test) && !run.trial && !run.hands_off {
            st.discord.restore(file("discord_call.json"));
        }
        st.rights = os::helper::rights();
        st.elevated = os::helper::elevated();
        st.first_launch = run.first_launch;
        st.user = util::user_name();
        st.downloads = os::files::downloads_dir();
        st.desktop_dir = os::files::desktop_dir();
        st.documents_dir = os::files::documents_dir();
        st.todos = store::load(&file("todos.json"));
        st.own = store::load(&file("events.json"));
        let (clipboard_history, stash) = if run.hands_off {
            Default::default()
        } else {
            crate::history::History::load(&util::data_dir())
        };
        st.stash = stash;
        st.recent_emojis = store::load(&file("emoji.json"));
        st.alarms = store::load(&file("alarms.json"));
        st.screen = store::load(&file("screen.json"));
        let session_id = util::logon_session_id();
        st.history = store::load(&file("windows.json"));
        if !run.hands_off {
            st.search_history = store::load(&file("search-history.json"));
        }
        // Promote the last session's windows on reboot, without ever launching anything automatically.
        let history_rolled = st.history.begin_session(session_id, st.now);
        st.battery = power::battery();
        st.claude_ready = crate::install::claude_ready();
        st.autostart = crate::install::autostart();
        st.has_wt = util::has_windows_terminal();
        let to = Services {
            audio: audio::start(link.post(Msg::Sound), link.post(Msg::AppVolume)),
            media: media::start(link.post(Msg::Track), link.post(Msg::Players)),
            net: net::start(link.post(Msg::Net)),
            notes: notify::start(link.post(Msg::Notes)),
            light: power::brightness(link.post(Msg::Screens)),
            stats: jobs::stats(&link),
            downloads: jobs::downloads(&link, st.downloads.clone()),
            devices: jobs::devices(&link),
            clips: jobs::clips(&link),
            ocr: Default::default(),
            text_copy: Default::default(),
            loader: Loader::new(&link),
        };
        let mut a = App {
            controller: Default::default(),
            gfx,
            st,
            motion: Motion::default(),
            run,
            link,
            rx,
            host,
            to,
            screens: vec![],
            shown: Shown::default(),
            dirty: topic::ALL,
            taskbar_gap_changed: false,
            timers: vec![],
            unsaved: Unsaved::default(),
            clipboard_history,
            lister: wins::Lister::default(),
            walls: HashMap::new(),
            used_up: HashMap::new(),
            agents_at: None,
            hover: None,
            file_hover: Default::default(),
            peek_hover: PeekHover::Idle,
            peek: wins::Peek::default(),
            pointer: None,
            last: (0, 0),
            switch_cursor: None,
            turned: 0,
            turned_for: None,
            app_vol_seq: 0,
            app_volume_at: None,
            grab: crate::input::Grab::None,
            focus_tray: false,
            space_button: false,
            focus: None,
            focus_name: String::new(),
            soft: false,
            before: 0,
            passing: None,
            active: false,
            over_desk: false,
            desk_left: false,
            choosing: false,
            tray_menu: None,
            clicks: Default::default(),
            mouse_watch: Default::default(),
            mouse_source: 0,
            switch_focused: false,
            covered: vec![],
            reached: vec![],
            revealed: None,
            edge_hold: EdgeHold::Idle,
            game: false,
            visible: true,
            reading_downloads: false,
            reading_devices: false,
            devices_at: None,
            bt_devices: vec![],
            other_devices: vec![],
            device_notices: Default::default(),
            listening: false,
            used: (String::new(), util::now()),
            event_seen: store::load(&file("event-reminders.json")),
            event_pending: false,
            calendar_generation: 0,
            local_offset: { let utc = util::now(); util::to_local(utc) - utc },
            said: (String::new(), Instant::now()),
            failed: 0,
            tray_click: None,
            starting: vec![],
            pending_places: vec![],
            placing: HashSet::new(),
            place_id: 0,
            place_runs: vec![],
            session_id,
            ending: false,
            asking: 0,
            switch_generation: 0,
            switch_all: vec![],
            activation_history: vec![],
            acted: None,
            desktop_at: None,
            pasting: None,
            flight: None,
            shots: Default::default(),
            sketch: None,
            taking: None,
            reveal: false,
            sync_recents_pointer: false,
            apps_at: None,
            apps_again: vec![],
            memory: store::load(&crate::update::memory_file()),
            pins_were: vec![],
            quit: false,
        };
        a.tidy();
        a.look();
        a.st.notebook = store::load(&file("notes.json"));
        if a.st.notebook.tidy(None) {
            a.unsaved.notebook = true;
            a.after(Tick::Save, 500);
        }
        a.windows();
        a.build(false)?;
        a.take_over();
        a.start_helper();
        // Everything else arrives while the bar is already there.
        wins::watch(a.link.post(Msg::Windows));
        os::privacy::watch(a.link.post(Msg::InUse));
        os::apps::watch(a.link.post(|()| Msg::AppsChanged));
        a.refresh_apps();
        a.wallpaper();
        a.power();
        // Known before Quick settings are opened for the first time, so they do not change size then.
        jobs::power(&a.link, None);
        let _ = a.to.light.send(power::Cmd::Refresh);
        let now = Instant::now();
        for t in [Tick::Minute, Tick::EventReminder, Tick::Weather, Tick::Calendars, Tick::Github, Tick::Limits, Tick::Agents, Tick::Look] {
            a.at(t, now);
        }
        a.arrived();
        if history_rolled {
            a.unsaved.windows = true;
            a.after(Tick::Save, 500);
        }
        if a.st.first_launch && !run.hands_off {
            a.open(What::Welcome(0), None, None);
        }
        Ok(a)
    }

    // Time.

    /// Do this at `when`; an earlier appointment is kept.
    pub fn at(&mut self, t: Tick, when: Instant) {
        match self.timers.iter_mut().find(|x| x.0 == t) {
            Some(x) => x.1 = x.1.min(when),
            None => self.timers.push((t, when)),
        }
    }
    pub fn after(&mut self, t: Tick, ms: u64) {
        self.at(t, Instant::now() + Duration::from_millis(ms));
    }
    /// Do this `ms` from now, however often it was asked for before.
    pub fn later(&mut self, t: Tick, ms: u64) {
        self.cancel(t);
        self.after(t, ms);
    }
    pub fn cancel(&mut self, t: Tick) {
        self.timers.retain(|x| x.0 != t);
    }
    pub fn waiting(&self, t: Tick) -> bool {
        self.timers.iter().any(|x| x.0 == t)
    }

    pub fn main_loop(&mut self) {
        while !self.quit {
            let next = self.settle();
            // The compositor sends what was changed from inside `GetMessageW`. Waiting in any
            // other way, however similar, leaves its changes lying around until something else happens.
            unsafe {
                let mut m = MSG::default();
                let due = next.is_some_and(|t| t <= Instant::now());
                if !due {
                    let ms = next.map_or(60_000, |t| t.saturating_duration_since(Instant::now()).as_millis().min(60_000) as u32 + 1);
                    SetTimer(Some(util::hwnd(self.host)), 1, ms, None);
                    let status = GetMessageW(&mut m, None, 0, 0).0;
                    if status < 0 {
                        let err = windows::Win32::Foundation::GetLastError();
                        crate::guard::record(std::process::id(), &format!("GetMessage failed: {}", err.0));
                        self.quit = true;
                        break;
                    }
                    if status == 0 {
                        crate::guard::record(std::process::id(), &format!("WM_QUIT ({})", m.wParam.0));
                        self.quit = true;
                    }
                    // Without this the key that wakes us up types nothing.
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    if m.message == WM_QUIT {
                        crate::guard::record(std::process::id(), &format!("WM_QUIT ({})", m.wParam.0));
                        self.quit = true;
                    }
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            while let Some(e) = win::next() {
                self.event(e);
            }
            self.link.awake();
            while let Ok(m) = self.rx.try_recv() {
                self.message(m);
            }
            let now = Instant::now();
            let due: Vec<Tick> = self.timers.iter().filter(|t| t.1 <= now).map(|t| t.0).collect();
            for t in due {
                self.cancel(t);
                self.tick(t);
            }
        }
        self.leave();
    }

    /// Repaint what changed and find out when something happens next.
    pub fn settle(&mut self) -> Option<Instant> {
        // win::push already merges adjacent moves. Even with other messages between
        // them, only the last position in this batch needs a compositor update.
        self.paint_colour_frame();
        loop {
            if self.dirty != 0 {
                self.aside();
                let dirty = std::mem::take(&mut self.dirty);
                self.refresh(dirty);
            }
            let now = Instant::now();
            self.sync_recents_pointer(now);
            if self.dirty == 0 {
                break;
            }
        }
        let now = Instant::now();
        let mut next = self.next_recents_pointer_at(now);
        for s in &mut self.screens {
            if let Some(t) = s.tick(now) {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        }
        self.timers.iter().map(|t| t.1).chain(next).min()
    }

    pub(crate) fn sync_recents_pointer(&mut self, now: Instant) {
        if !self.sync_recents_pointer || self.panel() != Some(&What::Start) || !self.st.showing_recents() || self.shown.menu.is_some() {
            self.sync_recents_pointer = false;
            return;
        }
        let Some((w, x, y)) = self.pointer.filter(|_| matches!(self.grab, crate::input::Grab::None)) else {
            self.sync_recents_pointer = false;
            return;
        };
        let Some(n) = self.index(w) else { return };
        let Some((front_n, slot)) = self.front() else { return };
        if front_n != n {
            return;
        }
        let row = self.screens[n]
            .hit(&self.st, x, y)
            .filter(|(s, _)| *s == slot)
            .and_then(|(s, p)| Some((s, p?)))
            .and_then(|(s, p)| self.screens[n].spot(s, p))
            .and_then(|(spot, _)| crate::views::start::pointed_recent_row(&spot.act, spot.role, &self.st.results));
        let target = row.unwrap_or(usize::MAX);
        if target != self.st.selected {
            self.st.selected = target;
            self.dirty |= topic::SEARCH;
        }
        if self.screens[n].surface(slot).is_some_and(|s| s.page.recents_settled(now)) {
            self.sync_recents_pointer = false;
        }
    }

    fn next_recents_pointer_at(&self, now: Instant) -> Option<Instant> {
        if !self.sync_recents_pointer || self.panel() != Some(&What::Start) || !self.st.showing_recents() || self.shown.menu.is_some() {
            return None;
        }
        let (w, x, y) = self.pointer?;
        let n = self.index(w)?;
        let (front_n, slot) = self.front()?;
        if front_n != n {
            return None;
        }
        let s = self.screens[n].surface(slot)?;
        let (lx, ly) = s.local(x, y)?;
        s.page.next_recents_hit(now, lx, ly)
    }

    fn refresh(&mut self, dirty: u32) {
        // Under a finger and while typing things are where they are at once.
        let still = !matches!(self.grab, crate::input::Grab::None | crate::input::Grab::Press { .. });
        self.st.finger = self.st.finger.filter(|_| matches!(self.grab, crate::input::Grab::Slide(..)));
        let clicked = self.clicked();
        let taskbar_gap_changed = std::mem::take(&mut self.taskbar_gap_changed);
        self.st.gentle = !still && (clicked || taskbar_gap_changed || dirty & topic::NEWS != 0 && dirty & topic::EDIT == 0);
        let mut failed = false;
        for s in &mut self.screens {
            failed |= s.refresh(&self.st, self.motion, &self.shown, dirty).is_err();
        }
        // The graphics device can be taken away at any time: a driver update, a crash, sleep.
        if failed && self.gfx.recover() {
            self.st.gentle = false;
            self.restyle();
            for s in &mut self.screens {
                s.reset_pictures(self.motion);
                let _ = s.refresh(&self.st, self.motion, &self.shown, topic::ALL);
            }
        }
        self.st.pin_melt = None;
        let wanted: Vec<String> = self.st.wanted.borrow_mut().drain().collect();
        self.take_off();
        if std::mem::take(&mut self.reveal) {
            if let Some((n, slot)) = self.front() {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
                    let what = s.what.clone();
                    s.page.reveal(cx, &what)
                });
            }
        }
        if !wanted.is_empty() {
            self.thin_out();
        }
        for k in wanted {
            // Remember that it is on its way, or it would be asked for with every repaint.
            if self.st.icons.borrow_mut().insert(k.clone(), None).is_none() {
                self.to.loader.load(k);
            }
        }
        self.check_focus();
        self.listen_for_clicks();
        self.demand();
        crate::uia::publish(self);
    }

    fn discord_visible(&self) -> bool {
        self.visible && !self.ending && self.screens.iter().any(|s| s.discord_visible())
    }

    /// The call is over: a preview that had nothing but its buttons goes.
    fn drop_call_preview(&mut self) {
        let Some((id, monitor)) = self.shown.panel.as_ref().and_then(|p| if let What::Windows(id) = &p.what { Some((id.clone(), p.monitor)) } else { None }) else { return };
        if self.st.windows_on(&id, monitor).is_empty() && !self.st.discord_over(&id) {
            self.close(true);
        }
    }

    fn schedule_discord(&mut self) {
        self.cancel(Tick::Discord);
        if let Some(t) = self.st.discord.deadline(self.discord_visible(), Instant::now()) {
            self.at(Tick::Discord, t);
        }
    }

    fn sync_discord(&mut self) {
        let poll_allowed = !self.run.trial
            && !self.run.hands_off
            && !self.ending
            && !self.quit
            && self.st.cfg.general.replace_taskbar
            && tray::running()
            && (self.st.cfg.bar.shows(Island::Discord) || self.st.cfg.bar.discord == smooth_core::config::DiscordPlace::Preview);
        self.st.discord.sync_dev(&self.link, poll_allowed, self.visible, self.game, &self.st.tray, &self.st.wins);
        self.schedule_discord();
    }

    fn watch_downloads(&self) -> bool {
        self.visible && !self.run.hands_off && !self.ending
            && self.st.cfg.bar.show_downloads && self.st.cfg.bar.shows(Island::Status)
            && self.screens.iter().any(|s| s.side == Side::Here)
    }

    fn schedule_downloads(&mut self) {
        if !self.watch_downloads() {
            self.cancel(Tick::Downloads);
        } else if !self.reading_downloads && !self.waiting(Tick::Downloads) {
            // Beside a game or a video on the other screen it only has to stay about right.
            let quiet = self.game || !self.covered.is_empty();
            self.after(Tick::Downloads, if quiet { 10_000 } else if self.st.transfers.is_empty() { 5000 } else { 1500 });
        }
    }

    fn watch_devices(&self) -> bool {
        self.visible && !self.run.hands_off && !self.ending && self.st.cfg.bar.device_battery
    }

    fn schedule_devices(&mut self) {
        if !self.watch_devices() {
            self.cancel(Tick::Devices);
        } else if !self.reading_devices && !self.waiting(Tick::Devices) {
            match self.devices_at {
                None => self.after(Tick::Devices, 3000),
                Some(last) => self.at(Tick::Devices, last + DEVICE_POLL),
            }
        }
    }

    fn wants_gpu(&self) -> bool {
        let bar = self.visible && !self.game && self.screens.iter().any(|s| s.side == Side::Here);
        let widget = matches!(self.shown.panel.as_ref().map(|p| &p.what), Some(What::Widget(Island::Gpu)));
        widget || bar && self.st.cfg.bar.shows(Island::Gpu)
    }

    /// Start and stop whatever costs something, depending on what is on show.
    fn demand(&mut self) {
        self.sync_discord();
        self.schedule_downloads();
        self.schedule_devices();
        self.schedule_game_edge();
        let bar = self.visible && !self.game && self.screens.iter().any(|s| s.side == Side::Here);
        let widget = match self.shown.panel.as_ref().map(|p| &p.what) {
            Some(What::Widget(i)) => Some(*i),
            _ => None,
        };
        let gpu_want = widget == Some(Island::Gpu) || bar && self.st.cfg.bar.shows(Island::Gpu);
        let measured = |i: &Island| matches!(i, Island::Memory | Island::Cpu | Island::Gpu | Island::Disk | Island::Network);
        let stats = widget.is_some_and(|i| measured(&i)) || bar && self.st.cfg.bar.shown().iter().any(measured);
        if stats && !self.waiting(Tick::Stats) {
            // Real numbers as soon as possible: the processor's and card's load need two looks.
            let warming = self.st.cpu.len() < 2 || gpu_want && self.st.gpu_load.len() < 2 && (!self.st.gpu_probed || self.st.gpu.is_some());
            self.after(
                Tick::Stats,
                if warming {
                    250
                } else if widget.is_some() {
                    1000
                } else {
                    2000
                },
            );
        } else if !stats {
            self.cancel(Tick::Stats);
        }
        // The second hand: a running timer, stopwatch, ringing alarm, or a song that is being looked at.
        let home = self.shown.panel.as_ref().is_some_and(|p| p.what == What::Home);
        let playing = self.st.track.as_ref().is_some_and(|t| t.playing);
        let running = self.st.timer.as_ref().filter(|t| t.paused.is_none()).map(|t| t.left());
        if let Some(left) = running {
            let ms = left.subsec_millis() as u64 + 2;
            self.after(Tick::Second, if ms > 990 || left.is_zero() { 1 } else { ms });
        } else if self.st.stopwatch.running() {
            let rem = 1000 - (self.st.stopwatch.elapsed().subsec_millis() as u64);
            self.after(Tick::Second, rem.clamp(20, 1000));
        } else if self.st.ringing.is_some() || (home && playing) {
            self.after(Tick::Second, 1000);
        }
        // When does what the pill shows run out?
        let now = Instant::now();
        let hold = self.toast_held();
        if let Some(t) = &mut self.st.toast {
            t.timer.hold(hold, now);
        }
        self.schedule_pill_tick(now);
        if self.event_pending && !self.event_blocked() {
            self.after(Tick::EventReminder, 0);
        }
        let dance = self.visible && !self.game && playing && !self.motion.reduced && self.screens.iter().any(|s| s.has_wave());
        if dance != self.listening {
            self.listening = dance;
            if dance {
                audio::listen(self.link.post(Msg::Levels));
            } else {
                audio::stop_listening();
                for s in &self.screens {
                    s.levels(&[0.0; 5], Duration::from_millis(250));
                }
            }
        }
        self.sync_records();
        self.sync_marks();
        self.sync_toast_ring();
    }

    fn schedule_pill_tick(&mut self, now: Instant) {
        let sent = self.st.replying.as_ref().and_then(|r| match r.stage {
            ReplyStage::Sent(t) => Some(t),
            _ => None,
        });
        let ends = [
            self.st.volume_until,
            self.st.app_volume.as_ref().map(|v| v.until),
            self.st.toast.as_ref().and_then(|t| t.timer.until),
            self.st.sent_until,
            sent,
            self.st.code.as_ref().map(|c| c.until),
            self.st.shot.map(|s| s.until),
        ];
        self.cancel(Tick::Pill);
        if let Some(t) = ends.into_iter().flatten().filter(|t| *t > now).min() {
            self.at(Tick::Pill, t);
        }
    }

    /// Pause or resume the toast countdown and its compositor ring when the pointer enters or leaves it.
    pub fn sync_toast_hold(&mut self) {
        let hold = self.toast_held();
        let now = Instant::now();
        let changed = self.st.toast.as_mut().is_some_and(|t| t.timer.hold(hold, now));
        if changed {
            self.schedule_pill_tick(now);
            self.sync_toast_ring();
        }
    }

    fn toast_held(&self) -> bool {
        if self.st.toast.is_none() || self.st.ringing.is_some() {
            return false;
        }
        if self.st.toast.as_ref().is_some_and(|t| matches!(t.to, To::Memo(_) | To::Event(..)))
            && self.shown.panel.as_ref().is_some_and(|p| p.hosts == Some(Island::Pill)) {
            return true;
        }
        // What comes in the meantime is shown when the answer is done.
        if self.st.answering() {
            return true;
        }
        let over_pill = matches!(self.hover, Some((_, Slot::Bar(Island::Pill), _)))
            || matches!(self.grab, crate::input::Grab::Press { slot: Slot::Bar(Island::Pill), .. });
        if !over_pill {
            return false;
        }
        self.shown.panel.as_ref().is_none_or(|p| p.hosts != Some(Island::Pill) && p.grows != Some(Island::Pill))
    }

    fn sync_toast_ring(&self) {
        let Some(t) = &self.st.toast else { return };
        let now = Instant::now();
        let want = if self.motion.reduced || !self.visible || self.ending {
            smooth_compose::parts::RingWant::Hold {
                id: t.seq,
                fraction: if self.motion.reduced { 1.0 } else { t.timer.fraction(now) },
            }
        } else if let Some(deadline) = t.timer.until {
            smooth_compose::parts::RingWant::Run {
                id: t.seq,
                fraction: t.timer.fraction(now),
                left: t.timer.left(now),
                deadline,
            }
        } else {
            smooth_compose::parts::RingWant::Hold { id: t.seq, fraction: t.timer.fraction(now) }
        };
        for s in &self.screens {
            s.sync_toast_ring(want);
        }
    }

    /// Start, ease to a stop, or immediately freeze the spinning record cover on every screen.
    fn sync_records(&self) {
        let enabled = self.st.cfg.bar.music_record;
        let record_view = self.st.cfg.bar.music != smooth_core::config::Music::Dots;
        let has_art = self.st.has_record_art();
        let playing = self.st.track.as_ref().is_some_and(|t| t.playing);
        let visible = self.visible && !self.ending;
        let game = self.game;
        let animations = self.motion.record().is_some();
        for s in &self.screens {
            let _scr = self.st.on_screen(s.m.id);
            let _laid = self.st.on_panel(s.hosted() == Some(Island::Pill));
            let want = smooth_compose::parts::record_spin_want(smooth_compose::parts::SpinContext {
                enabled,
                record_view,
                media_pill: self.st.pill() == Pill::Media,
                has_art,
                playing,
                visible,
                game,
                covered: self.covered.contains(&s.m.id),
                pill_shown: s.side.shows(Island::Pill),
                animations,
            });
            s.spin_record(want, self.motion);
        }
    }

    /// Pause or resume indeterminate `Busy` icon progress bars on every screen.
    fn sync_marks(&self) {
        let base = !self.motion.reduced && self.visible && !self.ending && !self.game;
        for s in &self.screens {
            let animated = base && !self.covered.contains(&s.m.id) && s.side.shows(Island::Apps);
            s.sync_marks(animated, self.motion);
        }
    }

    /// Keep a visible tooltip over an app icon up to date as its progress percentage changes.
    fn sync_mark_tip(&mut self) {
        let Some((win, slot, Some(place))) = self.hover else { return };
        if !matches!(slot, Slot::Bar(Island::Apps) | Slot::Pop) {
            return;
        }
        let Some(n) = self.screens.iter().position(|s| s.input == win) else { return };
        if slot == Slot::Pop && !self.screens[n].surface(slot).is_some_and(|s| s.what == What::Widget(Island::Apps)) {
            return;
        }
        let mon = self.screens[n].m.id;
        let id = match self.screens[n].spot(slot, place).map(|(s, _)| &s.act) {
            Some(Act::App(id)) => id.clone(),
            _ => return,
        };
        let Some(tip) = &mut self.shown.tip else { return };
        if tip.monitor != mon {
            return;
        }
        let name = self.st.app_name(&id);
        let progress = self.st.tasks_on(mon).iter().find(|t| t.id == id).and_then(|t| self.st.app_mark(t)).and_then(|m| m.progress);
        let next = crate::views::bar::app_tip(&name, progress);
        if slot == Slot::Pop && next == name {
            self.shown.tip = None;
        } else if tip.what != What::Tip(next.clone()) {
            tip.what = What::Tip(next);
        }
    }

    /// What time it is, here and where the second clock is.
    fn look_at_clocks(&mut self) {
        let utc = util::now();
        self.st.now = util::to_local(utc);
        if self.local_offset != self.st.now - utc {
            self.local_offset = self.st.now - utc;
            self.later(Tick::EventReminder, 0);
            self.later(Tick::Calendars, 0);
        }
        let g = &self.st.cfg.general;
        let there = g.elsewhere.as_ref().filter(|_| g.clocks == smooth_core::config::Clocks::Two);
        self.st.ahead = there.and_then(|t| util::zone_ahead(&t.zone, utc)).map(|s| utc + s - self.st.now);
    }
    fn tick(&mut self, t: Tick) {
        match t {
            Tick::Minute => {
                self.look_at_clocks();
                // The Discord second hand sleeps while the island is hidden.
                if self.st.discord.maintain(Instant::now()) {
                    self.dirty |= topic::DISCORD;
                    self.drop_call_preview();
                }
                self.dirty |= topic::CLOCK | topic::AGENDA;
                self.power();
                self.screen_time();
                if self.st.cfg.general.remember_windows && !self.ending && !self.run.hands_off {
                    self.snapshot_session();
                }
                self.check_alarms();
                if self.st.notebook.expire(self.st.now) {
                    self.st.note_rows();
                    self.unsaved.notebook = true;
                    self.after(Tick::Save, 500);
                    self.dirty |= topic::VIEW;
                }
                self.after(Tick::Minute, (60 - self.st.now.rem_euclid(60)) as u64 * 1000 + 20);
            }
            Tick::Discord => {
                if self.st.discord.expire(Instant::now()) {
                    self.dirty |= topic::DISCORD;
                    self.drop_call_preview();
                } else if self.discord_visible() {
                    self.dirty |= topic::DISCORD_TIME;
                }
            }
            Tick::Second => {
                if self.st.timer.as_ref().is_some_and(|t| t.paused.is_none() && t.left().is_zero()) {
                    self.timer_done();
                }
                self.check_alarms();
                if let Some(r) = &self.st.ringing {
                    let secs = r.since.elapsed().as_secs();
                    if !self.run.hands_off && secs > 0 && secs <= 300 && secs.is_multiple_of(3) {
                        unsafe {
                            let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONEXCLAMATION);
                        }
                    }
                }
                self.dirty |= topic::TIMER | topic::PILL | if self.shown.panel.as_ref().is_some_and(|p| p.what == What::Home) { topic::MEDIA } else { 0 };
            }
            Tick::Downloads => {
                if self.watch_downloads() && !self.reading_downloads {
                    self.reading_downloads = self.to.downloads.send(()).is_ok();
                }
            }
            Tick::Devices => {
                if self.watch_devices() && !self.reading_devices {
                    if let Some(last) = self.devices_at {
                        if last.elapsed() < DEVICE_POLL {
                            self.at(Tick::Devices, last + DEVICE_POLL);
                            return;
                        }
                    }
                    self.devices_at = Some(Instant::now());
                    self.reading_devices = self.to.devices.send(()).is_ok();
                }
            }
            Tick::Stats => {
                use smooth_platform::stats::Top;
                let top = match self.shown.panel.as_ref().map(|p| &p.what) {
                    Some(What::Widget(Island::Memory)) if self.st.cfg.bar.memory == smooth_core::config::MemoryShows::All => Some(Top::All),
                    Some(What::Widget(Island::Memory)) => Some(Top::Ram),
                    Some(What::Widget(Island::Cpu)) => Some(Top::Cpu),
                    _ => None,
                };
                let _ = self.to.stats.send(jobs::StatsAsk { top, gpu: self.wants_gpu() });
                self.language();
            }
            Tick::Language => {
                if !self.language() && self.asking > 0 {
                    self.asking -= 1;
                    self.after(Tick::Language, 100);
                }
            }
            Tick::Place => {
                let now = Instant::now();
                self.pending_places.retain(|p| now < p.deadline());
                if self.pending_places.iter().any(|p| p.poll <= now) {
                    self.windows();
                } else {
                    self.schedule_place();
                }
            }
            Tick::PlaceReport => self.report_places(),
            Tick::Session => {
                if self.st.cfg.general.remember_windows && !self.ending && !self.run.hands_off {
                    self.snapshot_session();
                }
            }
            Tick::Pill => {
                let now = Instant::now();
                if self.st.app_volume.as_ref().is_some_and(|v| v.until <= now) {
                    self.st.app_volume = None;
                    self.shown.app_volume = None;
                    self.app_volume_at = None;
                    self.dirty |= topic::VIEW;
                }
                if self.st.toast.as_ref().is_some_and(|t| t.timer.expired(now)) {
                    self.st.toast = None;
                    self.remind_note(self.st.now);
                }
                if self.st.replying.as_ref().is_some_and(|r| matches!(r.stage, ReplyStage::Sent(t) if t <= now)) {
                    self.st.replying = None;
                    self.st.gentle = true;
                }
                if self.st.sent_until.is_some_and(|t| t <= now) {
                    self.st.sent_until = None;
                    self.st.gentle = true;
                }
                if self.st.code.as_ref().is_some_and(|c| c.until <= now) {
                    self.st.code = None;
                    if self.soft && self.panel() == Some(&What::Code) {
                        self.close(false);
                    }
                }
                self.shot_expires();
                self.dirty |= topic::PILL | topic::NOTES;
            }
            Tick::Paste => self.go_on_pasting(),
            Tick::OcrCopy => {
                if self.st.text_copy.as_ref().is_some_and(|c| c.expired(Instant::now())) {
                    self.st.text_copy = None;
                    self.st.gentle = true;
                    self.dirty |= topic::LISTS;
                }
            }
            Tick::Land => self.land(),
            Tick::Level => self.level(),
            Tick::Windows => {
                self.windows();
                self.look_around();
            }
            Tick::Passing => {
                if let Some(p) = self.passing.take() {
                    let ours = self.screens.iter().any(|s| s.input == p.holder);
                    if ours && wins::foreground() == p.holder && self.shown.panel.is_none() && wins::exists(p.before) {
                        wins::activate(p.before);
                    }
                }
            }
            Tick::Haul => self.haul(),
            Tick::NoteSave => self.save_notes(),
            Tick::NoteUndo => {
                self.st.pad.undo = None;
                self.st.gentle = true;
                self.dirty |= topic::VIEW;
            }
            Tick::NoteScroll => self.note_scroll(),
            Tick::Look => {
                self.look_around();
                self.after(Tick::Look, 2000);
            }
            Tick::GameEdge => self.poll_game_edge(),
            Tick::Cover => {
                if !self.run.trial && self.st.cfg.general.replace_taskbar {
                    if taskbar::explorer_bars().is_empty() {
                        self.after(Tick::Cover, 1500);
                    } else if !taskbar::hidden() {
                        taskbar::hide();
                        self.reserve();
                    } else {
                        taskbar::cover();
                    }
                    // The initial hide can precede installation of the window event hook.
                    self.refresh_strip_rooms();
                }
            }
            Tick::Tip => self.show_tip(),
            Tick::FileHover => self.raise_under_file(),
            Tick::Peek => {
                if matches!(self.peek_hover, PeekHover::Rest(..) | PeekHover::Show(_)) {
                    self.track_peek();
                }
            }
            Tick::PinBack => self.pin_back(),
            Tick::PinFolder => self.pin_folder(),
            Tick::Unhover => {
                if self.soft {
                    self.close(false);
                }
            }
            Tick::Reveal => {
                if self.taking.is_some() && !self.still_taking() { return; }
                if let Some(s) = self.screens.iter().find(|s| s.side != Side::Here && !self.covered.contains(&s.m.id) && self.at_edge(s)) {
                    if self.taking.is_some() && !self.run.hands_off {
                        let (x, y) = self.pointer();
                        if win::window_at(x, y).is_some_and(|h| h != s.input && win::is_topmost(h)) { return; }
                    }
                    self.revealed = Some(s.m.id);
                    self.look_around();
                    if self.taking.is_some() {
                        self.hover_taking();
                    }
                }
            }
            Tick::Hop => self.hop(),
            Tick::Switcher => self.open_switcher(),
            Tick::Apps => {
                self.apps_at = None;
                self.refresh_apps();
                if let Some(ms) = self.apps_again.pop() {
                    self.after(Tick::Apps, ms);
                }
            }
            Tick::Files => {
                let q = self.st.draft(Field::Search).trim().to_string();
                if self.st.cfg.search.files && q.chars().count() >= 2 {
                    jobs::files(&self.link, q);
                }
            }
            Tick::Places => {
                let q = self.st.draft(Field::Elsewhere).trim().to_string();
                if q.chars().count() >= 2 {
                    jobs::places(&self.link, &q);
                } else if self.st.places.take().is_some() {
                    self.dirty |= topic::VIEW;
                }
            }
            Tick::Towns => {
                let q = self.st.draft(Field::Town).trim().to_string();
                if q.chars().count() >= 2 {
                    jobs::towns(&self.link, &q);
                }
            }
            Tick::Rescan => {
                if matches!(self.panel(), Some(What::Quick(Quick::Wifi | Quick::Bluetooth))) {
                    let _ = self.to.net.send(net::Cmd::Scan);
                    self.after(Tick::Rescan, 10_000);
                }
            }
            Tick::Weather => {
                if let Some(t) = &self.st.cfg.weather.town {
                    jobs::weather(&self.link, t);
                    self.after(Tick::Weather, 30 * 60_000);
                }
            }
            Tick::EventReminder => self.event_reminder(),
            Tick::Calendars => {
                let urls = self.st.cfg.feeds.calendars.clone();
                if !urls.is_empty() {
                    self.calendar_generation += 1;
                    jobs::calendars(&self.link, urls, self.calendar_generation);
                    self.after(Tick::Calendars, 30 * 60_000);
                }
            }
            Tick::Github => {
                if !self.st.cfg.feeds.github.is_empty() {
                    jobs::github(&self.link, &self.st.cfg.feeds.github);
                    self.after(Tick::Github, 60 * 60_000);
                }
            }
            Tick::Limits => {
                jobs::limits(&self.link, &self.st.cfg.ai);
                self.after(Tick::Limits, if self.st.cfg.bar.shows(Island::Ai) { 60_000 } else { 600_000 });
            }
            Tick::Agents if self.st.cfg.alerts.agents != Agents::Off => {
                let now = smooth_platform::agents::root().and_then(|r| smooth_platform::agents::stamp(&r));
                if now != self.agents_at {
                    self.agents_at = now;
                    jobs::agents(&self.link);
                }
                self.after(Tick::Agents, 2000);
            }
            Tick::Agents => {
                (self.agents_at, self.st.agents) = (None, None);
                self.dirty |= topic::APPS | topic::PILL;
            }
            Tick::Update => {
                if smooth_core::release::OURS && self.st.cfg.general.updates && !self.st.update.busy() {
                    crate::update::look(&self.link);
                    self.after(Tick::Update, LOOK);
                }
            }
            Tick::Clean if self.st.update.busy() => {}
            Tick::Clean => crate::update::clean(),
            Tick::Save => self.save(),
            Tick::Restyle => self.restyle(),
            Tick::Colour => self.apply_drag_colour(),
            Tick::Room => {
                self.sharpen();
                self.reserve();
                self.look_around();
            }
            Tick::TaskbarGap => self.read_taskbar_gap(),
            Tick::Display => {
                self.rebuild();
                self.watch_pointer();
            }
            Tick::Trim => {
                if self.shown.panel.is_none() && self.shown.desk.is_none() {
                    self.thin_out();
                    self.gfx.trim();
                    util::give_back();
                }
            }
            Tick::TrayClick => self.tray_click = None,
            Tick::TrayMenu => self.tray_foreground(true),
        }
    }

    // What the system says.

    fn event(&mut self, e: Ev) {
        // Window input is normally drained before worker messages. A new click can
        // already be queued behind a completed drop, while Taken is still waiting.
        if self.taking.is_some() && matches!(e, Ev::Press(..)) && !crate::take::OURS.load(Relaxed) {
            while self.taking.is_some() {
                let Ok(m) = self.rx.try_recv() else { break };
                self.message(m);
            }
        }
        match e {
            Ev::BackSettings(h) => {
                if self.shown.desk.as_ref().and_then(|p| self.screen(p.monitor)).is_some_and(|s| s.settings_hwnd == h) {
                    self.back_to_cards();
                }
            }
            Ev::CloseSettings(h) => {
                if self.shown.desk.as_ref().and_then(|p| self.screen(p.monitor)).is_some_and(|s| s.settings_hwnd == h) {
                    self.leave_desk();
                }
            }
            Ev::Active(h, on) => {
                if !self.ours(h) {
                    return;
                }
                // From one screen of ours to another nothing has been left.
                if !on && self.ours(wins::foreground()) {
                    return;
                }
                self.active = on;
                if self.tray_menu.is_some() {
                    self.watch_pointer();
                    self.tray_foreground(false);
                    return;
                }
                // Clicking anywhere else closes what is open.
                if !on && self.closes_outside() {
                    self.close(false);
                } else if !on {
                    self.close_menu();
                    self.leave_island_reply();
                }
                // The settings stay, but what was typed there is done.
                if self.shown.desk.is_some() {
                    if !on && self.shown.panel.is_none() {
                        self.set_field(None);
                        self.set_recording(None);
                    }
                    self.desk_left = !on;
                    self.aside();
                }
                self.watch_pointer();
            }
            Ev::Shell(code, h) => self.shell(code, h),
            Ev::Clipboard => {
                if self.st.cfg.feeds.clipboard {
                    let _ = self.to.clips.send(());
                }
            }
            Ev::Settings(what) => {
                // SPI_SETDESKWALLPAPER
                if what == 0x14 {
                    self.wallpaper();
                }
                let look = util::system_look();
                if look != self.st.look {
                    self.st.look = look;
                    self.st.gentle = true;
                    self.look();
                    self.restyle();
                    self.wallpaper();
                }
                self.after(Tick::Display, 400);
            }
            Ev::Display => {
                self.mouse_watch.stop();
                self.after(Tick::Display, 400);
            }
            Ev::ClockChanged => {
                self.after(Tick::Minute, 0);
                self.later(Tick::EventReminder, 0);
                self.later(Tick::Calendars, 0);
            }
            Ev::Resumed => {
                self.later(Tick::EventReminder, 0);
                self.power_changed();
                self.after(Tick::Display, 800);
                self.after(Tick::Minute, 0);
                for t in [Tick::Weather, Tick::Calendars, Tick::Github] {
                    self.later(t, 8000);
                }
                let _ = self.to.net.send(net::Cmd::Refresh);
            }
            Ev::Visible(on) => {
                if !on {
                    self.mouse_watch.stop();
                    self.stop_peek();
                }
                self.screen_time();
                self.visible = on;
                if on && !win::session_locked() {
                    self.mouse_watch.resume();
                    self.watch_pointer();
                }
                self.sync_discord();
                if on && self.st.discord.active() { self.dirty |= topic::DISCORD_TIME; }
                self.sync_records();
                self.sync_marks();
                self.sync_toast_ring();
                self.schedule_devices();
                self.schedule_game_edge();
                self.dirty |= topic::CLOCK;
            }
            Ev::Power => self.power_changed(),
            Ev::StripChanged(h) => {
                for s in &mut self.screens {
                    s.requery_strip(h);
                }
                if self.watch_taskbar_gap() {
                    if !self.waiting(Tick::TaskbarGap) {
                        self.read_taskbar_gap();
                    }
                    self.later(Tick::TaskbarGap, 500);
                }
            }
            Ev::StripPlaced(h) => {
                if self.screens.iter_mut().any(|s| s.strip_placed(h)) {
                    self.dirty |= topic::VIEW;
                }
            }
            Ev::Explorer => {
                // A new taskbar knows nothing about the old one, nor about our strips.
                if !self.run.trial && self.st.cfg.general.replace_taskbar {
                    taskbar::cover_again();
                }
                for s in &mut self.screens {
                    s.forget_strip();
                }
                self.reserve();
                self.after(Tick::Cover, 1500);
            }
            Ev::Ending => {
                self.finish_colour_drag();
                self.mouse_watch.stop();
                self.leave_note();
                self.stop_peek();
                self.ending = true;
                self.cancel(Tick::Session);
                self.sync_discord();
                self.schedule_devices();
                self.schedule_game_edge();
                self.screen_time();
                self.save();
            }
            Ev::Staying => {
                self.ending = false;
                self.sync_discord();
                self.schedule_devices();
                self.schedule_game_edge();
            }
            Ev::Call(Call::Quit) => self.quit(),
            Ev::Call(Call::Show) => self.open(What::Settings(Page::General), None, None),
            Ev::Keep(item) => {
                self.keep(item);
                self.later(Tick::Unhover, 1200);
            }
            Ev::Drop(action, files) => {
                if matches!(self.grab, crate::input::Grab::None) && self.taking.is_none() {
                    crate::drops::start(&self.link, action, files);
                }
            }
            Ev::Drag(h, at) => self.dragged(h, at),
            Ev::Ask(h, n, a) => self.asked(h, n, a),
            e => self.input(e),
        }
    }

    fn shell(&mut self, code: u32, h: isize) {
        const ACTIVATED: [u32; 2] = [4, 0x8004];
        const FLASH: u32 = 0x8006;
        if code == FLASH && self.pass_to(h) {
            return;
        }
        if code == FLASH {
            if h != self.st.active && self.st.attention.insert(h) {
                self.dirty |= topic::APPS;
                if let Some(id) = self.st.owner.get(&h).cloned() {
                    self.poke(&id, Poke::Hop(LEAP));
                }
            }
            return;
        }
        // HSHELL_LANGUAGE
        if code == 8 {
            return self.ask_language(20);
        }
        if ACTIVATED.contains(&code) {
            self.ask_language(60);
            self.activated();
            self.raise_overlays(wins::foreground());
        }
        self.after(Tick::Windows, 40);
    }
    pub(crate) fn raise_overlays(&self, front: isize) {
        let full = if self.taking.is_some() && !self.run.hands_off { wins::fullscreen(front) } else { None };
        for s in &self.screens {
            // While dragging, lift only the screens carrying the picture, and never over a game.
            if let Some(t) = &self.taking {
                if !s.touches(t.size, t.at) || self.covered.contains(&s.m.id) || full == Some(s.m.id) { continue; }
            }
            // A tray app's own popup must be free to appear over Quick settings.
            if !self.tray_menu.as_ref().is_some_and(|menu| menu.input == s.input) {
                s.raise();
            }
        }
    }
    /// Something is about to be started: its window is to have the keyboard.
    pub fn expect(&mut self) {
        let known = self.st.wins.iter().filter(|w| !w.minimized).map(|w| w.hwnd).collect();
        let holder = wins::foreground();
        self.passing = Some(Passing { holder, before: self.before, known });
        // Started from the bar, the keyboard is with another program, where somebody may go on typing.
        let ours = self.screens.iter().any(|s| s.input == holder);
        self.later(Tick::Passing, if ours { 15_000 } else { 5000 });
        wins::let_forward();
    }
    /// This is the window that was started, or one that wants to come forward and may not.
    fn pass_to(&mut self, h: isize) -> bool {
        let Some(p) = self.passing.take() else { return false };
        self.cancel(Tick::Passing);
        // Somebody else has the keyboard by now, most likely the right one.
        let still = wins::foreground() == p.holder && h != p.holder;
        if still {
            wins::activate(h);
        }
        still
    }
    /// Let the icon of an app feel something, wherever it can be seen.
    pub fn poke(&mut self, id: &str, p: Poke) {
        for s in self.screens.iter_mut().filter(|s| s.side == Side::Here) {
            let _ = s.with(&self.st, self.motion, Slot::Bar(Island::Apps), |cx, s| s.page.poke(cx, id, p));
        }
    }
    /// The icon hops until the app has a new window, or it takes too long.
    pub fn starts(&mut self, id: &str) {
        let had = self.open_windows(id);
        self.starting.retain(|s| s.0 != id);
        // An app that is open already may only come to the front.
        self.starting.push((id.into(), had, if had > 0 { 2 } else { 8 }));
        self.later(Tick::Hop, 0);
    }
    fn open_windows(&self, id: &str) -> usize {
        self.st.tasks.iter().find(|t| t.id == id).map_or(0, |t| t.windows.len())
    }
    fn hop(&mut self) {
        let mut list = std::mem::take(&mut self.starting);
        list.retain_mut(|(id, had, left)| {
            let on = *left > 0 && self.open_windows(id) <= *had;
            if on {
                *left -= 1;
                self.poke(id, Poke::Hop(LEAP));
            }
            on
        });
        self.starting = list;
        let time = self.motion.hop();
        if !self.starting.is_empty() && !time.is_zero() {
            self.after(Tick::Hop, time.as_millis() as u64 + 40);
        }
    }
    /// Which language is typed in now? True if it is not the one from before.
    fn language(&mut self) -> bool {
        use smooth_platform::lang;
        let all = lang::layouts();
        let mut new = self.st.languages.iter().map(|l| l.layout).ne(all.iter().copied());
        if new {
            self.st.languages = all.into_iter().map(lang::Language::new).collect();
        }
        if let Some(on) = lang::now() {
            let find = |same: &dyn Fn(isize) -> bool| self.st.languages.iter().position(|l| same(l.layout));
            // Some programs have a layout of their own for a language.
            let at = find(&|l| l == on).or_else(|| find(&|l| l & 0xffff == on & 0xffff)).unwrap_or(0);
            new |= std::mem::replace(&mut self.st.language, at) != at;
        }
        if new {
            self.dirty |= topic::TYPING;
        }
        new
    }
    /// It changes when the keys are let go, or a little later.
    pub fn ask_language(&mut self, ms: u64) {
        self.asking = 5;
        self.later(Tick::Language, ms);
    }
    pub fn next_language(&mut self) {
        let n = self.st.languages.len();
        if n < 2 {
            return;
        }
        let next = (self.st.language + 1) % n;
        if smooth_platform::lang::switch(self.st.languages[next].layout) {
            // Show it at once, and see later whether the program agreed.
            self.st.language = next;
            self.dirty |= topic::TYPING;
        }
        self.asking = 0;
        self.later(Tick::Language, 300);
    }
    /// Minimise open windows, or bring back those minimised by the previous click.
    pub fn show_desktop(&mut self) {
        self.close(false);
        self.windows();
        let list: Vec<(isize, bool)> = self.st.wins.iter().filter(|w| !self.ours(w.hwnd)).map(|w| (w.hwnd, w.minimized)).collect();
        match smooth_core::tasks::toggle_desktop(&mut self.st.desktop, &list) {
            smooth_core::tasks::DesktopAction::Minimize(ws) => {
                self.desktop_at = Some(Instant::now());
                for h in ws {
                    wins::minimize(h);
                }
            }
            smooth_core::tasks::DesktopAction::Restore(ws) => {
                self.desktop_at = None;
                if let Some((front, rest)) = ws.split_last() {
                    for &h in rest {
                        wins::restore(h);
                    }
                    wins::activate(*front);
                }
            }
            smooth_core::tasks::DesktopAction::Nothing => {
                self.desktop_at = None;
            }
        }
        self.dirty |= topic::APPS;
        self.after(Tick::Windows, 200);
    }
    /// Whether a click anywhere else closes the open panel.
    pub fn closes_outside(&self) -> bool {
        !self.soft && self.shown.panel.is_some() && !matches!(self.panel(), Some(What::Switcher | What::Welcome(_)))
    }
    /// Listen for clicks elsewhere only as long as there is something to close.
    fn listen_for_clicks(&mut self) {
        self.watch_pointer();
        let on = !self.run.hands_off && self.visible && (self.closes_outside() || self.shown.menu.is_some());
        self.clicks.listen(on, &self.link);
    }

    fn watch_pointer(&mut self) {
        if self.run.hands_off || !self.visible || self.ending || self.quit || win::session_locked() || self.waiting(Tick::Display)
            || !crate::pointer::needed(&self.shown, self.desk_left) {
            return self.mouse_watch.stop();
        }
        let front = wins::foreground();
        self.remember_game(front);
        let on = front != 0 && self.mouse_source != 0 && wins::exists(self.mouse_source);
        self.mouse_watch.listen(on, &self.st.monitors);
    }
    /// A click somewhere: usually the loss of the keyboard has closed everything already, but not when it was never here.
    fn clicked_somewhere(&mut self, c: crate::clicks::Click) {
        use crate::clicks::Away;
        // The menu of a tray program is part of what is open.
        if self.tray_menu.is_some() || self.choosing {
            return;
        }
        let Some(monitor) = self.shown.menu.as_ref().or(self.shown.panel.as_ref()).map(|p| p.monitor) else { return };
        let back = match crate::clicks::away(c, monitor) {
            Away::No => return,
            Away::Yes => false,
            Away::AndBack => true,
        };
        if self.closes_outside() {
            self.close(back);
        } else {
            self.close_menu();
        }
    }
    fn listed_foreground(&self, foreground: isize, root: isize) -> Option<isize> {
        [foreground, root].into_iter().find(|&h| h != 0 && self.st.wins.iter().any(|w| w.hwnd == h))
    }

    pub(crate) fn switch_active(&self) -> isize {
        let foreground = wins::foreground();
        let root = wins::root_owner(foreground);
        if self.screens.iter().any(|s| s.owns_overlay(foreground) || s.owns_overlay(root)) {
            self.st.active
        } else {
            self.listed_foreground(foreground, root).unwrap_or(0)
        }
    }

    /// Another window came to the front.
    fn activated(&mut self) {
        let foreground = wins::foreground();
        let h = wins::root_owner(foreground);
        if foreground != 0 && !self.ours(foreground) && (h == 0 || !self.ours(h)) {
            if let Some(window) = self.listed_foreground(foreground, h) {
                remember_activation(&mut self.activation_history, window);
            }
        }
        if self.screens.iter().any(|s| s.owns_overlay(h)) || h == 0 {
            return;
        }
        if !self.st.desktop.is_empty() && self.st.wins.iter().any(|w| w.hwnd == h && !w.minimized) {
            let settling = self.desktop_at.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) && self.st.desktop.contains(&h);
            if !settling {
                self.st.desktop.clear();
                self.desktop_at = None;
                self.dirty |= topic::APPS;
            }
        }
        if self.st.active != h {
            self.screen_time();
            self.st.active = h;
            self.file_hover.activated(h);
            self.st.attention.remove(&h);
            self.dirty |= topic::APPS;
        }
        self.used.0 = self.st.owner.get(&h).cloned().unwrap_or_default();
    }

    pub fn message(&mut self, m: Msg) {
        let st = &mut self.st;
        match m {
            Msg::TaskbarGap(gap) => {
                if self.watch_taskbar_gap() {
                    self.set_taskbar_gap(gap);
                }
            }
            Msg::Click(c) => self.clicked_somewhere(c),
            Msg::Key(k) => {
                if matches!(k, keys::Key::Switch(_)) { self.switch_generation = 0; }
                self.key(k);
            }
            Msg::Helper(cancel, event) => self.helper_event(cancel, event),
            Msg::RemoteKey((k, generation)) => {
                if matches!(k, keys::Key::Switch(_)) { self.switch_generation = generation; }
                self.key(k);
            }
            Msg::Players(players) => {
                st.players = players;
                self.dirty |= topic::PLAYERS;
            }
            Msg::Track(t) => {
                // Mode changes are player news, unlike the regular position updates.
                if st.track.as_ref().zip(t.as_ref()).is_some_and(|(was, now)| was.playback_modes() != now.playback_modes()) {
                    self.dirty |= topic::PLAYERS;
                }
                match t {
                    Some(track) => {
                        if let Some(id) = st.player_app(&track.app) {
                            st.remember_player(&track.app, id);
                        }
                        match track.cover.clone() {
                            Some(p) => {
                                if !st.cover.as_ref().is_some_and(|c| std::sync::Arc::ptr_eq(&c.0, &p)) {
                                    let tint = smooth_core::color::accent(&p.rgba());
                                    st.cover = Some((p.clone(), Bitmap::new(p.w, p.h, p.bgra.clone()), tint));
                                }
                            }
                            None => st.cover = None,
                        }
                        st.track = Some(track);
                        st.last_track = None;
                        st.last_cover = None;
                    }
                    None => {
                        if let Some(mut prev) = st.track.take() {
                            let resolved = st.player_app(&prev.app);
                            let cover = st.cover.take();
                            if let Some(id) = resolved {
                                st.remember_player(&prev.app, id);
                                prev.playing = false;
                                prev.sources = 0;
                                st.last_track = Some(prev);
                                st.last_cover = cover;
                            }
                        } else {
                            st.cover = None;
                        }
                    }
                }
                self.dirty |= topic::MEDIA;
            }
            Msg::Levels(v) => {
                st.levels = v;
                for s in self.screens.iter().filter(|s| s.has_wave()) {
                    s.levels(&v, Duration::from_millis(60));
                }
            }
            Msg::Sound(s) => {
                // While a slider is being dragged it knows better.
                let mine = matches!(&self.grab, crate::input::Grab::Slide(Slide::Volume | Slide::App(_), ..));
                if !mine && st.sound != s {
                    st.sound = s;
                    self.dirty |= topic::SOUND;
                }
            }
            Msg::AppVolume(s) => {
                let Some((_, id, monitor, from)) = self.app_volume_at.clone().filter(|a| a.1 == s.id && s.seq >= a.0) else { return };
                if self.soft && matches!(self.panel(), Some(What::Windows(_))) {
                    self.close(false);
                }
                self.cancel(Tick::Tip);
                self.shown.tip = None;
                self.st.app_volume = Some(AppVolume {
                    id,
                    volume: s.volume,
                    muted: s.muted,
                    until: Instant::now() + Duration::from_millis(1500),
                });
                let mut p = Panel::new(What::AppVolume, monitor, from);
                if let Some(screen) = self.screen(monitor) {
                    p.hold(screen.resting());
                }
                self.shown.app_volume = Some(p);
                self.dirty |= topic::SOUND | topic::VIEW;
            }
            Msg::Net(mut n) => {
                n.keep_pending_bt(&st.net);
                if st.net != n {
                    let bt_changed = st.net.devices != n.devices || st.net.bluetooth != n.bluetooth;
                    let bt_off = n.bluetooth == Some(false);
                    let has_bt = !n.devices.is_empty();
                    st.net = n;
                    self.dirty |= topic::NET;
                    let gone_bt_menu = matches!(
                        self.shown.menu.as_ref().map(|p| &p.what),
                        Some(What::Menu(Menu::Bluetooth(id) | Menu::BluetoothForget(id)))
                            if st.net.bluetooth != Some(true) || !st.net.devices.iter().any(|d| d.id == *id)
                    );
                    if gone_bt_menu {
                        self.close_menu();
                    }
                    if self.st.cfg.bar.device_battery && bt_changed && (has_bt || bt_off) {
                        self.bt_devices = if bt_off { vec![] } else { os::devices::bt_devices(&self.st.net.devices) };
                        self.update_devices();
                    }
                }
            }
            Msg::Screens(v) => {
                if !matches!(&self.grab, crate::input::Grab::Slide(Slide::Brightness(_), ..)) {
                    st.screens = v;
                    self.dirty |= topic::SOUND;
                }
            }
            Msg::Power(mode, plans) => {
                if st.mode != mode || st.plans != plans {
                    (st.mode, st.plans) = (mode, plans);
                    self.dirty |= topic::POWER;
                }
            }
            Msg::InUse(v) => {
                st.in_use = v;
                self.dirty |= topic::PRIVACY;
            }
            Msg::Notes(e) => self.notes(e),
            Msg::Tray(e) => self.tray(e),
            Msg::Discord(e) => {
                if !self.run.trial && st.cfg.general.replace_taskbar && tray::running() {
                    let out = st.discord.event(e, &st.tray, &st.wins);
                    if out.failed_click {
                        self.say(tr("Could not find the Discord buttons. Open its window"), "");
                    }
                    if out.changed {
                        self.dirty |= topic::DISCORD;
                        self.drop_call_preview();
                    }
                    if out.more {
                        self.st.discord.next(&self.link);
                    }
                    self.schedule_discord();
                }
            }
            Msg::Windows(wins::Change::List) => self.after(Tick::Windows, 40),
            Msg::Windows(wins::Change::Foreground) => {
                self.watch_pointer();
                if !self.place_runs.is_empty() {
                    let front = wins::foreground();
                    let ours = self.ours(front);
                    for run in &mut self.place_runs {
                        run.fronted(front, ours);
                    }
                }
                self.tray_foreground(false);
                if self.taking.is_some() {
                    let front = wins::foreground();
                    if !self.ours(front) {
                        self.raise_overlays(front);
                    }
                }
            }
            Msg::Placed(id, hwnd, result) => {
                self.placing.remove(&hwnd);
                if let (Some(id), Some(ok)) = (id, result) {
                    if let Some(run) = self.place_runs.iter_mut().find(|r| r.id == id) {
                        run.answer(Instant::now(), hwnd, ok);
                        self.report_places();
                    }
                }
            }
            Msg::Windows(wins::Change::Moved) => self.after(Tick::Look, 60),
            Msg::Windows(wins::Change::TaskbarHidden) => self.refresh_strip_rooms(),
            Msg::Windows(wins::Change::Taskbar) => {
                if !self.run.trial {
                    taskbar::cover();
                    self.after(Tick::Cover, 300);
                }
            }
            Msg::Downloads(items) => {
                self.reading_downloads = false;
                if self.watch_downloads() && self.st.transfers != items {
                    let tip = self.shown.tip.as_ref().is_some_and(|p| p.what == What::Tip(crate::views::bar::download_tip(&self.st)));
                    self.st.transfers = items;
                    self.dirty |= topic::DOWNLOADS;
                    if tip {
                        if self.st.transfers.is_empty() {
                            self.shown.tip = None;
                        } else if let Some(p) = &mut self.shown.tip {
                            p.what = What::Tip(crate::views::bar::download_tip(&self.st));
                        }
                    }
                    if self.st.transfers.is_empty() && self.panel() == Some(&What::Downloads) {
                        self.close(true);
                    }
                }
                self.schedule_downloads();
            }
            Msg::Devices(snap) => {
                self.reading_devices = false;
                if self.st.cfg.bar.device_battery {
                    self.bt_devices = snap.bt;
                    self.other_devices = snap.other;
                    self.update_devices();
                }
                self.schedule_devices();
            }
            Msg::Stats(s, top, gpu) => {
                st.cpu.push_back(s.cpu);
                st.traffic.push_back((s.down as f32, s.up as f32));
                while st.cpu.len() > 60 {
                    st.cpu.pop_front();
                }
                while st.traffic.len() > 60 {
                    st.traffic.pop_front();
                }
                st.stats = s;
                if let Some(t) = top {
                    st.top = t;
                }
                if let Some(g) = gpu {
                    st.gpu_probed = true;
                    if let Some(ref card) = g {
                        st.gpu_load.push_back(card.load);
                        while st.gpu_load.len() > 60 {
                            st.gpu_load.pop_front();
                        }
                    } else {
                        st.gpu_load.clear();
                    }
                    st.gpu = g;
                }
                self.dirty |= topic::STATS;
            }
            Msg::Copied(c) => self.copied(c),
            Msg::Recognized(answer) => self.recognized(answer),
            Msg::CopiedText(reply) => self.copied_text(reply),
            Msg::Dragged => self.drag_on(),
            Msg::DropFailed => self.say(tr("Could not open or transfer the files"), ""),
            Msg::Taken(yes) => self.taken(yes),
            Msg::Icon(k, p) => {
                // Whatever is still in use will be asked for again.
                if st.icons.borrow().len() > 500 {
                    st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:"));
                }
                st.icons.borrow_mut().insert(k, p.map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                self.dirty |= topic::ICONS;
            }
            Msg::Apps(v) => {
                if st.apps == v {
                    return;
                }
                let gone: Vec<String> = st.apps.iter().map(|a| a.id.clone()).filter(|id| !v.iter().any(|a| a.id == *id)).collect();
                if !gone.is_empty() {
                    let mut icons = st.icons.borrow_mut();
                    for id in &gone {
                        icons.remove(id);
                        icons.remove(&format!("{TILE}{id}"));
                    }
                    self.dirty |= topic::ICONS;
                }
                st.apps = v;
                st.added = note_apps(&st.apps);
                self.mend_pins();
                self.windows();
                self.refresh_search();
                self.dirty |= topic::APPS | topic::SEARCH;
            }
            Msg::AppsChanged => {
                self.apps_changed(1200);
            }
            Msg::Uninstalled(_, name, Err(e)) => self.say(&format!("{}: {name}", tr("That did not work")), &e),
            Msg::Uninstalled(id, name, Ok(())) => {
                st.apps.retain(|a| a.id != id);
                st.icons.borrow_mut().remove(&id);
                st.icons.borrow_mut().remove(&format!("{TILE}{id}"));
                let start = st.cfg.bar.start_pins.clone().filter(|v| v.contains(&id));
                let bar = Some(st.pins().to_vec()).filter(|v| v.contains(&id));
                if start.is_some() || bar.is_some() {
                    let without = |v: Vec<String>| v.into_iter().filter(|p| *p != id).collect::<Vec<_>>();
                    let (start, bar) = (start.map(without), bar.map(without));
                    self.set(|c| {
                        c.bar.start_pins = start.or(c.bar.start_pins.take());
                        c.bar.pins = bar.or(c.bar.pins.take());
                    });
                }
                self.windows();
                self.refresh_search();
                self.dirty |= topic::APPS | topic::SEARCH | topic::ICONS;
                // Its shortcut may go a moment later, so rescan once it has settled.
                self.apps_changed(2000);
                self.say(&tr("{} is uninstalled").replace("{}", &name), "");
            }
            Msg::Pins(v) => {
                st.taskbar_pins = v.iter().map(|p| p.id.clone()).collect();
                st.shortcuts = v;
                self.mend_pins();
                self.windows();
            }
            Msg::Name(exe, name) => {
                st.names.insert(exe, name);
                self.dirty |= topic::APPS | topic::STATS;
            }
            Msg::Recent(v) => {
                st.recent = v;
                self.dirty |= topic::SEARCH;
            }
            Msg::RecentFiles(checked) => {
                if !st.cfg.search.remember || self.run.hands_off {
                    return;
                }
                let Some(list) = &mut st.search_history.recents else { return };
                let mut changed = false;
                for (key, file) in checked {
                    // A removed entry must never come back when a slow drive wakes up.
                    let Some(i) = list.iter().position(|r| r.key == key) else { continue };
                    if let Some(f) = file {
                        let found = smooth_core::search::Recent { key: format!("file:{}", f.path), folder: f.folder };
                        changed |= list[i] != found;
                        list[i] = found;
                    } else {
                        list.remove(i);
                        changed = true;
                    }
                }
                if changed {
                    if self.panel() == Some(&What::Start) && self.st.showing_recents() {
                        self.sync_recents_pointer = true;
                    }
                    self.search_history_changed();
                }
            }
            Msg::Files(q, v) => {
                if st.draft(Field::Search).trim() == q {
                    st.results.retain(|h| !matches!(h.icon, IconRef::File(_)));
                    let hits: Vec<_> = v.iter().map(|f| crate::search::file_hit(st, &q, f)).collect();
                    st.results.extend(hits);
                    crate::search::sort(&mut st.results);
                    self.dirty |= topic::SEARCH;
                }
            }
            Msg::Weather(w) => match w {
                Some(w) => {
                    st.weather = Some(w);
                    self.dirty |= topic::WEATHER;
                }
                // Perhaps there is no network yet.
                None => self.later(Tick::Weather, 60_000),
            },
            Msg::Places(v) => {
                // The words may be gone by now.
                st.places = (st.draft(Field::Elsewhere).trim().chars().count() >= 2).then_some(v);
                self.dirty |= topic::VIEW;
            }
            Msg::Towns(v) => {
                st.towns = v;
                self.dirty |= topic::VIEW;
            }
            Msg::Events(generation, v) => {
                if generation != self.calendar_generation { return; }
                st.events = v;
                self.later(Tick::EventReminder, 0);
                self.dirty |= topic::AGENDA;
            }
            Msg::Github(v) => {
                st.github = v;
                self.dirty |= topic::GITHUB;
            }
            Msg::Limits(accounts, found) => {
                if st.accounts != accounts || st.found != found {
                    (st.accounts, st.found) = (accounts, found);
                    self.dirty |= topic::LIMITS;
                }
                self.limits();
            }
            Msg::Release(a) => self.newest(a),
            Msg::Fetched(v) => {
                if st.update.busy() {
                    st.update.stage = Stage::Fetching(v);
                    self.dirty |= topic::UPDATE;
                }
            }
            Msg::Updated(Ok(())) => {
                st.update.stage = Stage::Ready;
                self.dirty |= topic::UPDATE;
                self.keep_timer();
                self.quit();
            }
            Msg::Updated(Err(e)) => {
                if self.panel() != Some(&What::Update) {
                    self.say(tr("That did not work"), &e);
                }
                self.st.update.stage = Stage::Failed(e);
                self.dirty |= topic::UPDATE;
            }
            Msg::Agents(now) => {
                if now != st.agents {
                    self.agents(now);
                }
            }
            Msg::Wallpaper(small, accent, pair, blurred) => {
                st.wallpaper = Some(Bitmap::new(small.w, small.h, small.bgra));
                self.walls = blurred.into_iter().map(|(id, p)| (id, Bitmap::new(p.w, p.h, p.bgra))).collect();
                let accent = accent.unwrap_or(smooth_core::color::rgb(0x7aa2f7));
                let glass = !self.walls.is_empty();
                if (accent, pair) != (st.accent, st.wall) || glass {
                    (st.accent, st.wall) = (accent, pair);
                    st.gentle = true;
                    self.look();
                    self.restyle();
                }
                self.dirty |= topic::WALL;
            }
            Msg::Wallpapers(v) => {
                st.wallpapers = v;
                self.dirty |= topic::WALL;
            }
            Msg::Folder(path, exists, items) => {
                if st.folder_path == path {
                    st.folder_exists = exists;
                    st.folder_items = items;
                    st.folder_loading = false;
                    self.dirty |= topic::VIEW;
                }
            }
            Msg::ChosenIcon(id, path) => self.set(move |c| {
                c.bar.icons.insert(id.clone(), path.clone());
            }),
            Msg::ChosenFolder(path) => {
                self.choosing = false;
                if let Some(p) = path {
                    let set_p = p.clone();
                    if self.shown.desk.is_some() {
                        self.try_out(move |c| c.bar.folder = set_p);
                    } else {
                        self.set(move |c| c.bar.folder = set_p);
                    }
                    if self.panel() == Some(&What::Widget(Island::Folder)) {
                        self.st.folder_path = self.st.bar_folder_root();
                        self.st.folder_items.clear();
                        self.st.folder_exists = true;
                        self.st.folder_loading = true;
                        jobs::folder(&self.link, self.st.folder_path.clone());
                    }
                }
                self.aside();
                if let Some(m) = self.shown.desk.as_ref().map(|p| p.monitor) {
                    self.take_keyboard(m);
                }
            }
            Msg::SettingsFile(f) => {
                use jobs::SettingsFile::*;
                self.choosing = false;
                match f {
                    Left => {}
                    Saved(Some(p)) => self.st.filed = tr("Saved: {}").replace("{}", &p),
                    Saved(None) => self.st.filed = tr("The file could not be saved. Choose another place.").into(),
                    Loaded(t) => self.load_settings(t.as_deref().unwrap_or("")),
                }
                self.aside();
                if let Some(m) = self.shown.desk.as_ref().map(|p| p.monitor) {
                    self.take_keyboard(m);
                }
                self.show_filed();
            }
            Msg::Picked(target, p) => self.picked(target, p),
        }
    }

    // The desktop around.

    /// Everything about how it looks: language, colours, motion.
    pub fn look(&mut self) {
        let sys = self.st.look;
        smooth_core::i18n::set_russian(match self.st.cfg.general.language {
            Lang::Auto => sys.russian,
            Lang::En => false,
            Lang::Ru => true,
        });
        self.motion = Motion { pace: self.st.cfg.look.pace(), bounce: self.st.cfg.look.bounce(), reduced: !sys.animations };
        self.gfx.shared.set_corners(self.st.cfg.look.round);
        let next = self.st.palette_of(&self.st.cfg.look);
        self.st.changing_theme = self.st.pal != next;
        self.st.pal = next;
        let mut next_pals = HashMap::with_capacity(self.st.monitors.len());
        for m in &self.st.monitors {
            let look = self.st.cfg.look_for(&m.key);
            next_pals.insert(m.id, self.st.palette_of(&look));
        }
        for s in &mut self.screens {
            let look = self.st.cfg.look_for(&s.m.key);
            s.round = look.round;
            let was = self.st.pals.get(&s.m.id).copied().unwrap_or(self.st.pal);
            let now = next_pals.get(&s.m.id).copied().unwrap_or(next);
            s.changing_theme = was != now;
        }
        self.st.pals = next_pals;
        self.drift();
        self.sync_records();
        self.sync_marks();
    }
    /// Lights move in the glass only when the design has some, and not while a game or a film covers a screen.
    fn drift(&self) {
        let any_drift = if self.screens.is_empty() {
            self.st.pal.finish.drift.is_some()
        } else {
            self.screens.iter().any(|s| self.st.pal_on(s.m.id).finish.drift.is_some())
        };
        let lap = self.motion.drift().filter(|_| any_drift && self.covered.is_empty());
        let _ = self.gfx.drift(lap);
    }
    /// Without transparency in Windows there is nothing to blur.
    fn solid_for(&self, monitor: isize) -> bool {
        !self.st.look.transparency || self.st.look_on(monitor).glass == Glass::Solid
    }
    fn wallpaper_glass_for(&self, monitor: isize) -> bool {
        let g = self.st.look_on(monitor).glass;
        g == Glass::Wallpaper || (g == Glass::Live && !util::win11())
    }
    /// Something was chosen or switched just now.
    fn clicked(&self) -> bool {
        self.acted.is_some_and(|t| t.elapsed() < Duration::from_millis(400))
    }
    fn restyle_one(&mut self, i: usize) {
        let id = self.screens[i].m.id;
        let solid = self.solid_for(id);
        let use_wall = self.wallpaper_glass_for(id);
        let wall = self.walls.get(&id).filter(|_| use_wall);
        let _ = self.screens[i].restyle(&self.st, self.motion, solid, wall);
    }
    pub fn restyle(&mut self) {
        #[cfg(test)]
        RESTYLES.set(RESTYLES.get() + 1);
        for i in 0..self.screens.len() {
            self.restyle_one(i);
        }
        self.st.changing_theme = false;
        self.dirty = topic::ALL;
    }
    pub fn wallpaper(&self) {
        let v = self
            .screens
            .iter()
            .filter(|s| self.wallpaper_glass_for(s.m.id))
            .map(|s| (s.m.id, s.m.x, s.m.y, s.m.w, s.m.h))
            .collect();
        let main = self.screens.first().map_or((0, 0), |s| (s.m.x + s.m.w / 2, s.m.y + s.m.h / 2));
        jobs::wallpaper(&self.link, main, v);
    }

    fn pick_monitors(&self, all: Vec<util::Monitor>) -> Vec<util::Monitor> {
        match self.run.screens {
            0 if self.st.cfg.bar.all_screens => all,
            0 => all.into_iter().take(1).collect(),
            bits => all.into_iter().enumerate().filter(|(n, _)| bits >> n & 1 == 1).map(|m| m.1).collect(),
        }
    }
    fn build(&mut self, reserve: bool) -> Result<()> {
        let all = util::monitors();
        self.st.monitors = all.clone();
        self.look();
        self.screens.clear();
        for m in self.pick_monitors(all) {
            self.screens.push(Overlay::new(&self.gfx, &self.st, &m)?);
        }
        for s in &self.screens {
            crate::drop::accept(s.input, &s.drops);
        }
        self.st.monitor = self.screens.first().map_or(0, |s| s.m.id);
        self.st.main = self.st.monitor;
        self.sharpen();
        self.restyle();
        // On startup take_over first hides Explorer's taskbar, then reserves once.
        if reserve {
            self.reserve();
        }
        Ok(())
    }
    /// The pictures of apps are as large as the largest screen and the size of the bar need them.
    fn sharpen(&self) {
        let px = if self.screens.iter().any(|s| s.scale * self.st.scale_on(s.m.id).max(1.0) > 1.55) { 96 } else { 64 };
        if crate::icons::SIZE.swap(px, Relaxed) != px {
            self.st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:"));
        }
    }
    /// Screens came, went or changed size.
    fn rebuild(&mut self) {
        let all = util::monitors();
        let now = self.pick_monitors(all.clone());
        let same = now.len() == self.screens.len() && now.iter().zip(&self.screens).all(|(a, b)| *a == b.m);
        if same {
            if self.st.monitors != all {
                self.st.monitors = all;
                self.shown.desk_at = None;
                self.look();
                self.dirty |= topic::VIEW;
            }
            if self.gfx.recover() {
                self.restyle();
                for screen in &mut self.screens {
                    screen.reset_pictures(self.motion);
                }
            }
            return;
        }
        self.start_over();
        let _ = self.to.light.send(power::Cmd::Refresh);
    }
    /// Rebuild only the screens whose bar edge changed, keeping other screens (and the Settings window) untouched.
    fn rebuild_edges(&mut self, indices: &[usize]) {
        if indices.is_empty() {
            return;
        }
        let desk_mon = self.shown.desk.as_ref().map(|p| p.monitor);
        let mut desk_scroll = None;
        let mut reopen_panel = None;
        for &i in indices {
            let Some(id) = self.screens.get(i).map(|s| s.m.id) else { continue };
            if desk_mon == Some(id) {
                desk_scroll = self.screens[i].surface(Slot::Desk).map(|s| s.page.scrolled());
            }
            if self.shown.panel.as_ref().is_some_and(|p| p.monitor == id) {
                self.stop_peek();
                if self.panel() == Some(&What::Notes) { self.save_notes(); }
                reopen_panel = self.shown.panel.take();
            }
            if self.shown.menu.as_ref().is_some_and(|p| p.monitor == id) {
                self.shown.menu = None;
            }
            if self.shown.tip.as_ref().is_some_and(|p| p.monitor == id) {
                self.shown.tip = None;
            }
            if self.shown.app_volume.as_ref().is_some_and(|p| p.monitor == id) {
                self.shown.app_volume = None;
                self.st.app_volume = None;
                self.app_volume_at = None;
            }
            let win = self.screens[i].input;
            if self.file_hover.icon.as_ref().is_some_and(|a| a.0 == win) {
                self.file_hover.icon = None;
                self.cancel(Tick::FileHover);
            }
            if self.hover.is_some_and(|h| h.0 == win) {
                self.hover = None;
            }
            if self.pointer.is_some_and(|p| p.0 == win) {
                self.pointer = None;
            }
            if self.focus.is_some_and(|f| f.0 == win) {
                self.focus = None;
            }
            let m = self.screens[i].m.clone();
            match Overlay::new(&self.gfx, &self.st, &m) {
                Ok(overlay) => {
                    crate::drop::accept(overlay.input, &overlay.drops);
                    self.screens[i] = overlay;
                    self.restyle_one(i);
                }
                Err(_) => {
                    self.start_over();
                    return;
                }
            }
        }
        self.reserve();
        self.look_around();
        self.dirty = topic::ALL;
        if let (Some(id), Some(seen)) = (desk_mon, desk_scroll) {
            let what = self.shown.desk.as_ref().map(|p| p.what.clone());
            self.settle();
            if let (Some(what), Some(n)) = (what, self.screens.iter().position(|s| s.m.id == id)) {
                let _ = self.screens[n].with(&self.st, self.motion, Slot::Desk, |cx, s| s.page.scroll_to(cx, &what, seen));
            }
            self.take_keyboard(id);
        }
        if let Some(p) = reopen_panel {
            self.open(p.what, Some(p.monitor), None);
        }
    }

    pub fn start_over(&mut self) {
        self.mouse_watch.stop();
        if self.panel() == Some(&What::Notes) {
            self.leave_note();
            self.set_field(None);
        }
        self.stop_peek();
        self.edge_hold = EdgeHold::Idle;
        self.file_hover.icon = None;
        self.cancel(Tick::FileHover);
        let (desk, desk_at) = (self.shown.desk.take(), self.shown.desk_at);
        (self.shown, self.hover, self.pointer, self.focus, self.switch_cursor) = (Shown::default(), None, None, None, None);
        self.st.qr_item = None;
        (self.st.app_volume, self.app_volume_at) = (None, None);
        self.grab = crate::input::Grab::None;
        self.gfx.recover();
        if self.build(self.failed < GIVE_BACK).is_ok() {
            if self.failed >= GIVE_BACK {
                self.take_over();
            }
            self.failed = 0;
        } else {
            self.after(Tick::Display, 2000);
            self.failed += 1;
            if self.failed == GIVE_BACK && !self.run.trial {
                // Nothing to show, so nobody should have to do without the real one.
                keys::stop();
                tray::stop();
                self.st.discord.stop();
                self.dirty |= topic::DISCORD;
                taskbar::give_back(Duration::ZERO);
            }
        }
        // An answer that was being written goes on, on another screen if its own is gone.
        if let Some(m) = self.st.island_reply_monitor().filter(|m| self.screen(*m).is_none()) {
            let main = self.st.monitor;
            if let Some(r) = self.st.replying.as_mut().filter(|_| m != 0) {
                r.where_ = ReplyWhere::Island(main);
            }
        }
        // Stay in the settings while trying things out, on another screen if theirs is gone.
        // If a display was disconnected, don't strand the title bar off screen.
        self.shown.desk_at = desk_at.filter(|&(x, y, _)| self.st.monitors.iter().any(|m| {
            (m.x..m.x + m.w).contains(&(x + 120)) && (m.y..m.y + m.h).contains(&(y + 24))
        }));
        self.shown.desk = desk.map(|p| Panel { monitor: self.screen(p.monitor).map_or(self.st.monitor, |s| s.m.id), ..p });
        self.wallpaper();
        self.look_around();
    }

    /// Hide the taskbar, take the keys: whatever the settings say.
    pub fn take_over(&mut self) {
        self.ask_language(20);
        let g = &self.st.cfg.general;
        let on = !self.run.trial;
        self.sync_hotkeys();
        let has_sets = self.st.cfg.sets.values().any(|s| s.hotkey().is_some());
        // The list of Windows does the job when ours has nothing to show.
        let clips = g.clips_key && self.st.cfg.feeds.clipboard;
        keys::configure(on && g.win_key, on && g.alt_tab, on && g.media_keys, on && clips);
        if on && !self.game && (g.win_key || g.alt_tab || g.media_keys || clips || has_sets) {
            keys::start(self.link.post(Msg::Key));
        } else {
            keys::stop();
        }
        if on && g.replace_taskbar {
            taskbar::hide();
            self.after(Tick::Cover, 500);
            self.reserve();
            // Better before there is a tray host of ours in between, but not at any price.
            taskbar::finish(Duration::from_millis(300));
            tray::start(self.link.post(Msg::Tray));
            return;
        } else if on {
            tray::stop();
            self.reserve();
            taskbar::give_back(Duration::ZERO);
            self.st.discord.stop();
            self.dirty |= topic::DISCORD;
            self.st.tray.clear();
            return;
        }
        self.reserve();
    }
    // Hiding Explorer doesn't necessarily move the AppBar or change rcWork.
    // Visit every display even when the first one has already changed.
    fn refresh_strip_rooms(&mut self) {
        if self.run.trial || !self.st.cfg.general.replace_taskbar { return; }
        for screen in &mut self.screens {
            if screen.refresh_strip_room() {
                self.dirty |= topic::VIEW;
            }
        }
    }

    fn watch_taskbar_gap(&self) -> bool {
        !self.run.hands_off && !self.run.trial && self.st.cfg.general.replace_taskbar
    }

    fn set_taskbar_gap(&mut self, gap: bool) {
        if self.st.taskbar_gap != gap {
            self.st.taskbar_gap = gap;
            if let Some(page) = self.settings_page() {
                self.taskbar_gap_changed = page == Page::Bar;
                self.dirty |= topic::VIEW;
            }
        }
    }

    fn read_taskbar_gap(&self) {
        if self.watch_taskbar_gap() {
            let strips = self.screens.iter().filter_map(Overlay::strip_hwnd).collect();
            let reply = self.link.post(Msg::TaskbarGap);
            taskbar::read_hidden_gap(strips, move |gap| reply(gap));
        }
    }

    fn refresh_taskbar_gap(&mut self) {
        if self.watch_taskbar_gap() {
            self.read_taskbar_gap();
            self.later(Tick::TaskbarGap, 500);
        } else {
            self.cancel(Tick::TaskbarGap);
            self.set_taskbar_gap(false);
        }
    }

    /// Keep maximised windows off the bar, or keep an eye on whether they reach it.
    fn reserve(&mut self) {
        let c = &self.st.cfg;
        wins::FOLLOW.store(c.bar.hide == Hide::Covered, Relaxed);
        let on = c.bar.reserve_space && c.bar.hide == Hide::Never && c.general.replace_taskbar && !self.run.trial;
        for s in &mut self.screens {
            s.reserve(&self.st, on);
        }
    }

    pub fn refresh_apps(&mut self) {
        if self.apps_at.is_none_or(|t| t.elapsed().as_secs() > 600) {
            self.apps_at = Some(Instant::now());
            jobs::apps(&self.link);
        }
    }
    /// Look at the apps again in `ms`, and twice more: Windows takes some seconds to put a new shortcut into its own
    /// list, or to drop one, and does not say when it has.
    fn apps_changed(&mut self, ms: u64) {
        self.apps_at = None;
        self.apps_again = vec![10_000, 4000];
        self.later(Tick::Apps, ms);
    }
    fn refresh_search(&mut self) {
        if self.panel() != Some(&What::Start) {
            return;
        }
        let q = self.st.draft(Field::Search).to_string();
        if q.trim().is_empty() {
            if self.st.search_recents {
                self.refresh_recents();
            }
            return;
        }
        self.st.results = crate::search::refresh(&self.st, &q, &self.st.results);
        self.st.selected = self.st.selected.min(self.st.results.len().saturating_sub(1));
    }
    pub fn click_search(&mut self, at: crate::acts::At) {
        self.set_field(Some(Field::Search));
        if !self.st.draft(Field::Search).trim().is_empty() {
            return;
        }
        self.show_focus(None);
        if self.st.search_recents {
            self.st.selected = usize::MAX;
            self.dirty |= topic::SEARCH;
            return;
        }
        self.opens(&at, true);
        self.st.letters = false;
        self.st.folder = None;
        self.st.closing_folder.set(None);
        self.st.jump.set(None);
        self.sync_recents_pointer = false;
        self.st.search_recents = true;
        self.st.selected = usize::MAX;
        if !self.run.hands_off && self.st.cfg.search.remember {
            if crate::search::seed(&mut self.st) {
                self.unsaved.search_history = true;
                self.after(Tick::Save, 500);
            }
            jobs::recent_files(&self.link, &self.st.search_history);
        }
        self.refresh_recents();
    }
    pub fn leave_recents(&mut self) {
        if self.st.search_recents {
            self.st.search_recents = false;
            self.sync_recents_pointer = false;
            self.st.results.clear();
            self.st.selected = 0;
            self.show_focus(None);
            self.dirty |= topic::SEARCH;
        }
    }
    pub fn refresh_recents(&mut self) {
        let old = self.st.results.get(self.st.selected).and_then(|h| h.key.as_ref());
        let next = if self.run.hands_off { vec![] } else { crate::search::recents(&self.st) };
        self.st.selected = old.and_then(|key| next.iter().position(|h| h.key.as_ref() == Some(key))).unwrap_or(usize::MAX);
        self.st.results = next;
        self.dirty |= topic::SEARCH;
    }
    fn search_history_changed(&mut self) {
        self.unsaved.search_history = true;
        self.after(Tick::Save, 500);
        if self.panel() == Some(&What::Start) && self.st.showing_recents() {
            self.refresh_recents();
        }
    }
    pub fn forget_search(&mut self, key: Option<&str>) {
        if self.run.hands_off || !self.st.cfg.search.remember {
            return;
        }
        match key {
            Some(key) => self.st.search_history.forget(key),
            None => self.st.search_history.clear_recent(),
        }
        self.sync_recents_pointer = key.is_some() && self.st.showing_recents();
        self.show_focus(None);
        self.search_history_changed();
    }
    /// Remember a search selection locally on this computer when enabled.
    pub fn record_search_pick(&mut self, hit: &Hit) {
        if !self.run.hands_off && crate::search::record(&mut self.st, hit) {
            self.search_history_changed();
        }
    }
    /// Wipe the local search selection history from memory and disk.
    pub fn clear_search_history(&mut self) {
        if self.run.hands_off {
            return;
        }
        self.st.search_history.clear();
        self.unsaved.search_history = true;
        self.save();
        self.refresh_search();
        self.dirty |= topic::VIEW | topic::SEARCH;
    }

    /// Exchange pins that cannot be started for the apps they stand for.
    fn mend_pins(&mut self) {
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let mend = |v: &[String]| smooth_core::tasks::mend(v, &st.shortcuts, &apps);
        let (bar, start) = (st.cfg.bar.pins.as_deref().map(mend), st.cfg.bar.start_pins.as_deref().map(mend));
        st.taskbar_pins = mend(&st.taskbar_pins);
        self.set(|c| (c.bar.pins, c.bar.start_pins) = (bar, start));
    }

    /// Read the list of windows and match them with apps.
    pub fn windows(&mut self) {
        let list = self.lister.list();
        // A window on another desktop can be absent from the list while still open.
        self.activation_history.retain(|&h| wins::exists(h));
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let mut owner = HashMap::new();
        for w in &list {
            let own = smooth_core::tasks::own_shortcut(&w.aumid, &st.shortcuts, &apps).map(str::to_string);
            let app = || smooth_core::tasks::match_app(&w.aumid, &w.exe, &apps).map(|i| st.apps[i].id.clone());
            let id = own.or_else(app).unwrap_or_else(|| {
                // A pinned program that is not in the app list goes by its path.
                if !w.exe.is_empty() {
                    w.exe.clone()
                } else {
                    w.aumid.clone()
                }
            });
            owner.insert(w.hwnd, id);
        }
        let pairs: Vec<(isize, String)> = list.iter().map(|w| (w.hwnd, owner[&w.hwnd].clone())).collect();
        let pins = st.pins().to_vec();
        if st.cfg.bar.pins.is_none() && self.pins_were != pins {
            // The taskbar's pins arrive after the first look at the windows, and again with better ids. An arrangement
            // of one's own is in the settings.
            smooth_core::tasks::pins_first(&mut st.order, &pins);
            self.pins_were.clone_from(&pins);
        }
        let tasks = smooth_core::tasks::arrange(&mut st.order, &pins, &pairs, &st.cfg.bar.hidden_apps);
        for id in owner.values() {
            if id.contains(":\\") && !st.apps.iter().any(|a| a.id == *id) && !st.names.contains_key(id) {
                st.names.insert(id.clone(), util::file_stem(id));
                jobs::describe(&self.link, id.clone());
            }
        }
        let windows_changed = tasks != st.tasks || list != st.wins;
        if windows_changed {
            self.dirty |= topic::APPS;
        }
        st.attention.retain(|h| owner.contains_key(h));
        if !st.desktop.is_empty() {
            let before = st.desktop.len();
            st.desktop.retain(|h| owner.contains_key(h));
            if st.desktop.len() != before {
                self.dirty |= topic::APPS;
            }
        }
        (st.wins, st.owner, st.tasks) = (list, owner, tasks);
        self.file_hover.retain(&st.owner);
        self.sync_discord();
        if matches!(self.peek_hover, PeekHover::Show(h) | PeekHover::Rest(h, _) if !self.st.owner.contains_key(&h)) {
            self.stop_peek();
        }
        if windows_changed && self.st.cfg.general.remember_windows && !self.ending && !self.run.hands_off {
            self.later(Tick::Session, 5000);
        }
        // Closing one window may take others of its program along.
        let gone: Vec<isize> = self.switch_all.iter().filter(|h| !self.st.wins.iter().any(|w| w.hwnd == **h)).copied().collect();
        for h in gone {
            self.drop_from_switcher(h);
        }
        self.activated();
        if let Some(p) = &self.passing {
            if let Some(h) = self.st.wins.iter().find(|w| !w.minimized && !p.known.contains(&w.hwnd)).map(|w| w.hwnd) {
                self.pass_to(h);
            }
        }
        if let Some(source) = self.st.track.as_ref().map(|t| t.app.clone()) {
            if let Some(id) = self.st.player_app(&source) {
                self.st.remember_player(&source, id);
            }
        }
        if !self.pending_places.is_empty() {
            self.place_pending();
        }
    }

    pub fn sync_hotkeys(&self) {
        let list: Vec<_> = self.st.cfg.sets.values().filter_map(|s| s.hotkey()).collect();
        keys::set_hotkeys(list);
    }

    pub fn set_recording(&mut self, target: Option<String>) {
        keys::recording(target.is_some());
        if self.st.recording_set != target {
            self.st.recording_set = target;
            self.dirty |= topic::VIEW;
        }
    }

    pub fn record_hotkey(&mut self, hk: smooth_core::sets::Hotkey) {
        let Some(name) = self.st.recording_set.clone() else { return };
        match hk.validate() {
            Ok(()) => {
                if let Some(other) = self.st.cfg.sets.iter().find(|(k, s)| k.as_str() != name.as_str() && s.hotkey() == Some(hk)).map(|(k, _)| k.clone()) {
                    self.st.set_note = tr("Already used by set {}").replace("{}", &other);
                    self.dirty |= topic::VIEW;
                    return;
                }
                self.set_recording(None);
                self.st.set_note.clear();
                self.try_out(|c| {
                    let _ = c.set_hotkey(&name, Some(hk));
                });
            }
            Err(smooth_core::sets::HotkeyError::Invalid) => {
                self.st.set_note = tr("Use Ctrl, Alt or Win with another key").into();
                self.dirty |= topic::VIEW;
            }
            Err(smooth_core::sets::HotkeyError::Reserved) => {
                self.st.set_note = tr("This shortcut is reserved by Windows").into();
                self.dirty |= topic::VIEW;
            }
            Err(smooth_core::sets::HotkeyError::Builtin) => {
                self.st.set_note = tr("This shortcut is already used by Smooth Plus").into();
                self.dirty |= topic::VIEW;
            }
            Err(smooth_core::sets::HotkeyError::Taken(other)) => {
                self.st.set_note = tr("Already used by set {}").replace("{}", &other);
                self.dirty |= topic::VIEW;
            }
        }
    }

    fn monitor_identity(&self, monitor: isize) -> (String, String) {
        self.st.monitor_info(monitor).map_or_else(
            || (String::new(), String::new()),
            |m| (m.key.clone(), if m.label.trim().is_empty() { m.name.clone() } else { m.label.trim().to_owned() }),
        )
    }

    fn resolve_monitor(&self, key: &str) -> isize {
        if key.is_empty() {
            return self.st.main;
        }
        self.st.monitors.iter().find(|m| m.key == key).map_or(self.st.main, |m| m.id)
    }

    fn spot_to_place(&self, spot: wins::WindowSpot) -> smooth_core::sets::Place {
        let (screen, screen_name) = self.monitor_identity(spot.monitor);
        let (snap, box_) = smooth_core::sets::from_work_rect(spot.work, spot.seen, spot.maximized);
        smooth_core::sets::Place { screen, screen_name, snap, box_ }
    }

    /// Current open window placement for `app_id`, if any window of that app is open.
    pub fn current_place_of(&mut self, app_id: &str) -> Option<smooth_core::sets::Place> {
        self.windows();
        let w = self.st.wins.iter().find(|w| {
            !self.ours(w.hwnd) && self.st.owner.get(&w.hwnd).is_some_and(|o| o.eq_ignore_ascii_case(app_id))
        })?;
        let spot = wins::snapshot(w.hwnd)?;
        Some(self.spot_to_place(spot))
    }

    fn next_set_name(&self) -> String {
        let base = tr("Set");
        (1..=999).map(|n| format!("{base} {n}")).find(|cand| !self.st.cfg.has_set(cand)).unwrap_or_else(|| format!("{base} 1000"))
    }

    pub fn create_set(&mut self, from_open: bool) {
        self.set_recording(None);
        let typed = self.st.draft(Field::SetName).trim().to_owned();
        if typed.chars().any(char::is_control) {
            self.st.set_note = tr("Use a single line for the name").into();
            self.dirty |= topic::VIEW;
            return;
        }
        let name = if typed.is_empty() {
            if !from_open {
                self.set_field(Some(Field::SetName));
                self.dirty |= topic::EDIT;
                return;
            }
            self.next_set_name()
        } else if self.st.cfg.has_set(&typed) {
            self.st.set_note = tr("This name is taken. Choose another.").into();
            self.set_field(Some(Field::SetName));
            if let Some(t) = self.st.drafts.get_mut(&Field::SetName) {
                t.select_all();
            }
            self.dirty |= topic::VIEW | topic::EDIT;
            return;
        } else {
            typed
        };

        let mut apps = vec![];
        if from_open {
            self.windows();
            let mut seen = std::collections::HashSet::new();
            for w in &self.st.wins {
                if self.ours(w.hwnd) {
                    continue;
                }
                let Some(id) = self.st.owner.get(&w.hwnd).cloned() else { continue };
                if id.is_empty() || !seen.insert(id.to_lowercase()) {
                    continue;
                }
                let place = wins::snapshot(w.hwnd).map(|s| self.spot_to_place(s)).unwrap_or_default();
                apps.push(smooth_core::sets::SetApp { id, place });
            }
            if apps.is_empty() {
                self.st.set_note = tr("No open windows right now").into();
                self.dirty |= topic::VIEW;
                return;
            }
        }

        let created_name = name.clone();
        self.acted = Some(Instant::now());
        self.try_out(|c| {
            c.add_set(&created_name, apps);
        });
        self.st.drafts.insert(Field::SetName, TextBox::default());
        self.set_field(None);
        self.st.edit_set = Some(name);
        self.st.pick_set_app = !from_open;
        self.st.set_note = if from_open {
            tr("Open windows and their places have been saved").into()
        } else {
            String::new()
        };
        if !from_open {
            self.st.drafts.insert(Field::SetAppFilter, TextBox::default());
            self.refresh_apps();
        }
        self.dirty |= topic::VIEW | topic::EDIT;
    }

    pub fn capture_set(&mut self, name: &str) {
        self.set_recording(None);
        let Some(existing) = self.st.cfg.sets.get(name).cloned() else { return };
        self.windows();
        let mut updates: Vec<(String, smooth_core::sets::Place)> = vec![];
        if existing.apps.is_empty() {
            let mut seen = std::collections::HashSet::new();
            for w in &self.st.wins {
                if self.ours(w.hwnd) {
                    continue;
                }
                let Some(id) = self.st.owner.get(&w.hwnd).cloned() else { continue };
                if !id.is_empty() && seen.insert(id.to_lowercase()) {
                    if let Some(spot) = wins::snapshot(w.hwnd) {
                        updates.push((id, self.spot_to_place(spot)));
                    }
                }
            }
        } else {
            for entry in &existing.apps {
                let win = self.st.wins.iter().find(|w| {
                    !self.ours(w.hwnd) && self.st.owner.get(&w.hwnd).is_some_and(|o| o.eq_ignore_ascii_case(&entry.id))
                });
                if let Some(spot) = win.and_then(|w| wins::snapshot(w.hwnd)) {
                    updates.push((entry.id.clone(), self.spot_to_place(spot)));
                }
            }
        }
        if updates.is_empty() {
            self.st.set_note = tr("None of the apps in this set are open right now").into();
            self.dirty |= topic::VIEW;
            return;
        }
        let count = updates.len();
        let set_name = name.to_owned();
        let add_new = existing.apps.is_empty();
        self.acted = Some(Instant::now());
        self.try_out(|c| {
            for (id, place) in updates {
                if add_new {
                    c.add_set_app(&set_name, &id, place);
                } else {
                    c.edit_set_app(&set_name, &id, |p| *p = place);
                }
            }
        });
        let word = smooth_core::i18n::plural(count as u64, "window", "windows", ["окно", "окна", "окон"]);
        self.st.set_note = format!("{} {word}", tr("Saved places for"));
        self.dirty |= topic::VIEW;
    }

    fn apply_place(&mut self, hwnd: isize, place: &smooth_core::sets::Place, run: Option<u64>) -> bool {
        if self.run.hands_off || !self.placing.insert(hwnd) {
            return false;
        }
        let target = place.resolved().map(|(frac, maximized)| (self.resolve_monitor(&place.screen), frac, maximized));
        jobs::place(&self.link, run, hwnd, target);
        true
    }

    pub fn run_set(&mut self, name: &str) {
        let Some(set) = self.st.cfg.sets.get(name).cloned() else { return };
        if set.apps.is_empty() {
            self.say(name, tr("This set has no apps yet"));
            return;
        }
        self.execute_apps(name, &set.apps);
    }

    pub fn restore_session(&mut self) {
        let saved = self.st.history.previous_windows().to_vec();
        if saved.is_empty() {
            self.say(tr("Previous windows"), tr("No saved windows from a previous session"));
            return;
        }
        let apps: Vec<smooth_core::sets::SetApp> = saved.into_iter().map(|w| smooth_core::sets::SetApp { id: w.id, place: w.place }).collect();
        self.execute_apps(tr("Previous windows"), &apps);
    }

    pub fn restore_session_window(&mut self, index: usize) {
        let Some(win) = self.st.history.previous_windows().get(index).cloned() else { return };
        let title = self.st.app_name(&win.id);
        let one = [smooth_core::sets::SetApp { id: win.id, place: win.place }];
        self.execute_apps(&title, &one);
    }

    fn snapshot_session(&mut self) {
        let raw: Vec<smooth_core::session::SavedWin> = self
            .st
            .wins
            .iter()
            .filter(|w| !self.ours(w.hwnd))
            .filter_map(|w| {
                let id = self.st.owner.get(&w.hwnd)?.clone();
                let spot = wins::snapshot(w.hwnd)?;
                Some(smooth_core::session::SavedWin {
                    id,
                    title: w.title.clone(),
                    place: self.spot_to_place(spot),
                    minimized: spot.minimized,
                })
            })
            .collect();
        if self.st.history.record(self.session_id, self.st.now, raw) {
            self.unsaved.windows = true;
            self.after(Tick::Save, 2000);
            self.dirty |= topic::VIEW;
        }
    }

    fn execute_apps(&mut self, heading: &str, apps: &[smooth_core::sets::SetApp]) {
        let foreground = Some(wins::foreground()).filter(|h| *h != 0 && !self.ours(*h));
        self.close(false);
        self.windows();
        let now = Instant::now();
        self.pending_places.retain(|p| now < p.deadline());

        let open: Vec<(isize, String)> = self
            .st
            .wins
            .iter()
            .filter(|w| !self.ours(w.hwnd))
            .filter_map(|w| Some((w.hwnd, self.st.owner.get(&w.hwnd)?.clone())))
            // A repeated command during the grace period must not move a splash immediately.
            .filter(|(h, id)| !self.pending_places.iter().any(|p| {
                !p.placed_fixed && p.app_id.eq_ignore_ascii_case(id) && !p.before.contains(h)
            }))
            .collect();
        let starting_ids: Vec<String> = self.pending_places.iter().filter(|p| !p.placed_fixed).map(|p| p.app_id.clone()).collect();
        let plan = smooth_core::sets::plan_launch(apps, &open, &starting_ids);

        self.place_id += 1;
        let mut run = PlaceRun {
            id: self.place_id,
            heading: heading.to_owned(),
            opening: plan.start.len(),
            deadline: now + Duration::from_secs(2),
            foreground,
            left: false,
            windows: Vec::new(),
        };
        for (hwnd, _id, place) in &plan.move_now {
            for pending in &mut self.pending_places {
                pending.before.insert(*hwnd);
            }
            if self.apply_place(*hwnd, place, Some(run.id)) {
                run.windows.push((*hwnd, None));
            }
        }

        if !plan.start.is_empty() {
            let before: HashSet<isize> = self.st.wins.iter().map(|w| w.hwnd).collect();
            let mut to_launch = Vec::with_capacity(plan.start.len());
            for (id, place) in plan.start {
                self.starts(&id);
                to_launch.push(id.clone());
                // A fresh start takes precedence over an old watch for a possible second window.
                self.pending_places.retain(|p| !p.placed_fixed || !p.app_id.eq_ignore_ascii_case(&id));
                self.pending_places.push(PendingPlace::new(id, place, before.clone(), now));
            }
            if !self.run.hands_off {
                if self.st.helper == crate::helper::Status::Running {
                    wins::let_forward();
                }
                util::thread("launch-set", move || {
                    for (i, id) in to_launch.into_iter().enumerate() {
                        if i > 0 {
                            std::thread::sleep(Duration::from_millis(140));
                        }
                        smooth_platform::apps::launch(&id, false);
                    }
                });
            }
            self.after(Tick::Place, 500);
        }

        self.place_runs.push(run);
        self.report_places();
        self.after(Tick::Windows, 250);
    }

    fn report_places(&mut self) {
        let now = Instant::now();
        for run in std::mem::take(&mut self.place_runs) {
            if run.ready(now) {
                self.report_place(run);
            } else {
                self.at(Tick::PlaceReport, run.deadline);
                self.place_runs.push(run);
            }
        }
    }

    fn report_place(&mut self, mut run: PlaceRun) {
        let front = wins::foreground();
        run.fronted(front, self.ours(front));
        if self.shown.desk.is_none() && !self.run.hands_off {
            if let Some(h) = run.first().filter(|h| wins::exists(*h)) {
                wins::activate(h);
            }
        }
        let started = run.opening;
        let moved = run.windows.iter().filter(|(_, r)| *r == Some(true)).count();
        let denied = run.windows.iter().any(|(_, r)| *r == Some(false));
        let mut parts = vec![];
        if started > 0 {
            parts.push(format!("{}: {started}", tr("Opening")));
        }
        if moved > 0 || (started == 0 && !denied && !run.windows.is_empty()) {
            parts.push(format!("{}: {moved}", tr("Placed")));
        }
        if denied {
            parts.push(tr("Some windows run as administrator").into());
        }
        if !parts.is_empty() {
            self.say(&run.heading, &parts.join(" · "));
        }
    }

    fn place_pending(&mut self) {
        let now = Instant::now();
        let mut pending = std::mem::take(&mut self.pending_places);
        let moves = pending_moves(&mut pending, now, |p| {
            self.st.wins.iter()
                .filter(|w| !self.ours(w.hwnd) && !p.before.contains(&w.hwnd))
                .filter(|w| self.st.owner.get(&w.hwnd).is_some_and(|o| o.eq_ignore_ascii_case(&p.app_id)))
                .filter_map(|w| {
                    let sure = wins::looks_main_window(w.hwnd)?;
                    Some((w.hwnd, sure))
                })
                .collect()
        });
        self.pending_places = pending;
        for (hwnd, place) in moves {
            self.apply_place(hwnd, &place, None);
        }
        self.schedule_place();
    }

    fn schedule_place(&mut self) {
        self.cancel(Tick::Place);
        if let Some(next) = self.pending_places.iter().map(|p| p.poll.min(p.deadline())).min() {
            self.at(Tick::Place, next);
        }
    }

    fn known_game(&self, h: isize) -> bool {
        let exe = self.st.wins.iter().find(|w| w.hwnd == h).map(|w| w.exe.to_lowercase()).unwrap_or_default();
        exe.contains("\\steamapps\\common\\") || self.st.cfg.games.exes.iter().any(|e| exe.ends_with(&e.to_lowercase())) || wins::listed_game(&exe)
    }

    // A covered screen elsewhere must not turn a normal foreground app into a game.
    fn remember_game(&mut self, front: isize) {
        self.mouse_source = crate::pointer::source(self.mouse_source, front, self.ours(front), || {
            wins::fullscreen(front).is_some() || self.known_game(front)
        });
    }

    /// Step aside on screens where something covers everything; let go of the keys during games.
    pub fn look_around(&mut self) {
        let front = wins::foreground();
        let mut covered: Vec<isize> = vec![];
        self.reached.clear();
        for s in &self.screens {
            let reaches = |w: &wins::Win| !w.minimized && wins::reaches(w.hwnd, s.m.id, s.area(&self.st));
            if self.st.cfg.bar.hide == Hide::Covered && self.st.wins.iter().any(reaches) {
                self.reached.push(s.m.id);
            }
            // What is in front on that screen decides, not only what has the keyboard.
            let top = self.st.wins.iter().find(|w| w.monitor == s.m.id && !w.minimized).map(|w| w.hwnd);
            if [Some(front), top].into_iter().flatten().any(|h| wins::fullscreen(h) == Some(s.m.id)) {
                covered.push(s.m.id);
            }
        }
        let game = self.st.cfg.games.step_aside && !covered.is_empty() && {
            wins::fullscreen(front).is_some() && self.known_game(front) || wins::game_running()
        };
        if game != self.game {
            self.game = game;
            if game {
                self.close(false);
                keys::stop();
            } else {
                self.take_over();
            }
            self.dirty |= topic::CLOCK;
        }
        // A hover preview must not keep an auto-hidden bar up over a new full-screen window.
        if self.soft && self.shown.panel.as_ref().is_some_and(|p| {
            matches!(p.what, What::Windows(_)) && covered.contains(&p.monitor) && !self.covered.contains(&p.monitor)
        }) {
            self.close(false);
        }
        let mode = self.st.cfg.games.fullscreen;
        if let Some(m) = self.revealed {
            // Shown by the pointer at the edge; hidden again once the pointer is elsewhere.
            let near = self.screens.iter().any(|s| s.m.id == m && self.near(s));
            let busy = self.shown.panel.is_some() || self.shown.menu.is_some() || self.st.island_replying() || !matches!(self.grab, crate::input::Grab::None);
            if !keep_revealed(mode, self.covered.contains(&m), covered.contains(&m), near, busy) {
                self.revealed = None;
            } else {
                self.after(Tick::Look, 400);
            }
        }
        // Only where the game is: on the other screens the bar can be seen, so it has to take the first click.
        // With "Hold the pointer at the edge", the bar takes clicks while it is out and becomes click-through again afterwards.
        for s in &mut self.screens {
            s.vanish(should_vanish(game, covered.contains(&s.m.id), mode, self.revealed == Some(s.m.id)));
        }
        self.covered = covered;
        if self.file_hover.icon.as_ref().and_then(|(h, _)| self.index(*h)).is_some_and(|n| self.covered.contains(&self.screens[n].m.id)) {
            self.clear_file_hover(None);
        }
        if self.shown.panel.as_ref().is_some_and(|p| self.covered.contains(&p.monitor)) {
            self.stop_peek();
        }
        self.scan_shots();
        self.drift();
        self.aside();
        self.watch_pointer();
        self.sync_records();
        self.sync_marks();
        self.sync_discord();
        self.schedule_downloads();
        self.schedule_game_edge();
    }

    fn watch_game_edge(&self) -> bool {
        self.st.cfg.games.fullscreen == FullscreenBar::HoldEdge
            && self.visible
            && !self.ending
            && !self.quit
            && !self.run.hands_off
            && self.screens.iter().any(|s| self.covered.contains(&s.m.id) && s.side != Side::Here && self.revealed != Some(s.m.id))
    }

    fn schedule_game_edge(&mut self) {
        if !self.watch_game_edge() {
            self.cancel(Tick::GameEdge);
            self.edge_hold = EdgeHold::Idle;
        } else {
            // Keep an earlier tick, but honor a shorter hold even mid-gesture.
            self.at(Tick::GameEdge, self.edge_hold.next_poll(Instant::now(), game_hold(self.st.cfg.games.hold)));
        }
    }

    fn poll_game_edge(&mut self) {
        if !self.watch_game_edge() {
            self.edge_hold = EdgeHold::Idle;
            return;
        }
        let screens: Vec<EdgeScreen> = self
            .screens
            .iter()
            .map(|s| EdgeScreen {
                id: s.m.id,
                x: s.m.x,
                y: s.m.y,
                w: s.m.w,
                h: s.m.h,
                edge: s.edge,
                covered: self.covered.contains(&s.m.id) && s.side != Side::Here,
            })
            .collect();
        let pos = util::cursor();
        let at_any_edge = screens.iter().copied().any(|s| s.covered && self.revealed != Some(s.id) && in_edge_strip(pos, s));
        let probe = if at_any_edge {
            PointerProbe {
                pos,
                visible: util::cursor_visible(),
                clip: util::cursor_clip(),
                button_down: util::mouse_button_down(),
            }
        } else {
            PointerProbe { pos, visible: true, clip: None, button_down: false }
        };
        let now = Instant::now();
        let duration = game_hold(self.st.cfg.games.hold);
        match self.edge_hold.step(true, duration, &screens, self.revealed, probe, now) {
            EdgeHoldResult::Reveal(m) => {
                self.revealed = Some(m);
                self.look_around();
            }
            EdgeHoldResult::Holding | EdgeHoldResult::Idle => {
                self.at(Tick::GameEdge, self.edge_hold.next_poll(now, duration));
            }
        }
    }
    /// Show as much of the bar on each screen as is wanted there.
    pub fn aside(&mut self) {
        for n in 0..self.screens.len() {
            let id = self.screens[n].m.id;
            let full = self.covered.contains(&id);
            // The settings do not stand in the way of a game or a video that is in use.
            let desk = self.shown.desk.as_ref().is_some_and(|p| p.monitor == id);
            // Nor in front of the window in which a file is chosen for them.
            let off = full && self.desk_left || self.choosing;
            if desk && std::mem::replace(&mut self.shown.desk_off, off) != off {
                self.dirty |= topic::VIEW;
            }
            self.screens[n].keep_off(&self.st, self.motion, full);
            let s = &self.screens[n];
            let away = full || self.st.cfg.bar.hide == Hide::Always || self.reached.contains(&id);
            // It does not leave from under the pointer, except for something that is full screen.
            if away && !full && s.side == Side::Here && self.revealed.is_none() && self.near(s) {
                self.revealed = Some(id);
                self.after(Tick::Look, 400);
            }
            let s = &self.screens[n];
            let panel = self.shown.panel.as_ref().filter(|p| p.monitor == id).map(|p| in_the_middle(&p.what));
            let cargo = self.shown.cargo.as_ref().is_some_and(|c| s.concerns(c)) || !full && self.taking.as_ref().is_some_and(|t| s.touches(t.size, t.at));
            let menu = self.shown.menu.as_ref().is_some_and(|p| p.monitor == id)
                || self.tray_menu.as_ref().is_some_and(|m| m.input == s.input);
            // A screenshot preview can float above the pill while the other islands stay hidden.
            let shot = panel.is_some() && self.panel() == Some(&What::Shot);
            // Nor does the pill, while it is pointed at or answering a message.
            let pointed = s.side == Side::Pill && matches!(self.hover, Some((w, Slot::Bar(Island::Pill), _)) if w == s.input);
            let replying = self.st.replying_on(id);
            let side = Side::of(Scene {
                away,
                revealed: self.revealed == Some(id),
                used: panel == Some(false) && !shot || panel.is_none() && menu,
                middle: panel == Some(true)
                    || desk && !off
                    || cargo
                    || self.shown.picker.as_ref().is_some_and(|p| p.monitor == id)
                    || self.shown.app_volume.as_ref().is_some_and(|p| p.monitor == id),
                news: pointed || shot || replying || self.news(full),
            });
            if s.side != side {
                let from = self.along(&self.screens[n]);
                self.screens[n].step_aside(&self.st, self.motion, side, from);
                if side == Side::Here && self.st.discord.active() {
                    self.dirty |= topic::DISCORD_TIME;
                }
                self.dirty |= topic::CLOCK;
            }
            if pointed {
                self.after(Tick::Look, 400);
            }
        }
    }
    /// Has the pill something to say that is worth coming out for? Over a video only the volume is.
    fn news(&self, full: bool) -> bool {
        let (st, now) = (&self.st, Instant::now());
        let secs = Duration::from_secs(st.cfg.alerts.seconds as u64);
        // A code is offered for longer than anyone wants the pill in the way.
        let code = st.code.as_ref().is_some_and(|c| c.until > now && (c.copied || c.until - now + secs > CODE));
        let shot = st.shot.is_some_and(|s| s.until > now);
        st.ringing.is_some() || st.volume_until.is_some_and(|t| t > now) || !full && (shot || st.toast.as_ref().is_some_and(|t| t.timer.active(now)) || code)
    }
    /// Where the pointer is on the desktop. Automatic checks only pretend to have one.
    pub fn pointer(&self) -> (i32, i32) {
        if self.run.hands_off {
            self.last
        } else {
            util::cursor()
        }
    }
    /// How far the pointer is from the edge the bar is at, if it is on that screen.
    pub fn depth(&self, s: &Overlay) -> Option<i32> {
        let (x, y) = self.pointer();
        (util::monitor_at(x, y) == s.m.id).then_some(match s.edge {
            Edge::Top => y - s.m.y,
            Edge::Bottom => s.m.y + s.m.h - y,
            Edge::Left => x - s.m.x,
            Edge::Right => s.m.x + s.m.w - x,
        })
    }
    /// Where along the bar the pointer is, if it is on that screen.
    fn along(&self, s: &Overlay) -> Option<f32> {
        let (x, y) = self.pointer();
        (util::monitor_at(x, y) == s.m.id).then(|| s.edge.along(x - s.m.x, y - s.m.y) as f32 / s.scale)
    }
    pub fn at_edge(&self, s: &Overlay) -> bool {
        self.depth(s).is_some_and(|d| (d as f32) <= (6.0 * s.scale).max(4.0))
    }
    fn near(&self, s: &Overlay) -> bool {
        self.depth(s).is_some_and(|d| (d as f32) < 80.0 * s.scale * s.ctx.zoom.max(1.0))
    }

    fn power_changed(&mut self) {
        self.power();
        if matches!(self.panel(), Some(What::Quick(_))) {
            jobs::power(&self.link, None);
            let _ = self.to.light.send(power::Cmd::Refresh);
        }
    }
    fn power(&mut self) {
        let b = power::battery();
        if b != self.st.battery {
            self.st.battery = b;
            self.dirty |= topic::POWER;
        }
    }
    /// Give the time since the last look to the app that was in front, unless nobody was there.
    fn screen_time(&mut self) {
        let now = util::now();
        let secs = now - self.used.1;
        self.used.1 = now;
        if self.visible && (1..=300).contains(&secs) && util::idle_seconds() < 180 && !self.used.0.is_empty() {
            let id = self.used.0.clone();
            self.st.screen.add(self.st.today(), &id, secs);
            self.unsaved.screen = true;
            self.after(Tick::Save, 60_000);
            self.dirty |= topic::SCREEN;
        }
    }

    // Panels.

    pub fn panel(&self) -> Option<&What> {
        self.shown.panel.as_ref().map(|p| &p.what)
    }

    pub fn stop_peek(&mut self) {
        if self.peek_hover != PeekHover::Idle {
            self.cancel(Tick::Peek);
            self.peek_hover = PeekHover::Idle;
            self.peek.end();
        }
    }

    /// Hit-test again on Tick: the pointer may be still while the list changes underneath it.
    pub fn track_peek(&mut self) {
        use PeekHover::*;
        if !self.st.cfg.bar.peek || self.run.hands_off || !self.visible || self.ending || self.quit
            || self.shown.menu.is_some() || self.tray_menu.is_some() || self.taking.is_some()
            || !matches!(self.grab, crate::input::Grab::None)
        {
            return self.stop_peek();
        }
        let Some(p) = self.shown.panel.as_ref().filter(|p| matches!(p.what, What::Windows(_))) else { return self.stop_peek() };
        let Some(s) = self.screen(p.monitor) else { return self.stop_peek() };
        if self.covered.contains(&p.monitor) || self.pointer.is_none_or(|(w, ..)| w != s.input) {
            return self.stop_peek();
        }
        let (x, y) = self.pointer();
        let (x, y) = s.point(x - s.m.x, y - s.m.y);
        let Some((Slot::Pop, place)) = s.hit(&self.st, x, y) else { return self.stop_peek() };
        let picture = match place.and_then(|place| s.spot(Slot::Pop, place)) {
            Some((spot, r)) => match spot.act {
                Act::Window(h) if crate::views::widgets::preview_picture(r).contains(x, y) => Some(h),
                Act::Window(_) => None,
                _ => return self.stop_peek(),
            },
            None => None,
        };
        let caller = s.show;
        let next = self.peek_hover.next(picture, Instant::now());
        // Movement within one picture needn't query DWM at mouse report rate.
        // The scheduled tick is removed before it calls us.
        if next == self.peek_hover && self.waiting(Tick::Peek) {
            return;
        }
        match next {
            Show(h) => {
                let Some(w) = self.st.wins.iter().find(|w| w.hwnd == h) else { return self.stop_peek() };
                if self.covered.contains(&w.monitor) || wins::fullscreen(wins::foreground()).is_some_and(|m| m == p.monitor || m == w.monitor) {
                    return self.stop_peek();
                }
                if self.peek_hover != next {
                    if !self.peek.show(h, caller) {
                        self.peek_hover = Failed(h);
                        return self.cancel(Tick::Peek);
                    }
                } else if !wins::exists(h) || wins::hung(h) {
                    return self.stop_peek();
                }
                self.after(Tick::Peek, 100);
            }
            Rest(_, until) => self.at(Tick::Peek, until),
            _ => {
                self.peek.end();
                self.cancel(Tick::Peek);
            }
        }
        self.peek_hover = next;
    }

    /// The screen to open something on when nobody said which.
    pub fn here(&self) -> isize {
        let (x, y) = util::cursor();
        let m = util::monitor_at(x, y);
        if self.screens.iter().any(|s| s.m.id == m) {
            m
        } else {
            self.st.monitor
        }
    }
    /// The screen where the user is working: the foreground window's screen, or else the pointer's.
    pub fn working(&self) -> isize {
        let front = wins::foreground();
        let own = self.screens.iter().find(|s| s.owns_window(front)).map(|s| s.m.id);
        let active = own.or_else(|| wins::window_monitor(front));
        let all: Vec<isize> = self.screens.iter().map(|s| s.m.id).collect();
        choose_screen(active, self.here(), &all, self.st.monitor)
    }
    /// What opens in Start next grows out of the place that was clicked, or goes back into it.
    pub fn opens(&mut self, at: &crate::acts::At, deeper: bool) {
        let Some(r) = self.screen(at.monitor).and_then(|s| s.surface(at.slot)).map(|s| s.rect) else { return };
        if deeper {
            self.st.nest = (at.from.cx() - r.x, at.from.cy() - r.y);
        }
        self.st.opens.set(Some((self.st.nest, deeper)));
    }
    pub fn screen(&self, id: isize) -> Option<&Overlay> {
        self.screens.iter().find(|s| s.m.id == id)
    }

    fn back_to_cards(&mut self) {
        if self.shown.menu.is_none() && matches!(self.settings_page(), Some(Page::Island(_))) {
            self.open(What::Settings(Page::Islands), None, None);
        }
    }

    /// The settings open in the middle of the screen and stay there until they are closed.
    fn open_desk(&mut self, what: What, monitor: Option<isize>) {
        self.finish_colour_drag();
        let at = |p: &Option<Panel>| p.as_ref().map(|p| p.monitor);
        let monitor = monitor.or(at(&self.shown.desk)).or(at(&self.shown.panel)).filter(|m| self.screen(*m).is_some()).unwrap_or_else(|| self.here());
        self.fold();
        if self.st.island_replying() {
            self.cancel_reply_quiet();
        }
        self.cancel(Tick::Unhover);
        self.set_field(None);
        if self.shown.desk.is_none() {
            self.refresh_taskbar_gap();
            (self.st.kept, self.st.saved) = (Some(self.st.cfg.clone()), false);
            self.st.undo.clear();
            self.st.settings_view = Default::default();
        }
        let previous = self.settings_page();
        self.st.settings_view.own_colour = None;
        if previous.is_some_and(|p| what != What::Settings(p)) {
            self.st.gentle = true;
        }
        if matches!(what, What::Settings(Page::Island(_))) {
            // A link from Services has no card position to go back to.
            self.st.settings_view.cards_scroll = if previous == Some(Page::Islands) && self.st.draft(Field::FindSetting).is_empty() {
                self.shown.desk.as_ref().and_then(|p| self.screen(p.monitor))
                    .and_then(|s| s.surface(Slot::Desk)).map_or(0.0, |s| s.page.scrolled())
            } else { 0.0 };
        }
        self.st.settings_view.restore_cards.set(matches!(previous, Some(Page::Island(_))) && what == What::Settings(Page::Islands));
        self.st.drafts.insert(Field::FindSetting, TextBox::default());
        self.st.find.target.set(None);
        self.st.find.reveal.set(false);
        self.st.settings_view.reveal_fold.set(None);
        self.st.settings_view.fold_revealed.set(false);
        let fresh = self.shown.desk.as_ref().is_none_or(|p| p.what != what);
        if fresh {
            self.st.settings_from = None;
            self.st.language_choices = false;
        }
        if self.shown.desk.as_ref().is_some_and(|p| p.monitor != monitor) {
            self.shown.desk_at = None;
        }
        self.shown.desk = Some(Panel::new(what.clone(), monitor, Rect::default()));
        self.desk_left = false;
        if fresh {
            self.prepare(&what);
        }
        self.dirty |= topic::VIEW;
        self.take_keyboard(monitor);
    }
    /// The settings are to be closed. What was only tried out needs an answer first: it is asked at the cross.
    pub fn leave_desk(&mut self) {
        self.finish_colour_drag();
        self.set_field(None);
        let Some(monitor) = self.shown.desk.as_ref().map(|p| p.monitor) else { return };
        if !self.st.unsaved() {
            return self.close_desk();
        }
        // It is asked where it can be seen.
        if !self.run.hands_off {
            if let Some(s) = self.screen(monitor) {
                win::reveal_settings(s.settings_hwnd);
            }
        }
        let (id, from) = self.desk_cross(monitor).unwrap_or((monitor, Rect::default()));
        self.open_menu(What::Menu(Menu::Unsaved), id, from);
    }
    /// The cross of the settings: the screen it is on, and where.
    fn desk_cross(&self, monitor: isize) -> Option<(isize, Rect)> {
        let s = self.screen(monitor)?;
        let (_, r) = s.surface(Slot::Desk)?.page.out.spots.iter().find(|x| matches!(x.act, Act::Close)).map(|x| ((), x.r))?;
        let a = s.desk_screen_rect(r);
        let t = self.screens.iter().find(|s| {
            let m = &s.m;
            (m.x..m.x + m.w).contains(&(a.cx() as i32)) && (m.y..m.y + m.h).contains(&(a.cy() as i32))
        })?;
        let k = t.scale;
        Some((t.m.id, rect((a.x - t.m.x as f32) / k, (a.y - t.m.y as f32) / k, a.w / k, a.h / k)))
    }
    pub fn close_desk(&mut self) {
        self.finish_colour_drag();
        self.set_field(None);
        self.st.settings_view.own_colour = None;
        self.set_recording(None);
        self.st.kept = None;
        self.st.undo.clear();
        self.st.language_choices = false;
        self.st.edit_screen = None;
        self.st.edit_set = None;
        self.st.pick_set_app = false;
        self.st.set_note.clear();
        if self.shown.desk.take().is_none() {
            return;
        }
        self.close_menu();
        self.shown.tip = None;
        self.focus = None;
        self.over_desk = false;
        self.dirty |= topic::VIEW;
        self.later(Tick::Trim, 5000);
        if self.shown.panel.is_none() {
            self.hand_back();
        }
    }
    /// Keep what was changed in the settings.
    pub fn keep_changes(&mut self) {
        self.finish_colour_drag();
        self.set_field(None);
        if self.st.kept.is_some() {
            (self.st.kept, self.st.saved) = (Some(self.st.cfg.clone()), true);
        }
        self.unsaved.config = true;
        self.save();
        self.dirty |= topic::VIEW;
    }
    /// Put back what it was like before.
    pub fn undo_changes(&mut self) {
        if let Some(k) = self.st.kept.take() {
            self.set(|c| *c = k);
        }
    }
    fn ours(&self, h: isize) -> bool {
        self.screens.iter().any(|s| s.owns_window(h))
    }
    /// Close what is open above the settings, and go on there.
    pub fn fold(&mut self) {
        let before = self.before;
        self.close(false);
        self.before = before;
    }
    /// Whether the island reply on `monitor` currently holds keyboard priority over Settings.
    pub fn island_reply_focused_on(&self, monitor: isize) -> bool {
        self.st.replying_on(monitor)
            && (self.shown.desk.is_none()
                || self.st.field == Some(Field::Reply)
                || matches!(self.focus, Some((_, Slot::Bar(Island::Pill), _)))
                || self.desk_left)
    }
    /// Another window took focus while answering on the island:
    /// keep the draft and field while it has text; cancel without sending when empty.
    pub fn leave_island_reply(&mut self) {
        let Some(stage) = self.st.replying.as_ref().filter(|r| matches!(r.where_, ReplyWhere::Island(_))).map(|r| r.stage) else { return };
        self.before = 0;
        match stage {
            ReplyStage::Editing | ReplyStage::Failed => {
                if self.st.draft(Field::Reply).trim().is_empty() {
                    self.cancel_reply_quiet();
                } else if self.st.field == Some(Field::Reply) {
                    self.set_field(None);
                }
            }
            ReplyStage::Sending | ReplyStage::Sent(_) => {}
        }
    }
    /// Take the keyboard, and remember whose it was.
    pub fn take_keyboard(&mut self, monitor: isize) {
        let Some(screen) = self.screen(monitor).filter(|_| !self.run.hands_off) else { return };
        let settings = self.shown.panel.is_none() && self.shown.menu.is_none()
            && !self.island_reply_focused_on(monitor)
            && self.shown.desk.as_ref().is_some_and(|p| p.monitor == monitor);
        let h = if settings { screen.settings_hwnd } else { screen.input };
        let front = wins::foreground();
        self.remember_game(front);
        if self.panel() == Some(&What::Switcher) {
            // Only the delayed switcher gets here. Its list is already frozen,
            // and Start's input window is a tool window excluded from that list.
            if front == 0 || self.mouse_source != front { return; }
            self.switch_focused = true;
        }
        if settings {
            win::reveal_settings(h);
        }
        if front != h {
            if !self.ours(front) {
                self.before = front;
            }
            win::focus(h);
        }
    }
    /// Return it.
    pub fn hand_back(&mut self) {
        self.mouse_watch.stop();
        if self.before != 0 && self.ours(wins::foreground()) && wins::exists(self.before) {
            wins::activate(self.before);
        }
        self.before = 0;
    }

    pub fn clear_app_volume(&mut self) {
        self.app_volume_at = None;
        if self.st.app_volume.take().is_some() | self.shown.app_volume.take().is_some() {
            self.dirty |= topic::VIEW;
        }
    }
    /// Open a panel. `from`: what it belongs to; found out when not given.
    pub fn open(&mut self, what: What, monitor: Option<isize>, from: Option<Rect>) {
        self.clear_app_volume();
        // Whoever opens something else does not press a new shortcut any more. Its keys would be missing there.
        self.set_recording(None);
        if matches!(what, What::Settings(_)) {
            return self.open_desk(what, monitor);
        }
        self.clear_tray_menu();
        self.close_menu();
        self.cancel(Tick::Unhover);
        // A screen that has just lost its bar cannot show anything.
        let monitor = monitor.filter(|m| self.screen(*m).is_some()).unwrap_or_else(|| match &self.shown.panel {
            Some(p) => p.monitor,
            None => self.here(),
        });
        let island = match &what {
            What::Start if self.st.cfg.bar.floating_panels => Island::Apps,
            What::Windows(_) | What::Widget(Island::Apps) => Island::Apps,
            w => crate::overlay::panel_owner(&self.st, w).unwrap_or(Island::Pill),
        };
        let from = from.or_else(|| {
            let s = self.screen(monitor)?;
            if !self.st.cfg.bar.floating_panels || crate::overlay::panel_owner(&self.st, &what).is_none() {
                return s.island(island).or_else(|| s.island(Island::Pill)).or_else(|| Some(s.middle()));
            }
            // Keyboard shortcuts and deeper Quick settings pages use the same button as a click.
            let target = if matches!(what, What::Quick(_)) { &What::Quick(Quick::Main) } else { &what };
            let Some(bar) = s.surface(Slot::Bar(island)).or_else(|| s.surface(Slot::Bar(Island::Pill))) else { return Some(s.middle()) };
            let button = bar.page.out.spots.iter().find(|b| matches!(&b.act, Act::Toggle(w) if w == target));
            Some(button.map_or(bar.rect, |b| bar.outer(b.r)))
        });
        let fresh = self.panel() != Some(&what);
        let was = std::mem::take(&mut self.soft);
        if was || self.shown.panel.is_none() {
            self.over_desk = self.shown.desk.is_some() && self.ours(wins::foreground());
        }
        self.put_up(what.clone(), monitor, from.unwrap_or(rect(0.0, 0.0, 0.0, 0.0)));
        self.passing = None;
        self.shown.tip = None;
        self.st.monitor = monitor;
        self.focus = None;
        self.set_field(None);
        if fresh {
            self.switch_cursor = matches!(what, What::Switcher).then(|| self.pointer());
        }
        if fresh || was || what == What::Notes {
            self.prepare(&what);
        }
        if self.viewing_notes() {
            self.mark_notes_seen();
        }
        self.dirty |= topic::VIEW;
        self.switch_focused = false;
        self.take_keyboard(monitor);
    }
    fn put_up(&mut self, what: What, monitor: isize, from: Rect) {
        if what != What::Home || self.st.island_replying() {
            self.cancel_reply_quiet();
        }
        self.stop_peek();
        if self.panel() == Some(&What::Notes) && what != What::Notes {
            self.leave_note();
        }
        let mut p = Panel::new(what, monitor, from);
        p.grows = crate::overlay::grows_from(&self.st, &p.what);
        p.hosts = crate::overlay::hosted_by(&self.st, &p.what);
        // From one page of Quick settings to another it stays where it is.
        if let Some(old) = self.shown.panel.as_ref().filter(|o| o.monitor == monitor && matches!((&o.what, &p.what), (What::Quick(_), What::Quick(_)))) {
            (p.grows, p.hosts) = (old.grows, old.hosts);
        }
        if let Some(s) = self.screen(monitor) {
            p.hold(s.resting());
        }
        self.shown.panel = Some(p);
    }
    /// Open by pointing: no keyboard, and it leaves with the pointer.
    pub fn open_soft(&mut self, what: What, monitor: isize, from: Rect) {
        self.put_up(what, monitor, from);
        self.shown.tip = None;
        self.soft = true;
        self.dirty |= topic::VIEW;
    }
    /// Have ready what a panel is going to show.
    fn prepare(&mut self, w: &What) {
        (self.st.mixer, self.st.outputs) = (false, false);
        let watch = matches!(w, What::Quick(Quick::Sound) | What::Widget(Island::Sound));
        let _ = self.to.audio.send(audio::Cmd::Watch(watch));
        match w {
            What::Start => {
                self.st.drafts.insert(Field::Search, TextBox::default());
                self.st.drafts.remove(&Field::FolderName);
                (self.st.results, self.st.selected) = (vec![], 0);
                self.st.search_recents = false;
                self.st.folder = None;
                self.st.renaming_folder = None;
                self.st.folder_error = None;
                self.st.pin_preview = None;
                self.st.pin_drop = None;
                self.st.folder_preview = None;
                self.st.pin_land.set(None);
                self.st.ungrouping.take();
                self.st.pin_out.set(None);
                self.st.pin_melt = None;
                self.st.pin_appear.set(None);
                self.st.pin_from_grid = false;
                self.st.closing_folder.set(None);
                self.st.cargo_instant.set(false);
                self.st.letters = false;
                self.st.jump.set(None);
                self.st.start_pins_scroll.set(0.0);
                self.sync_recents_pointer = false;
                self.set_field(Some(Field::Search));
                self.refresh_apps();
                if self.st.cfg.search.recent {
                    jobs::recent(&self.link);
                }
            }
            What::Notes => self.open_notes(),
            What::Clips => self.open_clips(),
            What::Home => {
                self.st.event_calendar = false;
                self.st.day = self.st.today();
                self.look_at_clocks();
            }
            What::Quick(q) => {
                jobs::power(&self.link, None);
                let _ = self.to.light.send(power::Cmd::Refresh);
                match q {
                    Quick::Wifi | Quick::Bluetooth => {
                        self.forget_password();
                        self.after(Tick::Rescan, 0);
                    }
                    Quick::Main => {
                        let _ = self.to.net.send(net::Cmd::Refresh);
                    }
                    _ => {}
                }
            }
            What::Update if self.st.update.release.is_none() => self.look_for_update(),
            What::Widget(Island::Wallpaper) => jobs::wallpapers(&self.link),
            What::Widget(Island::Folder) => {
                self.st.folder_path = self.st.bar_folder_root();
                self.st.folder_items.clear();
                self.st.folder_exists = true;
                self.st.folder_loading = true;
                jobs::folder(&self.link, self.st.folder_path.clone());
            }
            What::Widget(Island::Ai) => self.after(Tick::Limits, 0),
            What::Widget(Island::ScreenTime) => {
                self.st.screen_day = 0;
                self.screen_time();
            }
            What::Widget(Island::Memory | Island::Cpu | Island::Gpu | Island::Disk | Island::Network) => {
                self.st.top.clear();
                self.later(Tick::Stats, 0);
            }
            What::Settings(_) => {
                let c = &self.st.cfg;
                for (f, t) in [(Field::Name, &c.general.name), (Field::Font, &c.look.font), (Field::Github, &c.feeds.github)] {
                    self.st.drafts.insert(f, TextBox::new(t));
                }
                if !(self.run.trial && self.st.first_launch) {
                    self.st.autostart = crate::install::autostart();
                }
                self.st.claude_ready = crate::install::claude_ready();
                if !self.run.hands_off {
                    self.st.has_wt = util::has_windows_terminal();
                }
            }
            _ => {}
        }
    }
    /// Close what is open. `back`: return the keyboard to whoever had it.
    pub fn close(&mut self, back: bool) {
        self.stop_peek();
        self.clear_tray_menu();
        self.close_menu();
        self.shown.tip = None;
        let Some(p) = self.shown.panel.take() else { return };
        if self.shown.cargo.is_none() {
            self.mouse_watch.stop();
        }
        if p.what == What::Switcher && std::mem::take(&mut self.switch_focused) {
            self.clear_switch();
        }
        if p.what == What::Notes { self.leave_note(); }
        if p.what == What::Clips { self.st.qr_item = None; }
        if self.st.home_replying() {
            self.cancel_reply_quiet();
        }
        // What only passed by over the settings leaves the field in use there alone.
        if !self.soft || self.shown.desk.is_none() {
            self.commit_field();
            self.set_field(None);
        }
        if p.what == What::Start {
            self.cancel(Tick::PinBack);
            self.cancel(Tick::PinFolder);
            self.st.renaming_folder = None;
            self.st.folder_error = None;
            self.st.pin_preview = None;
            self.st.pin_drop = None;
            self.st.folder_preview = None;
            self.st.pin_land.set(None);
            self.st.ungrouping.take();
            self.st.pin_out.set(None);
            self.st.pin_melt = None;
            self.st.pin_appear.set(None);
            self.st.pin_from_grid = false;
            self.st.closing_folder.set(None);
            self.st.cargo_instant.set(false);
            self.st.drafts.remove(&Field::FolderName);
        }
        self.forget_password();
        if matches!(p.what, What::Welcome(_)) && !self.st.trial && !self.st.cfg.general.welcomed {
            self.set(|c| c.general.welcomed = true);
        }
        let _ = self.to.audio.send(audio::Cmd::Watch(false));
        self.focus = None;
        self.soft = false;
        self.switch_cursor = None;
        self.dirty |= topic::VIEW;
        self.later(Tick::Trim, 5000);
        if std::mem::take(&mut self.over_desk) && self.shown.desk.is_some() {
            return;
        }
        if back {
            self.hand_back();
        }
        self.before = 0;
    }
    pub fn forget_password(&mut self) {
        self.st.wifi_ask = None;
        self.st.drafts.remove(&Field::WifiPassword);
    }
    pub fn close_menu(&mut self) {
        if self.shown.menu.take().is_some() {
            if !crate::pointer::needed(&self.shown, self.desk_left) {
                self.mouse_watch.stop();
            }
            self.focus = None;
            self.dirty |= topic::VIEW;
        }
    }
    pub fn open_menu(&mut self, what: What, monitor: isize, from: Rect) {
        if matches!(what, What::Menu(Menu::System)) && !self.run.hands_off {
            self.st.has_wt = util::has_windows_terminal();
        }
        self.stop_peek();
        self.clear_app_volume();
        self.clear_tray_menu();
        self.shown.tip = None;
        self.cancel(Tick::Tip);
        self.focus = None;
        let mut menu = Panel::new(what, monitor, from);
        if let Some(s) = self.screen(monitor).filter(|_| from.w > 0.0 && from.h > 0.0) {
            menu.hold(s.resting());
        }
        self.shown.menu = Some(menu);
        self.dirty |= topic::VIEW;
        if !self.run.hands_off {
            if let Some(h) = self.screen(monitor).map(|s| s.input) {
                let front = wins::foreground();
                if front != h {
                    self.before = front;
                    self.remember_game(front);
                    win::focus(h);
                }
            }
        }
    }
    /// Whether this is already open, in any of its variants.
    pub fn is_open(&self, w: &What, monitor: isize) -> bool {
        self.shown.panel.as_ref().is_some_and(|p| p.monitor == monitor && (p.what == *w || matches!((&p.what, w), (What::Quick(_), What::Quick(_)))))
    }

    // Things that happen to the user.

    /// Whether the Notifications tab of the Home panel is currently on screen.
    pub fn viewing_notes(&self) -> bool {
        // Without that tab there is nothing more to look at than the panel itself.
        self.panel() == Some(&What::Home) && (crate::views::home::tab(&self.st) == Some(Tab::Notes) || !self.st.cfg.home.notifications)
    }
    pub fn mark_notes_seen(&mut self) {
        if self.st.unseen.clear() {
            self.dirty |= topic::NOTES;
        }
    }

    fn notes(&mut self, e: notify::Event) {
        match e {
            notify::Event::Denied => {
                self.st.notes_denied = true;
                self.st.unseen.clear();
            }
            // Told, and in front of everything: nothing left to do.
            notify::Event::Opened(n, ok) => {
                if !ok || !self.sender_in_front(&n) {
                    self.show_sender(&n);
                }
            }
            notify::Event::Replied(id, ok) => {
                let Some(where_) = self.st.replying.as_ref().filter(|r| r.note.id == id && r.stage == ReplyStage::Sending).map(|r| r.where_) else { return };
                let same = self.st.replying.as_ref().is_some_and(|r| self.st.notes.contains(&r.note));
                match where_ {
                    ReplyWhere::Island(_) => {
                        if ok {
                            if same {
                                self.dismiss(id);
                            }
                            self.st.drafts.remove(&Field::Reply);
                            if let Some(r) = self.st.replying.as_mut() {
                                r.stage = ReplyStage::Sent(Instant::now() + Duration::from_secs(2));
                            }
                            if self.shown.panel.is_none() && self.shown.menu.is_none() {
                                self.hand_back();
                            }
                            self.st.gentle = true;
                            crate::uia::announce(self, tr("Sent"));
                        } else if !self.st.cfg.alerts.reply {
                            self.cancel_reply();
                            self.say(tr("Could not be sent, open the program"), "");
                        } else {
                            if let Some(r) = self.st.replying.as_mut() {
                                r.stage = ReplyStage::Failed;
                            }
                            self.st.gentle = true;
                            if self.shown.panel.is_none() && self.st.ringing.is_none() && (self.active || self.ours(wins::foreground()) || self.run.hands_off || cfg!(test)) {
                                self.show_focus(None);
                                self.set_field(Some(Field::Reply));
                            }
                            crate::uia::announce(self, tr("Could not be sent, open the program"));
                        }
                        self.dirty |= topic::PILL | topic::VIEW;
                    }
                    ReplyWhere::Home => {
                        let here = self.st.tab == Tab::Notes && self.shown.panel.as_ref().is_some_and(|p| p.what == What::Home);
                        if let Some(r) = self.st.replying.as_mut() {
                            r.stage = if ok { ReplyStage::Editing } else { ReplyStage::Failed };
                        }
                        if ok {
                            self.cancel_reply_quiet();
                            if same {
                                self.dismiss(id);
                            }
                            if here {
                                self.st.sent_until = Some(Instant::now() + Duration::from_secs(2));
                                crate::uia::announce(self, tr("Sent"));
                            } else {
                                self.say(tr("Sent"), "");
                            }
                        } else if !self.st.cfg.alerts.reply {
                            self.cancel_reply_quiet();
                            self.say(tr("Could not be sent, open the program"), "");
                        } else if here {
                            self.show_focus(None);
                            self.set_field(Some(Field::Reply));
                            crate::uia::announce(self, tr("Could not be sent, open the program"));
                        } else {
                            self.say(tr("Could not be sent, open the program"), "");
                        }
                    }
                }
            }
            notify::Event::All(v, new) => {
                self.st.notes_denied = false;
                self.st.notes = v;
                let present: Vec<u32> = self.st.notes.iter().filter(|n| !self.st.cfg.alerts.muted.contains(&n.aumid)).map(|n| n.id).collect();
                self.st.unseen.retain_present(&present);
                // Pictures of people go when their messages do.
                let notes = &self.st.notes;
                self.st.icons.borrow_mut().retain(|k, _| k.strip_prefix(FACE).is_none_or(|p| notes.iter().any(|n| n.face.as_ref().is_some_and(|f| f.path == p))));
                let fresh: Vec<_> = self.st.notes.iter().filter(|n| new.contains(&n.id) && !self.st.cfg.alerts.muted.contains(&n.aumid)).cloned().collect();
                for n in fresh.into_iter().rev() {
                    self.toast(n);
                }
            }
        }
        self.dirty |= topic::NOTES;
    }
    pub fn quiet(&self) -> bool {
        self.st.cfg.alerts.do_not_disturb || self.st.timer.as_ref().is_some_and(|t| t.focus && t.paused.is_none())
    }
    /// Let the pill say something.
    pub fn toast(&mut self, n: notify::Note) {
        // The same thing said twice: by a program and by the phone, or as a balloon that Windows
        // turns into a notification.
        let text = format!("{}\n{}", n.title, n.body);
        let again = self.said.0 == text && self.said.1.elapsed() < Duration::from_secs(4);
        self.said = (text, Instant::now());
        if again || self.told_by_shot(&n.aumid) {
            return;
        }
        // The agents of T3 Code are told about by `agents`, which knows the thread.
        if self.st.cfg.alerts.agents != Agents::Off && self.st.t3().is_some_and(|a| a.id == self.st.sender(&n)) {
            return;
        }
        let secs = Duration::from_secs(self.st.cfg.alerts.seconds as u64);
        if self.st.cfg.alerts.codes {
            if let Some(d) = smooth_core::codes::find(&format!("{}\n{}", n.title, n.body)) {
                let from = if n.title.is_empty() { n.app.clone() } else { n.title.clone() };
                self.keep(StashKind::Code { code: d.clone(), from: from.clone() });
                self.st.code = Some(Code { digits: d, from, copied: false, until: Instant::now() + CODE });
                self.dirty |= topic::PILL;
                return;
            }
        }
        if n.id != 0 && !self.viewing_notes() && self.st.unseen.arrive(n.id) {
            self.dirty |= topic::NOTES;
        }
        if self.st.cfg.alerts.in_pill && !self.quiet() {
            self.st.toast = Some(Toast::new(n, Instant::now(), secs, To::Sender));
            self.dirty |= topic::NOTES;
        }
    }
    /// A message of our own.
    pub fn say(&mut self, title: &str, body: &str) {
        let n = notify::Note { id: 0, app: smooth_core::NAME.into(), aumid: String::new(), program: String::new(), title: title.into(), body: body.into(), at: util::now(), face: None, link: None, reply: None };
        self.st.toast = Some(Toast::new(n, Instant::now(), Duration::from_secs(self.st.cfg.alerts.seconds as u64), To::Sender));
        crate::uia::announce(self, &format!("{title} {body}"));
        self.dirty |= topic::NOTES;
    }
    /// Whether the tray icons are shown in a panel, which has the keyboard. On the bar they leave it where it is.
    fn tray_in_panel(&self) -> bool {
        self.panel() == Some(&What::Quick(Quick::Main))
    }
    /// A tray app can only take focus for its menu if the foreground app grants it. Until the menu is gone the bar stays
    /// below it.
    pub fn begin_tray_menu(&mut self, input: isize, window: isize, pid: u32) {
        self.stop_peek();
        if pid == 0 || self.run.hands_off {
            return;
        }
        let panel = self.tray_in_panel();
        if panel && wins::foreground() != input {
            win::focus(input);
        }
        self.tray_menu = Some(TrayMenu { window, pid, input, focus: MenuFocus::Waiting });
        self.dirty |= topic::VIEW;
        // On the bar nothing waits to be closed, so a slow program may take its time.
        self.later(Tick::TrayMenu, if panel { 500 } else { 3000 });
    }

    pub fn resume_tray_input(&mut self, input: isize) {
        if !self.run.hands_off && self.tray_in_panel() && self.tray_menu.as_ref().is_some_and(|menu| menu.input == input) && wins::foreground() != input {
            win::focus(input);
        }
    }

    pub fn clear_tray_menu(&mut self) {
        self.tray_menu = None;
        self.dirty |= topic::VIEW;
        self.cancel(Tick::TrayMenu);
    }

    fn tray_foreground(&mut self, settled: bool) {
        let Some(menu) = &mut self.tray_menu else { return };
        let front = wins::foreground();
        let foreground = if front == menu.input {
            Foreground::Panel
        } else if wins::pid(util::hwnd(front)) == menu.pid {
            Foreground::Owner
        } else {
            Foreground::Elsewhere
        };
        match menu.focus.change(foreground, settled, wins::exists(menu.window)) {
            tray_menu::Action::KeepWaiting => {}
            tray_menu::Action::TrackOwner => {
                menu.focus = MenuFocus::App;
                self.cancel(Tick::TrayMenu);
            }
            tray_menu::Action::WaitForExit => self.later(Tick::TrayMenu, 120),
            tray_menu::Action::Clear => self.clear_tray_menu(),
            tray_menu::Action::Close => self.close(false),
            tray_menu::Action::Restore => {
                let input = menu.input;
                self.clear_tray_menu();
                if self.tray_in_panel() {
                    win::focus(input);
                }
            }
        }
    }

    /// The app a message came from, among those there are.
    fn sender_app(&self, n: &notify::Note) -> String {
        let id = self.st.sender(n);
        // The name Discord sends under belongs to no app. When nothing says which Discord it was, the usual one.
        if id == n.aumid && self.st.app(&id).is_none() && crate::official_discord(&n.aumid, &n.program, &n.app) {
            if let Some(a) = self.st.apps.iter().find(|a| a.id.eq_ignore_ascii_case(crate::DISCORD)) {
                return a.id.clone();
            }
        }
        id
    }
    pub fn show_sender(&mut self, n: &notify::Note) {
        if !n.aumid.is_empty() {
            let id = self.sender_app(n);
            self.show(&id);
        }
    }
    fn sender_in_front(&self, n: &notify::Note) -> bool {
        let id = self.sender_app(n);
        self.st.owner.get(&wins::foreground()).is_some_and(|o| *o == id)
    }

    fn tray(&mut self, e: tray::Event) {
        match e {
            tray::Event::Icons(v) => {
                if !self.run.trial && self.st.cfg.general.replace_taskbar && tray::running() {
                    self.st.discord.icons(&self.link, &self.st.tray, &v);
                } else {
                    self.st.discord.stop();
                    self.dirty |= topic::DISCORD;
                }
                self.st.icons.borrow_mut().retain(|k, _| !k.starts_with("tray:"));
                for (i, t) in v.iter().enumerate() {
                    self.st.keep_tray(i, t.image.as_deref());
                }
                self.st.tray = v;
                self.sync_discord();
                self.dirty |= topic::TRAY;
            }
            tray::Event::Marks(v) => {
                if self.st.marks == v {
                    return;
                }
                let shown = self.st.cfg.bar.marks || self.st.cfg.bar.counts;
                let before = shown.then(|| self.st.task_marks());
                self.st.marks = v;
                if !shown {
                    return;
                }
                let after = self.st.task_marks();
                if before.as_ref() != Some(&after) {
                    self.dirty |= topic::MARKS;
                    self.sync_mark_tip();
                }
            }
            tray::Event::Balloon { hwnd, title, body } => {
                let exe = self.st.tray.iter().find(|i| i.hwnd == hwnd).and_then(|i| util::process_path(tray::owner_pid(i))).unwrap_or_default();
                let id = self.st.apps.iter().find(|a| a.target.eq_ignore_ascii_case(&exe)).map_or(exe, |a| a.id.clone());
                if !self.st.cfg.alerts.muted.contains(&id) {
                    let app = self.st.app_name(&id);
                    self.toast(notify::Note { id: 0, app, aumid: id, program: String::new(), title, body, at: util::now(), face: None, link: None, reply: None });
                }
            }
        }
    }
    fn update_devices(&mut self) {
        let mut all = Vec::with_capacity(self.bt_devices.len() + self.other_devices.len());
        all.extend(self.bt_devices.iter().cloned());
        all.extend(self.other_devices.iter().cloned());
        let merged = smooth_core::devices::merge(all);
        if self.st.devices != merged {
            self.st.devices = merged;
            self.dirty |= topic::DEVICES;
        }
        let low = self.device_notices.update(&self.st.devices);
        if !low.is_empty() && !self.quiet() && !self.run.hands_off {
            self.say_device_battery(&low);
        }
    }
    fn say_device_battery(&mut self, low: &[smooth_core::devices::Device]) {
        if low.len() == 1 {
            let d = &low[0];
            let body = format!("{} · {}", tr("Low battery"), crate::views::quick::level_text(d.level));
            self.say(&d.name, &body);
            if let Some(t) = &mut self.st.toast {
                t.to = To::Devices(d.kind);
            }
        } else if !low.is_empty() {
            let body = low
                .iter()
                .map(|d| format!("{} {}", smooth_core::devices::short_name(&d.name), crate::views::quick::level_text(d.level)))
                .collect::<Vec<_>>()
                .join(", ");
            let kind = low.iter().min_by_key(|d| d.level.rank()).map_or(smooth_core::devices::Kind::Other, |d| d.kind);
            self.say(tr("Low battery"), &body);
            if let Some(t) = &mut self.st.toast {
                t.to = To::Devices(kind);
            }
        }
    }
    /// Say when a limit is nearly used up, and when it is back.
    fn limits(&mut self) {
        let now = util::now();
        let seats = usage::seats(&self.st.cfg.ai, &self.st.accounts);
        let mut news = vec![];
        for (p, seat) in self.st.accounts.iter().zip(seats) {
            for w in &p.windows {
                let is = w.current(now);
                let was = self.used_up.insert((p.id.clone(), w.label.clone(), w.length), is.used);
                if let Some(t) = was.and_then(|was| usage::turn(was, is.used)).filter(|_| seat != Seat::Hidden) {
                    news.push((p.name.clone(), t, is));
                }
            }
        }
        if self.st.cfg.ai.warn && !self.quiet() {
            for (name, t, w) in news {
                let what = crate::views::widgets::window_name(&w);
                let limit = |used| crate::views::bar::limit(&self.st.cfg.ai, used);
                match t {
                    Turn::NearlyOut if w.resets_at > now => {
                        self.say(&format!("{name}: {}", tr("limit nearly used up")), &format!("{what}: {}, {} {}", limit(w.used), tr("resets in"), smooth_core::date::span(w.resets_at - now)))
                    }
                    Turn::NearlyOut => self.say(&format!("{name}: {}", tr("limit nearly used up")), &format!("{what}: {}", limit(w.used))),
                    Turn::Fresh => self.say(&format!("{name}: {}", tr("limit is back")), &what),
                }
            }
        }
    }
    /// Agents have moved on. What matters most is told, unless the user is looking at T3 Code anyway.
    fn agents(&mut self, now: Option<Vec<Agent>>) {
        let was = std::mem::replace(&mut self.st.agents, now);
        self.dirty |= topic::APPS | topic::PILL;
        let (Some(was), Some(now)) = (was, &self.st.agents) else { return };
        let mut news = smooth_core::agents::news(&was, now);
        news.retain(|a| a.phase.wanted(self.st.cfg.alerts.agents));
        let Some(a) = news.into_iter().max_by_key(|a| (a.phase.waits(), a.phase == Phase::Failed)).cloned() else { return };
        let app = self.st.t3().map_or(String::new(), |a| a.id.clone());
        let looking = !app.is_empty() && self.st.owner.get(&self.st.active) == Some(&app);
        if looking || self.quiet() {
            return;
        }
        let body = [crate::views::bar::doing(a.phase), a.project.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        self.say(&a.title, &body);
        if let Some(t) = &mut self.st.toast {
            (t.note.app, t.note.aumid, t.to) = ("T3 Code".into(), app, To::Thread(a.id));
        }
    }
    // New versions.

    /// The first moments of this copy. If it is an update, or one that had to be taken back, that is worth a word.
    fn arrived(&mut self) {
        let kept = file("timer.json");
        if kept.exists() {
            let t: KeptTimer = store::load(&kept);
            let _ = std::fs::remove_file(kept);
            if let Some(ms) = t.now(util::now()) {
                let left = Duration::from_millis(ms as u64);
                self.st.timer = Some(Timer { total: t.total, ends: Instant::now() + left, paused: t.paused.then_some(left), focus: t.focus });
            }
        }
        let kept_sw = file("stopwatch.json");
        if kept_sw.exists() {
            let sw: smooth_core::alarms::KeptStopwatch = store::load(&kept_sw);
            let _ = std::fs::remove_file(kept_sw);
            let ms = sw.now_ms(util::now());
            if sw.running || ms > 0 {
                self.st.stopwatch = Stopwatch { elapsed_ms: ms, started: sw.running.then(Instant::now) };
            }
        }
        let was = self.memory.clone();
        let own = Version::own();
        let news = self.memory.begin(own);
        if self.memory != was {
            crate::install::refresh();
            let _ = store::save(&crate::update::memory_file(), &self.memory);
        }
        // Whoever has just updated may ask at once what is new. Otherwise there is no hurry, and maybe no network yet.
        self.after(Tick::Update, if news == Some(News::Updated) { 1000 } else { 40_000 });
        // By then the old copy has seen that this one is well.
        self.after(Tick::Clean, 40_000);
        let own = own.to_string();
        match news {
            Some(News::Updated) => self.say_update(&tr("Smooth Plus is now {}").replace("{}", &own), tr("Click to see what is new")),
            Some(News::Failed(v)) => self.say_update(&tr("Smooth Plus {} did not start").replace("{}", &v), &tr("So this is {} again").replace("{}", &own)),
            None => {}
        }
    }
    /// A word about a version; a click on it shows more.
    fn say_update(&mut self, title: &str, body: &str) {
        self.say(title, body);
        if let Some(t) = &mut self.st.toast {
            t.to = To::Update;
            t.timer.extend(Instant::now(), Duration::from_secs(6));
        }
    }
    pub fn look_for_update(&mut self) {
        if smooth_core::release::OURS && !self.st.update.busy() {
            self.st.update.stage = Stage::Looking;
            self.dirty |= topic::UPDATE;
            crate::update::look(&self.link);
        }
    }
    fn newest(&mut self, a: Answer) {
        let u = &mut self.st.update;
        if u.busy() {
            return;
        }
        let asked = u.stage == Stage::Looking;
        u.stage = Stage::Rest;
        match a {
            Answer::Newest(r) => (u.release, u.looked) = (Some(r), Some(util::local_now())),
            Answer::Nothing => u.looked = Some(util::local_now()),
            Answer::Silence => {
                if asked {
                    u.stage = Stage::Failed(tr("GitHub does not answer").into());
                }
                self.later(Tick::Update, 30 * 60_000);
            }
        }
        self.dirty |= topic::UPDATE;
        // Told once for each version, and not while somebody wants quiet. A later look tells it then.
        let Some(v) = self.st.update.newer().map(|r| r.version) else { return };
        let looking = asked || matches!(self.panel(), Some(What::Update));
        if (looking || !self.quiet() && !self.game) && self.memory.tell(v) {
            let _ = store::save(&crate::update::memory_file(), &self.memory);
            if looking {
                return;
            }
            self.say_update(&tr("Smooth Plus {} is here").replace("{}", &v.to_string()), tr("Click to see what is new"));
        }
    }
    /// A timer and stopwatch go on in the next copy.
    fn keep_timer(&self) {
        if let Some(t) = &self.st.timer {
            let t = KeptTimer { total: t.total, left: t.left().as_millis() as i64, at: util::now(), paused: t.paused.is_some(), focus: t.focus };
            let _ = store::save(&file("timer.json"), &t);
        }
        if self.st.stopwatch.active() {
            let sw = smooth_core::alarms::KeptStopwatch {
                elapsed_ms: self.st.stopwatch.elapsed().as_millis() as u64,
                at: util::now(),
                running: self.st.stopwatch.running(),
            };
            let _ = store::save(&file("stopwatch.json"), &sw);
        }
    }

    pub fn alarms_changed(&mut self) {
        self.unsaved.alarms = true;
        self.after(Tick::Save, 400);
        self.dirty |= topic::TIMER | topic::PILL | topic::VIEW;
    }

    fn event_blocked(&self) -> bool {
        self.st.ringing.is_some() || self.st.answering() || !self.visible
            || self.st.toast.as_ref().is_some_and(|t| t.timer.active(Instant::now()))
    }

    fn event_reminder(&mut self) {
        use smooth_core::{date, event_reminders};
        self.event_pending = false;
        let utc = util::now();
        let old = self.event_seen.len();
        let cutoff = util::to_local(utc) - 7 * date::DAY;
        self.event_seen.retain(|_, start| *start >= cutoff);
        if self.event_seen.len() != old && !self.run.hands_off {
            self.unsaved.reminders = true;
            self.after(Tick::Save, 0);
        }
        let minutes = self.st.cfg.home.event_reminder;
        let Some(r) = event_reminders::next(&self.st.events, &self.st.own, &self.event_seen, minutes, utc, &util::to_local) else { return };
        if r.delay > 0 {
            self.after(Tick::EventReminder, r.delay.min(400 * date::DAY) as u64 * 1000);
            return;
        }
        if self.event_blocked() {
            self.event_pending = true;
            return;
        }
        self.event_seen.insert(r.key, r.start);
        if !self.quiet() && !self.game && self.st.cfg.alerts.in_pill {
            let title: String = r.title.chars().take(120).collect();
            let body = event_reminders::body(r.start, r.left, r.all_day, r.place, self.st.h24());
            let to = To::Event(date::Date::of(r.start), r.link.map(str::to_owned));
            self.say(if title.is_empty() { tr("Calendar") } else { &title }, &body);
            if let Some(t) = &mut self.st.toast { t.to = to; }
            self.dirty |= topic::PILL;
        }
        if !self.run.hands_off {
            self.unsaved.reminders = true;
            self.after(Tick::Save, 0);
        }
        self.after(Tick::EventReminder, 0);
    }

    fn check_alarms(&mut self) {
        let local_now = util::local_now();
        self.st.now = local_now;
        if let Some(t) = self.st.alarms.due(local_now) {
            self.st.ring_next.push(Ringing { id: t.id, hour: t.hour, minute: t.minute, label: t.label, since: Instant::now() });
            self.unsaved.alarms = true;
            self.after(Tick::Save, 400);
        }
        if self.st.ring_next.is_empty() { self.remind_note(local_now); }
        // One at a time. One that nobody has turned off and that has gone quiet makes room for the next.
        match &self.st.ringing {
            _ if self.st.ring_next.is_empty() => return,
            Some(r) if r.since.elapsed().as_secs() <= 300 => return,
            Some(r) => self.st.alarms.dismiss(r.id),
            None => {}
        }
        self.st.ringing = Some(Ringing { since: Instant::now(), ..self.st.ring_next.remove(0) });
        if self.st.island_replying() && self.st.field == Some(Field::Reply) {
            self.set_field(None);
        }
        if !self.run.hands_off {
            unsafe {
                let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONEXCLAMATION);
            }
        }
        self.unsaved.alarms = true;
        self.after(Tick::Save, 400);
        self.dirty |= topic::TIMER | topic::PILL | topic::VIEW;
        self.look_around();
    }

    pub fn dismiss_alarm(&mut self) {
        let Some(r) = self.st.ringing.take() else { return };
        self.st.alarms.dismiss(r.id);
        self.cancel(Tick::Second);
        self.alarms_changed();
        self.check_alarms();
        self.resume_island_reply_after_alarm();
        self.look_around();
    }

    pub fn snooze_alarm(&mut self) {
        let Some(r) = self.st.ringing.take() else { return };
        let mins = self.st.cfg.home.alarm_snooze.clamp(1, 60);
        let local_now = util::local_now();
        self.st.alarms.snooze(r.id, r.hour, r.minute, r.label.clone(), local_now, mins);
        self.cancel(Tick::Second);
        self.alarms_changed();
        let title = if r.label.is_empty() { tr("Alarm").to_string() } else { r.label };
        self.say(&title, &tr("Snoozed for {} min").replace("{}", &mins.to_string()));
        self.check_alarms();
        self.resume_island_reply_after_alarm();
        self.look_around();
    }

    fn resume_island_reply_after_alarm(&mut self) {
        if self.st.ringing.is_some() || self.shown.panel.is_some() {
            return;
        }
        if let Some((ReplyWhere::Island(m), ReplyStage::Editing | ReplyStage::Failed)) = self.st.replying.as_ref().map(|r| (r.where_, r.stage)) {
            self.set_field(Some(Field::Reply));
            self.desk_left = true;
            self.take_keyboard(m);
            self.dirty |= topic::NOTES | topic::PILL | topic::EDIT;
        }
    }

    fn timer_done(&mut self) {
        let Some(t) = self.st.timer.take() else { return };
        unsafe {
            let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK);
        }
        let len = smooth_core::date::exact(t.total);
        self.say(if t.focus { tr("Focus is over") } else { tr("Time is up") }, &len);
        self.dirty |= topic::TIMER;
    }

    // Settings and files.

    fn settings_page(&self) -> Option<Page> {
        match self.shown.desk.as_ref().map(|p| &p.what) {
            Some(What::Settings(p)) => Some(*p),
            _ => None,
        }
    }

    /// Change something in the settings themselves: it shows at once, and is kept with "Save".
    pub fn try_out(&mut self, f: impl FnOnce(&mut Config)) {
        self.try_out_grouped(None, f);
    }
    /// Same as [`Self::try_out`], grouping consecutive edits of the same control into one undo step.
    pub fn try_out_grouped(&mut self, group: Option<UndoGroup>, f: impl FnOnce(&mut Config)) {
        let before = self.st.cfg.clone();
        let kept = self.st.kept.take();
        self.set(f);
        self.st.kept = kept;
        let after = self.st.cfg.clone();
        if before != after {
            self.st.saved = false;
            if let Some(page) = self.settings_page() {
                self.st.undo.record(page, group, before, after, Instant::now());
            }
        }
    }
    /// Undo (`redo == false`) or redo (`redo == true`) one settings step, going to its page if another is open.
    pub fn step_settings(&mut self, redo: bool) {
        self.finish_colour_drag();
        let Some(monitor) = self.shown.desk.as_ref().map(|p| p.monitor) else { return };
        self.set_field(None);
        let next = if redo { self.st.undo.redo(&self.st.cfg) } else { self.st.undo.undo(&self.st.cfg) };
        let Some((target, page)) = next else { return };
        self.set_recording(None);
        self.st.language_choices = false;
        self.acted = Some(Instant::now());
        self.st.gentle = true;
        let kept = self.st.kept.take();
        self.set(|c| *c = target);
        self.st.kept = kept;
        if let Some(hsv) = self.st.settings_view.own_colour {
            let colour = self.st.accent_of(&self.st.cfg.look);
            let look = &self.st.cfg.look;
            if look.custom_accent().is_none() && (look.accent.is_empty() || look.accent != look.own_accent) {
                self.st.settings_view.own_colour = None;
            } else if hsv.colour().hex() != colour.hex() {
                self.st.show_colour(hsv.from_colour(colour));
            }
        }
        self.st.saved = false;
        for (f, t) in [
            (Field::Name, &self.st.cfg.general.name),
            (Field::Font, &self.st.cfg.look.font),
            (Field::Github, &self.st.cfg.feeds.github),
        ] {
            self.st.drafts.insert(f, TextBox::new(t));
        }
        if !self.st.draft(Field::FindSetting).is_empty() {
            self.st.drafts.insert(Field::FindSetting, TextBox::default());
        }
        if self.settings_page() != Some(page) {
            self.open(What::Settings(page), Some(monitor), None);
        }
        self.st.gentle = true;
        self.dirty = topic::ALL;
    }
    /// Change the settings and do whatever follows from the change.
    pub fn set(&mut self, f: impl FnOnce(&mut Config)) {
        let was = self.st.cfg.clone();
        f(&mut self.st.cfg);
        self.st.cfg.repair();
        let now = self.st.cfg.clone();
        if now.look.accent_locked() && self.st.settings_view.own_colour.take().is_some() {
            if self.st.field == Some(Field::ColourCode) { self.st.field = None; }
            self.st.gentle = true;
        }
        if !now.alerts.reply {
            self.cancel_reply();
        }
        if was == now {
            return;
        }
        // Not done in the settings, so it does not wait for "Save" there.
        if let Some(k) = &mut self.st.kept {
            k.also(&was, &now);
        }
        self.unsaved.config = true;
        self.after(Tick::Save, 400);
        if was.look != now.look
            || was.general.language != now.general.language
            || was.bar.per_screen != now.bar.per_screen
            || was.screens != now.screens
            || was.themes != now.themes
        {
            if was.look.font != now.look.font {
                self.gfx.shared.set_family(&now.look.font);
            }
            // The shadow changes softly, and how things move is not to be seen on what stands still, so nothing else
            // is made anew for these.
            let same_visual = |a: &smooth_core::config::Look, b: &smooth_core::config::Look| {
                let smooth_core::config::Look { shadow, shadow_soft, style, speed, pace, bounce, .. } = a.clone();
                smooth_core::config::Look { shadow, shadow_soft, style, speed, pace, bounce, ..b.clone() } == *a
            };
            let lang_changed = was.general.language != now.general.language;
            let changed_screens: Vec<usize> = self
                .screens
                .iter()
                .enumerate()
                .filter(|(_, s)| lang_changed || !same_visual(&was.look_for(&s.m.key), &now.look_for(&s.m.key)))
                .map(|(i, _)| i)
                .collect();
            let any_glass = was.look.glass != now.look.glass
                || self.screens.iter().any(|s| was.look_for(&s.m.key).glass != now.look_for(&s.m.key).glass);
            let any_theme = was.look.design != now.look.design
                || was.look.theme != now.look.theme
                || was.look.colour_glass != now.look.colour_glass
                || was.look.settings_skin != now.look.settings_skin
                || self.screens.iter().any(|s| {
                    let (a, b) = (was.look_for(&s.m.key), now.look_for(&s.m.key));
                    a.design != b.design || a.theme != b.theme || a.colour_glass != b.colour_glass || a.settings_skin != b.settings_skin
                });
            let visual_changed = lang_changed || !same_visual(&was.look, &now.look) || !changed_screens.is_empty();
            self.look();
            let time = if self.clicked() { self.motion.bloom() } else { Duration::ZERO };
            for s in &mut self.screens {
                let (a, b) = (was.look_for(&s.m.key), now.look_for(&s.m.key));
                if a.settings_skin != b.settings_skin {
                    s.changing_theme = true;
                }
                if a.shadow_soft != b.shadow_soft {
                    s.soften(&self.st, time);
                }
                if a.shadow != b.shadow {
                    s.shade(b.shadow, self.motion.bloom());
                }
            }
            if visual_changed {
                if any_glass {
                    self.wallpaper();
                }
                // Keep the live palette and the open fold in place even after a long drag.
                if self.clicked() || any_theme || self.st.finger.is_some_and(|f| f.colour.is_some()) {
                    // The glass and what is on it change together.
                    self.st.gentle = true;
                    if changed_screens.len() == self.screens.len() {
                        self.restyle();
                    } else {
                        for i in changed_screens {
                            self.restyle_one(i);
                        }
                        self.st.changing_theme = false;
                        self.dirty = topic::ALL;
                    }
                } else {
                    self.after(Tick::Restyle, 25);
                }
            }
        }
        let edge_screens: Vec<usize> = self
            .screens
            .iter()
            .enumerate()
            .filter(|(_, s)| was.edge_for(&s.m.key) != now.edge_for(&s.m.key))
            .map(|(i, _)| i)
            .collect();
        if was.general.size != now.general.size || was.bar.all_screens != now.bar.all_screens {
            let open = self.shown.panel.clone();
            self.start_over();
            if let Some(p) = open {
                self.open(p.what, Some(p.monitor), None);
            } else if let Some(m) = self.shown.desk.as_ref().map(|p| p.monitor) {
                self.take_keyboard(m);
            }
        } else if !edge_screens.is_empty() {
            self.rebuild_edges(&edge_screens);
        }
        let g = |c: &Config| {
            let g = &c.general;
            let has_sets = c.sets.values().any(|s| s.hotkey().is_some());
            (g.replace_taskbar, g.win_key, g.alt_tab, g.media_keys, g.clips_key && c.feeds.clipboard, c.bar.reserve_space, c.bar.hide, has_sets)
        };
        if was.sets != now.sets {
            self.sync_hotkeys();
        }
        if self.st.showing_recents() && (was.search != now.search || was.sets != now.sets || was.general.language != now.general.language) {
            self.refresh_search();
        }
        if g(&was) != g(&now) {
            self.take_over();
            self.look_around();
        } else if was.games != now.games {
            self.look_around();
        }
        if was.bar.hide != now.bar.hide || was.general.replace_taskbar != now.general.replace_taskbar {
            self.refresh_taskbar_gap();
        }
        if !now.alerts.shots || !now.feeds.clipboard {
            self.drop_shot();
        }
        if was.feeds.recognizes_shots() != now.feeds.recognizes_shots() {
            self.scan_shots();
            if self.panel() == Some(&What::Clips) {
                self.list_clips();
            }
        }
        if (was.general.clocks, &was.general.elsewhere) != (now.general.clocks, &now.general.elsewhere) {
            self.st.places = None;
            self.look_at_clocks();
            self.dirty |= topic::CLOCK;
        }
        if was.weather.town != now.weather.town {
            self.st.weather = None;
            self.st.towns.clear();
            self.later(Tick::Weather, 0);
        }
        if was.home.event_reminder != now.home.event_reminder || was.feeds.calendars != now.feeds.calendars {
            self.later(Tick::EventReminder, 0);
        }
        if was.feeds.calendars != now.feeds.calendars {
            self.calendar_generation += 1;
            self.st.events.clear();
            self.later(Tick::Calendars, 0);
        }
        if was.alerts.agents != now.alerts.agents {
            self.after(Tick::Agents, 0);
        }
        if was.ai != now.ai {
            self.after(Tick::Limits, 0);
        }
        if now.general.updates && !was.general.updates {
            self.look_for_update();
        }
        if was.feeds.github != now.feeds.github {
            self.st.github.clear();
            self.later(Tick::Github, 0);
        }
        if was.bar.memory != now.bar.memory || !was.bar.shows(Island::Gpu) && now.bar.shows(Island::Gpu) {
            self.later(Tick::Stats, 0);
        }
        if !now.bar.show_downloads || !now.bar.shows(Island::Status) {
            self.st.transfers.clear();
            if self.panel() == Some(&What::Downloads) {
                self.close(true);
            }
        }
        if !now.bar.device_battery {
            self.cancel(Tick::Devices);
            self.bt_devices.clear();
            self.other_devices.clear();
            if !self.st.devices.is_empty() {
                self.st.devices.clear();
                self.dirty |= topic::DEVICES;
            }
        } else if !was.bar.device_battery {
            self.schedule_devices();
        }
        if was.bar.pins != now.bar.pins || was.bar.hidden_apps != now.bar.hidden_apps {
            self.windows();
        }
        if was.bar.pins != now.bar.pins || was.bar.start_pins != now.bar.start_pins {
            crate::search::pins_changed(&mut self.st);
        }
        if was.bar.icons != now.bar.icons || was.bar.magnify != now.bar.magnify || was.bar.icon_size != now.bar.icon_size {
            self.after(Tick::Restyle, 0);
        }
        let scale_changed = was.bar.scale != now.bar.scale
            || was.bar.per_screen != now.bar.per_screen
            || self.screens.iter().any(|s| was.scale_for(&s.m.key) != now.scale_for(&s.m.key));
        if scale_changed {
            // Other windows make room when the finger rests, not at every step.
            self.after(Tick::Room, 350);
        }
        if self.viewing_notes() {
            self.mark_notes_seen();
        }
        self.dirty = topic::ALL;
    }

    pub fn pick_accent(&mut self) {
        if self.choosing || self.run.hands_off || self.st.settings_view.own_colour.is_none() {
            return;
        }
        self.set_field(None);
        if crate::pick::colour(&self.link, crate::pick::Target::Accent) {
            self.choosing = true;
            self.aside();
        }
    }

    pub fn end_accent_pick(&mut self) {
        self.choosing = false;
        self.desk_left = false;
        self.aside();
        if let Some(m) = self.shown.desk.as_ref().map(|p| p.monitor) {
            self.take_keyboard(m);
        }
    }

    /// Choose a folder to show on the bar's Folder island.
    pub fn choose_folder(&mut self) {
        if self.choosing || self.run.hands_off {
            return;
        }
        self.set_field(None);
        if self.shown.desk.is_none() {
            self.close(false);
        }
        self.choosing = true;
        self.aside();
        jobs::choose_folder(&self.link);
    }
    /// Choose where everything goes, or where it comes from. The settings step aside meanwhile.
    pub fn choose_file(&mut self, save: bool) {
        if self.choosing || self.run.hands_off {
            return;
        }
        self.set_field(None);
        self.save_notes();
        let text = save.then(|| (format!("{} {}.toml", smooth_core::NAME, self.st.today().key()), self.all_settings()));
        self.choosing = true;
        self.aside();
        jobs::settings_file(&self.link, text);
    }
    /// The settings and what else belongs to them, as a file.
    pub fn all_settings(&self) -> String {
        use smooth_core::backup::{self, Image, More};
        let st = &self.st;
        let picture = |(id, path): (&String, &String)| {
            let p = std::path::Path::new(path);
            let bytes = std::fs::read(p).ok().filter(|b| b.len() < 4 << 20)?;
            Some((id.clone(), Image::new(&p.file_name()?.to_string_lossy(), &bytes)))
        };
        let more = More { made: st.today().key(), todos: st.todos.clone(), notes: Some(st.notebook.clone()), events: st.own.clone(), screen: st.screen.clone(), pictures: st.cfg.bar.icons.iter().filter_map(picture).collect() };
        backup::write(&st.cfg, &more).unwrap_or_default()
    }
    /// Take everything over from such a file. Anything else changes nothing.
    pub fn load_settings(&mut self, text: &str) {
        let Some((mut cfg, mut more)) = smooth_core::backup::read(text) else {
            self.st.filed = tr("This is not a settings file of Smooth Plus. Nothing was changed.").into();
            return;
        };
        // Pictures that are not on this computer come out of the file.
        for (id, path) in &mut cfg.bar.icons {
            let Some(p) = more.pictures.remove(id).filter(|_| !std::path::Path::new(path.as_str()).exists()) else { continue };
            let (Some(bytes), Some(name)) = (p.bytes(), std::path::Path::new(&p.name).file_name()) else { continue };
            let to = (0..100).map(|n| file("icons").join(if n == 0 { name.into() } else { std::ffi::OsString::from(format!("{n} {}", name.to_string_lossy())) }));
            // Never over another one.
            let Some(to) = to.into_iter().find(|t| std::fs::read(t).map_or(true, |b| b == bytes)) else { continue };
            if store::write_atomic(&to, &bytes).is_ok() {
                *path = to.to_string_lossy().into_owned();
            }
        }
        cfg.general.welcomed = true;
        self.merge_notes(more);
        self.later(Tick::EventReminder, 0);
        (self.unsaved.todos, self.unsaved.own, self.unsaved.screen) = (true, true, true);
        self.st.before_file = Some(self.st.cfg.clone());
        self.replace_settings(cfg);
        self.st.filed = tr("Everything has been loaded from the file").into();
    }
    fn merge_notes(&mut self, more: smooth_core::backup::More) {
        self.leave_note();
        self.unsaved.notebook |= more.notes.is_some();
        more.join(&mut self.st.todos, &mut self.st.own, &mut self.st.screen, &mut self.st.notebook);
        self.unsaved.notebook |= self.st.notebook.expire(self.st.now);
        self.st.note_rows();
        self.save_notes();
    }

    /// Other settings altogether, kept at once.
    pub fn replace_settings(&mut self, mut cfg: Config) {
        // Permission for this machine is never imported from a backup.
        cfg.general.helper = self.st.cfg.general.helper;
        let before = self.st.cfg.clone();
        // As after a click: the look turns softly into the new one.
        self.acted = Some(Instant::now());
        self.set(|c| *c = cfg);
        let after = self.st.cfg.clone();
        if before != after {
            if let Some(page) = self.settings_page() {
                self.st.undo.record(page, None, before, after, Instant::now());
            }
        }
        if self.st.kept.is_some() {
            self.st.kept = Some(self.st.cfg.clone());
        }
        // The fields of the settings show what is in them now.
        if let Some(w) = self.shown.desk.as_ref().map(|p| p.what.clone()) {
            self.prepare(&w);
        }
        self.unsaved.config = true;
        self.save();
        self.dirty = topic::ALL;
        self.show_filed();
    }
    /// What there is to say about the file stands at the end of its page, which has come back at the top.
    fn show_filed(&mut self) {
        if self.shown.desk.as_ref().is_some_and(|p| p.what == What::Settings(Page::Backup)) {
            self.st.jump.set(Some(f32::MAX));
        }
        self.dirty |= topic::VIEW;
    }

    pub fn save(&mut self) {
        if self.run.trial && self.st.first_launch {
            // Do not create config.toml while the user is only trying the bar on first launch.
            // What is unsaved stays marked, so that it is written if the bar is kept.
            return;
        }
        if self.unsaved.notebook && !self.waiting(Tick::NoteSave) {
            self.save_notes();
        }
        let notebook = std::mem::take(&mut self.unsaved.notebook);
        let mut u = std::mem::take(&mut self.unsaved);
        let st = &mut self.st;
        let mut ok = true;
        if u.config {
            ok &= st.cfg.save(&file("config.toml")).is_ok();
        }
        if u.todos {
            ok &= store::save(&file("todos.json"), &st.todos).is_ok();
        }
        if u.reminders {
            ok &= store::save(&file("event-reminders.json"), &self.event_seen).is_ok();
        }
        if u.own {
            ok &= store::save(&file("events.json"), &st.own).is_ok();
        }
        if u.stash && self.clipboard_history.save(&mut st.stash) {
            u.stash = false;
            crate::clips::retire_pictures(&st.stash, std::mem::take(&mut self.clipboard_history.retired_pictures));
        }
        if u.emoji {
            ok &= store::save(&file("emoji.json"), &st.recent_emojis).is_ok();
        }
        if u.alarms {
            ok &= store::save(&file("alarms.json"), &st.alarms).is_ok();
        }
        if u.screen {
            ok &= store::save(&file("screen.json"), &st.screen).is_ok();
        }
        if u.windows {
            ok &= store::save(&file("windows.json"), &st.history).is_ok();
        }
        if u.search_history {
            let p = file("search-history.json");
            if st.search_history.is_empty() {
                ok &= match std::fs::remove_file(&p) {
                    Ok(()) => true,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
                    Err(_) => false,
                };
            } else {
                ok &= store::save(&p, &st.search_history).is_ok();
            }
        }
        let retry = u.stash && self.clipboard_history.writable();
        if !ok {
            // The disk may be full or busy; what is not written yet is not forgotten.
            self.unsaved = u;
        } else {
            self.unsaved.stash = u.stash;
        }
        if !ok || retry {
            self.later(Tick::Save, 30_000);
        }
        self.unsaved.notebook = notebook;
    }

    pub fn quit(&mut self) {
        self.finish_colour_drag();
        self.mouse_watch.stop();
        self.leave_note();
        self.stop_peek();
        self.quit = true;
        self.st.discord.stop();
        self.schedule_game_edge();
    }

    /// Leave "Try first" mode and switch to full mode in one click.
    pub fn enable_full(&mut self) {
        if !self.run.trial {
            return;
        }
        let first = std::mem::take(&mut self.run.first_launch);
        self.run.trial = false;
        self.st.trial = false;
        if !cfg!(test) && !self.run.hands_off {
            self.st.discord.restore(file("discord_call.json"));
        }
        self.st.first_launch = false;
        self.st.cfg.general.welcomed = true;
        if matches!(self.panel(), Some(What::Welcome(_))) {
            self.close(false);
        }
        if !self.run.hands_off {
            crate::guard::start();
        }
        self.unsaved.config = true;
        self.save();
        self.take_over();
        self.look_around();
        self.dirty = topic::ALL;
        self.say(smooth_core::NAME, tr("Full mode is on"));
        if first && self.st.autostart != crate::install::autostart() {
            if let Err(e) = crate::install::set_autostart(self.st.autostart) {
                self.say(tr("That did not work"), &e.message());
            }
            self.st.autostart = crate::install::autostart();
        }
        self.start_helper();
    }
    fn leave(&mut self) {
        self.finish_colour_drag();
        self.mouse_watch.stop();
        self.leave_note();
        self.controller.stop();
        self.stop_peek();
        keys::recording(false);
        self.screen_time();
        self.save();
        audio::stop_listening();
        keys::stop();
        tray::stop();
        self.st.discord.stop();
        self.screens.clear();
        if !self.run.trial {
            taskbar::give_back(Duration::from_secs(2));
        }
    }

    // For the parts of the program that live in other files.

    pub fn link_host(&self) -> isize {
        self.host
    }
    /// Whose keyboard it was before a panel took it, or 0.
    pub fn before(&self) -> isize {
        self.before
    }
}

/// Start the interface and stay in it until the end.
pub fn start(run: Run) -> Result<()> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
    // Animations need it for as long as the thread runs.
    let _queue =
        unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
    // For dragging things onto the bar.
    unsafe { windows::Win32::System::Ole::OleInitialize(None)? };
    let result = App::new(run).map(|mut app| app.main_loop());
    unsafe { windows::Win32::System::Ole::OleUninitialize() };
    result
}

fn choose_screen(active: Option<isize>, cursor: isize, screens: &[isize], fallback: isize) -> isize {
    if let Some(m) = active.filter(|m| screens.contains(m)) {
        m
    } else if screens.contains(&cursor) {
        cursor
    } else {
        fallback
    }
}

#[cfg(test)]
thread_local! {
    pub(crate) static RESTYLES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn reactivating_a_window_moves_it_to_the_front_once() {
        let mut history = vec![];
        remember_activation(&mut history, 1);
        remember_activation(&mut history, 2);
        remember_activation(&mut history, 1);
        assert_eq!(history, [1, 2]);
        remember_activation(&mut history, 1);
        assert_eq!(history, [1, 2]);
    }

    fn waiting(start: Instant) -> PendingPlace {
        PendingPlace::new("editor".into(), Default::default(), HashSet::from([9]), start)
    }

    fn poll(pending: &mut Vec<PendingPlace>, now: Instant, windows: &[(isize, bool)]) -> Vec<isize> {
        pending_moves(pending, now, |_| windows.to_vec()).into_iter().map(|(h, _)| h).collect()
    }

    #[test]
    fn main_window_is_placed_once_even_alongside_a_splash() {
        let now = Instant::now();
        for windows in [vec![(9, true), (2, true)], vec![(1, false), (2, true)]] {
            let mut pending = vec![waiting(now)];
            assert_eq!(poll(&mut pending, now, &windows), [2]);
            assert!(pending.is_empty());
            assert!(poll(&mut pending, now, &windows).is_empty());
        }
    }

    #[test]
    fn splash_yields_to_main_during_grace_period() {
        let now = Instant::now();
        let mut pending = vec![waiting(now)];
        assert!(poll(&mut pending, now, &[(1, false)]).is_empty());
        assert!(poll(&mut pending, now + Duration::from_millis(2999), &[(1, false)]).is_empty());
        assert_eq!(poll(&mut pending, now + Duration::from_secs(3), &[(1, false), (2, true)]), [2]);
        assert!(pending.is_empty());
    }

    #[test]
    fn fixed_window_gets_three_seconds_of_its_own_then_is_released() {
        let now = Instant::now();
        let at = |s| now + Duration::from_secs(s);
        let mut pending = vec![waiting(now)];
        assert!(poll(&mut pending, at(1), &[(1, false)]).is_empty());
        assert!(poll(&mut pending, at(4), &[(2, false)]).is_empty());
        assert_eq!(poll(&mut pending, at(7), &[(2, false)]), [2]);
        assert!(pending[0].placed_fixed);
        assert!(poll(&mut pending, at(11), &[(2, true), (3, false)]).is_empty());
        assert!(poll(&mut pending, at(44), &[(2, false), (3, false)]).is_empty());
        assert!(poll(&mut pending, at(45), &[(4, true)]).is_empty());
        assert!(pending.is_empty());
    }

    #[test]
    fn lasting_splash_allows_one_late_main_and_slow_polling() {
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        let mut pending = vec![waiting(now)];
        assert!(poll(&mut pending, at(10000), &[(1, false)]).is_empty());
        assert!(poll(&mut pending, at(12000), &[(1, false)]).is_empty());
        assert_eq!(poll(&mut pending, at(13000), &[(1, false)]), [1]);
        pending_moves(&mut pending, at(13999), |_| panic!("polled twice inside one second"));
        assert_eq!(poll(&mut pending, at(14000), &[(1, false), (2, true)]), [2]);
        assert!(pending.is_empty());
    }

    #[test]
    fn only_a_seen_splash_extends_the_deadline_even_if_it_disappears() {
        let now = Instant::now();
        let at = |s| now + Duration::from_secs(s);
        let mut p = waiting(now);
        assert_eq!(p.decide(at(11), &[]), PlaceStep::Wait);
        assert_eq!(p.decide(at(12), &[(1, true)]), PlaceStep::Drop);
        let mut p = waiting(now);
        assert_eq!(p.decide(at(11), &[(1, false)]), PlaceStep::Wait);
        assert_eq!(p.decide(at(12), &[]), PlaceStep::Wait);
        assert_eq!(p.decide(at(44), &[]), PlaceStep::Wait);
        assert_eq!(p.decide(at(45), &[]), PlaceStep::Drop);
    }

    #[test]
    fn two_entries_claim_different_windows_across_polls() {
        let now = Instant::now();
        let mut pending = vec![waiting(now), waiting(now)];
        assert_eq!(poll(&mut pending, now, &[(1, true)]), [1]);
        assert_eq!(poll(&mut pending, now, &[(1, true), (2, true)]), [2]);
        assert!(pending.is_empty());
        let mut pending = vec![waiting(now), waiting(now)];
        let both = [(1, false), (2, false)];
        assert!(poll(&mut pending, now, &both).is_empty());
        assert_eq!(poll(&mut pending, now + Duration::from_secs(3), &both), [1, 2]);
        assert_eq!(poll(&mut pending, now + Duration::from_secs(4), &[(1, true), (3, true), (4, true)]), [3, 4]);
    }

    #[test]
    fn placement_report_uses_set_order_foreground_and_deadline() {
        let now = Instant::now();
        let deadline = now + Duration::from_secs(2);
        let mut run = PlaceRun {
            id: 1, heading: "Set".into(), opening: 1, deadline, foreground: Some(9), left: false,
            windows: vec![(1, None), (2, None), (3, None)],
        };
        run.answer(now, 3, true);
        run.answer(now, 2, true);
        assert!(!run.ready(now));
        assert!(run.ready(deadline));
        run.answer(deadline, 1, false);
        assert_eq!(run.windows[0].1, None);
        assert_eq!(run.first(), Some(2));
        run.answer(now, 1, true);
        assert!(run.ready(now));
        assert_eq!(run.first(), Some(1));
        // The panel, nothing at all and a window of the set don't mean that the user has left.
        for (h, ours) in [(9, false), (0, false), (7, true), (3, false)] {
            run.fronted(h, ours);
            assert_eq!(run.first(), Some(1));
        }
        run.fronted(8, false);
        run.fronted(9, false);
        assert_eq!(run.first(), None);
        // Started from the panel: the first window in front after it is where the user was.
        (run.foreground, run.left) = (None, false);
        run.fronted(7, true);
        run.fronted(8, false);
        assert_eq!(run.first(), Some(1));
        run.fronted(9, false);
        assert_eq!(run.first(), None);
        (run.windows, run.left) = (vec![], false);
        assert!(run.ready(now));
        assert_eq!(run.first(), None);
    }

    #[test]
    fn peek_waits_for_one_picture_and_cancels_on_leave() {
        use PeekHover::*;
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        let first = Idle.next(Some(1), now);
        assert_eq!(first, Rest(1, at(400)));
        assert_eq!(first.next(Some(1), at(399)), first);
        assert_eq!(first.next(None, at(399)), Idle);
        assert_eq!(first.next(Some(2), at(399)), Rest(2, at(799)));
        assert_eq!(first.next(Some(1), at(400)), Show(1));
        assert_eq!(Failed(1).next(Some(1), at(800)), Failed(1));
        assert_eq!(Failed(1).next(None, at(800)), Idle);
    }

    #[test]
    fn peek_changes_immediately_across_a_short_gap_but_ends_in_the_gap() {
        use PeekHover::*;
        let now = Instant::now();
        assert_eq!(Show(1).next(Some(1), now), Show(1));
        assert_eq!(Show(1).next(Some(2), now), Show(2));
        let gap = Show(1).next(None, now);
        assert!(matches!(gap, Gap(1, _)));
        assert_eq!(gap.next(None, now).next(Some(2), now), Show(2));
        assert!(matches!(gap.next(Some(1), now), Rest(1, _)));
        assert!(matches!(gap.next(Some(2), now + Duration::from_millis(300)), Rest(2, _)));
    }

    #[test]
    fn shortcuts_open_on_the_working_screen() {
        let screens = [10, 20];
        assert_eq!(choose_screen(Some(20), 10, &screens, 10), 20, "active window wins over cursor");
        assert_eq!(choose_screen(None, 20, &screens, 10), 20, "desktop falls back to cursor");
        assert_eq!(choose_screen(Some(30), 20, &screens, 10), 20, "screen without a bar falls back to cursor");
        assert_eq!(choose_screen(Some(30), 30, &screens, 10), 10, "otherwise falls back to main");
    }

    fn probe(pos: (i32, i32)) -> PointerProbe {
        PointerProbe { pos, visible: true, clip: None, button_down: false }
    }

    #[test]
    fn edge_hold_uses_current_duration_and_wakes_at_deadline() {
        let screen = [EdgeScreen { id: 1, x: 0, y: 0, w: 1920, h: 1080, edge: Edge::Top, covered: true }];
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        for (seconds, ms) in [(0.1, 100), (0.3, 300), (2.0, 2000)] {
            let mut hold = EdgeHold::Idle;
            let duration = game_hold(seconds);
            let check = |h: &mut EdgeHold, d, t| h.step(true, d, &screen, None, probe((500, 0)), at(t));
            assert_eq!(check(&mut hold, duration, 0), EdgeHoldResult::Holding);
            assert_eq!(hold.next_poll(start, duration), at(100));
            assert_eq!(check(&mut hold, duration, ms - 1), EdgeHoldResult::Holding);
            assert_eq!(hold.next_poll(at(ms - 1), duration), at(ms));
            assert_eq!(check(&mut hold, duration, ms), EdgeHoldResult::Reveal(1));
            assert_eq!(check(&mut hold, game_hold(0.1), 0), EdgeHoldResult::Holding);
            assert_eq!(check(&mut hold, game_hold(2.0), 100), EdgeHoldResult::Holding);
            assert_eq!(check(&mut hold, game_hold(0.1), 101), EdgeHoldResult::Reveal(1));
        }
    }

    #[test]
    fn edge_hold_waits_300ms_and_resets_when_leaving_or_disabled() {
        let screen = [EdgeScreen { id: 1, x: 0, y: 0, w: 1920, h: 1080, edge: Edge::Top, covered: true }];
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);

        let mut hold = EdgeHold::Idle;
        // Disabled ("Stay hidden") never triggers.
        assert_eq!(hold.step(false, game_hold(0.3), &screen, None, probe((500, 0)), at(0)), EdgeHoldResult::Idle);
        assert_eq!(hold.step(false, game_hold(0.3), &screen, None, probe((500, 0)), at(1000)), EdgeHoldResult::Idle);

        // Resting within the outermost 2 pixels triggers at 300 ms, even while sliding sideways along the edge.
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, probe((500, 0)), at(0)), EdgeHoldResult::Holding);
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, probe((520, 1)), at(100)), EdgeHoldResult::Holding);
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, probe((540, 0)), at(299)), EdgeHoldResult::Holding);
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, probe((540, 1)), at(300)), EdgeHoldResult::Reveal(1));
        assert_eq!(hold, EdgeHold::Idle);

        // Already revealed on that screen stays idle.
        assert_eq!(hold.step(true, game_hold(0.3), &screen, Some(1), probe((500, 0)), at(400)), EdgeHoldResult::Idle);

        // Moving away from the outermost 2 pixels resets the hold timer.
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, probe((500, 0)), at(500)), EdgeHoldResult::Holding);
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, probe((500, 1)), at(700)), EdgeHoldResult::Holding);
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, probe((500, 2)), at(750)), EdgeHoldResult::Idle);
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, probe((500, 0)), at(760)), EdgeHoldResult::Holding);
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, probe((500, 0)), at(1059)), EdgeHoldResult::Holding);
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, probe((500, 0)), at(1060)), EdgeHoldResult::Reveal(1));
    }

    #[test]
    fn edge_hold_ignores_mouse_button_hidden_cursor_and_clipped_cursor() {
        let screen = [EdgeScreen { id: 1, x: 0, y: 0, w: 1920, h: 1080, edge: Edge::Top, covered: true }];
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);

        // Mouse button held down blocks start and cancels an in-progress hold.
        let mut hold = EdgeHold::Idle;
        let down = PointerProbe { button_down: true, ..probe((500, 0)) };
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, down, at(0)), EdgeHoldResult::Idle);
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, down, at(500)), EdgeHoldResult::Idle);
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, probe((500, 0)), at(600)), EdgeHoldResult::Holding);
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, down, at(800)), EdgeHoldResult::Idle);
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, probe((500, 0)), at(850)), EdgeHoldResult::Holding);
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, probe((500, 0)), at(1149)), EdgeHoldResult::Holding);
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, probe((500, 0)), at(1150)), EdgeHoldResult::Reveal(1));

        // Hidden cursor never triggers and resets an in-progress hold.
        let hidden = PointerProbe { visible: false, ..probe((500, 0)) };
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, hidden, at(0)), EdgeHoldResult::Idle);
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, hidden, at(500)), EdgeHoldResult::Idle);
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, probe((500, 0)), at(600)), EdgeHoldResult::Holding);
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, hidden, at(800)), EdgeHoldResult::Idle);
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, probe((500, 0)), at(850)), EdgeHoldResult::Holding);
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, probe((500, 0)), at(1150)), EdgeHoldResult::Reveal(1));

        // Clipped cursor that does not reach the outermost 2 px never triggers.
        for clip in [
            (959, 539, 961, 541),
            (100, 100, 1820, 980),
            (0, 2, 1920, 1080),
            (500, 500, 500, 500),
        ] {
            let clipped = PointerProbe { clip: Some(clip), ..probe((500, 0)) };
            assert_eq!(hold.step(true, game_hold(0.3), &screen, None, clipped, at(0)), EdgeHoldResult::Idle);
            assert_eq!(hold.step(true, game_hold(0.3), &screen, None, clipped, at(500)), EdgeHoldResult::Idle);
        }

        // Clipped to the full monitor (common in borderless strategy games) still reaches the edge.
        let full_clip = PointerProbe { clip: Some((0, 0, 1920, 1080)), ..probe((500, 0)) };
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, full_clip, at(0)), EdgeHoldResult::Holding);
        assert_eq!(hold.step(true, game_hold(0.3), &screen, None, full_clip, at(300)), EdgeHoldResult::Reveal(1));
    }

    #[test]
    fn edge_hold_respects_all_four_edges_including_negative_coordinates() {
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);
        let cases = [
            (Edge::Top, [(-1000, -1080), (-1000, -1079)], (-1000, -1078), (-1000, -1), (-1920, -1078, 0, 0)),
            (Edge::Bottom, [(-1000, -1), (-1000, -2)], (-1000, -3), (-1000, -1080), (-1920, -1080, 0, -2)),
            (Edge::Left, [(-1920, -500), (-1919, -500)], (-1918, -500), (-1, -500), (-1918, -1080, 0, 0)),
            (Edge::Right, [(-1, -500), (-2, -500)], (-3, -500), (-1920, -500), (-1920, -1080, -2, 0)),
        ];
        for (edge, good, third_px, opposite_edge, short_clip) in cases {
            let screen = [EdgeScreen { id: 7, x: -1920, y: -1080, w: 1920, h: 1080, edge, covered: true }];
            for p in good {
                let mut hold = EdgeHold::Idle;
                assert_eq!(hold.step(true, game_hold(0.3), &screen, None, probe(p), at(0)), EdgeHoldResult::Holding, "{edge:?} {p:?}");
                assert_eq!(hold.step(true, game_hold(0.3), &screen, None, probe(p), at(300)), EdgeHoldResult::Reveal(7), "{edge:?} {p:?}");
            }
            let mut hold = EdgeHold::Idle;
            assert_eq!(hold.step(true, game_hold(0.3), &screen, None, probe(third_px), at(0)), EdgeHoldResult::Idle, "{edge:?} 3rd px");
            assert_eq!(hold.step(true, game_hold(0.3), &screen, None, probe(opposite_edge), at(0)), EdgeHoldResult::Idle, "{edge:?} opposite");
            let clipped = PointerProbe { clip: Some(short_clip), ..probe(good[0]) };
            assert_eq!(hold.step(true, game_hold(0.3), &screen, None, clipped, at(0)), EdgeHoldResult::Idle, "{edge:?} short clip");
        }
    }

    #[test]
    fn edge_hold_handles_two_screens_independently() {
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);

        // One covered screen and one uncovered desktop screen: only the covered one uses edge-hold.
        let mixed = [
            EdgeScreen { id: 1, x: 0, y: 0, w: 1920, h: 1080, edge: Edge::Top, covered: true },
            EdgeScreen { id: 2, x: 1920, y: 0, w: 1920, h: 1080, edge: Edge::Top, covered: false },
        ];
        let mut hold = EdgeHold::Idle;
        assert_eq!(hold.step(true, game_hold(0.3), &mixed, None, probe((2500, 0)), at(0)), EdgeHoldResult::Idle);
        assert_eq!(hold.step(true, game_hold(0.3), &mixed, None, probe((2500, 0)), at(500)), EdgeHoldResult::Idle);
        assert_eq!(hold.step(true, game_hold(0.3), &mixed, None, probe((500, 0)), at(600)), EdgeHoldResult::Holding);
        assert_eq!(hold.step(true, game_hold(0.3), &mixed, None, probe((500, 0)), at(900)), EdgeHoldResult::Reveal(1));

        // Two covered screens meeting at x = 0: seam pixels belong strictly to their own monitor,
        // and crossing from one monitor's edge to the other resets the timer.
        let seam = [
            EdgeScreen { id: 1, x: -1920, y: 0, w: 1920, h: 1080, edge: Edge::Right, covered: true },
            EdgeScreen { id: 2, x: 0, y: 0, w: 1920, h: 1080, edge: Edge::Left, covered: true },
        ];
        let mut hold = EdgeHold::Idle;
        assert_eq!(hold.step(true, game_hold(0.3), &seam, None, probe((-1, 500)), at(0)), EdgeHoldResult::Holding);
        assert_eq!(hold.step(true, game_hold(0.3), &seam, None, probe((-2, 500)), at(200)), EdgeHoldResult::Holding);
        // Cross seam to screen 2: starts a fresh 300 ms hold for screen 2.
        assert_eq!(hold.step(true, game_hold(0.3), &seam, None, probe((0, 500)), at(200)), EdgeHoldResult::Holding);
        assert_eq!(hold.step(true, game_hold(0.3), &seam, None, probe((1, 500)), at(499)), EdgeHoldResult::Holding);
        assert_eq!(hold.step(true, game_hold(0.3), &seam, None, probe((0, 500)), at(500)), EdgeHoldResult::Reveal(2));

        // Clipping confined to screen 1 prevents revealing screen 2.
        let clip_s1 = PointerProbe { clip: Some((-1920, 0, 0, 1080)), ..probe((0, 500)) };
        assert_eq!(hold.step(true, game_hold(0.3), &seam, None, clip_s1, at(0)), EdgeHoldResult::Idle);
        assert_eq!(hold.step(true, game_hold(0.3), &seam, None, clip_s1, at(500)), EdgeHoldResult::Idle);
    }

    #[test]
    fn vanish_and_reveal_preserve_as_now_and_toggle_clicks_for_hold_edge() {
        // "Stay hidden": vanish depends only on game && covered, never on revealed.
        assert!(should_vanish(true, true, FullscreenBar::AsNow, false));
        assert!(should_vanish(true, true, FullscreenBar::AsNow, true));
        assert!(!should_vanish(true, false, FullscreenBar::AsNow, false));
        assert!(!should_vanish(false, true, FullscreenBar::AsNow, false));

        // "Hold the pointer at the edge": click-through while hidden, clickable while revealed, click-through again after.
        assert!(should_vanish(true, true, FullscreenBar::HoldEdge, false));
        assert!(!should_vanish(true, true, FullscreenBar::HoldEdge, true));
        assert!(!should_vanish(true, false, FullscreenBar::HoldEdge, false));
        assert!(!should_vanish(false, true, FullscreenBar::HoldEdge, false));

        // "Stay hidden" drops revealed on a covered screen (unless busy), matching existing behaviour.
        assert!(!keep_revealed(FullscreenBar::AsNow, true, true, true, false));
        assert!(keep_revealed(FullscreenBar::AsNow, true, true, false, true));
        assert!(keep_revealed(FullscreenBar::AsNow, false, false, true, false));

        // "Hold the pointer at the edge" drops revealed when a screen newly becomes covered,
        // keeps it while near/busy once revealed on an already-covered screen, and hides when pointer leaves.
        assert!(!keep_revealed(FullscreenBar::HoldEdge, false, true, true, false));
        assert!(keep_revealed(FullscreenBar::HoldEdge, true, true, true, false));
        assert!(keep_revealed(FullscreenBar::HoldEdge, true, true, false, true));
        assert!(!keep_revealed(FullscreenBar::HoldEdge, true, true, false, false));
    }

    pub(crate) fn test_app() -> (App, Receiver<notify::Cmd>, windows::System::DispatcherQueueController) {
        use windows::Win32::System::WinRT::*;
        let _ = unsafe { RoInitialize(RO_INIT_SINGLETHREADED) };
        let queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })
        }
        .unwrap();
        let (link, rx) = Link::new(0);
        let gfx = Gfx::new().unwrap();
        let look = util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = State::new(Config::default(), look);
        st.monitor = 1;
        let (notes_tx, notes_rx) = std::sync::mpsc::channel();
        let to = Services {
            audio: std::sync::mpsc::channel().0,
            media: std::sync::mpsc::channel().0,
            net: std::sync::mpsc::channel().0,
            notes: notes_tx,
            light: std::sync::mpsc::channel().0,
            stats: std::sync::mpsc::channel().0,
            downloads: std::sync::mpsc::channel().0,
            devices: std::sync::mpsc::channel().0,
            clips: std::sync::mpsc::channel().0,
            ocr: Default::default(),
            text_copy: Default::default(),
            loader: Loader::dummy(),
        };
        let app = App {
            controller: Default::default(),
            gfx,
            st,
            motion: Motion::default(),
            run: Run { hands_off: true, ..Default::default() },
            link,
            rx,
            host: 0,
            to,
            screens: vec![],
            shown: Shown::default(),
            dirty: 0,
            taskbar_gap_changed: false,
            timers: vec![],
            unsaved: Unsaved::default(),
            clipboard_history: Default::default(),
            lister: wins::Lister::default(),
            walls: HashMap::new(),
            used_up: HashMap::new(),
            agents_at: None,
            hover: None,
            file_hover: Default::default(),
            peek_hover: PeekHover::Idle,
            peek: wins::Peek::default(),
            pointer: None,
            last: (0, 0),
            switch_cursor: None,
            turned: 0,
            turned_for: None,
            app_vol_seq: 0,
            app_volume_at: None,
            grab: crate::input::Grab::None,
            focus_tray: false,
            space_button: false,
            focus: None,
            focus_name: String::new(),
            soft: false,
            before: 0,
            passing: None,
            active: false,
            over_desk: false,
            desk_left: false,
            choosing: false,
            tray_menu: None,
            clicks: Default::default(),
            mouse_watch: Default::default(),
            mouse_source: 0,
            switch_focused: false,
            covered: vec![],
            reached: vec![],
            revealed: None,
            edge_hold: EdgeHold::Idle,
            game: false,
            visible: true,
            reading_downloads: false,
            reading_devices: false,
            devices_at: None,
            bt_devices: vec![],
            other_devices: vec![],
            device_notices: smooth_core::devices::Notices::default(),
            listening: false,
            used: (String::new(), 0),
            event_seen: Default::default(),
            event_pending: false,
            calendar_generation: 0,
            local_offset: 0,
            said: (String::new(), Instant::now() - Duration::from_secs(60)),
            failed: 0,
            tray_click: None,
            starting: vec![],
            pending_places: vec![],
            placing: HashSet::new(),
            place_id: 0,
            place_runs: vec![],
            session_id: 0,
            ending: false,
            asking: 0,
            switch_generation: 0,
            switch_all: vec![],
            activation_history: vec![],
            acted: None,
            desktop_at: None,
            pasting: None,
            flight: None,
            shots: smooth_core::stash::ShotOffers::default(),
            sketch: None,
            taking: None,
            reveal: false,
            sync_recents_pointer: false,
            apps_at: None,
            apps_again: vec![],
            memory: Memory::default(),
            pins_were: vec![],
            quit: false,
        };
        (app, notes_rx, queue)
    }

    #[test]
    fn failed_clipboard_save_stays_dirty_and_retries_on_save_tick() {
        struct DropDir(PathBuf);
        impl Drop for DropDir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let (mut app, _, _queue) = test_app();
        let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("smooth-save-{}-{time}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let _cleanup = DropDir(dir.clone());
        app.clipboard_history = crate::history::History::load(&dir).0;
        use std::os::windows::fs::OpenOptionsExt;
        let path = dir.join("stash.dat");
        std::fs::write(&path, b"other session").unwrap();
        let busy = std::fs::File::options().read(true).share_mode(0).open(&path).unwrap();
        app.unsaved.stash = true;
        let before = Instant::now();
        app.save();
        assert!(app.unsaved.stash);
        assert!(app.timers.iter().any(|&(tick, at)| tick == Tick::Save && at >= before + Duration::from_secs(30)));
        drop(busy);
        assert_eq!(std::fs::read(&path).unwrap().as_slice(), b"other session");
        app.save();
        assert!(!app.unsaved.stash);
        assert!(std::fs::read_dir(&dir).unwrap().flatten().any(|e| e.path().extension().is_some_and(|ext| ext == "locked")));
    }

    #[test]
    fn copied_secrets_are_skipped_but_deliberate_drops_are_kept() {
        let (mut app, _, _queue) = test_app();
        app.st.cfg.feeds.clipboard = true;
        let item = StashKind::Text("password: A7b8C9d0".into());
        let copied = || crate::jobs::Copied { kind: item.clone(), picture: None, small: None };
        app.copied(copied());
        assert!(app.st.stash.items.is_empty());
        app.keep(item.clone());
        assert_eq!(app.st.stash.items[0].kind, item);
        app.st.cfg.feeds.skip_secrets = false;
        app.st.stash.clear();
        app.copied(copied());
        assert_eq!(app.st.stash.items[0].kind, item);
    }

    #[test]
    fn drag_leave_schedules_unhover_and_a_drop_extends_it() {
        let (mut app, _, _queue) = test_app();
        let deadline = |app: &App| app.timers.iter().find(|t| t.0 == Tick::Unhover).unwrap().1;
        let before = Instant::now();
        app.event(Ev::Drag(17, None));
        assert!(deadline(&app) >= before + Duration::from_millis(350));
        assert!(deadline(&app) <= Instant::now() + Duration::from_millis(350));
        let item = smooth_core::stash::StashKind::Text("Привет".into());
        let before = Instant::now();
        app.event(Ev::Keep(item.clone()));
        assert_eq!(app.st.stash.items[0].kind, item);
        assert!(deadline(&app) >= before + Duration::from_millis(1200));
        assert!(deadline(&app) <= Instant::now() + Duration::from_millis(1200));
    }

    #[test]
    fn notes_survive_close_and_switch_but_blank_drafts_do_not() {
        use crate::notes::{Action::*, Shelf};
        let (mut app, _, _queue) = test_app();
        let book = app.st.notebook.add_book("Trips".into());
        app.open(What::Notes, Some(1), None);
        app.memo_action(Browse(Shelf::Book(book)), 1);
        app.memo_action(New, 1);
        let id = app.st.pad.current.unwrap();
        app.st.area.edit.insert("hello\nworld");
        app.st.area.edit.place(3, false);
        app.st.pad.scroll.set(96.);
        app.close(false);
        let changed = app.st.memo(id).unwrap().changed;
        app.open(What::Notes, Some(1), None);
        assert_eq!(app.st.pad.current, Some(id));
        assert!(app.st.pad.shelf == Shelf::Book(book));
        assert_eq!(app.st.pad.scroll.get(), 96.);
        assert_eq!(app.st.area.edit.caret(), 3);
        app.st.area.edit.undo();
        assert!(app.st.area.edit.is_empty());
        app.st.area.edit.redo();
        app.memo_action(New, 1);
        assert_eq!(app.st.memo(id).unwrap().changed, changed);
        app.st.area.edit.undo();
        assert!(app.st.area.edit.is_empty());
        app.close(false);
        assert_eq!(app.st.notebook.notes.len(), 1);
        app.open(What::Notes, Some(1), None);
        app.memo_action(Trash, 1);
        assert_eq!(app.st.pad.undo, Some(id));
        assert!(app.st.memo(id).unwrap().removed.is_some());
        app.memo_action(Restore(id), 1);
        assert!(app.st.memo(id).unwrap().removed.is_none());
        assert_eq!(app.st.area.edit.text(), "hello\nworld");
        app.memo_action(DeleteBook(book), 1);
        assert!(app.st.memo(id).unwrap().removed.is_some());
        assert!(!app.st.notebook.books.iter().any(|b| b.id == book));
    }

    #[test]
    fn calendar_reminder_waits_for_a_free_island_and_opens_its_day() {
        let (mut app, _, _queue) = test_app();
        let start = util::local_now() + 300;
        let day = smooth_core::date::Date::of(start);
        app.st.cfg.home.calendar = false;
        app.st.own.push(store::OwnEvent { title: "Call https://meet.example.org".into(), start, all_day: Some(false) });
        app.say("Busy", "");
        app.event_reminder();
        assert!(app.event_pending && app.event_seen.is_empty());
        app.st.toast = None;
        app.event_reminder();
        assert_eq!(app.st.toast.as_ref().unwrap().to, To::Event(day, Some("https://meet.example.org".into())));
        app.act(Act::EventDay(day), app.keyboard());
        assert_eq!(app.panel(), Some(&What::Home));
        assert!(app.st.event_calendar && !app.st.cfg.home.calendar);
        assert_eq!(app.st.day, day);
        app.event_reminder();
        assert!(app.st.toast.is_none());
    }

    #[test]
    fn note_search_and_missed_reminder_open_by_id_without_history() {
        use crate::notes::Action;
        let (mut app, _, _queue) = test_app();
        let id = app.st.notebook.add(1, 1);
        let n = app.st.notebook.get_mut(id).unwrap();
        n.text = "Weekend\nsecretword".into();
        n.remind = Some(2);
        let other = app.st.notebook.add(1, 9);
        app.st.notebook.get_mut(other).unwrap().text = "Other".into();
        app.remind_note(42);
        assert_eq!(app.st.toast.take().unwrap().to, To::Memo(id));
        app.remind_note(43);
        assert!(app.st.toast.is_none());
        let h = crate::search::results(&app.st, "secretword").into_iter().next().unwrap();
        assert!(h.key.is_none());
        assert!(matches!(h.act, Act::Memo(Action::Open(i)) if i == id));
        app.act(h.act, app.keyboard());
        assert_eq!(app.st.pad.current, Some(id));
        assert_eq!(app.st.area.edit.text(), "Weekend\nsecretword");
    }

    #[test]
    fn only_a_successful_note_write_clears_the_pending_status() {
        let (mut app, _, _queue) = test_app();
        app.memo_action(crate::notes::Action::New, 1);
        app.st.area.edit.insert("Hello");
        app.edited(Field::Note);
        assert!(app.waiting(Tick::NoteSave) && app.st.pad.pending);
        app.note_save_result(Err(std::io::ErrorKind::PermissionDenied.into()));
        assert!(app.st.pad.failed && app.unsaved.notebook && app.waiting(Tick::NoteSave));
        app.note_save_result(Ok(()));
        assert!(!app.st.pad.failed && !app.st.pad.pending && !app.unsaved.notebook && !app.waiting(Tick::NoteSave));
        app.edited(Field::Note);
        assert!(!app.waiting(Tick::NoteSave));
    }

    #[test]
    fn restoring_notes_preserves_open_edits_and_both_versions() {
        let (mut app, _, _queue) = test_app();
        let id = app.st.notebook.add(1, 123);
        app.st.notebook.get_mut(id).unwrap().text = "first".into();
        let backup = app.all_settings();
        app.open(What::Notes, Some(1), None);
        app.st.area.edit.select_all();
        app.st.area.edit.insert("current");
        app.merge_notes(smooth_core::backup::read(&backup).unwrap().1);
        assert_eq!(app.st.memo(id).unwrap().text, "current");
        assert_eq!(app.st.area.edit.text(), "current");
        assert_ne!(app.st.notebook.find("first")[0].id, id);
        app.close(false);
        assert_eq!(app.st.notebook.notes.len(), 2);
    }

    #[test]
    fn note_panels_and_menus_fit_each_edge() {
        use crate::ui::{Ctx, Ui};
        use crate::{layout, views};
        use smooth_core::config::Edge;
        let (mut app, _, _queue) = test_app();
        let st = &mut app.st;
        let id = st.notebook.add(1, 123);
        st.notebook.get_mut(id).unwrap().text = "Title\n☐ item".into();
        st.note_rows();
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            st.cfg.bar.edge = edge;
            for width in [480., 590., 780., 850., 1280.] {
                let mut ctx = Ctx { apps: 0, monitor: 1, w: width, h: 480., zoom: 1. };
                let host = crate::overlay::hosted_by(st, &What::Notes).unwrap();
                assert_eq!(host, Island::Notes);
                let sh = &app.gfx.shared;
                let size = views::size(st, sh, layout::beside(st, ctx, host), &What::Notes);
                let (_, page) = layout::around(st, sh, &mut ctx, host, size).unwrap();
                assert!(page.x >= 0. && page.right() <= width && page.y >= 0. && page.bottom() <= ctx.h, "{edge:?} {page:?}");
                for detail in [false, true] {
                    st.pad.detail = detail;
                    app.gfx.offscreen(page.w.ceil() as u32, page.h.ceil() as u32, 1., |p| {
                        let mut ui = Ui::new(p, st, ctx);
                        views::notes::draw(&mut ui);
                        let mut areas: Vec<_> = ui.out.spots.iter().map(|s| s.r).collect();
                        if let Some((r, _)) = ui.out.body { areas.push(r); }
                        let text = ui.out.edits.iter().any(|e| e.0 == Field::Note);
                        assert_eq!(text, page.w >= 560. || detail);
                        assert_eq!(ui.out.body.is_some(), page.w >= 560. || !detail);
                        for (i, a) in areas.iter().enumerate() {
                            assert!(a.x >= 0. && a.y >= 0. && a.right() <= page.w && a.bottom() <= page.h);
                            for b in &areas[..i] {
                                assert!(a.x >= b.right() || b.x >= a.right() || a.y >= b.bottom() || b.y >= a.bottom(), "{edge:?}: {a:?}, {b:?}");
                            }
                        }
                        for m in [Menu::Remind(id), Menu::EmptyBin, Menu::EraseNote(id)] {
                            let size = views::size(st, sh, ctx, &What::Menu(m));
                            for from in [areas[0], *areas.last().unwrap()] {
                                let r = layout::by_button(st, ctx, from.offset(page.x, page.y), size, 7.);
                                assert!(r.x >= 0. && r.right() <= width && r.y >= 0. && r.bottom() <= ctx.h);
                                assert_eq!((r.w, r.h), size);
                            }
                        }
                    }).unwrap();
                }
            }
        }
    }

    #[test]
    fn note_editing_uses_visual_rows_and_publishes_the_plain_text() {
        use windows::Win32::UI::Input::KeyboardAndMouse::*;
        use smooth_core::config::Edge;
        use crate::ui::{Ctx, Role, Ui};
        let (mut app, _, _queue) = test_app();
        app.set_field(Some(Field::Note));
        let sample = "Header\nabcdef\nx\nabcdef\n☑ item\n👩‍👩‍👧\n";
        app.st.area.edit.insert(sample);
        let draw = |app: &App| {
            let ctx = Ctx { apps: 0, monitor: 1, w: 240., h: 104., zoom: 1. };
            app.gfx.offscreen(240, 104, 1., |p| {
                let mut ui = Ui::new(p, &app.st, ctx);
                ui.area(rect(0., 0., 240., 104.), Field::Note, "Notes");
                assert!(matches!(ui.out.spots[0].role, Role::Field));
                let c = ui.out.caret.unwrap();
                assert!(c.y >= 4. && c.bottom() <= 100.01);
            }).unwrap();
        };
        for edge in [Edge::Top, Edge::Left, Edge::Right, Edge::Bottom] {
            app.st.cfg.bar.edge = edge;
            for dark in [true, false] {
                app.st.pal = smooth_core::color::Palette::new(dark, app.st.accent, 0.5);
                draw(&app);
            }
        }
        assert!(app.st.area.offset() > 0.);
        app.st.area.edit.place(11, false);
        app.note_key(VK_DOWN, false, false);
        assert_eq!(app.st.area.edit.caret(), 15);
        app.note_key(VK_DOWN, false, false);
        assert_eq!(app.st.area.edit.caret(), 20);
        app.note_key(VK_HOME, false, false);
        app.note_key(VK_END, false, true);
        assert_eq!(app.st.area.edit.selected(), "abcdef");
        app.note_key(VK_NEXT, false, false);
        assert!(app.st.area.edit.caret() >= sample.chars().count() - 1);
        app.note_key(VK_PRIOR, false, false);
        assert!(app.st.area.edit.caret() < 22);
        app.note_key(VK_HOME, true, false);
        draw(&app);
        assert_eq!(app.st.area.offset(), 0.);
        app.note_key(VK_END, true, true);
        assert_eq!(app.st.area.edit.selected(), sample);
        app.note_key(VK_TAB, false, false);
        app.note_key(VK_RETURN, false, false);
        assert_eq!(app.st.draft(Field::Note), "    \n");
        app.note_key(VK_Z, true, false);
        app.note_key(VK_Z, true, true);
        assert_eq!(app.st.draft(Field::Note), "    \n");
        app.note_key(VK_Z, true, false);
        app.note_key(VK_Z, true, false);
        assert_eq!(app.st.draft(Field::Note), sample);
        app.note_key(VK_Y, true, false);
        assert_eq!(app.st.draft(Field::Note), "    ");
    }

    fn reply_note(id: u32, title: &str, body: &str) -> notify::Note {
        notify::Note {
            id,
            app: "Telegram".into(),
            aumid: "Telegram".into(),
            program: String::new(),
            title: title.into(),
            body: body.into(),
            at: 0,
            face: None,
            link: None,
            reply: Some(smooth_core::toast::Reply { input: "text".into(), placeholder: "Reply".into(), arguments: "send".into() }),
        }
    }

    #[test]
    fn one_press_starts_reply_on_island_or_home_and_keeps_it_without_expiring() {
        let (mut app, notes_rx, _queue) = test_app();
        let n1 = reply_note(1, "Alex", "Are you free at 7?");
        let n2 = reply_note(2, "Maria", "Second message");
        app.st.notes = vec![n1.clone()];
        app.st.toast = Some(Toast::new(n1.clone(), Instant::now(), Duration::from_secs(5), To::Sender));

        // Pressing Reply on the island turns the toast into an inline answer without opening Home.
        app.start_reply(n1.clone(), true, 1, rect(100.0, 0.0, 60.0, 30.0));
        assert!(app.shown.panel.is_none());
        assert!(app.st.toast.is_none());
        assert_eq!(app.st.field, Some(Field::Reply));
        assert_eq!(app.st.pill(), Pill::Reply);
        assert!(app.st.island_replying());

        // Pill expiry ticks and incoming alerts do not drop or replace the answer; new messages mark unseen.
        app.st.drafts.insert(Field::Reply, TextBox::new("On my way"));
        app.tick(Tick::Pill);
        app.toast(n2.clone());
        app.say("Notice", "Something else");
        app.st.volume_until = Some(Instant::now() + Duration::from_secs(4));
        assert_eq!(app.st.pill(), Pill::Reply);
        assert_eq!(app.st.draft(Field::Reply), "On my way");
        // What came last waits for its turn, with all its time.
        app.sync_toast_hold();
        assert!(app.st.toast.as_ref().is_some_and(|t| t.timer.until.is_none()));
        assert_eq!(app.st.unseen_notes(), 1);
        assert!(notes_rx.try_recv().is_err());

        // When the pill is taken off the bar, Reply falls back to Home in one press and keeps `replying`.
        app.cancel_reply();
        app.st.cfg.bar.show(Island::Pill, false);
        app.start_reply(n1.clone(), true, 1, rect(0.0, 0.0, 40.0, 30.0));
        assert_eq!(app.panel(), Some(&What::Home));
        assert_eq!(app.st.tab, Tab::Notes);
        assert!(app.st.home_replying());
        assert_eq!(app.st.field, Some(Field::Reply));

        // Pressing Reply from Home's own list also starts in one press.
        app.cancel_reply();
        app.start_reply(n1, false, 1, rect(0.0, 0.0, 40.0, 30.0));
        assert_eq!(app.panel(), Some(&What::Home));
        assert_eq!(app.st.tab, Tab::Notes);
        assert!(app.st.home_replying());
        assert_eq!(app.st.field, Some(Field::Reply));
        assert!(notes_rx.try_recv().is_err());
    }

    #[test]
    fn a_click_on_another_screen_closes_what_is_open_even_without_the_keyboard() {
        use crate::clicks::Click;
        let (mut app, _notes, _queue) = test_app();
        let far = Click { monitor: 2, ours: false, passive: false, keys: false };
        // In a game the keyboard may never have come here, so nothing says that it left.
        app.active = false;
        app.open(What::Start, Some(1), None);
        app.message(Msg::Click(Click { ours: true, ..far }));
        assert_eq!(app.panel(), Some(&What::Start));
        app.message(Msg::Click(far));
        assert!(app.shown.panel.is_none());
        // Twice, or with nothing open, changes nothing.
        app.message(Msg::Click(far));
        assert!(app.shown.panel.is_none());

        for what in [What::Home, What::Clips, What::Quick(Quick::Main), What::Widget(Island::Sound)] {
            app.open(what, Some(1), None);
            app.message(Msg::Click(Click { monitor: 1, passive: true, ..far }));
            assert!(app.shown.panel.is_some());
            app.message(Msg::Click(Click { passive: true, ..far }));
            assert!(app.shown.panel.is_none());
        }
        // What only passes by and the choice of windows have their own ways to go.
        app.open(What::Start, Some(1), None);
        app.soft = true;
        app.message(Msg::Click(far));
        assert!(app.shown.panel.is_some());
        app.close(false);
        app.open(What::Switcher, Some(1), None);
        app.message(Msg::Click(far));
        assert!(app.shown.panel.is_some());
        app.close(false);
        // The settings stay, only the menu above them goes.
        app.open(What::Settings(Page::General), Some(1), None);
        app.open_menu(What::Menu(Menu::Bar), 1, Rect::default());
        app.message(Msg::Click(far));
        assert!(app.shown.menu.is_none() && app.shown.desk.is_some());
    }

    #[test]
    fn esc_cross_and_opening_panel_cancel_reply_without_sending() {
        let (mut app, notes_rx, _queue) = test_app();
        let n = reply_note(1, "Alex", "Ping");
        app.st.notes = vec![n.clone()];

        // Cross cancels without sending.
        app.start_reply(n.clone(), true, 1, Rect::default());
        app.st.drafts.insert(Field::Reply, TextBox::new("Draft 1"));
        app.act(Act::CancelReply, crate::acts::At { monitor: 1, slot: Slot::Bar(Island::Pill), from: Rect::default(), x: 0.0, y: 0.0 });
        assert!(app.st.replying.is_none());
        assert!(app.st.draft(Field::Reply).is_empty());
        assert!(notes_rx.try_recv().is_err());

        // Esc cancels without sending.
        app.start_reply(n.clone(), true, 1, Rect::default());
        app.st.drafts.insert(Field::Reply, TextBox::new("Draft 2"));
        app.event(Ev::Key(windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE.0));
        assert!(app.st.replying.is_none());
        assert!(app.st.field.is_none());
        assert!(notes_rx.try_recv().is_err());

        // Opening any panel cancels without sending.
        app.start_reply(n.clone(), true, 1, Rect::default());
        app.st.drafts.insert(Field::Reply, TextBox::new("Draft 3"));
        app.open(What::Quick(Quick::Main), Some(1), None);
        assert!(app.st.replying.is_none());
        assert!(notes_rx.try_recv().is_err());
        app.close(false);

        // Clicking elsewhere keeps non-empty draft (without sending), cancels when empty.
        app.start_reply(n.clone(), true, 1, Rect::default());
        app.st.drafts.insert(Field::Reply, TextBox::new("Keep me"));
        app.leave_island_reply();
        assert!(app.st.island_replying());
        assert_eq!(app.st.draft(Field::Reply), "Keep me");
        assert!(app.st.field.is_none());
        assert!(notes_rx.try_recv().is_err());

        app.st.drafts.insert(Field::Reply, TextBox::default());
        app.leave_island_reply();
        assert!(app.st.replying.is_none());
        assert!(notes_rx.try_recv().is_err());
    }

    #[test]
    fn alarm_preempts_island_reply_and_restores_draft_and_reply_outcomes_work() {
        let (mut app, _notes_rx, _queue) = test_app();
        let n = reply_note(5, "Alex", "Ready?");
        app.st.notes = vec![n.clone()];
        app.start_reply(n.clone(), true, 1, Rect::default());
        app.st.drafts.insert(Field::Reply, TextBox::new("Almost there"));

        // Ringing alarm takes the pill; stopping it returns the answer with its draft intact.
        app.st.ringing = Some(Ringing { id: 9, hour: 8, minute: 0, label: "Alarm".into(), since: Instant::now() });
        assert_eq!(app.st.pill(), Pill::Alarm);
        app.dismiss_alarm();
        assert_eq!(app.st.pill(), Pill::Reply);
        assert_eq!(app.st.draft(Field::Reply), "Almost there");
        assert_eq!(app.st.field, Some(Field::Reply));

        // Failure keeps text and switches to Failed so user can retry.
        app.st.replying.as_mut().unwrap().stage = ReplyStage::Sending;
        app.notes(notify::Event::Replied(5, false));
        assert_eq!(app.st.replying.as_ref().map(|r| r.stage), Some(ReplyStage::Failed));
        assert_eq!(app.st.draft(Field::Reply), "Almost there");

        // Success clears draft, shows Sent for 2 s, then returns the island to normal on Tick::Pill.
        app.st.replying.as_mut().unwrap().stage = ReplyStage::Sending;
        app.notes(notify::Event::Replied(5, true));
        assert!(matches!(app.st.replying.as_ref().map(|r| r.stage), Some(ReplyStage::Sent(_))));
        assert!(app.st.draft(Field::Reply).is_empty());
        app.st.replying.as_mut().unwrap().stage = ReplyStage::Sent(Instant::now() - Duration::from_millis(10));
        app.tick(Tick::Pill);
        assert!(app.st.replying.is_none());
    }

    #[test]
    fn held_toast_does_not_expire_and_keeps_remaining_fraction() {
        let (mut app, _, _queue) = test_app();
        let n = reply_note(3, "Mail", "Hello");
        let t0 = Instant::now() - Duration::from_secs(4);
        app.st.toast = Some(Toast::new(n, t0, Duration::from_secs(10), To::Sender));

        // Hovering over Island::Pill holds the toast countdown at ~60%.
        app.hover = Some((1, Slot::Bar(Island::Pill), None));
        app.sync_toast_hold();
        let held_frac = app.st.toast.as_ref().unwrap().timer.fraction(Instant::now());
        assert!((0.5..=0.65).contains(&held_frac), "expected ~0.6 remaining, got {held_frac}");
        assert!(app.st.toast.as_ref().unwrap().timer.until.is_none());

        // Tick::Pill does not dismiss a held toast.
        app.tick(Tick::Pill);
        assert!(app.st.toast.is_some());

        // Leaving resumes from the remaining fraction instead of jumping back to 1.0.
        app.hover = None;
        app.sync_toast_hold();
        let resumed_frac = app.st.toast.as_ref().unwrap().timer.fraction(Instant::now());
        assert!(app.st.toast.as_ref().unwrap().timer.until.is_some());
        assert!((resumed_frac - held_frac).abs() < 0.05, "resumed {resumed_frac} jumped from held {held_frac}");
    }

    #[test]
    fn shot_dismiss_clears_pill_without_removing_stash_or_breaking_drag() {
        let (mut app, _, _queue) = test_app();
        let pic = smooth_core::stash::Picture { w: 640, h: 360, bytes: 1234, shot: true };
        app.st.stash.push(StashKind::Image("shot-keep.png".into()), 100, Some(pic));
        let id = app.st.stash.items[0].id;
        app.st.shot = Some(Shot { id, until: Instant::now() + Duration::from_secs(60), away: false });
        assert_eq!(app.st.pill(), Pill::Shot);

        let at = crate::acts::At { monitor: 1, slot: Slot::Bar(Island::Pill), from: Rect::default(), x: 0.0, y: 0.0 };
        app.act(Act::ShotDismiss, at);
        assert!(app.st.shot.is_none());
        assert_ne!(app.st.pill(), Pill::Shot);
        assert!(app.shown.panel.is_none());
        assert!(app.st.stash.get(id).is_some());
        assert_eq!(app.st.stash.items.len(), 1);
        assert_ne!(app.dirty & topic::PILL, 0);

        // When the screenshot is being dragged away (`away: true` without an incoming flight), dismiss does not disrupt it.
        app.st.shot = Some(Shot { id, until: Instant::now() + Duration::from_secs(60), away: true });
        app.act(Act::ShotDismiss, at);
        assert!(app.st.shot.is_some());
        assert!(app.st.stash.get(id).is_some());

        // While flying into the pill (`Tick::Land` pending), dismiss cancels the flight cleanly and keeps the stash item.
        app.at(Tick::Land, Instant::now() + Duration::from_secs(1));
        app.act(Act::ShotDismiss, at);
        assert!(app.st.shot.is_none());
        assert!(!app.waiting(Tick::Land));
        assert!(app.st.stash.get(id).is_some());
    }

    #[test]
    fn start_recents_require_a_click_and_a_selection_and_escape_in_two_steps() {
        use windows::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP};
        let (mut app, _, _queue) = test_app();
        app.apps_at = Some(Instant::now());
        app.st.cfg.search.recent = false;
        app.shown.panel = Some(Panel::new(What::Start, 1, Rect::default()));
        app.prepare(&What::Start);
        assert_eq!(app.st.field, Some(Field::Search));
        assert!(!app.st.search_recents);
        let h = crate::search::results(&app.st, "some web query").remove(0);
        app.record_search_pick(&h);
        assert!(app.st.search_history.is_empty()); // hands_off
        app.run.hands_off = false;
        app.st.search_history.remember("web:one", false);
        app.st.search_history.remember("web:two", false);
        app.st.drafts.insert(Field::Search, TextBox::new("x"));
        app.edited(Field::Search);
        app.input(Ev::Key(VK_ESCAPE.0));
        assert!(!app.st.search_recents && app.st.results.is_empty());
        app.st.letters = true;
        app.act(Act::Field(Field::Search), app.keyboard());
        assert!(app.st.showing_recents() && !app.st.letters);
        assert_eq!(app.st.results.len(), 2);
        assert!(app.st.results.get(app.st.selected).is_none());
        for h in &mut app.st.results {
            h.act = Act::None;
        }
        app.input(Ev::Key(VK_RETURN.0));
        assert!(!app.unsaved.search_history);
        assert!(app.shown.panel.is_some());
        app.input(Ev::Key(VK_DOWN.0));
        assert_eq!(app.st.selected, 0);
        app.input(Ev::Key(VK_UP.0));
        assert_eq!(app.st.selected, 1);
        app.input(Ev::Key(VK_RETURN.0));
        assert_eq!(app.st.results[0].title, "one");
        assert!(app.unsaved.search_history);
        app.st.drafts.insert(Field::Search, TextBox::new("2+2"));
        app.edited(Field::Search);
        assert_eq!(app.st.results[0].title, "4");
        app.input(Ev::Key(VK_ESCAPE.0));
        assert!(app.st.showing_recents());
        assert_eq!(app.st.results[0].title, "one");
        assert!(app.st.results.get(app.st.selected).is_none());
        app.input(Ev::Key(VK_ESCAPE.0));
        assert!(!app.st.search_recents && app.shown.panel.is_some());
        app.input(Ev::Key(VK_ESCAPE.0));
        assert!(app.shown.panel.is_none());
        app.st.search_recents = true;
        app.prepare(&What::Start);
        assert!(!app.st.search_recents);
    }

    #[test]
    fn checked_files_keep_their_names_and_never_undo_removal() {
        let (mut app, _, _queue) = test_app();
        app.run.hands_off = false;
        app.shown.panel = Some(Panel::new(What::Start, 1, Rect::default()));
        app.st.search_recents = true;
        let (gone, kept, removed) = (r"file:C:\gone.txt", r"file:C:\work", r"file:C:\removed");
        for key in [gone, kept, removed] {
            app.st.search_history.remember(key, false);
        }
        app.forget_search(Some(removed));
        let folder = os::files::Hit { path: r"C:\Work".into(), name: "Work".into(), folder: true };
        app.message(Msg::RecentFiles(vec![(removed.into(), Some(folder.clone())), (gone.into(), None), (kept.into(), Some(folder))]));
        assert_eq!(app.st.results.len(), 1);
        assert_eq!(app.st.results[0].title, "Work");
        assert_eq!(app.st.results[0].kind, tr("Folder"));
        app.forget_search(None);
        assert!(app.st.results.is_empty());
        assert!(app.unsaved.search_history);
    }

    #[test]
    fn recents_support_30_rows_arrows_and_preserve_pins_scroll() {
        use windows::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_ESCAPE, VK_UP};
        let (mut app, _, _queue) = test_app();
        app.run.hands_off = false;
        app.shown.panel = Some(Panel::new(What::Start, 1, Rect::default()));
        app.prepare(&What::Start);
        assert_eq!(app.st.start_pins_scroll.get(), 0.0);

        for i in 0..30 {
            app.st.search_history.remember(&format!("web:item{i}"), false);
        }
        // Pins scrolled down before opening recents.
        app.st.start_pins_scroll.set(240.0);
        app.act(Act::Field(Field::Search), app.keyboard());
        assert!(app.st.showing_recents());
        assert_eq!(app.st.results.len(), 30);
        assert_eq!(app.st.jump.get(), None);
        assert_eq!(app.st.start_pins_scroll.get(), 240.0);

        // Arrow Down / Up reach beyond 8 rows (all 30) and request smooth reveal.
        app.input(Ev::Key(VK_UP.0));
        assert_eq!(app.st.selected, 29);
        assert!(app.reveal);
        app.reveal = false;
        for _ in 0..10 {
            app.input(Ev::Key(VK_DOWN.0));
        }
        assert_eq!(app.st.selected, 9);
        assert!(app.reveal);

        // Returning to pins leaves recents without disturbing saved pins scroll.
        app.input(Ev::Key(VK_ESCAPE.0));
        assert!(!app.st.search_recents);
        assert_eq!(app.st.start_pins_scroll.get(), 240.0);

        // Opening recents again resets jump to top while pins scroll stays intact.
        app.st.jump.set(Some(99.0));
        app.act(Act::Field(Field::Search), app.keyboard());
        assert_eq!(app.st.jump.get(), None);
        assert_eq!(app.st.start_pins_scroll.get(), 240.0);
    }

    #[test]
    fn start_folder_rename_escape_open_folder_and_ungroup_work_cleanly() {
        use crate::views::start::{self, PinDrop, RenameError};
        let (mut app, _, _queue) = test_app();
        app.st.cfg.bar.start_pins = Some(["folder:Папка|a|b", "folder:Игры|c|d", "e"].map(String::from).to_vec());

        // Start renaming "Папка": text is selected in full.
        app.start_folder_rename("Папка".into());
        assert_eq!(app.st.renaming_folder.as_deref(), Some("Папка"));
        assert_eq!(app.st.field, Some(Field::FolderName));
        let tb = app.st.drafts.get(&Field::FolderName).unwrap();
        assert_eq!(tb.selected(), "Папка");

        // Taken name shows hint and keeps field open.
        app.st.drafts.insert(Field::FolderName, TextBox::new("Игры"));
        assert!(!app.finish_folder_rename());
        assert_eq!(app.st.folder_error, Some(RenameError::Taken));
        assert_eq!(app.st.field, Some(Field::FolderName));
        assert_eq!(app.st.renaming_folder.as_deref(), Some("Папка"));

        // Pipe character shows hint and keeps field open.
        app.st.drafts.insert(Field::FolderName, TextBox::new("Bad|Name"));
        assert!(!app.finish_folder_rename());
        assert_eq!(app.st.folder_error, Some(RenameError::Invalid));
        assert_eq!(app.st.field, Some(Field::FolderName));

        // Empty name leaves the previous name and closes the field.
        app.st.drafts.insert(Field::FolderName, TextBox::new("   "));
        assert!(app.finish_folder_rename());
        assert!(app.st.renaming_folder.is_none());
        assert_eq!(start::folders(&start::saved_pinned(&app.st)), vec!["Папка", "Игры"]);

        // Escape key keeps the previous name without closing Start.
        app.shown.panel = Some(Panel::new(What::Start, 1, Rect::default()));
        app.start_folder_rename("Папка".into());
        app.st.drafts.insert(Field::FolderName, TextBox::new("Другое"));
        app.input(Ev::Key(windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE.0));
        assert!(app.st.renaming_folder.is_none());
        assert!(app.shown.panel.is_some());
        assert_eq!(app.st.field, Some(Field::Search));
        assert_eq!(start::folders(&start::saved_pinned(&app.st)), vec!["Папка", "Игры"]);

        // Renaming an open folder updates st.folder key too so it stays open.
        app.st.folder = Some("Папка".into());
        app.start_folder_rename("Папка".into());
        app.st.drafts.insert(Field::FolderName, TextBox::new("  Работа  "));
        assert!(app.finish_folder_rename());
        assert_eq!(app.st.folder.as_deref(), Some("Работа"));
        assert_eq!(start::saved_pinned(&app.st), ["folder:Работа|a|b", "folder:Игры|c|d", "e"]);

        // Ungrouping an open folder closes it and restores apps in order at its position.
        let at = crate::acts::At { monitor: 1, slot: Slot::Pop, from: Rect::default(), x: 0.0, y: 0.0 };
        app.act(Act::UngroupFolder("Работа".into()), at);
        assert!(app.st.folder.is_none());
        assert_eq!(start::saved_pinned(&app.st), ["a", "b", "folder:Игры|c|d", "e"]);

        // Tick::PinFolder enables folder_preview only while holding over the target's centre.
        let saved_before = start::saved_pinned(&app.st);
        app.st.lifted = Some("a".into());
        app.st.pin_drop = Some(PinDrop::MakeFolder("b".into()));
        app.grab = crate::input::Grab::Pin("a".into(), 1, Slot::Pop);
        app.tick(Tick::PinFolder);
        assert_eq!(app.st.folder_preview.as_deref(), Some("b"));

        // Escape while dragging a pin cancels preview and restores saved pins unchanged.
        app.st.pin_preview = Some(["b", "a", "folder:Игры|c|d", "e"].map(String::from).to_vec());
        app.after(Tick::PinFolder, 250);
        app.after(Tick::PinBack, 400);
        app.input(Ev::Key(windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE.0));
        assert!(app.st.lifted.is_none());
        assert!(app.st.pin_preview.is_none());
        assert!(app.st.pin_drop.is_none());
        assert!(app.st.folder_preview.is_none());
        assert!(!app.waiting(Tick::PinFolder));
        assert!(!app.waiting(Tick::PinBack));
        assert_eq!(start::saved_pinned(&app.st), saved_before);
    }

    #[test]
    fn only_ungroup_on_the_animated_start_grid_arms_folder_flights() {
        use crate::views::start::saved_pinned;
        let (mut app, _, _queue) = test_app();
        app.shown.panel = Some(Panel::new(What::Start, 1, Rect::default()));
        let at = crate::acts::At { monitor: 1, slot: Slot::Pop, from: Rect::default(), x: 0.0, y: 0.0 };
        let pins = ["a", "folder:Work|b|c", "folder:More|d|e", "f"].map(String::from).to_vec();
        app.st.cfg.bar.start_pins = Some(pins.clone());
        app.act(Act::FromFolder("b".into()), at);
        app.act(Act::UngroupFolder("Missing".into()), at);
        assert!(app.st.ungrouping.take().is_empty());

        for (reduced, open) in [(true, false), (false, true), (false, false)] {
            app.motion.reduced = reduced;
            app.st.folder = open.then(|| "Work".into());
            app.st.cfg.bar.start_pins = Some(pins.clone());
            app.act(Act::UngroupFolder("Work".into()), at);
            assert!(app.st.folder.is_none());
            assert_eq!(saved_pinned(&app.st), ["a", "b", "c", "folder:More|d|e", "f"]);
            if reduced || open {
                assert!(app.st.ungrouping.take().is_empty());
            } else {
                app.act(Act::UngroupFolder("More".into()), at);
                assert_eq!(saved_pinned(&app.st), ["a", "b", "c", "d", "e", "f"]);
                assert_eq!(app.st.ungrouping.take(), pins[1..3]);
                assert!(app.st.ungrouping.take().is_empty());
            }
        }
    }

    #[test]
    fn ungroup_last_column_keeps_scroll_and_all_destinations_even_below_the_view() {
        use crate::surface::{Cx, Surface};
        use crate::ui::Ctx;
        use smooth_compose::{glass::Shade, parts::Lens, Backdrop, GlassStyle};
        let (mut app, _, _queue) = test_app();
        app.shown.panel = Some(Panel::new(What::Start, 1, Rect::default()));
        let mut pins: Vec<_> = (0..24).map(|i| format!("id{i}")).collect();
        pins[11] = "folder:Work|a|b|c|d|e|f|g|h|i|j|k|l".into();
        app.st.cfg.bar.start_pins = Some(pins);
        let lens = Lens::new(&app.gfx).unwrap();
        let ctx = Ctx { w: 1280.0, h: 720.0, monitor: 1, apps: 0, zoom: 1.0 };
        let scale = 1.5;
        let style = GlassStyle::new(&app.gfx, Backdrop::Solid, scale, Shade { on: false, strength: 1.0, soft: 0.5 }).unwrap();
        let r = rect(0.0, 0.0, 640.0, 300.0);
        let cx = Cx { gfx: &app.gfx, st: &app.st, motion: app.motion, ctx, scale, base: scale, lens: &lens, changing_theme: false, pal: None };
        let mut s = Surface::new(&cx, &style, (1920.0, 1080.0), &What::Start, r, (0.0, 0.0), 0.0).unwrap();
        s.page.scroll_to(&cx, &What::Start, 100.0).unwrap();
        let at = crate::acts::At { monitor: 1, slot: Slot::Pop, from: Rect::default(), x: 0.0, y: 0.0 };
        app.act(Act::UngroupFolder("Work".into()), at);
        let cx = Cx { gfx: &app.gfx, st: &app.st, motion: app.motion, ctx, scale, base: scale, lens: &lens, changing_theme: false, pal: None };
        s.update(&cx, &style, &What::Start, r, topic::APPS, None).unwrap();
        assert!(app.st.ungrouping.take().is_empty());
        assert_eq!(s.page.scrolled(), 100.0);
        for (i, id) in crate::views::start::saved_pinned(&app.st).iter().enumerate() {
            let p = Place::Body(i);
            assert!(matches!(&s.page.spot(p).unwrap().act, Act::Launch(key) if key == id));
            if id == "l" {
                assert!(!s.page.in_view(s.page.place(p).unwrap()));
            }
        }
    }

    #[test]
    fn start_unpin_keeps_the_lifted_card_at_release_with_a_near_far_or_missing_row() {
        use crate::overlay::Cargo;
        use crate::surface::{px, Cx, Surface};
        use crate::ui::Ctx;
        use crate::views::start;
        use smooth_compose::{glass::Shade, parts::Lens, Backdrop, GlassStyle};
        let (mut app, _, _queue) = test_app();
        app.shown.panel = Some(Panel::new(What::Start, 1, Rect::default()));
        app.st.cfg.search.all_apps = true;
        app.st.apps = ('A'..='Z').map(|c| os::apps::App {
            id: c.to_string(), name: c.to_string(), ..Default::default()
        }).collect();
        app.st.cfg.bar.start_pins = Some(["A", "Z", "missing"].map(String::from).to_vec());
        assert!(start::letter_at(&app.st, 'A') < 300.0);
        assert!(start::letter_at(&app.st, 'Z') > 1000.0);
        assert!(app.st.app("missing").is_none());
        let release = (-780, 450);
        let origin = (-1920, 0);
        let lens = Lens::new(&app.gfx).unwrap();
        let ctx = Ctx { w: 1280.0, h: 720.0, monitor: 1, apps: 3, zoom: 1.0 };
        for id in ["A", "Z", "missing"] {
            app.last = release;
            app.drop_pin_body(id.into(), true, Some((140.0, 156.0, 600.0)), None, None);
            assert!(!start::is_pinned(&app.st, id));
            assert!(app.st.pin_out.take().is_none());
            assert!(!app.st.cargo_instant.take());
            let plan = app.st.pin_melt.as_ref().unwrap();
            assert_eq!(plan.app, id);
            assert_eq!(plan.at, release);
            for scale in [1.0, 1.25, 1.5] {
                let start = Cargo::pin(release).bounds(origin, scale);
                let end = Cargo::pin(plan.at).bounds(origin, scale);
                assert_eq!(start, end);
                let gfx = &app.gfx;
                let style = GlassStyle::new(gfx, Backdrop::Solid, scale, Shade { on: false, strength: 1.0, soft: 0.5 }).unwrap();
                let cx = Cx { gfx, st: &app.st, motion: app.motion, ctx, scale, base: scale, lens: &lens, changing_theme: false, pal: None };
                let mut s = Surface::new(&cx, &style, (1920.0, 1080.0), &What::Lifted, start, (0.0, 0.0), 0.0).unwrap();
                s.glass.show().unwrap();
                s.release_pin(id, app.motion).unwrap();
                let centre = s.glass.root.CenterPoint().unwrap();
                let r = px(start, scale);
                assert_eq!((centre.X, centre.Y), (r.cx(), r.cy()));
                assert_eq!(s.glass.target().rect, r);
                assert!(s.glass.leaving());
                assert!(s.tick(Instant::now() + Duration::from_secs(1)).is_none());
                assert!(!s.glass.leaving());
            }
        }
    }

    #[test]
    fn start_grid_transfers_keep_bar_pins_and_only_animate_real_changes() {
        use crate::views::start::{self, PinOut};
        let (mut app, _, _queue) = test_app();
        app.shown.panel = Some(Panel::new(What::Start, 1, Rect::default()));
        let bar = ["a", "b", "folder:Work|c"].map(String::from).to_vec();
        app.st.cfg.bar.pins = Some(bar.clone());
        app.st.cfg.bar.start_pins = None;
        let below = Some((140.0, 156.0, 600.0));
        let preview = start::unpin_preview(&bar, "a", true, below);
        // Outside, search and footer all have no body point, even after a valid preview.
        app.drop_pin_body("a".into(), true, None, None, preview.clone());
        app.drop_pin_body("folder:Work|c".into(), true, below, None, None);
        app.drop_pin_body("a".into(), false, below, None, None);
        app.drop_pin_body("d".into(), false, below, None, None);
        assert!(app.st.cfg.bar.start_pins.is_none());
        assert!(app.st.pin_out.take().is_none());
        assert!(app.st.pin_melt.is_none());

        app.st.pin_preview = preview;
        app.st.pin_from_grid = true;
        app.st.lifted = Some("a".into());
        app.grab = crate::input::Grab::Pin("a".into(), 1, Slot::Pop);
        app.input(Ev::Key(windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE.0));
        assert!(app.st.pin_preview.is_none());
        assert!(app.st.cfg.bar.start_pins.is_none());
        assert!(app.st.pin_out.take().is_none());
        assert!(app.st.pin_melt.is_none());

        app.drop_pin_body("a".into(), true, below, None, None);
        assert_eq!(start::saved_pinned(&app.st), ["b", "folder:Work|c"]);
        assert_eq!(app.st.pins(), bar.as_slice());
        assert!(app.st.pin_out.take().is_none());
        assert_eq!(app.st.pin_melt.take(), Some(start::PinMelt { app: "a".into(), at: app.last }));
        let empty = Some((550.0, 75.0, 600.0));
        app.drop_pin_body("a".into(), false, empty, None, None);
        let flight = app.st.pin_out.take().unwrap();
        assert_eq!(flight, PinOut { app: "a".into(), from: (550.0, 75.0) });
        // The next frame would take it; there is no screen here.
        assert!(app.st.cargo_instant.take());
        assert!(app.st.pin_melt.is_none());
        assert_eq!(start::plan_pin_flight(flight.from, rect(200.0, 30.0, 100.0, 92.0), 0.0, 300.0).end, (250.0, 65.0));
        app.drop_pin_body("b".into(), true, empty, None, None);
        assert_eq!(start::saved_pinned(&app.st), ["folder:Work|c", "a", "b"]);
        assert!(app.st.pin_out.take().is_none());

        let at = crate::acts::At { monitor: 1, slot: Slot::Pop, from: Rect::default(), x: 0.0, y: 0.0 };
        for id in ["a", "c"] {
            app.act(Act::StartPin(id.into(), true), at);
            assert!(app.st.pin_appear.take().is_none());
        }
        app.act(Act::StartPin("d".into(), true), at);
        assert_eq!(app.st.pin_appear.take().as_deref(), Some("d"));
        app.act(Act::StartPin("d".into(), false), at);
        assert!(app.st.pin_appear.take().is_none());
        app.motion.reduced = true;
        app.drop_pin_body("a".into(), true, below, None, None);
        assert!(!start::is_pinned(&app.st, "a"));
        assert!(app.st.pin_out.take().is_none());
        assert!(app.st.pin_melt.is_none());
        assert!(!app.st.cargo_instant.take());
        app.act(Act::StartPin("a".into(), true), at);
        assert!(app.st.pin_appear.take().is_none());
        assert_eq!(app.st.pins(), bar.as_slice());
    }

    #[test]
    fn existing_folder_landings_use_the_miniature_or_sink_into_the_centre() {
        use crate::views::start;
        let (mut app, _, _queue) = test_app();
        app.shown.panel = Some(Panel::new(What::Start, 1, Rect::default()));
        for count in [0, 1, 3, 4, 10] {
            let mut folder = String::from("folder:Work");
            for i in 0..count {
                folder.push_str(&format!("|app{i}"));
            }
            // From the grid (the folder shifts left), a list, or another folder after holding.
            for (first, from_grid) in [("a", true), ("b", false), ("folder:Other|a|b", false)] {
                app.st.cfg.bar.start_pins = Some(vec![first.into(), folder.clone(), "c".into()]);
                app.drop_pin_body("a".into(), from_grid, Some((164.0, 82.0, 600.0)), None, None);
                let land = app.st.pin_land.take().unwrap();
                assert_eq!(land.folder, "Work");
                assert_eq!(land.app, "a");
                assert_eq!(land.from, (164.0, 82.0));
                assert_eq!(land.slot, count);
                assert!(land.from_app.is_none());
                let x = if from_grid { 0.0 } else { 100.0 };
                let target = land.target(rect(x, 30.0, 100.0, 92.0));
                let expected = match count {
                    0 => (32.0, 47.0),
                    1 => (51.0, 47.0),
                    3 => (51.0, 66.0),
                    _ => (41.5, 56.5),
                };
                assert_eq!(target, rect(x + expected.0, expected.1, 17.0, 17.0));
                let pins = start::saved_pinned(&app.st);
                assert_eq!(pins[usize::from(!from_grid)], format!("{folder}|a"));
                assert_eq!(start::folder_of(&pins, "a"), Some("Work"));
                assert!(!pins.iter().any(|p| p == "a"));
                assert!(app.st.pin_out.take().is_none());
            }
        }
        app.motion.reduced = true;
        app.st.cfg.bar.start_pins = Some(["a", "folder:Work|b|c|d|e"].map(String::from).to_vec());
        app.drop_pin_body("a".into(), true, Some((150.0, 65.0, 600.0)), None, None);
        assert_eq!(start::saved_pinned(&app.st), ["folder:Work|b|c|d|e|a"]);
        assert!(app.st.pin_land.take().is_none());
        assert!(app.st.pin_out.take().is_none());
    }

    #[test]
    fn dropping_from_a_folder_uses_the_chosen_grid_cell_even_without_a_preview() {
        use crate::views::start;
        let (mut app, _, _queue) = test_app();
        app.shown.panel = Some(Panel::new(What::Start, 1, Rect::default()));
        for reduced in [false, true] {
            app.motion.reduced = reduced;
            app.st.cfg.bar.start_pins = Some(["folder:Work|a|b", "c", "d", "e"].map(String::from).to_vec());
            app.drop_pin_body("a".into(), false, Some((205.0, 65.0, 600.0)), None, None);
            assert_eq!(start::saved_pinned(&app.st), ["folder:Work|b", "c", "a", "d", "e"]);
            assert_eq!(app.st.pin_out.take().is_some(), !reduced);
            assert!(app.st.pin_land.take().is_none());
        }
    }

    #[test]
    fn start_pin_fly_out_hold_escape_menu_and_reduced_motion() {
        use crate::overlay::Cargo;
        use crate::views::start::{self, PinOut};
        let (mut app, _, _queue) = test_app();
        let initial = ["folder:Work|a|b", "c", "d"].map(String::from).to_vec();
        app.st.cfg.bar.start_pins = Some(initial.clone());
        app.shown.panel = Some(Panel::new(What::Start, 1, Rect::default()));
        let at_pop = crate::acts::At { monitor: 1, slot: Slot::Pop, from: Rect::default(), x: 180.0, y: 92.0 };

        // 1. Holding 400 ms on the folder header folds back to main without changing pins or dropping cargo.
        app.st.folder = Some("Work".into());
        app.st.lifted = Some("a".into());
        app.shown.cargo = Some(Cargo { win: 0, app: true, at: (180, 92), grip: (30.0, 30.0), home: Rect::default(), to: None });
        app.grab = crate::input::Grab::Pin("a".into(), 1, Slot::Pop);
        app.return_from_folder(at_pop);
        assert!(app.st.folder.is_none());
        assert_eq!(app.st.closing_folder.take().as_deref(), Some("Work"));
        assert_eq!(app.st.lifted.as_deref(), Some("a"));
        assert!(app.shown.cargo.is_some());
        assert!(matches!(app.grab, crate::input::Grab::Pin(ref id, ..) if id == "a"));
        assert_eq!(start::saved_pinned(&app.st), initial);
        assert!(app.st.pin_out.take().is_none());

        // 2. Escape after hold cancels the drag and loses nothing, even if a grid preview was active.
        app.st.pin_preview = Some(["folder:Work|b", "c", "a", "d"].map(String::from).to_vec());
        app.input(Ev::Key(windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE.0));
        assert!(matches!(app.grab, crate::input::Grab::None));
        assert!(app.st.lifted.is_none());
        assert!(app.shown.cargo.is_none());
        assert!(app.st.pin_preview.is_none());
        assert!(app.st.pin_out.take().is_none());
        assert_eq!(start::saved_pinned(&app.st), initial);

        // 3. Dropping on the open folder header switches to main, takes the app out, and arms PinOut.
        app.st.folder = Some("Work".into());
        app.drop_from_folder("a".into(), at_pop, Some((162.0, 14.0)));
        assert!(app.st.folder.is_none());
        assert_eq!(app.st.closing_folder.take().as_deref(), Some("Work"));
        let flight = app.st.pin_out.take().unwrap();
        assert_eq!(flight, PinOut { app: "a".into(), from: (162.0, 14.0) });
        assert!(app.st.pin_melt.is_none());
        assert_eq!(start::plan_pin_flight(flight.from, rect(300.0, 30.0, 100.0, 92.0), 0.0, 300.0).end, (350.0, 65.0));
        assert!(app.st.cargo_instant.take());
        assert_eq!(start::saved_pinned(&app.st), ["folder:Work|b", "c", "d", "a"]);

        // 4. Dropping on the main page's hint header (after hold returned to main) also arms PinOut
        //    and leaves an emptied folder in place as before.
        app.drop_from_folder("b".into(), at_pop, Some((140.0, 12.0)));
        assert!(app.st.folder.is_none());
        assert!(app.st.closing_folder.take().is_none());
        assert_eq!(app.st.pin_out.take(), Some(PinOut { app: "b".into(), from: (140.0, 12.0) }));
        assert!(app.st.cargo_instant.take());
        assert_eq!(start::saved_pinned(&app.st), ["folder:Work", "c", "d", "a", "b"]);

        // 5. The menu keeps the folder open, and the app still goes to the end of the main grid.
        app.st.cfg.bar.start_pins = Some(initial.clone());
        app.st.folder = Some("Work".into());
        let at_menu = crate::acts::At { monitor: 1, slot: Slot::Menu, from: Rect::default(), x: 0.0, y: 0.0 };
        app.act(Act::FromFolder("a".into()), at_menu);
        assert_eq!(app.st.folder.as_deref(), Some("Work"));
        assert!(app.st.closing_folder.take().is_none());
        assert!(app.st.pin_out.take().is_none());
        assert_eq!(start::saved_pinned(&app.st), ["folder:Work|b", "c", "d", "a"]);

        // 6. With reduced motion ("without animations"), dropping still closes the folder and moves the pin,
        //    but does not arm a flight.
        app.motion.reduced = true;
        app.st.cfg.bar.start_pins = Some(initial);
        app.st.folder = Some("Work".into());
        app.st.cargo_instant.set(false);
        app.drop_from_folder("a".into(), at_pop, Some((162.0, 14.0)));
        assert!(app.st.folder.is_none());
        assert!(app.st.pin_out.take().is_none());
        assert!(!app.st.cargo_instant.take());
        assert_eq!(start::saved_pinned(&app.st), ["folder:Work|b", "c", "d", "a"]);

        // Closing Start clears any unconsumed flight handoff.
        app.motion.reduced = false;
        app.st.pin_out.set(Some(PinOut { app: "a".into(), from: (50.0, 15.0) }));
        app.st.closing_folder.set(Some("Work".into()));
        app.close(false);
        assert!(app.st.pin_out.take().is_none());
        assert!(app.st.closing_folder.take().is_none());
    }

    #[test]
    fn clip_qr_toggles_gently_and_clears_on_item_change_or_close() {
        use smooth_core::stash::Sort;
        use windows::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_UP};
        let (mut app, _, _queue) = test_app();
        app.st.stash.push(StashKind::Text("plain note".into()), 1, None);
        app.st.stash.push(StashKind::Text("https://example.org/second".into()), 2, None);
        let second = app.st.stash.items[0].id;
        app.st.stash.push(StashKind::Text("https://www.rust-lang.org/learn".into()), 3, None);
        let first = app.st.stash.items[0].id;
        app.st.stash.push(StashKind::Text(format!("https://example.com/{}", "x".repeat(1300))), 4, None);
        let too_long = app.st.stash.items[0].id;

        app.open(What::Clips, Some(1), None);
        assert_eq!(app.panel(), Some(&What::Clips));
        assert_eq!(app.st.qr_item, None);

        let at = crate::acts::At { monitor: 1, slot: Slot::Pop, from: Rect::default(), x: 0.0, y: 0.0 };

        // Too-long link never activates QR.
        app.act(Act::StashQr(too_long), at);
        assert_eq!(app.st.qr_item, None);

        // First click shows QR smoothly; second click returns to normal view smoothly.
        app.st.gentle = false;
        app.act(Act::StashQr(first), at);
        assert_eq!(app.st.qr_item, Some(first));
        assert!(app.st.qr_shown_for(first));
        assert!(app.st.gentle);

        app.st.gentle = false;
        app.act(Act::StashQr(first), at);
        assert_eq!(app.st.qr_item, None);
        assert!(!app.st.qr_shown_for(first));
        assert!(app.st.gentle);

        // Moving to another item with the keyboard clears QR, and returning does not bring it back.
        app.act(Act::StashQr(first), at);
        assert_eq!(app.st.qr_item, Some(first));
        assert!(app.clips_key(VK_DOWN, false));
        assert_eq!(app.st.clips.get(app.st.selected), Some(&second));
        assert_eq!(app.st.qr_item, None);
        assert!(app.clips_key(VK_UP, false));
        assert_eq!(app.st.clips.get(app.st.selected), Some(&first));
        assert_eq!(app.st.qr_item, None);

        // Switching sort or filtering clears QR.
        app.act(Act::StashQr(first), at);
        assert_eq!(app.st.qr_item, Some(first));
        app.act(Act::Sort(Sort::Texts), at);
        assert_eq!(app.st.qr_item, None);

        // Closing Win+V clears QR.
        app.act(Act::StashQr(first), at);
        assert_eq!(app.st.qr_item, Some(first));
        app.close(false);
        assert_eq!(app.st.qr_item, None);

        // Invoking QR from a menu while Win+V is closed opens Win+V on that link with QR shown.
        app.act(Act::StashQr(second), at);
        assert_eq!(app.panel(), Some(&What::Clips));
        assert_eq!(app.st.clips.get(app.st.selected), Some(&second));
        assert_eq!(app.st.qr_item, Some(second));
        assert!(app.st.qr_shown_for(second));
    }

    #[test]
    fn island_back_restores_cards_and_folds_belong_to_one_window() {
        use crate::surface::{Cx, Surface};
        use crate::ui::{Ctx, Role};
        use smooth_compose::{glass::Shade, parts::Lens, Backdrop, GlassStyle};
        let (mut app, _, _queue) = test_app();
        app.run.trial = true;
        app.st.first_launch = true;
        app.motion.reduced = true;
        let cards = What::Settings(Page::Islands);
        app.open(cards.clone(), Some(1), None);
        let at = || crate::acts::At { monitor: 1, slot: Slot::Desk, from: Rect::default(), x: 0.0, y: 0.0 };
        app.act(Act::FoldSetting(Page::Islands, "more"), at());
        assert!(!app.st.settings_view.expanded(Page::Icons, "more"));
        let lens = Lens::new(&app.gfx).unwrap();
        let ctx = Ctx { w: 800.0, h: 600.0, monitor: 1, apps: 0, zoom: 1.0 };
        let style = GlassStyle::new(&app.gfx, Backdrop::Solid, 1.0, Shade { on: false, strength: 1.0, soft: 0.5 }).unwrap();
        let r = rect(0.0, 0.0, 776.0, 510.0);
        let cx = Cx { gfx: &app.gfx, st: &app.st, motion: app.motion, ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
        let mut desk = Surface::new(&cx, &style, (800.0, 600.0), &cards, r, (0.0, 0.0), 0.0).unwrap();
        let island = What::Settings(Page::Island(Island::Pill));
        let order = desk.page.order();
        let n = order.iter().position(|&p| matches!(&desk.page.spot(p).unwrap().act, Act::Open(w) if *w == island)).unwrap();
        let (card, switch) = (order[n], order[n + 1]);
        let q = desk.page.spot(card).unwrap().r;
        desk.page.scroll_to(&cx, &cards, q.y - 10.0).unwrap();
        let scroll = desk.page.scrolled();
        assert!(scroll > 0.0);
        for place in [card, switch] {
            let a = desk.page.place(place).unwrap();
            assert_eq!(desk.page.hit(a.cx(), a.cy()), Some(place));
            let spot = desk.page.spot(place).unwrap();
            assert!(!spot.label.is_empty() && !spot.detail.is_empty());
        }
        let knob = desk.page.spot(switch).unwrap();
        assert!(matches!(knob.role, Role::Toggle(_)));
        assert_eq!((knob.r.w, knob.r.h, q.h), (42.0, 23.0, 98.0));
        let Act::Set(change) = &knob.act else { panic!("switch must only toggle") };
        let mut cfg = app.st.cfg.clone();
        change(&mut cfg);
        assert_ne!(cfg.bar.shows(Island::Pill), app.st.cfg.bar.shows(Island::Pill));
        let before = app.st.cfg.clone();
        let open = desk.page.spot(card).unwrap().act.clone();
        desk.update(&cx, &style, &island, r, topic::VIEW, None).unwrap();
        app.act(open, at());
        assert_eq!(app.settings_page(), Some(Page::Island(Island::Pill)));
        assert_eq!(before, app.st.cfg);
        // test_app has no HWND-backed overlays. Supply the offset from our offscreen surface.
        app.st.settings_view.cards_scroll = scroll;
        app.back_to_cards();
        assert_eq!(app.settings_page(), Some(Page::Islands));
        assert!(app.st.settings_view.expanded(Page::Islands, "more"));
        let cx = Cx { gfx: &app.gfx, st: &app.st, motion: app.motion, ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
        desk.update(&cx, &style, &cards, r, topic::VIEW, None).unwrap();
        assert_eq!(desk.page.scrolled(), scroll);
        app.act(Act::FoldSetting(Page::Islands, "more"), at());
        assert!(!app.st.settings_view.expanded(Page::Islands, "more"));
        app.act(Act::FoldSetting(Page::Islands, "more"), at());
        app.open(What::Settings(Page::Ai), None, None);
        app.open(What::Settings(Page::Island(Island::Ai)), None, None);
        app.back_to_cards();
        assert_eq!(app.settings_page(), Some(Page::Islands));
        assert_eq!(app.st.settings_view.cards_scroll, 0.0);
        app.leave_desk();
        app.open(cards, None, None);
        assert!(!app.st.settings_view.expanded(Page::Islands, "more"));
    }

    #[test]
    fn finding_a_setting_opens_the_fold_and_scrolls_to_the_control() {
        use crate::surface::{Cx, Surface};
        use crate::ui::Ctx;
        use smooth_compose::{glass::Shade, parts::Lens, Backdrop, GlassStyle};
        let (mut app, _, _queue) = test_app();
        app.run.trial = true;
        app.st.first_launch = true;
        app.motion.reduced = true;
        app.open(What::Settings(Page::General), Some(1), None);
        let query = tr("Middle-click to close an app");
        app.st.drafts.insert(Field::FindSetting, TextBox::new(query));
        let results = crate::views::settings::matches(&app.st, query);
        let hit = results.iter().find(|e| e.page == Page::Icons && e.title == query).unwrap();
        assert!(!app.st.settings_view.expanded(Page::Icons, "more"));
        app.act(hit.act(), crate::acts::At { monitor: 1, slot: Slot::Desk, from: Rect::default(), x: 0.0, y: 0.0 });
        assert_eq!(app.settings_page(), Some(Page::Icons));
        assert!(app.st.draft(Field::FindSetting).is_empty());
        let lens = Lens::new(&app.gfx).unwrap();
        let ctx = Ctx { w: 800.0, h: 600.0, monitor: 1, apps: 0, zoom: 1.0 };
        let style = GlassStyle::new(&app.gfx, Backdrop::Solid, 1.0, Shade { on: false, strength: 1.0, soft: 0.5 }).unwrap();
        let cx = Cx { gfx: &app.gfx, st: &app.st, motion: app.motion, ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
        let desk = Surface::new(&cx, &style, (800.0, 600.0), &What::Settings(Page::Icons), rect(0.0, 0.0, 776.0, 510.0), (0.5, 0.5), 0.0).unwrap();
        assert!(app.st.settings_view.expanded(Page::Icons, "more"));
        assert!(app.st.find.target.get().is_none());
        assert!(desk.page.scrolled() > 0.0);
        let area = desk.page.out.body.unwrap().0;
        let place = desk.page.order().into_iter().find(|&p| desk.page.spot(p).unwrap().label == query).unwrap();
        let row = desk.page.place(place).unwrap();
        assert!(row.y >= area.y && row.bottom() <= area.bottom());
    }

    #[test]
    fn fold_setting_action_sets_reveal_only_when_opening() {
        let (mut app, _, _queue) = test_app();
        app.run.trial = true;
        app.st.first_launch = true;
        let at = || crate::acts::At { monitor: 1, slot: Slot::Desk, from: Rect::default(), x: 0.0, y: 0.0 };
        app.open(What::Settings(Page::Colors), Some(1), None);
        assert_eq!(app.st.settings_view.reveal_fold.get(), None);
        app.act(Act::FoldSetting(Page::Colors, "more"), at());
        assert!(app.st.settings_view.expanded(Page::Colors, "more"));
        assert_eq!(app.st.settings_view.reveal_fold.get(), Some((Page::Colors, "more")));
        // Closing clears any pending reveal.
        app.act(Act::FoldSetting(Page::Colors, "more"), at());
        assert!(!app.st.settings_view.expanded(Page::Colors, "more"));
        assert_eq!(app.st.settings_view.reveal_fold.get(), None);
        // Opening another page clears a pending reveal.
        app.act(Act::FoldSetting(Page::Colors, "more"), at());
        app.open(What::Settings(Page::Islands), Some(1), None);
        assert_eq!(app.st.settings_view.reveal_fold.get(), None);
    }

    #[test]
    fn closing_the_settings_asks_only_about_unsaved_changes() {
        let (mut app, _, _queue) = test_app();
        // Nothing may be written to the real settings.
        app.run.trial = true;
        app.st.first_launch = true;
        let asks = |app: &App| matches!(app.shown.menu.as_ref().map(|p| &p.what), Some(What::Menu(Menu::Unsaved)));
        let at = || crate::acts::At { monitor: 1, slot: Slot::Menu, from: Rect::default(), x: 0.0, y: 0.0 };
        let open = |app: &mut App| app.open(What::Settings(Page::Look), Some(1), None);
        let tint = app.st.cfg.look.tint;

        // Nothing was changed: it simply closes.
        open(&mut app);
        app.leave_desk();
        assert!(app.shown.desk.is_none() && !asks(&app));

        // Changed: it asks, and "Cancel" leaves everything open.
        open(&mut app);
        app.try_out(|c| c.look.tint = 0.8);
        app.leave_desk();
        assert!(app.shown.desk.is_some() && asks(&app));
        app.act(Act::None, at());
        assert!(app.shown.desk.is_some() && app.st.unsaved());

        // "Do not save": closed, and as it was.
        app.leave_desk();
        app.act(Act::Leave(false), at());
        assert!(app.shown.desk.is_none() && app.st.cfg.look.tint == tint);

        // "Save" in the question keeps it and closes.
        open(&mut app);
        app.try_out(|c| c.look.tint = 0.8);
        app.leave_desk();
        app.act(Act::Leave(true), at());
        assert!(app.shown.desk.is_none() && app.st.cfg.look.tint == 0.8);

        // Saved with the button above: no question any more.
        open(&mut app);
        app.try_out(|c| c.look.tint = 0.5);
        app.keep_changes();
        app.leave_desk();
        assert!(app.shown.desk.is_none() && !asks(&app) && app.st.cfg.look.tint == 0.5);
    }

    #[test]
    fn colour_pauses_and_fast_release_form_one_step() {
        use crate::colour::{Channel, Hsv};
        let (mut app, _, _queue) = test_app();
        app.run.trial = true;
        app.st.first_launch = true;
        let start = Hsv { hue: 0.6, saturation: 0.7, value: 0.9 };
        app.st.cfg.look.use_colour(start.colour());
        app.open(What::Settings(Page::Colors), Some(1), None);
        app.st.show_colour(start);
        let before = app.st.cfg.clone();
        let slide = Slide::Colour(Channel::Hue);
        let r = rect(0., 0., 300., 32.);
        app.grab = app.begin_slide(Slot::Desk, &slide, r, true, 10., 16.);
        for x in [30., 80., 130.] {
            let now = Instant::now();
            app.slide(&slide, r, true, x, 16., false);
            let mut due = app.timers.iter().filter(|t| t.0 == Tick::Colour);
            assert!(due.next().unwrap().1 >= now + Duration::from_millis(120));
            assert!(due.next().is_none());
            app.cancel(Tick::Colour);
            app.tick(Tick::Colour);
            assert_eq!(app.st.cfg.look.accent, start.with_hue(x / r.w, false).colour().hex());
            assert_eq!(app.st.undo.undo_len(), 1);
        }
        app.slide(&slide, r, true, 150., 16., false);
        app.grab = crate::input::Grab::None;
        app.release_slide(&slide, r, true, 225., 16.);
        let last = start.with_hue(0.75, false).colour().hex();
        assert_eq!(app.st.cfg.look.accent, last);
        assert_eq!(app.st.draft(Field::ColourCode), last);
        assert_eq!(app.st.undo.undo_len(), 1);
        assert!(!app.waiting(Tick::Colour) && app.st.finger.is_none());
        app.step_settings(false);
        assert_eq!(app.st.cfg, before);
        app.step_settings(true);
        assert_eq!(app.st.cfg.look.accent, last);
    }

    #[test]
    fn pending_colour_survives_interruptions_and_save() {
        use crate::colour::{Channel, Hsv};
        use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
        let (mut app, _, _queue) = test_app();
        app.run.trial = true;
        app.st.first_launch = true;
        let start = Hsv { hue: 0.25, saturation: 0.6, value: 0.8 };
        let slide = Slide::Colour(Channel::Field);
        let r = rect(20., 40., 300., 190.);
        let last = start.at(Channel::Field, r, 100., 90., false).colour().hex();
        for path in ["lost", "escape", "cross", "close", "page", "save", "ending", "quit"] {
            app.st.cfg.look.use_colour(start.colour());
            app.open(What::Settings(Page::Colors), Some(1), None);
            app.st.show_colour(start);
            app.grab = app.begin_slide(Slot::Desk, &slide, r, true, 30., 60.);
            app.slide(&slide, r, true, 100., 90., false);
            assert!(app.waiting(Tick::Colour) && app.st.unsaved());
            assert_eq!(app.st.cfg.look.accent, start.colour().hex());
            match path {
                "lost" => app.event(Ev::Lost),
                "escape" => app.event(Ev::Key(VK_ESCAPE.0)),
                "cross" => app.leave_desk(),
                "close" => app.close_desk(),
                "page" => app.open(What::Settings(Page::Look), Some(1), None),
                "save" => {
                    app.act(Act::Save, crate::acts::At { monitor: 1, slot: Slot::Desk, from: r, x: r.x, y: r.y });
                    assert!(app.st.saved && !app.st.unsaved());
                }
                "ending" => app.event(Ev::Ending),
                "quit" => app.event(Ev::Call(Call::Quit)),
                _ => unreachable!(),
            }
            assert_eq!(app.st.cfg.look.accent, last, "{path}");
            assert_eq!(app.st.cfg.look.own_accent, last, "{path}");
            assert!(!app.waiting(Tick::Colour) && app.st.finger.is_none(), "{path}");
            assert!(matches!(app.grab, crate::input::Grab::None), "{path}");
            if matches!(path, "escape" | "cross") {
                assert!(matches!(app.shown.menu.as_ref().map(|p| &p.what), Some(What::Menu(Menu::Unsaved))));
            }
            app.close_desk();
        }
    }

    #[test]
    fn custom_colour_drag_picker_and_discard() {
        use crate::colour::Channel;
        use crate::pick::Target;
        use smooth_core::color::rgb;
        let (mut app, _, _queue) = test_app();
        app.run.trial = true;
        app.st.first_launch = true;
        app.st.cfg.look.accent = "#2357ac".into();
        let original = app.st.cfg.clone();
        let at = crate::acts::At { monitor: 1, slot: Slot::Desk, from: Rect::default(), x: 0.0, y: 0.0 };
        app.open(What::Settings(Page::Colors), Some(1), None);
        assert!(app.st.settings_view.own_colour.is_none());
        app.act(Act::OwnColour, at);
        assert_eq!(app.st.draft(Field::ColourCode), "#2357ac");
        assert!(!app.st.unsaved());
        let before = app.st.cfg.clone();
        let steps = app.st.undo.undo_len();
        let slider = Slide::Colour(Channel::Hue);
        app.st.undo.begin(UndoGroup::Slide(slider.clone()));
        for v in [0.1, 0.3, 0.3465, 0.3466] {
            app.slide_to(&slider, v);
            assert_eq!(app.st.settings_view.own_colour.unwrap().hue, v);
        }
        app.st.undo.end();
        assert_eq!(app.st.undo.undo_len(), steps + 1);
        app.step_settings(false);
        assert_eq!(app.st.cfg, before);
        assert_eq!(app.st.draft(Field::ColourCode), "#2357ac");
        let field = Slide::Colour(Channel::Field);
        let r = smooth_core::rect(20.0, 40.0, 300.0, 190.0);
        app.st.undo.begin(UndoGroup::Slide(field.clone()));
        for (i, (x, y)) in [(22., 50.), (200., 100.), (200., 140.), (5., 135.)].into_iter().enumerate() {
            app.slide(&field, r, true, x, y, i == 0);
        }
        app.st.undo.end();
        assert_eq!(app.st.undo.undo_len(), steps + 1);
        assert_eq!(app.st.cfg.look.accent, "#808080");
        let grey = app.st.cfg.clone();
        app.st.undo.begin(UndoGroup::Slide(slider.clone()));
        app.slide(&slider, r, true, 80., 135., true);
        app.slide(&slider, r, true, 170., 135., false);
        app.st.undo.end();
        assert_eq!(app.st.undo.undo_len(), steps + 2);
        let hsv = app.st.settings_view.own_colour.unwrap();
        assert_eq!((hsv.hue, hsv.saturation, hsv.value), (0.5, 0.7, 0.9));
        app.step_settings(false);
        assert_eq!(app.st.cfg, grey);
        assert_eq!(app.st.draft(Field::ColourCode), "#808080");
        app.step_settings(false);
        assert_eq!(app.st.cfg, before);
        app.set_field(Some(Field::ColourCode));
        app.st.drafts.insert(Field::ColourCode, TextBox::new("#abz"));
        app.submit(Field::ColourCode);
        assert_eq!(app.st.cfg, before);
        assert_eq!(app.st.draft(Field::ColourCode), "#abz");
        app.set_field(Some(Field::ColourCode));
        app.st.drafts.insert(Field::ColourCode, TextBox::new("#aBc"));
        assert!(app.st.unsaved());
        app.submit(Field::ColourCode);
        assert_eq!(app.st.cfg.look.accent, "#aabbcc");
        app.step_settings(false);
        assert_eq!(app.st.cfg, before);
        app.choosing = true;
        app.picked(Target::Accent, None);
        assert!(!app.choosing && !app.shown.desk_off);
        assert_eq!(app.st.cfg, before);
        app.picked(Target::Accent, Some((rgb(0x123456), 10, 20, true)));
        assert_eq!(app.settings_page(), Some(Page::Colors));
        assert_eq!(app.st.draft(Field::ColourCode), "#123456");
        assert_eq!(app.st.cfg.look.accent, "#123456");
        app.act(Act::CloseColour("windows"), at);
        assert!(app.st.settings_view.own_colour.is_none());
        app.act(Act::OwnColour, at);
        assert_eq!(app.st.cfg.look.accent, "#123456");
        app.act(Act::OwnColour, at);
        assert!(app.st.settings_view.own_colour.is_none());
        app.act(Act::OwnColour, at);
        app.try_out(|c| c.look.design = smooth_core::config::Design::Chameleon);
        assert!(app.st.settings_view.own_colour.is_none());
        app.undo_changes();
        assert_eq!(app.st.cfg, original);
    }

    #[test]
    fn settings_undo_redo_tracks_deletions_pages_and_ignores_bar_changes() {
        let (mut app, _, _queue) = test_app();
        // Prevent keep_changes() / save() from touching %LOCALAPPDATA%\Smooth\config.toml.
        app.run.trial = true;
        app.st.first_launch = true;
        app.open(What::Settings(Page::Colors), Some(1), None);
        assert!(!app.st.undo.can_undo() && !app.st.undo.can_redo());

        // Step 1 on Colors: change tint and save a custom theme.
        app.try_out(|c| c.look.tint = 0.8);
        app.open(What::Settings(Page::Look), Some(1), None);
        app.try_out(|c| { c.save_theme("Evening"); });
        assert!(app.st.cfg.themes.contains_key("Evening"));

        // Saving does not clear undo history.
        app.keep_changes();
        assert!(!app.st.unsaved() && app.st.saved);
        assert_eq!(app.st.undo.undo_len(), 2);

        // Delete theme through confirmation menu (Slot::Menu): must be undoable.
        app.shown.menu = Some(Panel::new(What::Menu(Menu::Theme("Evening".into())), 1, Rect::default()));
        let at_menu = crate::acts::At { monitor: 1, slot: Slot::Menu, from: Rect::default(), x: 0.0, y: 0.0 };
        app.act(Act::Set(Rc::new(|c| c.drop_theme("Evening"))), at_menu);
        assert!(!app.st.cfg.themes.contains_key("Evening"));
        assert_eq!(app.st.undo.undo_len(), 3);

        // Unrelated bar change while settings are open: neither recorded nor rolled back.
        let at_bar = crate::acts::At { monitor: 1, slot: Slot::Bar(Island::Apps), from: Rect::default(), x: 0.0, y: 0.0 };
        app.act(Act::Pin("Notes".into()), at_bar);
        assert_eq!(app.st.undo.undo_len(), 3);
        assert!(app.st.pins().contains(&"Notes".to_string()));

        // Switch to another page and undo: jumps back to Page::Look, restores theme, keeps bar pin.
        app.open(What::Settings(Page::General), Some(1), None);
        app.st.gentle = false;
        app.step_settings(false);
        assert_eq!(app.settings_page(), Some(Page::Look));
        assert!(app.st.cfg.themes.contains_key("Evening"));
        assert!(app.st.pins().contains(&"Notes".to_string()));
        assert!(app.st.gentle);
        assert!(!app.st.saved);

        // Undo again: removes saved theme, marks unsaved relative to saved state.
        app.step_settings(false);
        assert!(!app.st.cfg.themes.contains_key("Evening"));
        assert!(app.st.unsaved());

        // Undo once more: jumps to Page::Colors and restores tint.
        app.step_settings(false);
        assert_eq!(app.settings_page(), Some(Page::Colors));
        assert!((app.st.cfg.look.tint - Config::default().look.tint).abs() < 1e-4);
        assert!(!app.st.undo.can_undo() && app.st.undo.can_redo());

        // Redo jumps forward and restores tint.
        app.step_settings(true);
        assert_eq!(app.settings_page(), Some(Page::Colors));
        assert!((app.st.cfg.look.tint - 0.8).abs() < 1e-4);

        // Loading a backup file via replace_settings is undoable too.
        app.open(What::Settings(Page::Backup), Some(1), None);
        let mut loaded = Config::default();
        loaded.bar.gap = 24.0;
        app.replace_settings(loaded);
        assert_eq!(app.st.cfg.bar.gap, 24.0);
        app.step_settings(false);
        assert_eq!(app.settings_page(), Some(Page::Backup));
        assert_eq!(app.st.cfg.bar.gap, Config::default().bar.gap);

        // Closing settings clears history.
        app.close_desk();
        assert!(!app.st.undo.can_undo() && !app.st.undo.can_redo());
    }

    #[test]
    fn taking_hover_timer_starts_resets_cancels_and_ignores_settings_escape() {
        use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
        let (mut app, _, _queue) = test_app();
        app.run.trial = true;
        app.st.first_launch = true;

        // Screenshot in the pill + Settings open behind it.
        let pic = smooth_core::stash::Picture { w: 320, h: 180, bytes: 1024, shot: true };
        app.st.stash.push(StashKind::Image(r"C:\stash\shot.png".into()), 100, Some(pic));
        let shot_id = app.st.stash.items[0].id;
        app.st.shot = Some(Shot { id: shot_id, until: Instant::now() + Duration::from_secs(60), away: true });
        app.open(What::Settings(Page::General), Some(1), None);

        let face = Some(Bitmap::new(10, 10, vec![0; 400]));
        app.test_take(shot_id, face);
        assert!(app.taking.is_some());

        // Starting hover on icon A arms a 600 ms Tick::FileHover.
        let t0 = Instant::now();
        app.set_file_hover(Some((17, "app-a".into())));
        let d1 = app.timers.iter().find(|t| t.0 == Tick::FileHover).unwrap().1;
        assert!(d1 >= t0 + Duration::from_millis(600));

        // Staying on icon A preserves the existing deadline; switching to icon B starts a new 600 ms wait.
        std::thread::sleep(Duration::from_millis(15));
        app.set_file_hover(Some((17, "app-a".into())));
        let d1_same = app.timers.iter().find(|t| t.0 == Tick::FileHover).unwrap().1;
        assert_eq!(d1, d1_same);

        let t1 = Instant::now();
        app.set_file_hover(Some((17, "app-b".into())));
        let d2 = app.timers.iter().find(|t| t.0 == Tick::FileHover).unwrap().1;
        assert!(d2 >= t1 + Duration::from_millis(600));
        assert!(d2 > d1);

        // Escape and stray input events do not close Settings or disturb file_hover while taking.
        app.input(Ev::Key(VK_ESCAPE.0));
        app.input(Ev::Leave(17));
        app.event(Ev::Drag(17, None));
        assert!(!app.waiting(Tick::Unhover));
        app.input(Ev::Press(17, crate::win::Button::Left, 10, 10));
        app.input(Ev::Release(17, crate::win::Button::Left, 10, 10));
        assert!(app.shown.desk.is_some());
        assert_eq!(app.file_hover.icon, Some((17, "app-b".into())));
        assert!(matches!(app.grab, crate::input::Grab::None));

        // A late foreground event can arrive while the displays are being rebuilt.
        app.raise_overlays(999);
        assert!(app.shown.panel.is_none());
        assert_eq!(app.file_hover.icon, Some((17, "app-b".into())));

        // Moving off the icon cancels Tick::FileHover before 600 ms.
        app.set_file_hover(None);
        assert!(app.file_hover.icon.is_none());
        assert!(!app.waiting(Tick::FileHover));

        // Letting go without a drop clears file_hover, cancels the timer, and returns the screenshot to the pill.
        app.set_file_hover(Some((17, "app-a".into())));
        app.after(Tick::Reveal, 30);
        app.taken(false);
        assert!(!app.waiting(Tick::Reveal));
        assert!(!app.waiting(Tick::Tip));
        assert!(app.taking.is_none());
        assert!(app.file_hover.icon.is_none());
        assert!(!app.waiting(Tick::FileHover));
        assert!(app.st.shot.is_some());
        assert!(app.flight.is_some());

        // Dropping into a target window clears the pill screenshot while keeping the stash item.
        app.test_take(shot_id, None);
        app.set_file_hover(Some((17, "app-a".into())));
        app.taken(true);
        assert!(app.taking.is_none());
        assert!(app.file_hover.icon.is_none());
        assert!(!app.waiting(Tick::FileHover));
        assert!(app.st.shot.is_none());
        assert!(app.st.stash.get(shot_id).is_some());

        // The first click after a completed drop can precede the worker's message in the UI queue.
        app.test_take(shot_id, None);
        app.link.send(Msg::Taken(false));
        app.event(Ev::Press(17, crate::win::Button::Left, 10, 10));
        assert!(app.taking.is_none());
    }

    #[test]
    fn bar_apps_icons_across_all_edges_and_scales_map_to_running_and_minimized_windows() {
        use crate::surface::{Cx, Surface};
        use crate::ui::Ctx;
        use smooth_compose::{glass::Shade, parts::Lens, Backdrop, GlassStyle};

        let (mut app, _, _queue) = test_app();
        app.st.cfg.bar.pins = Some(["pinned", "editor", "browser"].map(String::from).to_vec());
        app.st.wins = vec![
            os::wins::Win { hwnd: 101, title: "Doc 1".into(), aumid: String::new(), exe: r"C:\Editor.exe".into(), pid: 1, class: String::new(), minimized: false, monitor: 1 },
            os::wins::Win { hwnd: 102, title: "Doc 2".into(), aumid: String::new(), exe: r"C:\Editor.exe".into(), pid: 1, class: String::new(), minimized: true, monitor: 1 },
            os::wins::Win { hwnd: 201, title: "Page".into(), aumid: String::new(), exe: r"C:\Browser.exe".into(), pid: 2, class: String::new(), minimized: true, monitor: 1 },
        ];
        app.st.owner = HashMap::from([(101, "editor".into()), (102, "editor".into()), (201, "browser".into())]);
        let pins = app.st.pins().to_vec();
        app.st.tasks = smooth_core::tasks::arrange(
            &mut app.st.order,
            &pins,
            &[(101, "editor".into()), (102, "editor".into()), (201, "browser".into())],
            &[],
        );
        // Most recently used window of "editor" is minimized hwnd 102 while hwnd 999 (another app) is active.
        app.file_hover.activated(102);
        app.file_hover.activated(999);
        app.st.active = 999;

        let pinned_wins: Vec<_> = app.st.windows_on("pinned", 1).iter().map(|w| w.hwnd).collect();
        assert_eq!(app.file_hover.window(&pinned_wins, app.st.active), None);
        let browser_wins: Vec<_> = app.st.windows_on("browser", 1).iter().map(|w| w.hwnd).collect();
        assert_eq!(app.file_hover.window(&browser_wins, app.st.active), Some(201));
        let editor_wins: Vec<_> = app.st.windows_on("editor", 1).iter().map(|w| w.hwnd).collect();
        assert_eq!(app.file_hover.window(&editor_wins, app.st.active), Some(102));

        let lens = Lens::new(&app.gfx).unwrap();
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            app.st.cfg.bar.edge = edge;
            for scale in [1.0f32, 1.5] {
                let ctx = Ctx { w: 1920.0 / scale, h: 1080.0 / scale, monitor: 1, apps: 5, zoom: 1.0 };
                let (w, h) = crate::views::bar::size(&app.st, &app.gfx.shared, ctx, Island::Apps);
                let style = GlassStyle::new(&app.gfx, Backdrop::Solid, scale, Shade { on: false, strength: 1.0, soft: 0.5 }).unwrap();
                let cx = Cx { gfx: &app.gfx, st: &app.st, motion: app.motion, ctx, scale, base: scale, lens: &lens, changing_theme: false, pal: None };
                let r = rect(20.0, 20.0, w, h);
                let apps_surface = Surface::new(&cx, &style, (1920.0, 1080.0), &What::Island(Island::Apps), r, (0.0, 0.0), 0.0).unwrap();

                // Start has no drag id; each app icon resolves cleanly under hit-testing.
                let start_spot = apps_surface.page.out.spots.iter().find(|s| matches!(s.act, Act::Toggle(What::Start))).unwrap();
                assert_eq!(start_spot.drag, None);
                for id in ["pinned", "editor", "browser"] {
                    let spot = apps_surface.page.out.spots.iter().find(|s| s.drag.as_deref() == Some(id)).unwrap();
                    let place = apps_surface.page.hit(spot.r.cx(), spot.r.cy()).unwrap();
                    assert_eq!(apps_surface.page.spot(place).and_then(|s| s.drag.as_deref()), Some(id), "{edge:?} scale={scale}");
                }
            }
        }
    }
}
