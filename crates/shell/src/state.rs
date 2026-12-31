//! Everything the interface can show, and everything it can ask for.
use smooth_compose::Bitmap;
use smooth_core::agents::{Agent, Phase};
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Agents, AppsOn, Clocks, Config, Island, Music};
use smooth_core::date::Date;
use smooth_core::edit::TextBox;
use smooth_core::feeds::{Town, Weather};
use smooth_core::ics::Event;
use smooth_core::release::{Release, Version};
use smooth_core::session::WindowHistory;
use smooth_core::stash::{Sort, Stash};
use smooth_core::store::{OwnEvent, ScreenTime, Todo};
use smooth_core::tasks::Task;
use smooth_core::usage::Plan;
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// Something that can be shown in a piece of glass.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Island(Island),
    Home,
    Start,
    Code,
    Notes,
    /// What was copied, to choose from.
    Clips,
    /// The screenshot that was just taken.
    Shot,
    /// A new version, and what is new in it.
    Update,
    Switcher,
    Quick(Quick),
    Widget(Island),
    Weather,
    Downloads,
    /// The windows of one app.
    Windows(String),
    /// One of them, taken from there by the pointer.
    Carried(isize),
    /// An app of Start under the pointer, on its way into a folder or out of one: `State::lifted`.
    Lifted,
    Menu(Menu),
    Tip(String),
    /// A hint from the settings window, with the monitor that owns that window.
    SettingsTip(String, isize),
    /// Volume of one app, shown beside its icon on the bar while turning the wheel on it.
    AppVolume,
    Settings(Page),
    Welcome(u8),
}

impl What {
    pub fn is_tip(&self) -> bool {
        matches!(self, Self::Tip(_) | Self::SettingsTip(..))
    }

    pub fn is_settings_tip(&self) -> bool {
        matches!(self, Self::SettingsTip(..))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quick {
    Main,
    Tray,
    Wifi,
    Bluetooth,
    Sound,
    Power,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Menu {
    NotesBar,
    Books(usize),
    Book(u64),
    RemoveBook(u64),
    EraseNote(u64),
    EmptyBin,
    Remind(u64),
    DefaultBook(usize),
    App(String),
    StartApp(String),
    /// Actions on a folder in Start's pinned grid.
    StartFolder(String),
    /// The folders of Start this app can go to.
    Folders(String),
    /// Asks first: many uninstallers do not.
    Uninstall(String),
    Bluetooth(String),
    BluetoothForget(String),
    /// Asks before Explorer is started again.
    Explorer,
    /// Asks before the bar itself ends.
    Quit,
    /// Asks what to do with the changes when the settings are closed.
    Unsaved,
    /// Asks before a theme of one's own is deleted.
    Theme(String),
    /// Asks before an app set is deleted.
    Set(String),
    /// Asks before restoring windows from the previous Windows session.
    RestoreSession,
    /// Asks before locking, sleeping, signing out, restarting or shutting down.
    Session(Session),
    /// Asks before clearing unpinned clipboard history.
    StashClear,
    /// Asks before clearing notifications.
    NotesClear,
    File(String),
    Bar,
    /// Windows system menu on right-clicking the Start button.
    System,
    Power,
    Stash(u64),
    /// A program that may have nothing but its icon in the notification area.
    Tray(Option<u32>, String),
    /// A program in the list of what takes the most.
    Program(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    General,
    Games,
    Clocks,
    Keys,
    Islands,
    Bar,
    Icons,
    QuickTiles,
    Monitors,
    Look,
    Colors,
    Motion,
    Search,
    Clipboard,
    Windows,
    Previous,
    Alerts,
    Home,
    Timers,
    Notes,
    Feeds,
    Ai,
    Backup,
    Confirm,
    About,
    Island(Island),
}

impl Page {
    pub const MAIN: [Page; 7] = [
        Page::General, Page::Islands, Page::Look, Page::Search, Page::Alerts, Page::Feeds, Page::Backup,
    ];

    pub const ALL: [Page; 35] = [
        Page::General, Page::Games, Page::Clocks, Page::Keys,
        Page::Islands, Page::Bar, Page::Icons, Page::QuickTiles, Page::Monitors,
        Page::Look, Page::Colors, Page::Motion,
        Page::Search, Page::Clipboard, Page::Windows, Page::Previous,
        Page::Alerts, Page::Home, Page::Timers, Page::Notes,
        Page::Feeds, Page::Ai,
        Page::Backup, Page::Confirm, Page::About,
        Page::Island(Island::Status),
        Page::Island(Island::Pill),
        Page::Island(Island::Discord),
        Page::Island(Island::Memory),
        Page::Island(Island::Gpu),
        Page::Island(Island::Disk),
        Page::Island(Island::Folder),
        Page::Island(Island::Ai),
        Page::Island(Island::Github),
        Page::Island(Island::Notes),
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Stash,
    Todo,
    Notes,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClockTool {
    #[default]
    Timer,
    Stopwatch,
    Alarm,
}

#[derive(Clone, Debug, Default)]
pub struct Stopwatch {
    pub elapsed_ms: u64,
    pub started: Option<Instant>,
}

impl Stopwatch {
    pub fn elapsed(&self) -> Duration {
        let base = Duration::from_millis(self.elapsed_ms);
        match self.started {
            Some(s) => base + s.elapsed(),
            None => base,
        }
    }
    pub fn secs(&self) -> u64 {
        self.elapsed().as_secs()
    }
    pub fn running(&self) -> bool {
        self.started.is_some()
    }
    pub fn active(&self) -> bool {
        self.running() || self.elapsed_ms > 0
    }
    pub fn toggle(&mut self) {
        if let Some(s) = self.started.take() {
            self.elapsed_ms = self.elapsed_ms.saturating_add(s.elapsed().as_millis() as u64);
        } else {
            self.started = Some(Instant::now());
        }
    }
    pub fn reset(&mut self) {
        self.elapsed_ms = 0;
        self.started = None;
    }
}

#[derive(Clone, Debug)]
pub struct Ringing {
    pub id: u64,
    pub hour: u8,
    pub minute: u8,
    pub label: String,
    pub since: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Field {
    FindSetting,
    NoteSearch,
    BookName,
    RemindTime,
    Note,
    Search,
    /// Inline rename field for a folder in Start.
    FolderName,
    Reply,
    Todo,
    Agenda,
    Timer,
    Alarm,
    WifiPassword,
    Town,
    /// Where the second clock is.
    Elsewhere,
    Github,
    Calendar,
    /// A file or address with limits.
    Limits,
    Name,
    Font,
    ColourCode,
    ThemeName,
    SetName,
    SetAppFilter,
    Filter,
    /// The search in what was copied.
    Clips,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Slide {
    /// How soft the shadow is.
    Shadow,
    Volume,
    Brightness(isize),
    App(String),
    Seek,
    Tint,
    Colour(crate::colour::Channel),
    IconSize,
    /// How large the bar is, how far its islands are apart and how round everything is.
    Scale,
    /// Bar scale for a single monitor: `(monitor_key, display_name)`.
    ScreenScale(String, String),
    Gap,
    GameHold,
    Round,
    /// How fast things move and how much they spring.
    Pace,
    Bounce,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Session {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
}

/// Control identity used to group repeated settings adjustments into one undo step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UndoGroup {
    Slide(Slide),
    Chip,
    QuickTile,
    Field(Field),
}

/// A change to the settings.
pub type Change = Rc<dyn Fn(&mut Config)>;

/// What happens when something is clicked.
#[derive(Clone)]
pub enum Act {
    FindSetting(Page, usize),
    Memo(crate::notes::Action),
    None,
    MinimizeSettings,
    #[allow(dead_code)] // no longer used since 1.3.0
    SettingsNav(usize),
    FoldSetting(Page, &'static str),
    LanguageChoices,
    Open(What),
    Toggle(What),
    Close,
    App(String),
    Windows(String),
    Launch(String),
    /// Open a folder among the pins of Start, or leave it.
    Folder(Option<String>),
    /// Show the letters of the list of apps, or leave them.
    Letters(bool),
    /// Go to the apps under this letter.
    Letter(char),
    Admin(String),
    NewWindow(String),
    Pin(String),
    Unpin(String),
    StartPin(String, bool),
    /// Put an app into the folder of Start with this name, or take it out of the one it is in.
    ToFolder(String, String),
    FromFolder(String),
    /// Begin inline renaming of a folder in Start.
    RenameFolder(String),
    /// Dissolve a folder in Start, placing its apps in order where the folder was.
    UngroupFolder(String),
    Uninstall(String),
    HideApp(String),
    ChooseIcon(String),
    ResetIcon(String),
    CloseApp(String),
    EndTask(String),
    EndProcess(u32),
    /// Restart the bar, with the newest build.
    Reload,
    /// Every process of a program, by the path of its file.
    EndProgram(String),
    Window(isize),
    CloseWindow(isize),
    ShowPlayer,
    Media(os::media::Cmd),
    Timer(i64),
    Focus,
    TimerPause,
    /// The next language of the keyboard.
    NextLanguage,
    /// Minimise all open windows, or bring back those minimised last time.
    ShowDesktop,
    DiscordOpen,
    DiscordToggle(crate::discord::Button),
    TimerStop,
    ClockTool(ClockTool),
    StopwatchToggle,
    StopwatchReset,
    AlarmToggle(u64),
    AlarmDelete(u64),
    /// The next alarms of a long list.
    AlarmMore,
    AlarmDismiss,
    AlarmSnooze,
    Tab(Tab),
    /// Copy it and put it where the user was writing.
    Paste(u64),
    /// Insert an emoji or symbol at the previous cursor and remember it in recents.
    PasteEmoji(usize),
    CopyEmoji(usize),
    StashCopy(u64),
    StashCopyText(u64),
    StashQr(u64),
    StashPin(u64),
    StashDelete(u64),
    StashClear,
    /// Hide the screenshot from the pill without deleting it from clipboard history.
    ShotDismiss,
    Sort(Sort),
    /// Draw on a picture.
    Edit(String),
    TodoDone(usize),
    TodoDelete(usize),
    NoteOpen(u32),
    Reply(u32),
    CancelReply,
    /// Show a thread of T3 Code.
    Agent(String),
    NoteDismiss(u32),
    NotesClear,
    CopyCode,
    EventDay(Date),
    Day(Date),
    Month,
    EventDelete(usize),
    Field(Field),
    Submit(Field),
    Slide(Slide),
    Result(usize),
    SearchBack,
    ForgetSearch(String),
    ClearRecentSearches,
    Session(Session),
    Wifi(bool),
    WifiScan,
    Bluetooth(bool),
    BluetoothAudio(String, bool),
    BluetoothRemove(String),
    Connect(String, bool),
    Disconnect,
    Output(String),
    /// Show the list of outputs, or go back to the apps.
    Outputs(bool),
    Mixer,
    Mute,
    MuteApp(String, bool),
    Mode(os::power::Mode),
    Plan(u128),
    Tray(usize),
    TrayMenu(usize),
    Wallpaper(String),
    ScreenDay(i64),
    Url(String),
    /// Run an executable or `.msc` file directly, optionally elevated via UAC (`runas`).
    Run(String, bool),
    /// Open the standard Windows "Run" dialog.
    RunDialog,
    Reveal(String),
    Copy(String),
    Town(Town),
    /// The second clock is there.
    Elsewhere(Town),
    /// Select which monitor is being edited in Settings (`None` = global defaults).
    EditScreen(Option<String>),
    /// Select which app set is being edited in Settings.
    EditSet(Option<String>),
    /// Create a new app set; `true` captures currently open windows and their places.
    CreateSet(bool),
    /// Launch and arrange all programs of a named app set.
    RunSet(String),
    /// Capture current open window positions into an existing app set.
    CaptureSet(String),
    /// Show or hide the inline app picker for the selected set.
    ToggleSetAppPicker(bool),
    AddSetApp(String, String),
    RemoveSetApp(String, String),
    /// Start (`Some(set_name)`) or stop (`None`) listening for a custom hotkey.
    RecordHotkey(Option<String>),
    ClearHotkey(String),
    /// Restore all windows remembered from before the last Windows restart.
    RestoreSession,
    /// Restore a single window from the previous session list.
    RestoreWindow(usize),
    /// Remove a single window from the previous session list.
    DropSessionWindow(usize),
    /// Clear the remembered previous session list.
    ClearSession,
    /// Open a subfolder or parent folder inside the bar's folder popup.
    BrowseFolder(String),
    /// Pick a new folder for the bar's folder island.
    ChooseFolder,
    /// Clear the local search choice history.
    ClearSearchHistory,
    Set(Change),
    /// Undo or redo the last settings change made in this session.
    Undo,
    Redo,
    /// Keep what was tried out in the settings.
    Save,
    /// The look of now, under the name that was typed.
    SaveTheme,
    /// Everything into a file, back from one, and back to what was there before that.
    SaveFile,
    LoadFile,
    BeforeFile,
    /// Close the settings, and keep that or not.
    Leave(bool),
    Autostart(bool),
    Helper(bool),
    /// Limits from the status line of Claude Code. Nothing offers it now that Claude Code is asked itself.
    #[allow(dead_code)]
    ClaudeSetup,
    /// Ask for a new version now.
    LookForUpdate,
    Update,
    ColorPicker,
    OwnColour,
    CloseColour(&'static str),
    PickAccent,
    Quit,
    EnableFull,
    RestartExplorer,
}

#[derive(Clone, Debug, PartialEq)]
pub enum IconRef {
    Glyph(char),
    App(String),
    File(String),
}

#[derive(Clone)]
pub struct Hit {
    pub title: String,
    pub sub: String,
    pub icon: IconRef,
    pub act: Act,
    pub kind: &'static str,
    /// Further things to do: glyph, name, action.
    pub more: Vec<(char, &'static str, Act)>,
    pub score: i32,
    /// Stable local key for remembering search picks (`None` for transient results like sums or notes).
    pub key: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Timer {
    pub total: i64,
    pub ends: Instant,
    pub paused: Option<Duration>,
    pub focus: bool,
}
impl Timer {
    pub fn left(&self) -> Duration {
        self.paused.unwrap_or_else(|| self.ends.saturating_duration_since(Instant::now()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplyWhere {
    Home,
    /// Answering directly on the music island of this monitor (`0` matches any screen in tests/render).
    Island(isize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplyStage {
    Editing,
    Sending,
    Failed,
    /// Brief "Sent" confirmation shown on the island before returning to normal.
    Sent(Instant),
}

pub struct Replying {
    /// Keep this exact message in view even if Windows replaces it.
    pub note: os::notify::Note,
    pub stage: ReplyStage,
    pub where_: ReplyWhere,
}

/// Countdown for a toast shown on the island: keeps total lifetime and what is left
/// so pausing and resuming never jump the ring back to full.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Countdown {
    pub total: Duration,
    /// Deadline while running; `None` while held.
    pub until: Option<Instant>,
    /// Time left captured when held.
    pub paused_left: Duration,
}
impl Countdown {
    pub fn new(now: Instant, total: Duration) -> Self {
        let total = total.max(Duration::from_millis(1));
        Self { total, until: Some(now + total), paused_left: total }
    }
    pub fn fixed(fraction: f32) -> Self {
        let total = Duration::from_secs(10);
        Self { total, until: None, paused_left: Duration::from_secs_f32(total.as_secs_f32() * fraction.clamp(0.0, 1.0)) }
    }
    pub fn extend(&mut self, now: Instant, extra: Duration) {
        self.total += extra;
        match &mut self.until {
            Some(u) => *u = (*u).max(now) + extra,
            None => self.paused_left += extra,
        }
    }
    pub fn left(&self, now: Instant) -> Duration {
        match self.until {
            Some(u) => u.saturating_duration_since(now),
            None => self.paused_left,
        }
    }
    pub fn fraction(&self, now: Instant) -> f32 {
        let total = self.total.as_secs_f32();
        if total <= 0.0 { 0.0 } else { (self.left(now).as_secs_f32() / total).clamp(0.0, 1.0) }
    }
    pub fn active(&self, now: Instant) -> bool {
        self.until.is_none_or(|u| u > now)
    }
    pub fn expired(&self, now: Instant) -> bool {
        self.until.is_some_and(|u| u <= now)
    }
    /// Pause (`true`) or resume (`false`) the countdown. Returns whether the state changed.
    pub fn hold(&mut self, hold: bool, now: Instant) -> bool {
        if hold && self.until.is_some() {
            self.paused_left = self.left(now);
            self.until = None;
            true
        } else if !hold && self.until.is_none() {
            self.until = Some(now + self.paused_left);
            true
        } else {
            false
        }
    }
}

static TOAST_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Something the pill says for a few seconds.
#[derive(Clone, Debug)]
pub struct Toast {
    pub seq: u64,
    pub note: os::notify::Note,
    pub timer: Countdown,
    /// Where a click leads.
    pub to: To,
}
impl Toast {
    pub fn new(note: os::notify::Note, now: Instant, dur: Duration, to: To) -> Self {
        Self { seq: TOAST_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed), note, timer: Countdown::new(now, dur), to }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    Event(Date, Option<String>),
    Memo(u64),
    /// Whoever sent it.
    Sender,
    /// A thread of T3 Code.
    Thread(String),
    Update,
    /// Quiet low-battery notice for a peripheral device; opens Quick settings.
    Devices(smooth_core::devices::Kind),
}

/// What is known about new versions.
#[derive(Clone, Debug, Default)]
pub struct Update {
    /// The newest one, which may be the one that is running.
    pub release: Option<Release>,
    pub stage: Stage,
    /// When GitHub answered last, in local time.
    pub looked: Option<i64>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Rest,
    Looking,
    Fetching(f32),
    /// In place; this copy is about to end.
    Ready,
    Failed(String),
}
impl Update {
    /// A version newer than this one.
    pub fn newer(&self) -> Option<&Release> {
        self.release.as_ref().filter(|r| smooth_core::release::OURS && r.version > Version::own())
    }
    pub fn busy(&self) -> bool {
        matches!(self.stage, Stage::Fetching(_) | Stage::Ready)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub digits: String,
    pub from: String,
    pub copied: bool,
    pub until: Instant,
}

/// A screenshot the pill has on offer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub id: u64,
    pub until: Instant,
    /// Its picture is still on the way there.
    pub away: bool,
}

/// Volume of one app adjusted with the wheel on its bar icon.
#[derive(Clone, Debug, PartialEq)]
pub struct AppVolume {
    pub id: String,
    pub volume: f32,
    pub muted: bool,
    pub until: Instant,
}

/// What the pill is showing while closed; the first that applies.
#[derive(Clone, Debug, PartialEq)]
pub enum Pill {
    /// A ringing alarm takes priority over everything else on the pill.
    Alarm,
    /// Answering a notification directly on the island; only a ringing alarm preempts it.
    Reply,
    /// Agents that wait or work, when there is nothing else to tell.
    Agents,
    Volume,
    Toast,
    Shot,
    Code,
    Timer,
    Stopwatch,
    Media,
    Next(usize),
    Idle,
}

pub struct State {
    pub cfg: Config,
    pub taskbar_gap: bool,
    /// While the settings are open: what they were before anything was tried out there.
    pub kept: Option<Config>,
    /// Undo/redo history for the current settings session; kept in memory only.
    pub undo: smooth_core::undo::History<Page, UndoGroup>,
    /// And whether that has just been kept.
    pub saved: bool,
    /// First sidebar item on a short screen. None keeps the active section in sight.
    pub find: crate::views::settings::Find,
    pub settings_view: crate::views::settings::SettingsView,
    pub settings_from: Option<usize>,
    pub language_choices: bool,
    /// What was said last about the file with all settings, and what they were before one was loaded.
    pub filed: String,
    pub before_file: Option<Config>,
    pub look: os::util::SystemLook,
    pub pal: Palette,
    /// Per-monitor palettes keyed by `Monitor::id`.
    pub pals: HashMap<isize, Palette>,
    /// Connected monitors known to the bar.
    pub monitors: Vec<os::util::Monitor>,
    /// Monitor selected in Settings → Bar (`None` = all screens).
    pub edit_screen: Option<String>,
    /// App set selected in Settings → Windows and sets.
    pub edit_set: Option<String>,
    /// Whether the inline app picker is open for the selected set.
    pub pick_set_app: bool,
    /// App set currently recording a global hotkey.
    pub recording_set: Option<String>,
    /// Short feedback line on the app sets page.
    pub set_note: String,
    /// What is painted now turns from what was there into what is new: it was clicked, or something has come in.
    pub gentle: bool,
    /// A palette change during this restyle, shared by every screen.
    pub changing_theme: bool,
    /// A slider is held.
    pub finger: Option<Finger>,
    /// Taken from the wallpaper.
    pub accent: Color,
    /// The pill lies on an open panel on the screen that is being drawn. See `on_panel`.
    laid: Cell<bool>,
    /// Screen currently being measured or painted, for helpers that only receive `&State`.
    active_monitor: Cell<Option<isize>>,
    /// The two colours the wallpaper has most of.
    pub wall: [Color; 2],
    /// Local time in seconds.
    pub now: i64,
    pub user: String,

    pub apps: Vec<os::apps::App>,
    pub wins: Vec<os::wins::Win>,
    /// Window → app id.
    pub owner: HashMap<isize, String>,
    pub names: HashMap<String, String>,
    pub active: isize,
    pub attention: HashSet<isize>,
    /// Windows minimised by the "Show desktop" island, front to back.
    pub desktop: Vec<isize>,
    pub tasks: Vec<Task>,
    pub order: Vec<String>,
    pub taskbar_pins: Vec<String>,
    /// The same pins as Windows keeps them.
    pub shortcuts: Vec<smooth_core::tasks::Shortcut>,
    pub icons: RefCell<HashMap<String, Option<Rc<Bitmap>>>>,
    pub wanted: RefCell<HashSet<String>>,

    pub track: Option<os::media::Track>,
    /// Last track whose player can still be launched even after the player was closed.
    pub last_track: Option<os::media::Track>,
    pub players: Vec<os::media::Player>,
    pub cover: Option<(Arc<Pixels>, Rc<Bitmap>, Option<Color>)>,
    pub last_cover: Option<(Arc<Pixels>, Rc<Bitmap>, Option<Color>)>,
    /// Last unambiguously resolved app id for a media session source, kept for launching after close.
    pub player_cache: HashMap<String, String>,
    pub levels: [f32; os::audio::BANDS],
    pub sound: os::audio::Sound,
    pub mixer: bool,
    /// The sound window shows what to play through in place of the apps.
    pub outputs: bool,
    pub net: os::net::Net,
    pub battery: Option<os::power::Battery>,
    pub devices: Vec<smooth_core::devices::Device>,
    pub screens: Vec<os::power::Screen>,
    pub mode: Option<os::power::Mode>,
    pub plans: Vec<os::power::Plan>,
    pub in_use: os::privacy::InUse,
    /// The languages of the keyboard, and which of them is on.
    pub languages: Vec<os::lang::Language>,
    pub language: usize,

    pub stats: os::stats::Stats,
    pub cpu: VecDeque<f32>,
    pub gpu: Option<os::gpu::Gpu>,
    pub gpu_load: VecDeque<f32>,
    pub gpu_probed: bool,
    pub traffic: VecDeque<(f32, f32)>,
    pub top: Vec<os::stats::Process>,

    pub notes: Vec<os::notify::Note>,
    /// Newly arrived notifications not yet looked at; kept in memory only.
    pub unseen: smooth_core::toast::Unseen,
    pub replying: Option<Replying>,
    pub sent_until: Option<Instant>,
    pub notes_denied: bool,
    pub toast: Option<Toast>,
    /// The threads of T3 Code, once they are known.
    pub agents: Option<Vec<Agent>>,
    pub code: Option<Code>,
    pub shot: Option<Shot>,
    pub text_copy: Option<crate::jobs::ocr::TextCopy>,
    pub volume_until: Option<Instant>,
    pub app_volume: Option<AppVolume>,
    pub discord: crate::discord::Discord,
    pub tray: Vec<os::tray::Icon>,
    /// Progress and small pictures that programs put on their taskbar buttons, by window.
    pub marks: Vec<os::tray::Mark>,
    /// Cached GPU-uploadable bitmaps for taskbar badge pictures, keyed by `Arc<Pixels>` address.
    mark_badges: RefCell<HashMap<usize, (Weak<Pixels>, Option<Rc<Bitmap>>)>>,

    pub weather: Option<Weather>,
    pub transfers: Vec<os::downloads::Download>,
    pub towns: Vec<Town>,
    /// Places for the second clock; `None` until there was an answer.
    pub places: Option<Vec<Town>>,
    /// How far the second clock is ahead of the own one, in seconds.
    pub ahead: Option<i64>,
    pub events: Vec<Event>,
    pub own: Vec<OwnEvent>,
    pub todos: Vec<Todo>,
    pub notebook: smooth_core::notes::Notes,
    pub stash: Stash,
    pub screen: ScreenTime,
    /// Windows remembered from the current and previous Windows logon sessions.
    pub history: WindowHistory,
    /// Local-only memory of search picks, used to rank chosen items higher.
    pub search_history: smooth_core::search::SearchHistory,
    pub accounts: Vec<Plan>,
    pub found: crate::jobs::Found,
    pub github: Vec<(Date, u8, u32)>,
    pub update: Update,
    pub wallpaper: Option<Rc<Bitmap>>,
    pub wallpapers: Vec<String>,
    /// Known user folders cached once so painting never queries the shell.
    pub downloads: String,
    pub desktop_dir: String,
    pub documents_dir: String,
    /// Currently browsed directory in the bar's Folder popup and its loaded items.
    pub folder_path: String,
    pub folder_items: Vec<os::files::Entry>,
    pub folder_exists: bool,
    pub folder_loading: bool,
    pub recent: Vec<(String, String)>,
    /// Apps installed lately: id and when, newest first.
    pub added: Vec<(String, u64)>,
    pub timer: Option<Timer>,
    pub stopwatch: Stopwatch,
    pub alarms: smooth_core::alarms::Alarms,
    pub ringing: Option<Ringing>,
    /// Alarms that came due while another was ringing.
    pub ring_next: Vec<Ringing>,
    /// The first of the alarms in the list, when there are more than fit.
    pub alarm_from: usize,
    pub clock_tool: ClockTool,

    // The interface itself.
    pub tab: Tab,
    pub event_calendar: bool,
    pub day: Date,
    pub month: bool,
    pub drafts: BTreeMap<Field, TextBox>,
    pub area: crate::area::Area,
    pub pad: crate::notes::Pad,
    pub field: Option<Field>,
    pub results: Vec<Hit>,
    /// Return here when the typed query is erased.
    pub search_recents: bool,
    /// Scroll offset preserved for plain pins while viewing recents or search results.
    pub start_pins_scroll: Cell<f32>,
    /// What the list of copied things shows, and which part of them.
    pub clips: Vec<u64>,
    /// Clipboard link item currently showing its QR code in Win+V.
    pub qr_item: Option<u64>,
    /// Cached QR codes keyed by stash item id and link text, computed at most once per item.
    pub qr_cache: RefCell<HashMap<u64, (String, Option<Rc<smooth_core::qr::Qr>>)>>,
    pub recent_emojis: smooth_core::emoji::Recent,
    pub emoji_sections: Vec<smooth_core::emoji::Section>,
    pub sort: Sort,
    /// Which of them, in search, in that list and in the switcher.
    pub selected: usize,
    pub folder: Option<String>,
    /// The app of Start that hangs on the pointer.
    pub lifted: Option<String>,
    /// Live preview order of Start pins while dragging an app or folder; committed on drop, discarded on Escape.
    pub pin_preview: Option<Vec<String>>,
    /// Only a drag started on a main-grid tile may unpin it.
    pub pin_from_grid: bool,
    pub pin_appear: Cell<Option<String>>,
    /// Last resolved drop target while dragging a Start pin, used for boundary hysteresis and quick drops.
    pub pin_drop: Option<crate::views::start::PinDrop>,
    /// Target app id whose folder backdrop preview is currently shown while holding another app over its centre.
    pub folder_preview: Option<String>,
    /// Folder currently being renamed inline in Start (its current key).
    pub renaming_folder: Option<String>,
    /// Validation hint shown while inline folder renaming stays open.
    pub folder_error: Option<crate::views::start::RenameError>,
    /// One-shot handoff so a dropped app icon flies smoothly into its folder slot.
    pub pin_land: Cell<Option<crate::views::start::PinLand>>,
    /// Old folder pins, consumed once by the main grid to reverse their landings.
    pub ungrouping: Cell<Vec<String>>,
    /// One-shot handoff from the pointer to a Start tile.
    pub pin_out: Cell<Option<crate::views::start::PinOut>>,
    /// Keep the lifted card for the release frame, across all screens it overlaps.
    pub pin_melt: Option<crate::views::start::PinMelt>,
    /// Folder just closed in Start so its collapse aims directly at that folder's tile on the main grid.
    pub closing_folder: Cell<Option<String>>,
    /// Dismiss the floating lifted card immediately when the flying icon takes over.
    pub cargo_instant: Cell<bool>,
    /// Where on the page of Start the next body opens from, and whether that goes deeper or back.
    pub opens: std::cell::Cell<Option<((f32, f32), bool)>>,
    /// Where the folder or the letters that are open now came from.
    pub nest: (f32, f32),
    pub letters: bool,
    /// Where the next body of a page is to begin.
    pub jump: std::cell::Cell<Option<f32>>,
    pub screen_day: i64,
    pub wifi_ask: Option<String>,
    pub switch: Vec<isize>,
    pub monitor: isize,
    /// The main one of the screens with a bar.
    pub main: isize,
    pub claude_ready: bool,
    pub autostart: bool,
    /// Whether Windows Terminal (`wt.exe`) is available in `%LOCALAPPDATA%\Microsoft\WindowsApps`.
    pub has_wt: bool,
    pub helper: crate::helper::Status,
    pub rights: os::helper::Rights,
    pub elevated: bool,
    /// Running beside the Windows taskbar without hiding it, taking keys, or enabling autostart.
    pub trial: bool,
    /// True only on a genuine first launch (no `config.toml` existed on startup).
    pub first_launch: bool,
}

/// Where a slider was pressed, and until when it may still run there. As soon as the pointer moves on, the slider is
/// under it: a spring that every step starts anew would only trail behind.
#[derive(Clone, Copy, Debug)]
pub struct Finger {
    x: f32,
    pub colour: Option<(crate::colour::Channel, f32)>,
    until: Instant,
}
impl Finger {
    const SLACK: f32 = 3.0;
    pub fn down(x: f32, now: Instant) -> Self {
        Finger { x, colour: None, until: now + Duration::from_millis(260) }
    }
    pub fn drag(&mut self, x: f32, y: f32, now: Instant) {
        if let Some((channel, start_y)) = self.colour {
            if x != self.x || (channel == crate::colour::Channel::Field && y != start_y) {
                self.until = self.until.min(now);
            }
        } else {
            self.moved(x, now);
        }
    }
    pub fn moved(&mut self, x: f32, now: Instant) {
        if (x - self.x).abs() > Self::SLACK {
            self.until = self.until.min(now);
        }
    }
    pub fn runs(&self, now: Instant) -> bool {
        now < self.until
    }
}

fn trimmed_badge(px: &Pixels) -> Option<Rc<Bitmap>> {
    let (mut left, mut top, mut right, mut bottom) = (px.w, px.h, 0, 0);
    for (i, p) in px.bgra.chunks_exact(4).enumerate() {
        if p[3] == 0 { continue; }
        let (x, y) = (i as u32 % px.w, i as u32 / px.w);
        left = left.min(x);
        top = top.min(y);
        right = right.max(x + 1);
        bottom = bottom.max(y + 1);
    }
    if right == 0 { return None; }
    let mut data = Vec::with_capacity(((right - left) * (bottom - top) * 4) as usize);
    for y in top..bottom {
        let at = |x| ((y * px.w + x) * 4) as usize;
        data.extend_from_slice(&px.bgra[at(left)..at(right)]);
    }
    Some(Bitmap::new(right - left, bottom - top, data))
}

#[test]
fn badge_trims_only_fully_transparent_pixels() {
    let mut px = Pixels { w: 6, h: 5, bgra: vec![0; 120] };
    assert!(trimmed_badge(&px).is_none());
    px.bgra[4 * 8 + 3] = 1;
    px.bgra[4 * 22 + 3] = 255;
    let b = trimmed_badge(&px).unwrap();
    assert_eq!((b.w, b.h), (3, 3));
    assert_eq!((b.bgra[3], b.bgra[35]), (1, 255));
    px.bgra.fill(255);
    assert_eq!(trimmed_badge(&px).unwrap().bgra, px.bgra);
}

impl State {
    pub fn new(cfg: Config, look: os::util::SystemLook) -> State {
        let accent = smooth_core::color::rgb(0x7aa2f7);
        let now = os::util::local_now();
        State {
            pal: Palette::new(true, accent, cfg.look.tint),
            pals: HashMap::new(),
            monitors: vec![],
            edit_screen: None,
            edit_set: None,
            pick_set_app: false,
            recording_set: None,
            set_note: String::new(),
            gentle: false,
            changing_theme: false,
            finger: None,
            cfg,
            taskbar_gap: false,
            kept: None,
            undo: Default::default(),
            filed: String::new(),
            before_file: None,
            saved: false,
            find: Default::default(),
            settings_view: Default::default(),
            settings_from: None,
            language_choices: false,
            look,
            accent,
            laid: Cell::new(false),
            active_monitor: Cell::new(None),
            wall: [accent; 2],
            now,
            user: String::new(),
            apps: vec![],
            wins: vec![],
            owner: Default::default(),
            names: Default::default(),
            active: 0,
            attention: Default::default(),
            desktop: vec![],
            agents: None,
            tasks: vec![],
            order: vec![],
            taskbar_pins: vec![],
            shortcuts: vec![],
            icons: Default::default(),
            wanted: Default::default(),
            track: None,
            last_track: None,
            players: vec![],
            cover: None,
            last_cover: None,
            player_cache: Default::default(),
            levels: Default::default(),
            sound: Default::default(),
            mixer: false,
            outputs: false,
            net: Default::default(),
            battery: None,
            devices: vec![],
            screens: vec![],
            mode: None,
            plans: vec![],
            in_use: Default::default(),
            languages: vec![],
            language: 0,
            stats: Default::default(),
            cpu: Default::default(),
            gpu: None,
            gpu_load: Default::default(),
            gpu_probed: false,
            traffic: Default::default(),
            top: vec![],
            notes: vec![],
            unseen: Default::default(),
            replying: None,
            sent_until: None,
            notes_denied: false,
            toast: None,
            code: None,
            shot: None,
            text_copy: None,
            volume_until: None,
            app_volume: None,
            discord: Default::default(),
            tray: vec![],
            marks: vec![],
            mark_badges: Default::default(),
            weather: None,
            transfers: vec![],
            towns: vec![],
            places: None,
            ahead: None,
            events: vec![],
            own: vec![],
            todos: vec![],
            notebook: Default::default(),
            area: Default::default(),
            pad: Default::default(),
            stash: Default::default(),
            screen: Default::default(),
            history: Default::default(),
            search_history: Default::default(),
            accounts: vec![],
            found: Default::default(),
            github: vec![],
            update: Update::default(),
            wallpaper: None,
            wallpapers: vec![],
            downloads: String::new(),
            desktop_dir: String::new(),
            documents_dir: String::new(),
            folder_path: String::new(),
            folder_items: vec![],
            folder_exists: true,
            folder_loading: false,
            recent: vec![],
            added: vec![],
            timer: None,
            stopwatch: Default::default(),
            alarms: Default::default(),
            ringing: None,
            ring_next: vec![],
            alarm_from: 0,
            clock_tool: ClockTool::Timer,
            tab: Tab::Stash,
            event_calendar: false,
            day: Date::of(now),
            month: false,
            drafts: Default::default(),
            field: None,
            results: vec![],
            search_recents: false,
            start_pins_scroll: Cell::new(0.0),
            clips: vec![],
            qr_item: None,
            qr_cache: Default::default(),
            recent_emojis: Default::default(),
            emoji_sections: vec![],
            sort: Sort::All,
            selected: 0,
            folder: None,
            lifted: None,
            pin_preview: None,
            pin_from_grid: false,
            pin_appear: Cell::new(None),
            pin_drop: None,
            folder_preview: None,
            renaming_folder: None,
            folder_error: None,
            pin_land: Cell::new(None),
            ungrouping: Cell::new(Vec::new()),
            pin_out: Cell::new(None),
            pin_melt: None,
            closing_folder: Cell::new(None),
            cargo_instant: Cell::new(false),
            opens: Default::default(),
            nest: (0.0, 0.0),
            letters: false,
            jump: Default::default(),
            screen_day: 0,
            wifi_ask: None,
            switch: vec![],
            monitor: 0,
            main: 0,
            claude_ready: false,
            autostart: false,
            has_wt: false,
            helper: crate::helper::Status::Off,
            rights: os::helper::Rights::Plain,
            elevated: false,
            trial: false,
            first_launch: false,
        }
    }
    pub fn today(&self) -> Date {
        Date::of(self.now)
    }
    pub fn text_copy_stage(&self, id: u64) -> Option<crate::jobs::ocr::TextStage> {
        self.text_copy.as_ref().filter(|c| c.id == id).map(|c| c.stage)
    }
    pub fn text_copy_busy(&self, id: u64) -> bool {
        self.text_copy_stage(id) == Some(crate::jobs::ocr::TextStage::Busy)
    }
    /// Cached QR code for a clipboard link item, computed at most once per item.
    pub fn qr_for(&self, item: &smooth_core::stash::StashItem) -> Option<Rc<smooth_core::qr::Qr>> {
        let link = item.link()?;
        let mut cache = self.qr_cache.borrow_mut();
        if let Some((cached, qr)) = cache.get(&item.id) {
            if cached == link {
                return qr.clone();
            }
        }
        if cache.len() >= 64 {
            cache.clear();
        }
        let qr = smooth_core::qr::Qr::new(link).map(Rc::new);
        cache.insert(item.id, (link.to_owned(), qr.clone()));
        qr
    }
    /// Whether Win+V is currently showing the QR view for `id`.
    pub fn qr_shown_for(&self, id: u64) -> bool {
        self.qr_item == Some(id) && self.clips.get(self.selected) == Some(&id)
    }
    /// Action for a power/session button: confirmation menu or immediate execution per `cfg.confirm`.
    pub fn session_act(&self, s: Session) -> Act {
        let ask = match s {
            Session::Lock => self.cfg.confirm.lock,
            Session::Sleep => self.cfg.confirm.sleep,
            Session::SignOut => self.cfg.confirm.sign_out,
            Session::Restart => self.cfg.confirm.restart,
            Session::ShutDown => self.cfg.confirm.shut_down,
        };
        if ask { Act::Open(What::Menu(Menu::Session(s))) } else { Act::Session(s) }
    }
    /// Action for clearing clipboard history: asks first unless disabled in `cfg.confirm`.
    pub fn stash_clear_act(&self) -> Act {
        if self.cfg.confirm.stash_clear { Act::Open(What::Menu(Menu::StashClear)) } else { Act::StashClear }
    }
    /// Action for clearing notifications: asks first unless disabled in `cfg.confirm`.
    pub fn notes_clear_act(&self) -> Act {
        if self.cfg.confirm.notes_clear { Act::Open(What::Menu(Menu::NotesClear)) } else { Act::NotesClear }
    }
    /// Root path of the folder island on the bar: the chosen folder, or Downloads by default.
    pub fn bar_folder_root(&self) -> String {
        let p = self.cfg.bar.folder.trim();
        if p.is_empty() { self.downloads.clone() } else { p.to_owned() }
    }
    /// Friendly name of any folder path, localising Downloads/Desktop/Documents.
    pub fn folder_display_name(&self, path: &str) -> String {
        use smooth_core::i18n::tr;
        fn norm(s: &str) -> &str {
            s.trim().trim_end_matches(['\\', '/'])
        }
        let n = norm(path);
        if n.is_empty() || (!self.downloads.is_empty() && n.eq_ignore_ascii_case(norm(&self.downloads))) {
            return tr("Downloads").into();
        }
        if !self.desktop_dir.is_empty() && n.eq_ignore_ascii_case(norm(&self.desktop_dir)) {
            return tr("Desktop").into();
        }
        if !self.documents_dir.is_empty() && n.eq_ignore_ascii_case(norm(&self.documents_dir)) {
            return tr("Documents").into();
        }
        n.rsplit(['\\', '/']).next().filter(|s| !s.is_empty()).unwrap_or(n).to_owned()
    }
    /// Short name shown on the bar's Folder island.
    pub fn bar_folder_name(&self) -> String {
        self.folder_display_name(&self.bar_folder_root())
    }
    pub fn h24(&self) -> bool {
        use smooth_core::config::Clock;
        match self.cfg.general.clock {
            Clock::Auto => self.look.h24,
            Clock::H24 => true,
            Clock::H12 => false,
        }
    }
    /// Where the second clock is, and what it shows.
    pub fn elsewhere(&self) -> Option<(&Town, i64)> {
        let town = self.cfg.general.elsewhere.as_ref().filter(|_| self.cfg.general.clocks == Clocks::Two)?;
        Some((town, self.now + self.ahead?))
    }
    pub fn clock(&self, minutes: i64) -> String {
        smooth_core::date::clock(minutes, self.h24())
    }
    /// Has anything been changed in the settings that was not kept yet?
    pub fn unsaved(&self) -> bool {
        let Some(k) = &self.kept else { return false };
        // A name that is being typed counts as well.
        let c = &self.cfg;
        let typed = |f: Field, t: &str| self.field == Some(f) && self.draft(f).trim() != t;
        *k != *c || typed(Field::Name, &c.general.name) || typed(Field::Font, &c.look.font) || typed(Field::Github, &c.feeds.github)
            || self.finger.is_some_and(|f| f.colour.is_some()) && self.draft(Field::ColourCode) != c.look.accent
            || self.field == Some(Field::ColourCode) && crate::colour::code(self.draft(Field::ColourCode))
                .is_some_and(|colour| Some(colour) != Color::parse(&c.look.accent))
    }
    pub fn showing_recents(&self) -> bool {
        self.search_recents && self.draft(Field::Search).trim().is_empty()
    }

    pub fn draft(&self, f: Field) -> &str {
        if f == Field::Note {
            return self.area.edit.text();
        }
        self.drafts.get(&f).map_or("", |t| t.text.as_str())
    }
    /// Which of the listed clips to begin with: the one copied last. Those kept for good stand above
    /// it. In a search the best is always the first.
    pub fn newest(&self) -> usize {
        let kept = |id: &u64| self.stash.get(*id).is_some_and(|i| i.pinned);
        self.clips.iter().position(|id| !kept(id)).filter(|_| self.draft(Field::Clips).trim().is_empty()).unwrap_or(0)
    }
    /// The picture for an app or file, or nothing yet; a missing one is asked for.
    pub fn icon(&self, key: &str) -> Option<Rc<Bitmap>> {
        let icons = self.icons.borrow();
        match icons.get(key) {
            Some(i) => i.clone(),
            None => {
                self.wanted.borrow_mut().insert(key.to_string());
                None
            }
        }
    }
    /// Current track, or the last remembered one whose player can be launched again.
    pub fn shown_track(&self) -> Option<&os::media::Track> {
        self.track.as_ref().or(self.last_track.as_ref())
    }
    pub fn shown_cover(&self) -> Option<&(Arc<Pixels>, Rc<Bitmap>, Option<Color>)> {
        if self.track.is_some() { self.cover.as_ref() } else { self.last_cover.as_ref() }
    }
    pub fn remember_player(&mut self, source: &str, id: String) {
        if !source.is_empty() && !id.is_empty() {
            self.player_cache.insert(source.to_ascii_lowercase(), id);
        }
    }
    /// Use the same ownership rules as transport controls. Never execute an
    /// arbitrary string supplied by a media session as a command.
    pub fn player_app(&self, source: &str) -> Option<String> {
        if source.is_empty() {
            return None;
        }
        let windows = self.wins.iter().filter_map(|w| Some((self.owner.get(&w.hwnd)?.as_str(), w.aumid.as_str(), w.exe.as_str())));
        if let Some(id) = smooth_core::tasks::media_owner(source, windows.clone()) {
            return Some(id.to_string());
        }
        if windows.clone().any(|w| smooth_core::tasks::media_owner(source, std::iter::once(w)).is_some()) {
            return None;
        }
        // Desktop apps like Spotify or VLC often live in AppsFolder by their executable path with an empty Link target.
        let installed = self.apps.iter().map(|a| {
            let exe = if !a.target.is_empty() { a.target.as_str() } else { a.id.as_str() };
            (a.id.as_str(), a.id.as_str(), exe)
        });
        if let Some(id) = smooth_core::tasks::media_owner(source, installed) {
            return Some(id.to_string());
        }
        // Packaged (Store/MSIX) apps have no Link target, only an AppID (`Family!App`) and install folder.
        if let Some((stem, ext)) = source.rsplit_once('.').filter(|(_, e)| e.eq_ignore_ascii_case("exe")) {
            let _ = ext;
            let mut packaged = self.apps.iter().filter(|a| {
                a.id.contains('!')
                    && ((!a.place.is_empty() && std::path::Path::new(&a.place).join(source).is_file())
                        || a.id.split_once('!').is_some_and(|(_, app)| app.eq_ignore_ascii_case(stem)))
            });
            if let Some(first) = packaged.next() {
                if packaged.next().is_none() {
                    return Some(first.id.clone());
                }
            }
        }
        let pinned = self.shortcuts.iter().map(|s| {
            let task = if !s.file.is_empty() { s.file.as_str() } else { s.id.as_str() };
            let exe = if !s.program.is_empty() { s.program.as_str() } else { s.id.as_str() };
            (task, s.id.as_str(), exe)
        });
        if let Some(id) = smooth_core::tasks::media_owner(source, pinned) {
            return Some(id.to_string());
        }
        self.player_cache.get(&source.to_ascii_lowercase()).cloned()
    }
    /// The app behind a notification. Some programs send theirs under a name of their own.
    pub fn sender(&self, n: &os::notify::Note) -> String {
        let apps: Vec<(&str, &str, &str)> = self.apps.iter().map(|a| (a.id.as_str(), a.name.as_str(), a.target.as_str())).collect();
        smooth_core::tasks::sender(&n.aumid, &n.app, &n.program, &apps)
    }
    pub fn app_name(&self, id: &str) -> String {
        if let Some(a) = self.app(id) {
            return a.name.clone();
        }
        self.names.get(id).cloned().unwrap_or_else(|| os::util::file_stem(id))
    }
    /// What an app on the bar is drawn with: its icon in the shape they all have, or as it is.
    /// While that is being fetched, the other of the two stays.
    pub fn bar_icon(&self, id: &str) -> Option<Rc<Bitmap>> {
        self.shaped(id, self.cfg.bar.one_shape)
    }
    /// What an app in Start is drawn with: in the one rounded shape, or as it is.
    pub fn start_icon(&self, id: &str) -> Option<Rc<Bitmap>> {
        self.shaped(id, self.cfg.bar.one_shape_start)
    }
    /// The icon of an app: in the one shape and size, or as it is.
    pub fn shaped(&self, id: &str, one: bool) -> Option<Rc<Bitmap>> {
        let tile = format!("{}{id}", crate::icons::TILE);
        let (this, other) = if one { (tile.as_str(), id) } else { (id, tile.as_str()) };
        self.icon(this).or_else(|| self.icons.borrow().get(other).cloned().flatten())
    }
    pub fn app(&self, id: &str) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.id == id)
    }
    /// Whether the buttons of the Discord call belong to the preview of this app.
    pub fn discord_over(&self, id: &str) -> bool {
        self.cfg.bar.discord == smooth_core::config::DiscordPlace::Preview && self.discord.program().is_some_and(|exe| self.audio_app(id).matches(exe))
    }
    /// What identifies an app on the bar when matching its audio sessions.
    pub fn audio_app(&self, id: &str) -> smooth_core::tasks::AudioApp {
        let mut open_exes: Vec<String> = self
            .wins
            .iter()
            .filter(|w| self.owner.get(&w.hwnd).is_some_and(|o| o == id))
            .map(|w| w.exe.as_str())
            .filter(|e| !e.is_empty() && !e.to_lowercase().ends_with("\\applicationframehost.exe"))
            .map(str::to_string)
            .collect();
        open_exes.sort_unstable();
        open_exes.dedup();
        let (target, place) = match self.app(id) {
            Some(a) => (a.target.clone(), a.place.clone()),
            None => (
                self.shortcuts.iter().find(|s| s.id == id || s.file == id).map_or_else(String::new, |s| s.program.clone()),
                String::new(),
            ),
        };
        smooth_core::tasks::AudioApp { id: id.into(), open_exes, target, place }
    }
    pub fn pins(&self) -> &[String] {
        self.cfg.bar.pins.as_deref().unwrap_or(&self.taskbar_pins)
    }
    /// Whether the bar of a screen leaves out what is on the others.
    fn own_only(&self, monitor: isize) -> bool {
        let b = &self.cfg.bar;
        b.all_screens && (b.apps_on == AppsOn::Own || b.apps_on == AppsOn::MainAndOwn && monitor != self.main)
    }
    /// The app buttons of one screen.
    pub fn tasks_on(&self, monitor: isize) -> Vec<Task> {
        if !self.own_only(monitor) {
            return self.tasks.clone();
        }
        smooth_core::tasks::only(&self.tasks, monitor == self.main, |h| self.wins.iter().any(|w| w.hwnd == h && w.monitor == monitor))
    }
    /// The windows an app button of that screen stands for, front to back. If they are all elsewhere, those.
    pub fn windows_on(&self, id: &str, monitor: isize) -> Vec<&os::wins::Win> {
        let all: Vec<_> = self.wins.iter().filter(|w| self.owner.get(&w.hwnd).is_some_and(|o| o == id)).collect();
        let own: Vec<_> = all.iter().copied().filter(|w| w.monitor == monitor).collect();
        if own.is_empty() || !self.own_only(monitor) {
            all
        } else {
            own
        }
    }
    pub fn monitor_info(&self, id: isize) -> Option<&os::util::Monitor> {
        self.monitors.iter().find(|m| m.id == id)
    }
    pub fn screen_key(&self, id: isize) -> &str {
        self.monitor_info(id).map_or("", |m| m.key.as_str())
    }
    pub fn edge_on(&self, id: isize) -> smooth_core::config::Edge {
        self.cfg.edge_for(self.screen_key(id))
    }
    pub fn scale_on(&self, id: isize) -> f32 {
        self.cfg.scale_for(self.screen_key(id))
    }
    pub fn look_on(&self, id: isize) -> smooth_core::config::Look {
        self.cfg.look_for(self.screen_key(id))
    }
    pub fn pal_on(&self, id: isize) -> Palette {
        self.pals.get(&id).copied().unwrap_or(self.pal)
    }
    pub(crate) fn accent_of(&self, look: &smooth_core::config::Look) -> Color {
        let accent = match look.accent.as_str() {
            "windows" => self.look.accent.map(|c| smooth_core::color::readable(smooth_core::color::rgb(c))),
            c => Color::parse(c),
        };
        accent.filter(|_| !look.accent_locked()).unwrap_or(self.accent)
    }
    pub fn own_colour(&self) -> Color {
        let look = &self.cfg.look;
        look.own_colour(self.accent_of(look))
    }

    pub fn show_colour(&mut self, hsv: crate::colour::Hsv) {
        self.settings_view.own_colour = Some(hsv);
        self.drafts.insert(Field::ColourCode, TextBox::new(&hsv.colour().hex()));
    }

    pub fn palette_of(&self, look: &smooth_core::config::Look) -> Palette {
        let dark = self.dark_for(look);
        let accent = self.accent_of(look);
        let palette = if look.colour_glass {
            Palette::coloured(look.design, dark, accent, look.tint)
        } else {
            Palette::of(look.design, dark, accent, self.wall, look.tint)
        };
        crate::colour::controls(look, palette)
    }
    /// The album cover colour to tint the music island with, when that setting is on,
    /// a track with a cover is shown on the island itself, and no panel is unfolded around it.
    pub fn pill_album_color(&self) -> Option<Color> {
        if !self.cfg.bar.music_glass || self.laid.get() {
            return None;
        }
        if self.pill() != Pill::Media || self.track.is_none() {
            return None;
        }
        let cover = self.cover.as_ref()?;
        Some(cover.2.unwrap_or(smooth_core::color::rgb(0x808080)))
    }
    /// Settings window skin on `monitor`, scaling radii by `look.round`.
    pub fn skin_for(&self, monitor: isize) -> crate::skin::Skin {
        let look = self.look_on(monitor);
        // `look.shadow` is about the islands and panels; knobs and plates need theirs to be seen.
        self.settings_skin(&look, look.settings_skin, true)
    }

    pub fn settings_skin(&self, look: &smooth_core::config::Look, kind: smooth_core::config::SettingsSkin, shadow: bool) -> crate::skin::Skin {
        use smooth_core::config::SettingsSkin::{Frosted, Round};
        use smooth_core::color::rgb;
        let dark = self.dark_for(look);
        let custom = matches!(kind, Frosted | Round) && !look.accent_locked() && look.custom_accent().is_some();
        let mut accent = self.accent_of(look);
        if custom {
            // Correct neutrals before the skin's hue-preserving colour boost.
            accent = crate::colour::control_colour(accent, dark, rgb(if dark { 0x505258 } else { 0xdcdce1 }));
        }
        let translucent = self.look.transparency && look.glass != smooth_core::config::Glass::Solid;
        let mut skin = crate::skin::of(kind, dark, accent, self.wall, look.tint, translucent, look.round, shadow);
        if custom && skin.switch_thumb.contrast(skin.switch_on) < 3.0 {
            skin.switch_thumb_on = Some(skin.window.on_accent);
        }
        skin
    }

    pub(crate) fn dark_for(&self, look: &smooth_core::config::Look) -> bool {
        use smooth_core::config::Theme;
        look.design.dark(match look.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::Auto => self.look.dark,
        })
    }

    /// Palette for a specific view on `monitor`. Settings windows use their skin palette;
    /// the resting music island takes the album colour.
    pub fn pal_for(&self, monitor: isize, what: &What) -> Palette {
        if let What::SettingsTip(_, owner) = what {
            use smooth_core::color::rgb;
            let dark = self.dark_for(&self.look_on(*owner));
            let (surface, text, rim) = if dark {
                (rgb(0x26282c), rgb(0xe9eaec), Color::WHITE)
            } else {
                (rgb(0xfafafb), rgb(0x2a2c30), Color::BLACK)
            };
            let rim = rim.alpha(0.10);
            let mut pal = Palette::new(dark, text, 0.6);
            pal.solid = surface;
            pal.tint = (surface, surface);
            pal.text = text;
            pal.rim = rim;
            for (_, color) in &mut pal.finish.rim.stops {
                *color = rim;
            }
            return pal;
        }
        if matches!(what, What::Settings(_)) {
            return self.skin_for(monitor).window;
        }
        let base = self.pal_on(monitor);
        if matches!(what, What::Island(Island::Pill)) {
            let _scr = self.on_screen(monitor);
            if let Some(col) = self.pill_album_color() {
                let mut look = self.look_on(monitor);
                // Album glass keeps its own colours, including Chameleon's original accent.
                look.colour_glass = false;
                let palette = Palette::album_glass(look.design, self.accent_of(&look), self.wall, look.tint, col);
                return crate::colour::controls(&look, palette);
            }
        }
        base
    }
    /// Scope the current monitor for helpers that only take `&State`. Nestable.
    pub fn on_screen(&self, id: isize) -> impl Drop + '_ {
        struct Until<'a>(&'a Cell<Option<isize>>, Option<isize>);
        impl Drop for Until<'_> {
            fn drop(&mut self) {
                self.0.set(self.1);
            }
        }
        let prev = self.active_monitor.replace(Some(id));
        Until(&self.active_monitor, prev)
    }
    pub fn cur_monitor(&self) -> isize {
        self.active_monitor.get().unwrap_or(self.monitor)
    }
    pub fn edge(&self) -> smooth_core::config::Edge {
        self.edge_on(self.cur_monitor())
    }
    pub fn active_pal(&self) -> Palette {
        self.pal_on(self.cur_monitor())
    }

    pub fn home_replying(&self) -> bool {
        self.replying.as_ref().is_some_and(|r| r.where_ == ReplyWhere::Home)
    }
    pub fn island_reply_monitor(&self) -> Option<isize> {
        let now = Instant::now();
        let r = self.replying.as_ref()?;
        if matches!(r.stage, ReplyStage::Sent(t) if t <= now) {
            return None;
        }
        match r.where_ {
            ReplyWhere::Island(m) => Some(m),
            ReplyWhere::Home => None,
        }
    }
    pub fn island_replying(&self) -> bool {
        self.island_reply_monitor().is_some()
    }
    /// The answer is being written or on its way. One that was left half written stays, but gives way to what is new.
    pub fn answering(&self) -> bool {
        self.island_replying() && (self.field == Some(Field::Reply) || self.replying.as_ref().is_some_and(|r| matches!(r.stage, ReplyStage::Sending | ReplyStage::Sent(_))))
    }
    pub fn replying_on(&self, monitor: isize) -> bool {
        self.island_reply_monitor().is_some_and(|m| m == 0 || m == monitor)
    }

    pub fn pill(&self) -> Pill {
        let now = Instant::now();
        // What has no room in the strip it has on a panel waits: a message, and in a bar at the side all that lies across.
        let laid = self.laid.get();
        let slim = laid && self.edge().vertical();
        let replying = self.replying_on(self.cur_monitor()) && !laid;
        let toast = self.toast.as_ref().filter(|t| t.timer.active(now) && !laid);
        let shot = self.shot.map(|s| s.until).filter(|t| *t > now);
        if self.ringing.is_some() {
            Pill::Alarm
        } else if replying && self.answering() {
            Pill::Reply
        } else if self.volume_until.is_some_and(|t| t > now) && !slim {
            Pill::Volume
        } else if shot.is_some() && toast.is_none_or(|t| t.timer.until.is_some_and(|u| shot.unwrap() > u)) {
            // Of these two whichever came last; a held toast stays put.
            Pill::Shot
        } else if toast.is_some() {
            Pill::Toast
        } else if replying {
            Pill::Reply
        } else if self.code.as_ref().is_some_and(|c| c.until > now) && !slim {
            Pill::Code
        } else if self.timer.is_some() {
            Pill::Timer
        } else if self.stopwatch.running() {
            Pill::Stopwatch
        } else if self.track.as_ref().is_some_and(|t| t.playing) {
            Pill::Media
        } else if let Some(i) = self.next_event() {
            Pill::Next(i)
        } else if !self.busy_agents().is_empty() {
            Pill::Agents
        } else if self.track.is_some() {
            Pill::Media
        } else {
            Pill::Idle
        }
    }
    /// For as long as the answer is kept, whether the pill lies on a panel: that is so on one screen and not on the others.
    pub fn on_panel(&self, laid: bool) -> impl Drop + '_ {
        struct Until<'a>(&'a Cell<bool>);
        impl Drop for Until<'_> {
            fn drop(&mut self) {
                self.0.set(false);
            }
        }
        self.laid.set(laid);
        Until(&self.laid)
    }
    /// The icon of an app in the background. One in a single shade that belongs to a taskbar of the other kind, black
    /// or white, comes in the opposite shade too: it would not be seen on ours.
    pub fn keep_tray(&self, i: usize, p: Option<&smooth_platform::image::Pixels>) {
        let bitmap = |p: &smooth_platform::image::Pixels| Bitmap::new(p.w, p.h, p.bgra.clone());
        let mut icons = self.icons.borrow_mut();
        icons.insert(format!("tray:{i}"), p.map(bitmap));
        let other = p.and_then(|p| match crate::tile::plain(p)? {
            v if v < 0.4 => Some(("light", crate::tile::shade(p, 245))),
            v if v > 0.7 => Some(("dark", crate::tile::shade(p, 28))),
            _ => None,
        });
        if let Some((name, p)) = other {
            icons.insert(format!("tray:{i}:{name}"), Some(bitmap(&p)));
        }
    }
    /// Has the pill something to say that should be seen even if it was taken off the bar?
    pub fn speaks(&self) -> bool {
        matches!(self.pill(), Pill::Alarm | Pill::Reply | Pill::Volume | Pill::Shot | Pill::Toast | Pill::Code | Pill::Timer | Pill::Stopwatch)
    }
    /// The language of the keyboard, if there is anything to choose.
    pub fn typing_in(&self) -> Option<&os::lang::Language> {
        self.languages.get(self.language).filter(|_| self.languages.len() > 1)
    }
    pub fn has_record_art(&self) -> bool {
        // Without a cover the note is on the record, so its shape stays the same from song to song.
        self.track.is_some() && self.cfg.bar.music != Music::Dots
    }

    /// The pill as small as it gets: a picture and no words, until there is something to tell.
    pub fn small(&self) -> bool {
        self.cfg.bar.music != Music::Full && matches!(self.pill(), Pill::Media | Pill::Idle)
    }
    /// T3 Code, if it is installed.
    pub fn t3(&self) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.name.starts_with("T3 Code"))
    }
    /// The agents that wait for the user, or else those at work, if that is of interest.
    pub fn busy_agents(&self) -> Vec<&Agent> {
        let all = || self.agents.iter().flatten();
        let waiting: Vec<_> = all().filter(|a| a.phase.waits()).collect();
        if waiting.is_empty() && self.cfg.alerts.agents == Agents::All {
            all().filter(|a| a.phase == Phase::Working).collect()
        } else {
            waiting
        }
    }
    /// Does a program want the user?
    pub fn alert(&self, t: &Task) -> bool {
        t.windows.iter().any(|w| self.attention.contains(w)) || !t.windows.is_empty() && self.t3().is_some_and(|a| a.id == t.id) && self.agents.iter().flatten().any(|a| a.phase.waits())
    }
    /// Cached bitmap for a taskbar badge picture so unchanged badges keep `Rc::ptr_eq`.
    pub fn badge_bitmap(&self, px: &Arc<Pixels>) -> Option<Rc<Bitmap>> {
        let key = Arc::as_ptr(px) as usize;
        let mut cache = self.mark_badges.borrow_mut();
        if let Some((w, bmp)) = cache.get(&key) {
            if w.upgrade().is_some_and(|a| Arc::ptr_eq(&a, px)) {
                return bmp.clone();
            }
        }
        if cache.len() > 32 {
            cache.retain(|_, (w, _)| w.strong_count() > 0);
        }
        let bmp = trimmed_badge(px);
        if let Some(b) = &bmp {
            let _ = crate::ui::badge_kind(b);
        }
        cache.insert(key, (Arc::downgrade(px), bmp.clone()));
        bmp
    }
    /// Combined taskbar badge and progress bar across all windows of `t`.
    /// Without what is turned off in `bar.marks` and `bar.counts`. `None` when no window of `t` carries a mark.
    pub fn app_mark(&self, t: &Task) -> Option<AppMark> {
        let (progress, counts) = (self.cfg.bar.marks, self.cfg.bar.counts);
        if !progress && !counts || self.marks.is_empty() {
            return None;
        }
        let mut matched: Vec<&os::tray::Mark> = t.windows.iter().filter_map(|h| self.marks.iter().find(|m| m.hwnd == *h)).collect();
        if !self.own_only(self.cur_monitor()) {
            for m in &self.marks {
                if !t.windows.contains(&m.hwnd) && self.owner.get(&m.hwnd).is_some_and(|o| o == &t.id) {
                    matched.push(m);
                }
            }
        }
        let m = merge_marks(matched)?;
        let m = AppMark { progress: m.progress.filter(|_| progress), badge: m.badge.filter(|_| counts) };
        (m.progress.is_some() || m.badge.is_some()).then_some(m)
    }
    /// Ready-to-draw mark (progress + cached badge bitmap) for `t`.
    pub fn icon_mark(&self, t: &Task) -> Option<crate::ui::IconMark> {
        let m = self.app_mark(t)?;
        Some(crate::ui::IconMark {
            progress: m.progress,
            badge: m.badge.as_ref().and_then(|p| self.badge_bitmap(p)),
        })
    }
    /// Resolved marks for every task on the bar, used to skip redundant repaints.
    pub fn task_marks(&self) -> Vec<(String, Option<AppMark>)> {
        self.tasks.iter().map(|t| (t.id.clone(), self.app_mark(t))).collect()
    }
    /// An event starting within the hour.
    fn next_event(&self) -> Option<usize> {
        self.events.iter().position(|e| !e.all_day && e.start >= self.now - 300 && e.start <= self.now + 3600)
    }
    /// Events of one day, own ones included, in order: start, end, title, place, index of an own event.
    pub fn agenda(&self, day: Date) -> Vec<(i64, i64, String, String, Option<usize>)> {
        let (a, b) = (day.at(0), day.add(1).at(0));
        let mut v: Vec<_> = self
            .events
            .iter()
            .filter(|e| e.start < b && e.end.max(e.start + 1) > a)
            .map(|e| (if e.all_day { a } else { e.start }, if e.all_day { b } else { e.end }, e.title.clone(), e.place.clone(), None))
            .collect();
        v.extend(self.own.iter().enumerate().filter(|(_, e)| e.start >= a && e.start < b).map(|(i, e)| (e.start, e.start, e.title.clone(), String::new(), Some(i))));
        v.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.cmp(&b.2)));
        v
    }
    pub fn can_reply(&self, n: &os::notify::Note) -> bool {
        self.cfg.alerts.reply && n.reply.is_some() && self.replying.is_none()
    }

    pub fn unread(&self) -> usize {
        self.notes.len()
    }
    pub fn unseen_notes(&self) -> usize {
        if self.cfg.alerts.dot { self.unseen.count() } else { 0 }
    }
    /// The single island that carries the unseen-notifications dot, if any.
    pub fn unseen_island(&self) -> Option<Island> {
        if self.unseen_notes() == 0 {
            return None;
        }
        if self.cfg.bar.shows(Island::Pill) {
            Some(Island::Pill)
        } else if self.cfg.bar.shows(Island::Status) {
            Some(Island::Status)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_second_screen_shows_what_is_on_it() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None });
        st.main = 1;
        for (hwnd, id, monitor) in [(10, "a", 1), (11, "a", 2), (12, "b", 1)] {
            st.wins.push(os::wins::Win { hwnd, title: "x".into(), aumid: id.into(), exe: String::new(), pid: 1, class: String::new(), minimized: false, monitor });
            st.owner.insert(hwnd, id.into());
        }
        let task = |id: &str, windows: &[isize], pinned| Task { id: id.into(), windows: windows.to_vec(), pinned };
        st.tasks = vec![task("pin", &[], true), task("a", &[10, 11], false), task("b", &[12], false)];
        let shown = |st: &State, m| st.tasks_on(m).iter().map(|t| format!("{}{}", t.id, t.windows.len())).collect::<Vec<_>>().join(" ");
        let windows = |st: &State, id, m| st.windows_on(id, m).iter().map(|w| w.hwnd).collect::<Vec<_>>();
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a2 b1".into(), "pin0 a2 b1".into()));
        st.cfg.bar.apps_on = AppsOn::MainAndOwn;
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a2 b1".into(), "a1".into()));
        assert_eq!((windows(&st, "a", 1), windows(&st, "a", 2)), (vec![10, 11], vec![11]));
        assert_eq!(windows(&st, "b", 2), [12], "better the one elsewhere than a second one");
        st.cfg.bar.apps_on = AppsOn::Own;
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a1 b1".into(), "a1".into()));
        // With a single bar nothing may go missing.
        st.cfg.bar.all_screens = false;
        assert_eq!(shown(&st, 1), "pin0 a2 b1");
    }
    #[test]
    fn a_holiday_lasts_all_day() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None });
        let d = Date::new(2026, 12, 24);
        st.events = vec![Event { reminder: Default::default(), title: "Holiday".into(), place: String::new(), start: d.at(0), end: d.add(2).at(0), all_day: true }];
        for day in [d, d.add(1)] {
            let v = st.agenda(day);
            assert_eq!((v.len(), v[0].0, v[0].1), (1, day.at(0), day.add(1).at(0)));
        }
        assert!(st.agenda(d.add(2)).is_empty());
    }
    #[test]
    fn audio_app_collects_open_exes_and_ignores_uwp_frame_host() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None });
        st.apps.push(os::apps::App {
            id: "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".into(),
            name: "Spotify".into(),
            target: String::new(),
            place: r"C:\Program Files\WindowsApps\SpotifyAB.SpotifyMusic_1.0".into(),
            ..Default::default()
        });
        st.shortcuts.push(smooth_core::tasks::Shortcut { id: "CustomPin".into(), program: r"D:\Audio\Player.exe".into(), file: r"C:\Pins\Player.lnk".into() });
        for (hwnd, exe) in [
            (1, r"C:\Windows\System32\ApplicationFrameHost.exe"),
            (2, r"C:\Program Files\WindowsApps\SpotifyAB.SpotifyMusic_1.0\Spotify.exe"),
            (3, r"C:\Program Files\WindowsApps\SpotifyAB.SpotifyMusic_1.0\Spotify.exe"),
        ] {
            st.owner.insert(hwnd, "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".into());
            st.wins.push(os::wins::Win { hwnd, title: "Spotify".into(), aumid: String::new(), exe: exe.into(), pid: hwnd as u32, class: String::new(), minimized: false, monitor: 1 });
        }
        let target = st.audio_app("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify");
        assert_eq!(target.open_exes, vec![r"C:\Program Files\WindowsApps\SpotifyAB.SpotifyMusic_1.0\Spotify.exe"]);
        assert_eq!(target.place, r"C:\Program Files\WindowsApps\SpotifyAB.SpotifyMusic_1.0");
        assert!(target.matches(r"C:\Program Files\WindowsApps\SpotifyAB.SpotifyMusic_1.0\Spotify.exe"));
        assert!(!target.matches(r"C:\Windows\System32\ApplicationFrameHost.exe"));

        let pinned = st.audio_app(r"C:\Pins\Player.lnk");
        assert_eq!(pinned.target, r"D:\Audio\Player.exe");
        assert!(pinned.matches(r"d:\audio\player.exe"));
    }

    #[test]
    fn per_monitor_look_edge_scale_persist_after_reconnect_with_new_handle() {
        use smooth_core::config::{Design, Edge, Theme};
        let mut cfg = Config::default();
        cfg.bar.edge = Edge::Top;
        cfg.bar.scale = 1.0;
        cfg.bar.per_screen = true;
        cfg.look.design = Design::Standard;
        cfg.look.theme = Theme::Dark;
        cfg.edit_screen("DISPLAY#GSM5B7F#4&2", "LG 27", |s| {
            s.edge = Some(Edge::Left);
            s.scale = Some(1.25);
            s.design = Some(Design::Liquid);
            s.theme = Some(Theme::Light);
        });
        let mut st = State::new(cfg, os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None });
        let mon = |id, name: &str, key: &str, primary| os::util::Monitor { id, name: name.into(), key: key.into(), label: String::new(), x: 0, y: 0, w: 1920, h: 1080, scale: 1.0, primary };
        st.monitors = vec![mon(10, r"\\.\DISPLAY1", "DISPLAY#DELA1D1#5&1", true), mon(20, r"\\.\DISPLAY2", "DISPLAY#GSM5B7F#4&2", false)];
        st.monitor = 10;
        assert_eq!((st.edge_on(10), st.scale_on(10), st.look_on(10).design), (Edge::Top, 1.0, Design::Standard));
        assert_eq!((st.edge_on(20), st.scale_on(20), st.look_on(20).design, st.look_on(20).theme), (Edge::Left, 1.25, Design::Liquid, Theme::Light));
        // Turning per_screen off reverts all monitors to global settings at once without erasing saved overrides.
        st.cfg.bar.per_screen = false;
        assert_eq!((st.edge_on(20), st.scale_on(20), st.look_on(20).design, st.look_on(20).theme), (Edge::Top, 1.0, Design::Standard, Theme::Dark));
        st.cfg.bar.per_screen = true;
        {
            let _g1 = st.on_screen(20);
            assert_eq!(st.edge(), Edge::Left);
            {
                let _g2 = st.on_screen(10);
                assert_eq!(st.edge(), Edge::Top);
            }
            assert_eq!(st.edge(), Edge::Left);
        }
        assert_eq!(st.edge(), Edge::Top);

        // Simulate disconnect and reconnect with a different HMONITOR id and GDI display number.
        st.monitors.retain(|m| m.id == 10);
        st.monitors.push(mon(99, r"\\.\DISPLAY3", "DISPLAY#GSM5B7F#4&2", false));
        assert_eq!((st.edge_on(99), st.scale_on(99), st.look_on(99).design, st.look_on(99).theme), (Edge::Left, 1.25, Design::Liquid, Theme::Light));
    }

    #[test]
    fn unseen_dot_picks_exactly_one_island_and_respects_setting() {
        let look = os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = State::new(Config::default(), look);
        assert_eq!(st.unseen_island(), None);
        assert_eq!(st.unseen_notes(), 0);

        st.unseen.arrive(7);
        assert_eq!(st.unseen_notes(), 1);
        assert_eq!(st.unseen_island(), Some(Island::Pill));

        // Taking the music island off the bar moves the dot to the status island beside the clock.
        st.cfg.bar.show(Island::Pill, false);
        assert_eq!(st.unseen_island(), Some(Island::Status));

        // Taking both off leaves no dot anywhere.
        st.cfg.bar.show(Island::Status, false);
        assert_eq!(st.unseen_island(), None);

        // Bringing Pill back puts it on Pill alone.
        st.cfg.bar.show(Island::Status, true);
        st.cfg.bar.show(Island::Pill, true);
        assert_eq!(st.unseen_island(), Some(Island::Pill));

        // Turning off the setting hides the dot without losing the tracked count.
        st.cfg.alerts.dot = false;
        assert_eq!(st.unseen_notes(), 0);
        assert_eq!(st.unseen_island(), None);
        st.cfg.alerts.dot = true;
        assert_eq!(st.unseen_notes(), 1);
        assert_eq!(st.unseen_island(), Some(Island::Pill));
    }

    #[test]
    fn glass_colour_is_opt_in_for_every_design_and_accent_source() {
        use smooth_core::color::{readable, rgb};
        use smooth_core::config::{Design, Theme};
        let sys = os::util::SystemLook { dark: false, transparency: true, animations: true, h24: true, russian: false, accent: Some(0x305080) };
        let st = State::new(Config::default(), sys);
        let mut look = st.cfg.look.clone();
        for design in Design::ALL {
            look.design = design;
            for dark in [false, true] {
                look.theme = if dark { Theme::Dark } else { Theme::Light };
                for (source, colour) in [("", st.accent), ("windows", readable(rgb(0x305080))), ("#bf5070", rgb(0xbf5070))] {
                    look.accent = source.into();
                    look.colour_glass = false;
                    assert_eq!(look.accent_locked(), design == Design::Chameleon);
                    let old = if design == Design::Chameleon { st.accent } else { colour };
                    assert_eq!(st.palette_of(&look), Palette::of(design, dark, old, st.wall, look.tint));
                    look.colour_glass = true;
                    assert!(!look.accent_locked());
                    assert_eq!(st.palette_of(&look), Palette::coloured(design, dark, colour, look.tint));
                }
            }
        }
    }

    #[test]
    fn custom_accent_contrast_and_unchanged_preset_palettes() {
        use smooth_core::config::{Design, Look, SettingsSkin, Theme};
        let sys = os::util::SystemLook { dark: false, transparency: true, animations: true, h24: true, russian: false, accent: Some(0x171717) };
        let st = State::new(Config::default(), sys);
        let mut look = st.cfg.look.clone();
        look.own_accent = "#000000".into();
        for design in Design::ALL {
            look.design = design;
            for theme in [Theme::Light, Theme::Dark] {
                look.theme = theme;
                let dark = st.dark_for(&look);
                for tint in [0.3, 0.62, 0.95] {
                    look.tint = tint;
                    for glass in [false, true] {
                        look.colour_glass = glass;
                        for source in Look::ACCENTS.into_iter().chain(["#000000", "#03051a", "#777777", "#808080", "#ffffff"]) {
                            look.accent = source.into();
                            let accent = st.accent_of(&look);
                            let old = if glass {
                                Palette::coloured(design, dark, accent, tint)
                            } else {
                                Palette::of(design, dark, accent, st.wall, tint)
                            };
                            let pal = st.palette_of(&look);
                            let custom = !look.accent_locked() && !Look::ACCENTS.contains(&source);
                            if custom {
                                assert_eq!((pal.tint, pal.solid, pal.finish), (old.tint, old.solid, old.finish));
                                assert!(pal.accent.contrast(pal.on_accent) >= 4.5, "{source} {design:?}");
                                assert!(pal.accent.contrast(pal.solid) >= 3.0, "{source} {design:?}");
                            } else {
                                assert_eq!(pal, old);
                            }
                            for kind in SettingsSkin::ALL {
                                let skin = st.settings_skin(&look, kind, true);
                                if custom && matches!(kind, SettingsSkin::Frosted | SettingsSkin::Round) {
                                    let p = skin.window;
                                    assert!(p.accent.contrast(p.solid) >= 3.0);
                                    assert!(p.accent.contrast(p.on_accent) >= 4.5);
                                    assert!(skin.switch_thumb_on.unwrap_or(skin.switch_thumb).contrast(skin.switch_on) >= 3.0);
                                } else {
                                    assert_eq!(skin, crate::skin::of(kind, dark, accent, st.wall, tint, true, look.round, true));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn album_glass_applies_only_to_resting_music_island_with_cover() {
        use smooth_core::color::rgb;
        use smooth_core::config::Theme;
        let look = os::util::SystemLook { dark: false, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut cfg = Config::default();
        cfg.look.theme = Theme::Light;
        let mut st = State::new(cfg, look);
        st.pal = st.palette_of(&st.cfg.look);
        let base = st.pal;
        assert!(!base.dark);

        let px = Arc::new(Pixels { w: 2, h: 2, bgra: [40, 80, 220, 255].repeat(4) });
        let bmp = Bitmap::new(2, 2, px.bgra.clone());
        st.cover = Some((px.clone(), bmp.clone(), Some(rgb(0xdc5028))));
        st.track = Some(os::media::Track {
            app: "MSEdge".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            cover: Some(px.clone()),
            playing: true,
            position: 0.0,
            duration: 180.0,
            at: Instant::now(),
            can_next: true,
            can_prev: true,
            can_seek: true,
            shuffle: None,
            repeat: None,
            can_shuffle: false,
            can_repeat: false,
            sources: 1,
        });

        // Off by default: present look does not change.
        assert_eq!(st.pal_for(0, &What::Island(Island::Pill)), base);

        // Enabled: only Island::Pill switches to dark album glass with light text.
        st.cfg.bar.music_glass = true;
        let album = st.pal_for(0, &What::Island(Island::Pill));
        let original = st.cfg.look.clone();
        st.cfg.look.accent = "#4ade80".into();
        for design in smooth_core::config::Design::ALL {
            st.cfg.look.design = design;
            st.cfg.look.colour_glass = false;
            let before = st.pal_for(0, &What::Island(Island::Pill));
            st.cfg.look.colour_glass = true;
            assert_eq!(st.pal_for(0, &What::Island(Island::Pill)), before);
        }
        st.cfg.look = original;
        assert!(album.dark && album.text.luminance() > 0.7 && album.worst_text_contrast() >= 4.5);
        assert_eq!(st.pal_for(0, &What::Home), base);
        assert_eq!(st.pal_for(0, &What::Island(Island::Status)), base);
        assert_eq!(st.pal_for(0, &What::Island(Island::Apps)), base);

        // While a panel is unfolded around the music island, the island falls back to the panel's glass.
        {
            let _laid = st.on_panel(true);
            assert_eq!(st.pal_for(0, &What::Island(Island::Pill)), base);
        }
        assert_eq!(st.pal_for(0, &What::Island(Island::Pill)), album);

        // Grey cover (accent == None) still gets a dark neutral shade.
        st.cover = Some((px, bmp, None));
        let grey = st.pal_for(0, &What::Island(Island::Pill));
        assert!(grey.dark && grey.worst_text_contrast() >= 4.5 && grey.tint.0.hsl().1 < 0.02);

        // No cover or nothing played: back to normal glass.
        st.cover = None;
        assert_eq!(st.pal_for(0, &What::Island(Island::Pill)), base);
        st.track = None;
        assert_eq!(st.pal_for(0, &What::Island(Island::Pill)), base);
    }

    #[test]
    fn pal_for_settings_differs_from_bar_while_other_views_stay_unchanged() {
        let cfg = Config::default();
        let look = os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let st = State::new(cfg, look);
        let bar = st.pal_on(0);
        assert_eq!(st.pal_for(0, &What::Home), bar);
        assert_eq!(st.pal_for(0, &What::Island(Island::Status)), bar);
        assert_ne!(st.pal_for(0, &What::Settings(Page::General)), bar);
        assert_ne!(st.skin_for(0).sidebar, bar);
    }

    #[test]
    fn settings_tips_follow_the_window_theme_with_neutral_high_contrast_colors() {
        use smooth_core::color::rgb;
        use smooth_core::config::{Design, Glass, SettingsSkin, Theme};

        let look = os::util::SystemLook { dark: false, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = State::new(Config::default(), look);
        let tip = What::SettingsTip("Default".into(), 0);
        let bar_tip = What::Tip("Default".into());
        for theme in [Theme::Light, Theme::Dark] {
            st.cfg.look.theme = theme;
            for design in Design::ALL {
                st.cfg.look.design = design;
                let dark = theme == Theme::Dark || design == Design::Obsidian;
                let (surface, text, rim) = if dark {
                    (rgb(0x26282c), rgb(0xe9eaec), Color::WHITE.alpha(0.10))
                } else {
                    (rgb(0xfafafb), rgb(0x2a2c30), Color::BLACK.alpha(0.10))
                };
                for skin in SettingsSkin::ALL {
                    st.cfg.look.settings_skin = skin;
                    for (glass, wall) in [(Glass::Live, rgb(0x943552)), (Glass::Solid, rgb(0x153b80))] {
                        st.cfg.look.glass = glass;
                        st.wall = [wall; 2];
                        st.pal = st.palette_of(&st.cfg.look);
                        let pal = st.pal_for(0, &tip);
                        assert_eq!(pal.dark, st.skin_for(0).window.dark);
                        assert_eq!((pal.solid, pal.tint, pal.text), (surface, (surface, surface), text));
                        assert!(pal.text.contrast(pal.solid) >= 7.0);
                        assert!(pal.finish.rim.stops.iter().all(|(_, color)| *color == rim));
                        assert_eq!(st.pal_for(0, &bar_tip), st.pal_on(0));
                    }
                }
            }
        }
    }

    #[test]
    fn countdown_tracks_total_left_and_preserves_remaining_fraction_when_held() {
        let t0 = Instant::now();
        let mut c = Countdown::new(t0, Duration::from_secs(10));
        assert!((c.fraction(t0) - 1.0).abs() < 1e-4);
        assert!(c.active(t0) && !c.expired(t0));

        // Four seconds pass: 60% remains.
        let t4 = t0 + Duration::from_secs(4);
        assert_eq!(c.left(t4), Duration::from_secs(6));
        assert!((c.fraction(t4) - 0.6).abs() < 1e-4);

        // Hold captures 6 s left; even 30 s later it stays at 60% and never expires.
        assert!(c.hold(true, t4));
        assert!(!c.hold(true, t4 + Duration::from_secs(1)));
        let t34 = t4 + Duration::from_secs(30);
        assert!(c.active(t34) && !c.expired(t34));
        assert_eq!(c.left(t34), Duration::from_secs(6));
        assert!((c.fraction(t34) - 0.6).abs() < 1e-4);

        // Resuming continues from 60%, never jumping back to 100%, and expires 6 s later.
        assert!(c.hold(false, t34));
        assert!(!c.hold(false, t34));
        assert!((c.fraction(t34) - 0.6).abs() < 1e-4);
        let t37 = t34 + Duration::from_secs(3);
        assert!((c.fraction(t37) - 0.3).abs() < 1e-4);
        assert!(!c.expired(t37));
        let t40 = t34 + Duration::from_secs(6);
        assert!(c.expired(t40) && !c.active(t40));
        assert_eq!(c.fraction(t40), 0.0);

        // Fixed fractions clamp to 0..=1.
        assert!((Countdown::fixed(0.6).fraction(t40) - 0.6).abs() < 1e-4);
        assert_eq!(Countdown::fixed(2.0).fraction(t40), 1.0);
        assert_eq!(Countdown::fixed(-0.5).fraction(t40), 0.0);
    }

    #[test]
    fn island_reply_holds_pill_over_other_alerts_except_alarm_and_widens_small_modes() {
        let look = os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = State::new(Config::default(), look);
        st.monitor = 1;
        let note = os::notify::Note {
            id: 7,
            app: "Telegram".into(),
            aumid: "Telegram".into(),
            program: String::new(),
            title: "Alex".into(),
            body: "See you?".into(),
            at: 0,
            face: None,
            link: None,
            reply: Some(smooth_core::toast::Reply { input: "text".into(), placeholder: "Reply".into(), arguments: "send".into() }),
        };
        let now = Instant::now();
        st.volume_until = Some(now + Duration::from_secs(5));
        st.code = Some(Code { digits: "123456".into(), from: "Bank".into(), copied: false, until: now + Duration::from_secs(10) });
        st.toast = Some(Toast::new(note.clone(), now, Duration::from_secs(10), To::Sender));
        st.replying = Some(Replying { note: note.clone(), stage: ReplyStage::Editing, where_: ReplyWhere::Island(1) });
        st.field = Some(Field::Reply);

        // On monitor 1, Reply wins over Volume, Toast, Code, and widens Cover/Small/Dots.
        assert_eq!(st.pill(), Pill::Reply);
        assert!(st.island_replying() && !st.home_replying());
        assert!(st.speaks());
        for mode in [smooth_core::config::Music::Cover, smooth_core::config::Music::Small, smooth_core::config::Music::Dots] {
            st.cfg.bar.music = mode;
            assert!(!st.small(), "island reply must widen in {mode:?}");
        }

        // On another monitor, Reply does not take over that monitor's pill.
        {
            let _other = st.on_screen(2);
            assert_ne!(st.pill(), Pill::Reply);
        }

        // Left half written, it lets a message through and comes back after it.
        st.field = None;
        st.volume_until = None;
        assert_eq!(st.pill(), Pill::Toast);
        st.toast = None;
        assert_eq!(st.pill(), Pill::Reply);
        st.field = Some(Field::Reply);

        // Only a ringing alarm preempts an island reply.
        st.ringing = Some(Ringing { id: 1, hour: 7, minute: 30, label: "Wake".into(), since: now });
        assert_eq!(st.pill(), Pill::Alarm);
        st.ringing = None;
        assert_eq!(st.pill(), Pill::Reply);
    }

    #[test]
    fn finger_lets_a_click_glide_and_stops_the_spring_once_dragged() {
        let t0 = Instant::now();
        let mut f = Finger::down(100.0, t0);
        assert!(f.runs(t0));
        assert!(f.runs(t0 + Duration::from_millis(259)));
        assert!(!f.runs(t0 + Duration::from_millis(260)));

        // Small hand tremor up to 3 units does not cancel the click glide.
        let t1 = t0 + Duration::from_millis(20);
        f.moved(102.5, t1);
        assert!(f.runs(t1));
        f.moved(97.0, t1);
        assert!(f.runs(t1));
        f.moved(103.0, t1);
        assert!(f.runs(t1));

        // Moving past 3 units switches to direct tracking immediately and stays off.
        let t2 = t0 + Duration::from_millis(40);
        f.moved(103.1, t2);
        assert!(!f.runs(t2));
        f.moved(100.0, t2 + Duration::from_millis(10));
        assert!(!f.runs(t2 + Duration::from_millis(10)));

        // The same in the negative direction.
        let mut g = Finger::down(50.0, t0);
        g.moved(46.9, t1);
        assert!(!g.runs(t1));
    }

    #[test]
    fn app_mark_combines_multiple_windows_by_priority_and_respects_setting() {
        use os::tray::{Mark, Progress::*};
        let look = os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = State::new(Config::default(), look);
        let badge_a = Arc::new(Pixels { w: 1, h: 1, bgra: vec![10, 20, 30, 255] });
        let badge_b = Arc::new(Pixels { w: 1, h: 1, bgra: vec![40, 50, 60, 255] });
        let task = Task { id: "Explorer".into(), windows: vec![101, 102, 103, 104], pinned: true };
        for &h in &task.windows {
            st.owner.insert(h, task.id.clone());
        }
        // Unrelated window must not affect Explorer.
        st.owner.insert(999, "Other".into());
        st.marks = vec![
            Mark { hwnd: 999, progress: Some(Failed(0.05)), badge: Some(badge_b.clone()) },
            Mark { hwnd: 101, progress: Some(Busy), badge: None },
            Mark { hwnd: 102, progress: Some(Going(0.8)), badge: Some(badge_a.clone()) },
            Mark { hwnd: 103, progress: Some(Going(0.25)), badge: Some(badge_b.clone()) },
        ];
        // First badge in Task.windows order wins; Going beats Busy; least complete Going wins.
        let m = st.app_mark(&task).expect("merged mark");
        assert_eq!(m.progress, Some(Going(0.25)));
        assert!(Arc::ptr_eq(m.badge.as_ref().unwrap(), &badge_a));

        // Paused beats Going; least complete Paused wins.
        st.marks.push(Mark { hwnd: 104, progress: Some(Paused(0.7)), badge: None });
        assert_eq!(st.app_mark(&task).unwrap().progress, Some(Paused(0.7)));
        st.marks[1].progress = Some(Paused(0.4));
        assert_eq!(st.app_mark(&task).unwrap().progress, Some(Paused(0.4)));

        // Failed beats Paused; least complete Failed wins.
        st.marks[2].progress = Some(Failed(0.6));
        assert_eq!(st.app_mark(&task).unwrap().progress, Some(Failed(0.6)));
        st.marks[3].progress = Some(Failed(0.2));
        assert_eq!(st.app_mark(&task).unwrap().progress, Some(Failed(0.2)));

        // Each has its own switch, and nothing stored is lost.
        st.cfg.bar.counts = false;
        let m = st.app_mark(&task).unwrap();
        assert!(m.badge.is_none() && m.progress.is_some());
        (st.cfg.bar.counts, st.cfg.bar.marks) = (true, false);
        let m = st.app_mark(&task).unwrap();
        assert!(m.badge.is_some() && m.progress.is_none());
        st.cfg.bar.counts = false;
        assert_eq!(st.app_mark(&task), None);
        (st.cfg.bar.counts, st.cfg.bar.marks) = (true, true);
        assert_eq!(st.app_mark(&task).unwrap().progress, Some(Failed(0.2)));
    }
}

#[test]
fn nothing_is_drawn_before_the_first_half_percent() {
    use os::tray::{Mark, Progress::*};
    let mark = |p| Mark { hwnd: 1, progress: Some(p), badge: None };
    for p in [Going(0.0), Paused(0.0), Failed(0.0), Going(f32::NAN)] {
        assert_eq!(merge_marks([&mark(p)]), None);
    }
    for p in [Busy, Going(0.005), Paused(0.3)] {
        assert_eq!(merge_marks([&mark(p)]).unwrap().progress, Some(p));
    }
    assert_eq!(merge_marks([&mark(Going(0.0)), &mark(Going(0.6))]).unwrap().progress, Some(Going(0.6)));
}

/// Aggregated taskbar progress and badge for one app button on the bar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppMark {
    pub progress: Option<os::tray::Progress>,
    pub badge: Option<Arc<Pixels>>,
}

fn progress_rank(p: os::tray::Progress) -> u8 {
    use os::tray::Progress::*;
    match p {
        Busy => 0,
        Going(_) => 1,
        Paused(_) => 2,
        Failed(_) => 3,
    }
}

fn clean_progress(p: os::tray::Progress) -> os::tray::Progress {
    use os::tray::Progress::*;
    let clean = |v: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
    match p {
        Busy => Busy,
        Going(v) => Going(clean(v)),
        Paused(v) => Paused(clean(v)),
        Failed(v) => Failed(clean(v)),
    }
}

fn pick_progress(a: os::tray::Progress, b: os::tray::Progress) -> os::tray::Progress {
    use os::tray::Progress::*;
    let (ra, rb) = (progress_rank(a), progress_rank(b));
    if rb > ra {
        return b;
    }
    if ra > rb {
        return a;
    }
    match (a, b) {
        (Busy, Busy) => Busy,
        (Going(x), Going(y)) => Going(x.min(y)),
        (Paused(x), Paused(y)) => Paused(x.min(y)),
        (Failed(x), Failed(y)) => Failed(x.min(y)),
        _ => a,
    }
}

/// Combine taskbar marks from multiple windows of one app:
/// badge from the first window that has one; progress by severity (`Failed` > `Paused` > `Going` > `Busy`),
/// and among equal severities the least complete one.
pub fn merge_marks<'a>(marks: impl IntoIterator<Item = &'a os::tray::Mark>) -> Option<AppMark> {
    let mut progress: Option<os::tray::Progress> = None;
    let mut badge: Option<Arc<Pixels>> = None;
    for m in marks {
        if badge.is_none() {
            if let Some(b) = &m.badge {
                badge = Some(b.clone());
            }
        }
        // Some programs (Spotify) leave "0 %" on their button for good. Windows shows nothing for it.
        if let Some(p) = m.progress.map(clean_progress).filter(|p| p.started()) {
            progress = Some(match progress {
                Some(cur) => pick_progress(cur, p),
                None => p,
            });
        }
    }
    (progress.is_some() || badge.is_some()).then_some(AppMark { progress, badge })
}
