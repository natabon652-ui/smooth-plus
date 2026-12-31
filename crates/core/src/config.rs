//! Settings. One TOML file; anything missing or wrong falls back to its default.
use crate::color::Color;
pub use crate::design::Design;
use crate::feeds::Town;
pub use crate::sets::{AppSet, Hotkey, HotkeyError, Place as SetPlace, SetApp, Snap};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

macro_rules! choice {
    ($(#[$m:meta])* $n:ident { $($v:ident),+ }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $n { #[default] $($v),+ }
        impl $n { pub const ALL: &'static [$n] = &[$($n::$v),+]; }
    };
}

choice!(Edge { Bottom, Top, Left, Right });
impl Edge {
    pub fn vertical(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
    /// The edge at the far end of its screen axis.
    pub fn far(self) -> bool {
        matches!(self, Self::Right | Self::Bottom)
    }
    pub fn along<T>(self, x: T, y: T) -> T {
        if self.vertical() { y } else { x }
    }
    /// Map distances along and across the bar to the screen axes.
    pub fn xy<T>(self, along: T, across: T) -> (T, T) {
        if self.vertical() { (across, along) } else { (along, across) }
    }
}
choice!(
    /// Which open apps the bar of a screen shows, when there is one on every screen. `MainAndOwn`: all of them on the
    /// main one, elsewhere those with a window there. `Own`: on each those with a window there; pins stay on the main one.
    AppsOn { Everywhere, MainAndOwn, Own }
);
choice!(
    /// An island of its own, or under the pictures of its windows when the icon of Discord is pointed at.
    DiscordPlace { Island, Preview }
);
choice!(
    /// What an icon does when it is clicked, and while its program is starting: hop, swell once and go back, or nothing.
    Press { Hop, Grow, Still }
);
choice!(
    /// Only the own clock, or one of another place too.
    Clocks { One, Two }
);
choice!(
    /// When the bar leaves by itself.
    Hide { Never, Covered, Always }
);
choice!(
    /// How the bar behaves on a screen covered by a full-screen window or game.
    FullscreenBar { AsNow, HoldEdge }
);
choice!(
    /// Which limit of an account stands for all of them.
    Number { Fullest, Session, Week }
);
choice!(
    /// What the numbers and rings of the AI limits stand for.
    Count { Left, Used }
);
choice!(
    /// How much of the AI limits the bar shows: only rings, one inside the other, or also words.
    Detail { Rings, Numbers, Names }
);
choice!(
    /// Which news of the agents in T3 Code the pill tells: none, only when one cannot go on alone, or also when one is done.
    Agents { Off, Needed, All }
);
choice!(
    /// Where an AI account is shown.
    Seat { Bar, Panel, Hidden }
);
choice!(
    /// What the disk island tells: the space that is left, or how busy the drive is.
    DiskShows { Free, Activity }
);
choice!(
    /// How the memory of programs is counted: what is in the main memory now, or all they were given.
    MemoryShows { Ram, All }
);
choice!(
    /// What the graphics card island tells: load, temperature, or both.
    GpuShows { Both, Load, Heat }
);
choice!(
    /// How much of the bar the music takes: its cover with the title, a coloured icon alone, or the cover alone.
    Music { Full, Small, Cover, Dots }
);
choice!(
    /// How files inside the bar folder popup are ordered.
    FolderSort { Newest, Name }
);
choice!(
    /// What is in the middle of the screen: the whole row of islands, or one of them with the others on its sides.
    Centre { Row, Apps, Pill, Status }
);
choice!(Glass { Live, Wallpaper, Solid });
choice!(Theme { Dark, Light, Auto });
choice!(MotionStyle { Springy, Calm });
choice!(MotionSpeed { Normal, Relaxed, Snappy });
choice!(Clock { Auto, H24, H12 });
choice!(Units { Celsius, Fahrenheit });
choice!(Lang { Auto, En, Ru });
choice!(Size { Normal, Small, Large, Larger });
choice!(
    /// Shortcut tiles shown in the Quick settings panel.
    QuickTile {
        Quiet,
        Focus,
        Theme,
        Screenshot,
        ColorPicker,
        NightLight,
        Cast,
        Accessibility,
        Clipboard,
        Notes,
        Desktop,
        Lock,
        Sleep,
        TaskManager,
        Display,
        Airplane,
        BarLock,
        Calculator,
        Settings,
        BarSettings
    }
);

impl QuickTile {
    pub const DEFAULT: &'static [QuickTile] = &[
        QuickTile::Quiet,
        QuickTile::Focus,
        QuickTile::Theme,
        QuickTile::Screenshot,
        QuickTile::ColorPicker,
        QuickTile::NightLight,
        QuickTile::Cast,
        QuickTile::Accessibility,
        QuickTile::Notes,
    ];
    pub const EXTRA: &'static [QuickTile] = &[
        QuickTile::Clipboard,
        QuickTile::Desktop,
        QuickTile::Lock,
        QuickTile::Sleep,
        QuickTile::TaskManager,
        QuickTile::Display,
        QuickTile::Airplane,
        QuickTile::BarLock,
        QuickTile::Calculator,
        QuickTile::Settings,
        QuickTile::BarSettings,
    ];
}

choice!(Engine { Google, DuckDuckGo, Bing, Brave });

/// Windows items shown in the Start button right-click menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StartMenuItem {
    Desktop,
    Power,
    Run,
    Search,
    Explorer,
    Settings,
    TaskManager,
    TerminalAdmin,
    Terminal,
    ComputerManagement,
    DiskManagement,
    NetworkConnections,
    DeviceManager,
    System,
    EventViewer,
    PowerOptions,
    InstalledApps,
}

impl StartMenuItem {
    /// All 17 Windows items in canonical top/left/right order.
    pub const ALL: [StartMenuItem; 17] = [
        StartMenuItem::Desktop,
        StartMenuItem::Power,
        StartMenuItem::Run,
        StartMenuItem::Search,
        StartMenuItem::Explorer,
        StartMenuItem::Settings,
        StartMenuItem::TaskManager,
        StartMenuItem::TerminalAdmin,
        StartMenuItem::Terminal,
        StartMenuItem::ComputerManagement,
        StartMenuItem::DiskManagement,
        StartMenuItem::NetworkConnections,
        StartMenuItem::DeviceManager,
        StartMenuItem::System,
        StartMenuItem::EventViewer,
        StartMenuItem::PowerOptions,
        StartMenuItem::InstalledApps,
    ];
    pub const GROUPS: [&'static [StartMenuItem]; 3] = [
        &[StartMenuItem::Desktop, StartMenuItem::Power],
        &[
            StartMenuItem::Run,
            StartMenuItem::Search,
            StartMenuItem::Explorer,
            StartMenuItem::Settings,
            StartMenuItem::TaskManager,
        ],
        &[
            StartMenuItem::TerminalAdmin,
            StartMenuItem::Terminal,
            StartMenuItem::ComputerManagement,
            StartMenuItem::DiskManagement,
            StartMenuItem::NetworkConnections,
            StartMenuItem::DeviceManager,
            StartMenuItem::System,
            StartMenuItem::EventViewer,
            StartMenuItem::PowerOptions,
            StartMenuItem::InstalledApps,
        ],
    ];
    pub const fn key(self) -> &'static str {
        match self {
            Self::Desktop => "desktop",
            Self::Power => "power",
            Self::Run => "run",
            Self::Search => "search",
            Self::Explorer => "explorer",
            Self::Settings => "settings",
            Self::TaskManager => "task-manager",
            Self::TerminalAdmin => "terminal-admin",
            Self::Terminal => "terminal",
            Self::ComputerManagement => "computer-management",
            Self::DiskManagement => "disk-management",
            Self::NetworkConnections => "network-connections",
            Self::DeviceManager => "device-manager",
            Self::System => "system",
            Self::EventViewer => "event-viewer",
            Self::PowerOptions => "power-options",
            Self::InstalledApps => "installed-apps",
        }
    }
}

impl Size {
    pub fn factor(self) -> f32 {
        match self {
            Size::Small => 0.88,
            Size::Normal => 1.0,
            Size::Large => 1.14,
            Size::Larger => 1.3,
        }
    }
}

impl Engine {
    pub fn url(self, q: &str) -> String {
        let base = match self {
            Engine::Google => "https://www.google.com/search?q=",
            Engine::DuckDuckGo => "https://duckduckgo.com/?q=",
            Engine::Bing => "https://www.bing.com/search?q=",
            Engine::Brave => "https://search.brave.com/search?q=",
        };
        format!("{base}{}", crate::search::encode(q))
    }
    pub fn name(self) -> &'static str {
        match self {
            Engine::Google => "Google",
            Engine::DuckDuckGo => "DuckDuckGo",
            Engine::Bing => "Bing",
            Engine::Brave => "Brave",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Island {
    Status,
    Pill,
    Apps,
    Memory,
    Cpu,
    Gpu,
    Disk,
    Network,
    Ai,
    Github,
    ScreenTime,
    Wallpaper,
    Tray,
    /// The language of the keyboard.
    Language,
    /// The volume of the computer and of each app.
    Sound,
    Discord,
    /// Minimise open windows, or bring them back.
    Desktop,
    /// A pinned folder (Downloads by default): click shows its contents.
    Folder,
    Notes,
}

impl Island {
    pub const ALL: &'static [Island] = &[
        Island::Status,
        Island::Language,
        Island::Sound,
        Island::Discord,
        Island::Pill,
        Island::Apps,
        Island::Memory,
        Island::Cpu,
        Island::Gpu,
        Island::Disk,
        Island::Network,
        Island::Ai,
        Island::Github,
        Island::ScreenTime,
        Island::Wallpaper,
        Island::Folder,
        Island::Notes,
        Island::Desktop,
        Island::Tray,
    ];
    /// Always in `order`, and the last to give way when the bar gets too tight.
    pub fn fixed(self) -> bool {
        matches!(self, Island::Pill | Island::Apps | Island::Status)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub look: Look,
    pub themes: BTreeMap<String, SavedTheme>,
    pub bar: Bar,
    /// Per-monitor overrides (place, theme, bar scale), keyed by stable display identity.
    pub screens: BTreeMap<String, ScreenCfg>,
    /// Named sets of programs with optional hotkeys and saved window placements.
    pub sets: BTreeMap<String, AppSet>,
    /// Which actions ask for confirmation before running (all on by default).
    pub confirm: Confirm,
    pub home: Home,
    pub weather: WeatherCfg,
    pub search: SearchCfg,
    pub alerts: Alerts,
    pub games: Games,
    pub feeds: Feeds,
    pub ai: Ai,
}

/// Settings that differ on a single monitor; anything `None` follows the global setting.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreenCfg {
    /// Last friendly name seen for this monitor, so it stays recognisable while disconnected.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge: Option<Edge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design: Option<Design>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<Theme>,
    /// Name of a saved theme in `Config::themes` applied to this screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
}

impl ScreenCfg {
    pub fn is_default(&self) -> bool {
        self.edge.is_none() && self.scale.is_none() && self.design.is_none() && self.theme.is_none() && self.preset.is_none()
    }
}

/// Which buttons ask for confirmation before acting. Every option is on by default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Confirm {
    pub lock: bool,
    pub sleep: bool,
    pub sign_out: bool,
    pub restart: bool,
    pub shut_down: bool,
    pub explorer: bool,
    pub quit: bool,
    pub uninstall: bool,
    pub theme: bool,
    pub set: bool,
    pub restore: bool,
    pub stash_clear: bool,
    pub notes_clear: bool,
    pub delete_book: bool,
    pub erase_note: bool,
    pub empty_bin: bool,
}
impl Default for Confirm {
    fn default() -> Self {
        Self {
            lock: true,
            sleep: true,
            sign_out: true,
            restart: true,
            shut_down: true,
            explorer: true,
            quit: true,
            uninstall: true,
            theme: true,
            set: true,
            restore: true,
            stash_clear: true,
            notes_clear: true,
            delete_book: true,
            erase_note: true,
            empty_bin: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    pub language: Lang,
    pub name: String,
    pub size: Size,
    pub helper: bool,
    pub replace_taskbar: bool,
    pub win_key: bool,
    pub alt_tab: bool,
    pub media_keys: bool,
    /// Win+V opens our list of copied things.
    pub clips_key: bool,
    pub clock: Clock,
    pub clocks: Clocks,
    /// Where the second clock is.
    pub elsewhere: Option<Town>,
    pub week_starts_monday: bool,
    /// Remember open windows so they can be restored on demand after a Windows restart.
    pub remember_windows: bool,
    pub welcomed: bool,
    /// Ask GitHub for new versions.
    pub updates: bool,
}

/// Visual look of the settings window (`[look] settings_skin`).
/// Unknown or malformed values default to `Frosted` so older builds stay readable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingsSkin {
    #[default]
    Frosted,
    Sky,
    Sea,
    Dots,
    Round,
    Windows,
    Green,
    Console,
    Plain,
}

impl SettingsSkin {
    pub const ALL: [Self; 9] = [
        Self::Frosted,
        Self::Sky,
        Self::Sea,
        Self::Dots,
        Self::Round,
        Self::Windows,
        Self::Green,
        Self::Console,
        Self::Plain,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Frosted => "frosted",
            Self::Sky => "sky",
            Self::Sea => "sea",
            Self::Dots => "dots",
            Self::Round => "round",
            Self::Windows => "windows",
            Self::Green => "green",
            Self::Console => "console",
            Self::Plain => "plain",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Frosted => "Frosted",
            Self::Sky => "Sky",
            Self::Sea => "Sea",
            Self::Dots => "Dots",
            Self::Round => "Round",
            Self::Windows => "Windows",
            Self::Green => "Green",
            Self::Console => "Console",
            Self::Plain => "Plain",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "frosted" => Some(Self::Frosted),
            "sky" => Some(Self::Sky),
            "sea" => Some(Self::Sea),
            "dots" => Some(Self::Dots),
            "round" => Some(Self::Round),
            "windows" => Some(Self::Windows),
            "green" => Some(Self::Green),
            "console" => Some(Self::Console),
            "plain" => Some(Self::Plain),
            _ => None,
        }
    }
}

impl<'de> serde::Deserialize<'de> for SettingsSkin {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct SkinVisitor;
        impl<'de> serde::de::Visitor<'de> for SkinVisitor {
            type Value = SettingsSkin;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a settings skin name")
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(SettingsSkin::parse(v).unwrap_or_default())
            }
            fn visit_string<E: serde::de::Error>(self, v: String) -> Result<Self::Value, E> {
                Ok(SettingsSkin::parse(&v).unwrap_or_default())
            }
            fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(SettingsSkin::Frosted)
            }
            fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(SettingsSkin::Frosted)
            }
            fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(SettingsSkin::Frosted)
            }
            fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(SettingsSkin::Frosted)
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                Ok(SettingsSkin::Frosted)
            }
            fn visit_none<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                Ok(SettingsSkin::Frosted)
            }
        }
        deserializer.deserialize_any(SkinVisitor)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub design: Design,
    pub settings_skin: SettingsSkin,
    pub theme: Theme,
    pub glass: Glass,
    /// 0.3 (clear) – 0.95 (nearly solid).
    pub tint: f32,
    /// `#rrggbb`; empty follows the wallpaper.
    pub accent: String,
    /// Last custom colour, kept when selecting a preset.
    pub own_accent: String,
    pub colour_glass: bool,
    pub font: String,
    pub style: MotionStyle,
    pub speed: MotionSpeed,
    pub marquee: bool,
    pub album_colour: bool,
    /// A shadow under the islands and panels.
    pub shadow: bool,
    /// From 0, hard and dark, to 1, wide and faint.
    pub shadow_soft: f32,
    /// How round the corners of islands and panels are: from 0, square, to 1.
    pub round: f32,
    /// How fast everything moves, 1 is normal; without it `speed` says so.
    pub pace: Option<f32>,
    /// How far everything swings, from 0, not at all; without it `style` says so.
    pub bounce: Option<f32>,
}

/// Only visual properties belong to a saved theme. Fonts, motion, and the
/// arrangement of the islands keep their independent settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedTheme {
    pub design: Design,
    theme: Theme,
    glass: Glass,
    tint: f32,
    accent: String,
    #[serde(default)]
    colour_glass: bool,
    round: f32,
    shadow: bool,
    shadow_soft: f32,
}

impl SavedTheme {
    pub fn from_look(l: &Look) -> Self {
        Self {
            design: l.design, theme: l.theme, glass: l.glass, tint: l.tint,
            colour_glass: l.colour_glass,
            accent: l.accent.clone(), round: l.round, shadow: l.shadow, shadow_soft: l.shadow_soft,
        }
    }

    pub fn apply(&self, l: &mut Look) {
        l.design = self.design;
        l.theme = self.theme;
        l.glass = self.glass;
        l.tint = self.tint;
        l.accent.clone_from(&self.accent);
        l.colour_glass = self.colour_glass;
        l.round = self.round;
        l.shadow = self.shadow;
        l.shadow_soft = self.shadow_soft;
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    pub edge: Edge,
    pub order: Vec<Island>,
    /// The islands cannot be dragged on the bar itself, only in the settings.
    pub locked: bool,
    pub centre: Centre,
    pub all_screens: bool,
    /// Use individual edge, theme and scale settings per monitor instead of the common ones everywhere.
    pub per_screen: bool,
    /// Only with a bar on every screen.
    pub apps_on: AppsOn,
    /// Open panels beside the bar without moving its islands.
    pub floating_panels: bool,
    pub hide: Hide,
    /// Only while the bar never hides.
    pub reserve_space: bool,
    /// App icon size in device-independent pixels.
    pub icon_size: f32,
    pub magnify: bool,
    /// Give all icons on the bar the same rounded shape.
    pub one_shape: bool,
    /// The same in the lists of programs that open from the islands.
    pub one_shape_lists: bool,
    /// The same for app icons in Start (pinned apps, folders, all apps and search).
    pub one_shape_start: bool,
    pub press: Press,
    pub middle_click_closes: bool,
    pub labels: bool,
    pub peek: bool,
    /// Show progress bars on app icons.
    pub marks: bool,
    /// Show unread counts and dots on app icons.
    pub counts: bool,
    pub show_downloads: bool,
    pub device_battery: bool,
    pub disk: DiskShows,
    pub memory: MemoryShows,
    pub gpu: GpuShows,
    pub music: Music,
    /// Where the buttons of a Discord call are.
    pub discord: DiscordPlace,
    /// Show the album cover on the music island as a spinning round record.
    pub music_record: bool,
    /// Tint the music island's glass with a dark shade of the album cover's colour.
    pub music_glass: bool,
    /// Folder shown by `Island::Folder`; empty means the user's Downloads folder.
    pub folder: String,
    pub folder_sort: FolderSort,
    /// App ids. `None` until the first change: then the taskbar's own pins are used.
    pub pins: Option<Vec<String>>,
    pub hidden_apps: Vec<String>,
    pub icons: BTreeMap<String, String>,
    pub start_pins: Option<Vec<String>>,
    /// Persistent notification icon identities, in the order they were pinned.
    pub tray_pins: Vec<String>,
    /// Shortcut tiles shown in Quick settings.
    pub quick_tiles: Vec<QuickTile>,
    /// Islands taken off the bar. They keep their place in `order` for when they come back.
    pub hidden: Vec<Island>,
    /// How large the bar is drawn; what opens from it goes by `general.size` alone.
    pub scale: f32,
    /// How far the islands are from each other, before `scale`.
    pub gap: f32,
}

impl Bar {
    /// Whether an island has a place on the bar. The tray needs something in it.
    pub fn shows(&self, i: Island) -> bool {
        self.order.contains(&i) && !self.hidden.contains(&i) && (i != Island::Tray || !self.tray_pins.is_empty()) && (i != Island::Discord || self.discord == DiscordPlace::Island)
    }
    /// The islands that can be seen, from left to right.
    pub fn shown(&self) -> Vec<Island> {
        self.order.iter().copied().filter(|i| self.shows(*i)).collect()
    }
    /// Toggle a shortcut tile in Quick settings, keeping canonical display order when re-enabled.
    pub fn has_quick_tile(&self, tile: QuickTile) -> bool {
        self.quick_tiles.contains(&tile)
    }
    pub fn toggle_quick_tile(&mut self, tile: QuickTile) {
        if let Some(pos) = self.quick_tiles.iter().position(|t| *t == tile) {
            self.quick_tiles.remove(pos);
        } else {
            self.quick_tiles.push(tile);
        }
    }
    pub fn move_quick_tile(&mut self, from: usize, to: usize) {
        if from < self.quick_tiles.len() && to < self.quick_tiles.len() && from != to {
            let tile = self.quick_tiles.remove(from);
            self.quick_tiles.insert(to, tile);
        }
    }
    /// Take an island off the bar, or put it back where it was. The apps always stay, with Start among
    /// them: whatever has lost its own island opens there. The tray goes by its pins.
    pub fn show(&mut self, i: Island, on: bool) {
        if on {
            self.hidden.retain(|h| *h != i);
            if i == Island::Discord {
                self.discord = DiscordPlace::Island;
            }
            if !self.order.contains(&i) {
                self.order.push(i);
            }
        } else if !matches!(i, Island::Apps | Island::Tray) && self.shows(i) {
            self.hidden.push(i);
        }
    }
    /// What is in the middle of the screen: nothing that is not there.
    pub fn centred(&self) -> Centre {
        match self.centre {
            Centre::Pill if !self.shows(Island::Pill) => Centre::Row,
            Centre::Status if !self.shows(Island::Status) => Centre::Row,
            c => c,
        }
    }
    pub fn toggle_tray_pin(&mut self, key: &str) {
        if self.tray_pins.iter().any(|k| k == key) {
            self.tray_pins.retain(|k| k != key);
        } else {
            self.tray_pins.push(key.to_owned());
            if !self.order.contains(&Island::Tray) {
                let at = self.order.iter().position(|i| *i == Island::Status).unwrap_or(0);
                self.order.insert(at, Island::Tray);
            }
        }
    }
}

impl Bar {
    pub const ICON_SIZE_MIN: f32 = 16.0;
    pub const ICON_SIZE_MAX: f32 = 32.0;
    /// From the smallest to the largest.
    pub const SCALE: (f32, f32) = (0.6, 1.5);
    pub const GAP: (f32, f32) = (0.0, 30.0);
}

impl MotionSpeed {
    pub fn pace(self) -> f32 {
        match self {
            MotionSpeed::Relaxed => 0.72,
            MotionSpeed::Normal => 1.0,
            MotionSpeed::Snappy => 1.4,
        }
    }
    /// The one closest to `pace`; twice as fast is as far as half as fast.
    pub fn near(pace: f32) -> MotionSpeed {
        let far = |s: &MotionSpeed| (s.pace() / pace).ln().abs();
        [MotionSpeed::Normal, MotionSpeed::Relaxed, MotionSpeed::Snappy].into_iter().min_by(|a, b| far(a).total_cmp(&far(b))).unwrap()
    }
}
impl MotionStyle {
    pub fn bounce(self) -> f32 {
        match self {
            MotionStyle::Springy => 1.0,
            MotionStyle::Calm => 0.0,
        }
    }
    pub fn near(bounce: f32) -> MotionStyle {
        if bounce < 0.5 { MotionStyle::Calm } else { MotionStyle::Springy }
    }
}
impl Look {
    pub const ACCENTS: [&'static str; 10] = ["", "windows", "#7aa2f7", "#a78bfa", "#f472b6", "#fb7185", "#fb923c", "#facc15", "#4ade80", "#2dd4bf"];

    pub fn custom_accent(&self) -> Option<Color> {
        let c = Color::parse(&self.accent)?;
        (!Self::ACCENTS.contains(&c.hex().as_str())).then_some(c)
    }

    pub fn own_colour(&self, current: Color) -> Color {
        self.custom_accent().or_else(|| Color::parse(&self.own_accent)).unwrap_or(current)
    }

    pub fn use_colour(&mut self, colour: Color) {
        self.accent = colour.hex();
        self.own_accent.clone_from(&self.accent);
    }

    pub fn use_preset(&mut self, preset: &str) {
        // A custom colour may come from an older config or a saved theme.
        if let Some(colour) = self.custom_accent() {
            self.own_accent = colour.hex();
        }
        preset.clone_into(&mut self.accent);
    }

    pub fn accent_locked(&self) -> bool {
        self.design == Design::Chameleon && !self.colour_glass
    }

    pub const PACE: (f32, f32) = (0.5, 2.0);
    pub const BOUNCE: (f32, f32) = (0.0, 1.5);
    pub fn pace(&self) -> f32 {
        self.pace.unwrap_or(self.speed.pace())
    }
    pub fn bounce(&self) -> f32 {
        self.bounce.unwrap_or(self.style.bounce())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub media: bool,
    pub timer: bool,
    pub stash: bool,
    pub todo: bool,
    pub notifications: bool,
    pub calendar: bool,
    pub event_reminder: i64,
    pub focus_minutes: i64,
    /// Minutes to postpone a ringing alarm when Snooze is clicked.
    pub alarm_snooze: i64,
    pub note_size: u8,
    pub note_book: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherCfg {
    pub town: Option<Town>,
    pub units: Units,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchCfg {
    pub engine: Engine,
    pub files: bool,
    /// Remember which search results the user picks locally to rank them higher.
    pub remember: bool,
    pub recent: bool,
    /// The programs installed in the last days, between the pins and the files in Start.
    pub added: bool,
    /// Every app below the pins in Start; without it the search still finds them.
    pub all_apps: bool,
    /// Stable keys of Windows items hidden from the Start right-click menu.
    pub start_menu_hidden: Vec<String>,
}

impl SearchCfg {
    pub fn shows_start_menu(&self, item: StartMenuItem) -> bool {
        !self.start_menu_hidden.iter().any(|k| k == item.key())
    }
    pub fn set_start_menu(&mut self, item: StartMenuItem, on: bool) {
        if on {
            self.start_menu_hidden.retain(|k| k != item.key());
        } else if self.shows_start_menu(item) {
            self.start_menu_hidden.push(item.key().to_owned());
        }
    }
    pub fn toggle_start_menu(&mut self, item: StartMenuItem) {
        let on = !self.shows_start_menu(item);
        self.set_start_menu(item, on);
    }
    pub fn has_hidden_start_menu(&self) -> bool {
        StartMenuItem::ALL.iter().any(|&item| !self.shows_start_menu(item))
    }
    pub fn reset_start_menu(&mut self) {
        self.start_menu_hidden.clear();
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alerts {
    pub do_not_disturb: bool,
    pub in_pill: bool,
    pub dot: bool,
    pub reply: bool,
    pub codes: bool,
    pub seconds: u32,
    pub agents: Agents,
    /// Screenshots wait in the pill for a moment, to be dragged somewhere.
    pub shots: bool,
    pub muted: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Games {
    pub step_aside: bool,
    pub fullscreen: FullscreenBar,
    pub hold: f32,
    pub exes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Feeds {
    pub github: String,
    pub calendars: Vec<String>,
    pub clipboard: bool,
    pub skip_secrets: bool,
    pub screenshot_ocr: bool,
}

impl Feeds {
    pub fn recognizes_shots(&self) -> bool {
        self.clipboard && self.screenshot_ocr
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ai {
    /// Read what T3 Code knows.
    pub t3: bool,
    pub codex: bool,
    /// Files and https addresses with numbers of one's own.
    pub sources: Vec<String>,
    pub number: Number,
    pub count: Count,
    pub detail: Detail,
    pub warn: bool,
    /// By account. For the others see `usage::seats`.
    pub accounts: BTreeMap<String, Seat>,
}

#[test]
fn old_general_config_keeps_keys_and_enables_helper() {
    let old = Config::parse("[general]\nname = 'Player'\nwin_key = false\nalt_tab = true\n[games]\nstep_aside = false");
    assert_eq!(old.general.name, "Player");
    assert!(old.general.helper && !old.general.win_key && old.general.alt_tab && !old.games.step_aside);
    assert!(!Config::parse("[general]\nhelper = false").general.helper);
}

impl Default for General {
    fn default() -> Self {
        Self {
            language: Lang::Auto,
            name: String::new(),
            size: Size::Normal,
            helper: true,
            replace_taskbar: true,
            win_key: true,
            alt_tab: true,
            media_keys: true,
            clips_key: true,
            clock: Clock::Auto,
            clocks: Clocks::One,
            elsewhere: None,
            week_starts_monday: true,
            remember_windows: true,
            welcomed: false,
            updates: true,
        }
    }
}
impl Default for Look {
    fn default() -> Self {
        Self {
            design: Design::Standard,
            settings_skin: SettingsSkin::Frosted,
            theme: Theme::Auto,
            glass: Glass::Live,
            tint: 0.62,
            accent: String::new(),
            own_accent: String::new(),
            colour_glass: false,
            font: String::new(),
            style: MotionStyle::Springy,
            speed: MotionSpeed::Normal,
            marquee: true,
            album_colour: true,
            shadow: false,
            shadow_soft: 0.5,
            round: 1.0,
            pace: None,
            bounce: None,
        }
    }
}
impl Default for Bar {
    fn default() -> Self {
        use Island::*;
        Self {
            edge: Edge::Bottom,
            order: vec![Disk, Memory, Cpu, Gpu, Language, Sound, Discord, Status, Pill, Apps, Ai, Folder, Notes, Desktop],
            locked: false,
            centre: Centre::Row,
            all_screens: true,
            per_screen: false,
            apps_on: AppsOn::Everywhere,
            floating_panels: false,
            hide: Hide::Never,
            reserve_space: true,
            icon_size: 26.0,
            magnify: true,
            one_shape: true,
            one_shape_lists: true,
            one_shape_start: true,
            press: Press::Hop,
            middle_click_closes: false,
            labels: true,
            peek: true,
            marks: true,
            counts: true,
            show_downloads: true,
            device_battery: true,
            disk: DiskShows::Free,
            memory: MemoryShows::Ram,
            gpu: GpuShows::Both,
            music: Music::Full,
            discord: DiscordPlace::Island,
            music_record: false,
            music_glass: false,
            folder: String::new(),
            folder_sort: FolderSort::Newest,
            pins: None,
            hidden_apps: vec![],
            icons: BTreeMap::new(),
            start_pins: None,
            tray_pins: vec![],
            quick_tiles: QuickTile::DEFAULT.to_vec(),
            hidden: vec![Gpu],
            scale: 1.0,
            gap: 8.0,
        }
    }
}
impl Default for Home {
    fn default() -> Self {
        Self { media: true, timer: true, stash: true, todo: true, notifications: true, calendar: true, event_reminder: 10, focus_minutes: 25, alarm_snooze: 5, note_size: 16, note_book: 0 }
    }
}
impl Default for WeatherCfg {
    fn default() -> Self {
        Self { town: None, units: Units::Celsius }
    }
}
impl Default for SearchCfg {
    fn default() -> Self {
        Self { engine: Engine::Google, files: true, remember: true, recent: true, added: true, all_apps: true, start_menu_hidden: vec![] }
    }
}
impl Default for Alerts {
    fn default() -> Self {
        Self { do_not_disturb: false, in_pill: true, dot: true, reply: true, codes: true, seconds: 6, agents: Agents::Off, shots: true, muted: vec![] }
    }
}
impl Games {
    pub const HOLD: (f32, f32) = (0.1, 2.0);
    pub const DEFAULT_HOLD: f32 = 0.3;
}

impl Default for Games {
    fn default() -> Self {
        Self { step_aside: true, fullscreen: FullscreenBar::AsNow, hold: Self::DEFAULT_HOLD, exes: vec![] }
    }
}
impl Default for Feeds {
    fn default() -> Self {
        Self { github: String::new(), calendars: vec![], clipboard: true, skip_secrets: true, screenshot_ocr: true }
    }
}

impl Default for Ai {
    fn default() -> Self {
        Self { t3: true, codex: true, sources: vec![], number: Number::Fullest, count: Count::Left, detail: Detail::Rings, warn: true, accounts: BTreeMap::new() }
    }
}
impl Ai {
    /// What to show for a limit of which this share, 0–1, is used.
    pub fn shown(&self, used: f32) -> f32 {
        match self.count {
            Count::Left => 1.0 - used,
            Count::Used => used,
        }
    }
}
impl Config {
    pub fn has_theme(&self, name: &str) -> bool {
        let key = name.trim().to_lowercase();
        self.themes.keys().any(|k| k.to_lowercase() == key)
    }

    pub fn save_theme(&mut self, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() || name.chars().any(char::is_control) || self.has_theme(name) {
            return false;
        }
        self.themes.insert(name.to_owned(), SavedTheme::from_look(&self.look));
        true
    }
    /// Only the saved one goes: how the bar looks now stays.
    pub fn drop_theme(&mut self, name: &str) {
        if let Some(saved) = self.themes.remove(name) {
            for s in self.screens.values_mut() {
                if s.preset.as_deref() == Some(name) {
                    s.preset = None;
                    s.design.get_or_insert(saved.design);
                    s.theme.get_or_insert(saved.theme);
                }
            }
        }
    }

    pub fn screen(&self, key: &str) -> Option<&ScreenCfg> {
        (!key.is_empty()).then(|| self.screens.get(key)).flatten()
    }
    pub fn edge_for(&self, key: &str) -> Edge {
        if !self.bar.per_screen {
            return self.bar.edge;
        }
        self.screen(key).and_then(|s| s.edge).unwrap_or(self.bar.edge)
    }
    pub fn scale_for(&self, key: &str) -> f32 {
        if !self.bar.per_screen {
            return self.bar.scale;
        }
        self.screen(key).and_then(|s| s.scale).unwrap_or(self.bar.scale)
    }
    pub fn look_for(&self, key: &str) -> Look {
        let mut l = self.look.clone();
        if !self.bar.per_screen {
            return l;
        }
        if let Some(s) = self.screen(key) {
            if let Some(saved) = s.preset.as_deref().and_then(|n| self.themes.get(n)) {
                saved.apply(&mut l);
            }
            if let Some(d) = s.design {
                l.design = d;
            }
            if let Some(t) = s.theme {
                l.theme = t;
            }
        }
        l
    }
    pub fn edit_screen(&mut self, key: &str, name: &str, f: impl FnOnce(&mut ScreenCfg)) {
        if key.is_empty() {
            return;
        }
        let entry = self.screens.entry(key.to_owned()).or_default();
        if !name.trim().is_empty() {
            entry.name = name.trim().to_owned();
        }
        f(entry);
        if entry.is_default() {
            self.screens.remove(key);
        }
    }
    pub fn reset_screen(&mut self, key: &str) {
        self.screens.remove(key);
    }

    pub fn has_set(&self, name: &str) -> bool {
        let key = name.trim().to_lowercase();
        self.sets.keys().any(|k| k.to_lowercase() == key)
    }
    pub fn add_set(&mut self, name: &str, apps: Vec<SetApp>) -> bool {
        let name = name.trim();
        if name.is_empty() || name.chars().any(char::is_control) || self.has_set(name) {
            return false;
        }
        let mut set = AppSet { hotkey: String::new(), apps };
        set.repair();
        self.sets.insert(name.to_owned(), set);
        true
    }
    pub fn drop_set(&mut self, name: &str) {
        self.sets.remove(name);
    }
    pub fn set_by_hotkey(&self, hk: Hotkey) -> Option<&str> {
        self.sets.iter().find(|(_, s)| s.hotkey() == Some(hk)).map(|(n, _)| n.as_str())
    }
    pub fn set_hotkey(&mut self, name: &str, hk: Option<Hotkey>) -> Result<(), HotkeyError> {
        if let Some(hk) = hk {
            hk.validate()?;
            if let Some(other) = self.sets.iter().find(|(k, s)| k.as_str() != name && s.hotkey() == Some(hk)).map(|(k, _)| k.clone()) {
                return Err(HotkeyError::Taken(other));
            }
            if let Some(s) = self.sets.get_mut(name) {
                s.hotkey = hk.canonical();
            }
        } else if let Some(s) = self.sets.get_mut(name) {
            s.hotkey.clear();
        }
        Ok(())
    }
    pub fn add_set_app(&mut self, name: &str, app_id: &str, place: SetPlace) {
        let app_id = app_id.trim();
        if app_id.is_empty() {
            return;
        }
        if let Some(s) = self.sets.get_mut(name) {
            if !s.apps.iter().any(|a| a.id.eq_ignore_ascii_case(app_id)) {
                let mut a = SetApp { id: app_id.to_owned(), place };
                a.place.repair();
                s.apps.push(a);
            }
        }
    }
    pub fn remove_set_app(&mut self, name: &str, app_id: &str) {
        if let Some(s) = self.sets.get_mut(name) {
            s.apps.retain(|a| !a.id.eq_ignore_ascii_case(app_id));
        }
    }
    pub fn edit_set_app(&mut self, name: &str, app_id: &str, f: impl FnOnce(&mut SetPlace)) {
        if let Some(a) = self.sets.get_mut(name).and_then(|s| s.apps.iter_mut().find(|a| a.id.eq_ignore_ascii_case(app_id))) {
            f(&mut a.place);
            a.place.repair();
        }
    }


    /// One bad value must not throw away the whole file, so each section is read on its own.
    pub fn parse(text: &str) -> Config {
        let Ok(t) = text.parse::<toml::Table>() else { return Config::default() };
        fn section<T: for<'a> Deserialize<'a> + Default + Serialize>(t: &toml::Table, k: &str) -> T {
            let Some(v) = t.get(k) else { return T::default() };
            if let Ok(x) = v.clone().try_into() {
                return x;
            }
            // Drop the keys that do not parse, keep the rest.
            let mut good = toml::Table::new();
            for (key, val) in v.as_table().into_iter().flatten() {
                let mut one = toml::Table::new();
                one.insert(key.clone(), val.clone());
                if toml::Value::Table(one).try_into::<T>().is_ok() {
                    good.insert(key.clone(), val.clone());
                }
            }
            toml::Value::Table(good).try_into().unwrap_or_default()
        }
        let mut c = Config {
            general: section(&t, "general"),
            look: section(&t, "look"),
            themes: section(&t, "themes"),
            bar: section(&t, "bar"),
            screens: section(&t, "screens"),
            sets: section(&t, "sets"),
            confirm: section(&t, "confirm"),
            home: section(&t, "home"),
            weather: section(&t, "weather"),
            search: section(&t, "search"),
            alerts: section(&t, "alerts"),
            games: section(&t, "games"),
            feeds: section(&t, "feeds"),
            ai: section(&t, "ai"),
        };
        // For a short while there was only a switch for the hop.
        if let Some(b) = t.get("bar").and_then(|v| v.as_table()) {
            if !b.contains_key("press") && b.get("hops").and_then(|v| v.as_bool()) == Some(false) {
                c.bar.press = Press::Still;
            }
        }
        // One switch used to stand for both the counts and the progress.
        if let Some(b) = t.get("bar").and_then(|v| v.as_table()) {
            if !b.contains_key("counts") {
                c.bar.counts = c.bar.marks;
            }
        }
        // Whoever chose the quick settings before there were notes gets that one too, once: the order that is saved from
        // now on has the island of the notes in it.
        if let Some(b) = t.get("bar").and_then(|v| v.as_table()) {
            let had = |k: &str| b.get(k).and_then(|v| v.as_array());
            let knows = had("order").is_some_and(|o| o.iter().any(|i| i.as_str() == Some("notes")));
            if had("quick_tiles").is_some() && had("order").is_some() && !knows && !c.bar.has_quick_tile(QuickTile::Notes) {
                c.bar.quick_tiles.push(QuickTile::Notes);
            }
        }
        // Files saved before `bar.per_screen` existed enabled per-monitor overrides whenever `[screens]` was non-empty.
        if !c.screens.is_empty() && t.get("bar").and_then(|v| v.as_table()).is_none_or(|b| !b.contains_key("per_screen")) {
            c.bar.per_screen = true;
        }
        // Hand-written configs with `bar.hidden` but no `bar.order` inherit the default order, where `gpu` starts hidden.
        if let Some(b) = t.get("bar").and_then(|v| v.as_table()) {
            if b.contains_key("hidden") && !b.contains_key("order") && !c.bar.hidden.contains(&Island::Gpu) {
                c.bar.hidden.push(Island::Gpu);
            }
        }
        c.repair();
        c
    }
    pub fn repair(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.bar.order.retain(|i| seen.insert(*i));
        for (must, at) in [(Island::Pill, self.bar.order.len() / 2), (Island::Status, 0), (Island::Apps, usize::MAX)] {
            if !self.bar.order.contains(&must) {
                self.bar.order.insert(at.min(self.bar.order.len()), must);
            }
        }
        // One that was taken off stays in the order, so who has never seen these gets them, next to the clock.
        for new in [Island::Language, Island::Sound] {
            if !self.bar.order.contains(&new) {
                let at = self.bar.order.iter().position(|i| *i == Island::Status).unwrap_or(0);
                self.bar.order.insert(at, new);
            }
        }
        if !self.bar.order.contains(&Island::Discord) {
            let sound = self.bar.order.iter().position(|i| *i == Island::Sound).unwrap();
            self.bar.order.insert(sound + 1, Island::Discord);
        }
        if !self.bar.order.contains(&Island::Notes) {
            let at = self.bar.order.iter().position(|i| *i == Island::Folder).map_or(self.bar.order.len(), |i| i + 1);
            self.bar.order.insert(at, Island::Notes);
        }
        let (order, mut seen) = (&self.bar.order, std::collections::HashSet::new());
        self.bar.hidden.retain(|i| !matches!(i, Island::Apps | Island::Tray) && order.contains(i) && seen.insert(*i));
        let mut seen_tiles = Vec::new();
        self.bar.quick_tiles.retain(|t| if seen_tiles.contains(t) { false } else { seen_tiles.push(*t); true });
        let mut seen_hidden = std::collections::HashSet::new();
        self.search.start_menu_hidden.retain(|k| !k.trim().is_empty() && seen_hidden.insert(k.clone()));
        self.look.tint = if self.look.tint.is_finite() { self.look.tint.clamp(0.3, 0.95) } else { 0.62 };
        self.look.shadow_soft = if self.look.shadow_soft.is_finite() { self.look.shadow_soft.clamp(0.0, 1.0) } else { 0.5 };
        let within = |v: f32, (low, high): (f32, f32), rest: f32| if v.is_finite() { v.clamp(low, high) } else { rest };
        self.look.round = within(self.look.round, (0.0, 1.0), 1.0);
        self.look.pace = self.look.pace.filter(|v| v.is_finite()).map(|v| within(v, Look::PACE, 1.0));
        self.look.bounce = self.look.bounce.filter(|v| v.is_finite()).map(|v| within(v, Look::BOUNCE, 1.0));
        for saved in self.themes.values_mut() {
            saved.tint = within(saved.tint, (0.3, 0.95), 0.62);
            saved.round = within(saved.round, (0.0, 1.0), 1.0);
            saved.shadow_soft = within(saved.shadow_soft, (0.0, 1.0), 0.5);
            if !matches!(saved.accent.as_str(), "" | "windows") && Color::parse(&saved.accent).is_none() {
                saved.accent.clear();
            }
        }
        self.bar.scale = within(self.bar.scale, Bar::SCALE, 1.0);
        self.games.hold = within(self.games.hold, Games::HOLD, Games::DEFAULT_HOLD);
        self.bar.gap = within(self.bar.gap, Bar::GAP, 8.0).round();
        self.bar.icon_size = if self.bar.icon_size.is_finite() { self.bar.icon_size.clamp(Bar::ICON_SIZE_MIN, Bar::ICON_SIZE_MAX).round() } else { 26.0 };
        for s in self.screens.values_mut() {
            s.name = s.name.trim().to_owned();
            s.scale = s.scale.filter(|v| v.is_finite()).map(|v| within(v, Bar::SCALE, 1.0));
            if s.preset.as_deref().is_some_and(|n| !self.themes.contains_key(n)) {
                s.preset = None;
            }
        }
        self.screens.retain(|k, s| !k.trim().is_empty() && !s.is_default());
        self.sets.retain(|k, _| !k.trim().is_empty() && !k.chars().any(char::is_control));
        let mut used_hotkeys = std::collections::HashSet::new();
        for s in self.sets.values_mut() {
            s.repair();
            if let Some(hk) = s.hotkey() {
                if !used_hotkeys.insert(hk) {
                    s.hotkey.clear();
                }
            }
        }
        if !matches!(self.look.accent.as_str(), "" | "windows") && Color::parse(&self.look.accent).is_none() {
            self.look.accent.clear();
        }
        if !self.look.own_accent.strip_prefix('#').is_some_and(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit())) {
            self.look.own_accent.clear();
        }
        self.alerts.seconds = self.alerts.seconds.clamp(2, 60);
        self.home.focus_minutes = self.home.focus_minutes.clamp(1, 240);
        self.home.alarm_snooze = self.home.alarm_snooze.clamp(1, 60);
    }
    pub fn load(path: &Path) -> Config {
        let Some(t) = crate::store::read(path) else { return Config::default() };
        if t.parse::<toml::Table>().is_err() {
            // A slip made by hand would otherwise be lost for good with the next change.
            let _ = std::fs::copy(path, path.with_extension("broken.toml"));
        }
        Config::parse(&t)
    }
    /// What was changed between `was` and `now` is changed here too, and nothing else.
    pub fn also(&mut self, was: &Config, now: &Config) {
        let table = |c: &Config| toml::Table::try_from(c).unwrap_or_default();
        let part = |t: &toml::Table, name: &str| t.get(name).and_then(|v| v.as_table()).cloned().unwrap_or_default();
        let (was, now, mut own) = (table(was), table(now), table(self));
        for name in now.keys() {
            let (a, b, mut c) = (part(&was, name), part(&now, name), part(&own, name));
            for k in a.keys().chain(b.keys()).filter(|k| a.get(*k) != b.get(*k)) {
                match b.get(k) {
                    Some(v) => c.insert(k.clone(), v.clone()),
                    None => c.remove(k),
                };
            }
            own.insert(name.clone(), c.into());
        }
        if let Ok(c) = own.try_into() {
            *self = c;
            self.repair();
        }
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::store::write_atomic(path, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obsolete_hidden_reservation_key_is_ignored() {
        let settings = "[bar]\nhide = 'covered'\nreserve_space = false\ngap = 13.0\n";
        let expected = Config::parse(settings);
        assert_eq!(expected.bar.hide, Hide::Covered);
        assert!(!expected.bar.reserve_space);
        assert_eq!(expected.bar.gap, 13.0);
        for value in [false, true] {
            assert_eq!(Config::parse(&format!("{settings}reserve_hidden = {value}\n")), expected);
        }
    }

    #[test]
    fn settings_skin_defaults_recovers_unknown_and_round_trips() {
        // Missing key defaults to Frosted without touching SavedTheme.
        let old = Config::parse("[look]\ntheme = \"light\"\n");
        assert_eq!(old.look.theme, Theme::Light);
        assert_eq!(old.look.settings_skin, SettingsSkin::Frosted);

        // Unknown value falls back to Frosted without losing other keys in [look] or elsewhere.
        let unknown = Config::parse(
            "[look]\nsettings_skin = \"future_skin_v99\"\ntheme = \"light\"\ntint = 0.77\n[general]\nsize = \"large\"\n",
        );
        assert_eq!(unknown.look.settings_skin, SettingsSkin::Frosted);
        assert_eq!(unknown.look.theme, Theme::Light);
        assert!((unknown.look.tint - 0.77).abs() < 1e-4);
        assert_eq!(unknown.general.size, Size::Large);

        // Round-trip every SettingsSkin variant cleanly.
        for skin in SettingsSkin::ALL {
            let mut cfg = Config::default();
            cfg.look.settings_skin = skin;
            let raw = toml::to_string(&cfg).unwrap();
            assert!(raw.contains(&format!("settings_skin = \"{}\"", skin.as_str())));
            let parsed = Config::parse(&raw);
            assert_eq!(parsed.look.settings_skin, skin);
        }
    }
    #[test]
    fn screenshot_ocr_respects_old_clipboard_preferences_and_round_trips() {
        let mut cfg = Config::parse("[feeds]\ngithub = 'sample'\nclipboard = false\ncalendars = ['local']");
        assert!(cfg.feeds.screenshot_ocr);
        assert!(cfg.feeds.skip_secrets);
        cfg.feeds.skip_secrets = false;
        assert!(!cfg.feeds.recognizes_shots());
        assert_eq!(cfg.feeds.calendars, ["local"]);
        assert_eq!(cfg.feeds.github, "sample");
        cfg.feeds.clipboard = true;
        assert!(cfg.feeds.recognizes_shots());
        cfg.feeds.screenshot_ocr = false;
        let file = crate::backup::write(&cfg, &Default::default()).unwrap();
        let (restored, _) = crate::backup::read(&file).unwrap();
        assert_eq!(restored.feeds, cfg.feeds);
        assert!(!restored.feeds.recognizes_shots());
    }

    #[test]
    fn old_accent_survives_presets_and_themes_do_not_store_the_editor_colour() {
        let mut cfg = Config::parse("[look]\naccent = '#AC1234'\ntint = 0.75");
        assert_eq!(cfg.look.tint, 0.75);
        assert_eq!(cfg.look.own_accent, "");
        assert_eq!(cfg.look.custom_accent().unwrap().hex(), "#ac1234");
        cfg.look.use_preset("#7AA2F7");
        assert!(cfg.look.custom_accent().is_none());
        assert!(cfg.save_theme("Blue"));
        let mut cfg = Config::parse(&toml::to_string(&cfg).unwrap());
        let c = cfg.look.own_colour(Color::BLACK);
        assert_eq!(c.hex(), "#ac1234");
        cfg.look.use_colour(c);
        assert_eq!(cfg.look.accent, "#ac1234");
        cfg.look.use_colour(Color::WHITE);
        cfg.themes["Blue"].apply(&mut cfg.look);
        assert_eq!(cfg.look.own_accent, "#ffffff");
        for bad in ["#abc", "#zzzzzz", "##123456", "windows"] {
            cfg.look.own_accent = bad.into();
            cfg.repair();
            assert!(cfg.look.own_accent.is_empty());
        }
    }

    #[test]
    fn glass_colour_follows_saved_themes_and_screen_overrides() {
        let mut cfg = Config::parse("[look]\naccent = 'windows'\n[themes.Old]\ndesign = 'silver'\ntheme = 'light'\nglass = 'live'\ntint = 0.8\naccent = '#654321'\nround = 0.4\nshadow = true\nshadow_soft = 0.7");
        assert!(!cfg.look.colour_glass && cfg.look.accent == "windows");
        cfg.look.colour_glass = true;
        assert!(cfg.save_theme("New"));
        cfg.themes["Old"].apply(&mut cfg.look);
        assert!(!cfg.look.colour_glass && cfg.look.accent == "#654321" && cfg.look.tint == 0.8);
        cfg.bar.per_screen = true;
        cfg.edit_screen("one", "One", |s| s.preset = Some("New".into()));
        let mut restored = Config::parse(&toml::to_string(&cfg).unwrap());
        assert!(restored.look_for("one").colour_glass && !restored.look_for("two").colour_glass);
        restored.reset_screen("one");
        assert!(!restored.look_for("one").colour_glass);

        let mut on = cfg.clone();
        on.look.colour_glass = true;
        let mut history = crate::undo::History::<(), ()>::default();
        history.record((), None, cfg.clone(), on.clone(), std::time::Instant::now());
        assert_eq!(history.undo(&on).unwrap().0, cfg);
        assert_eq!(history.redo(&cfg).unwrap().0, on);
    }

    #[test]
    fn named_themes_survive_restore_without_touching_other_settings() {
        let mut cfg = Config::parse("[look]\ndesign = \"liquid\"\ntheme = \"light\"\nglass = \"wallpaper\"\ntint = 0.8\naccent = \"#654321\"\nround = 0.4\nshadow = true\nshadow_soft = 0.7");
        let saved = SavedTheme::from_look(&cfg.look);
        assert!(cfg.save_theme("  Мой вечер  "));
        cfg.look = Look::default();
        assert!(!cfg.save_theme("МОЙ ВЕЧЕР"));
        assert!(!cfg.save_theme("   "));
        assert!(cfg.save_theme("Bright.2"));
        let file = crate::backup::write(&cfg, &Default::default()).unwrap();
        let (mut restored, _) = crate::backup::read(&file).unwrap();
        assert_eq!(restored.themes, cfg.themes);
        for edge in Edge::ALL {
            restored.bar.edge = *edge;
            restored.look.font = "Example".into();
            restored.look.pace = Some(1.7);
            restored.look.marquee = false;
            let before = restored.bar.clone();
            restored.themes["Мой вечер"].apply(&mut restored.look);
            assert_eq!(SavedTheme::from_look(&restored.look), saved);
            assert_eq!(restored.bar, before);
            assert_eq!(restored.look.font, "Example");
            assert_eq!(restored.look.pace, Some(1.7));
            assert!(!restored.look.marquee);
        }
    }

    #[test]
    fn a_theme_goes_alone_and_for_good() {
        let mut shown = Config::default();
        shown.look.tint = 0.8;
        assert!(shown.save_theme("Evening") && shown.save_theme("Bright.2"));
        // What the settings keep for later has only one of them yet.
        let mut kept = shown.clone();
        kept.themes.remove("Bright.2");
        kept.look.tint = 0.5;
        let was = shown.clone();
        shown.drop_theme("Evening");
        assert_eq!(shown.look, was.look);
        assert_eq!(shown.themes.keys().collect::<Vec<_>>(), ["Bright.2"]);
        kept.also(&was, &shown);
        assert!(kept.themes.is_empty());
        assert_eq!(kept.look.tint, 0.5);
    }

    #[test]
    fn a_config_from_before_the_designs_looks_as_it_did() {
        let old: Config = toml::from_str("[look]\ntheme = \"dark\"\ntint = 0.62\n").unwrap();
        assert_eq!(old.look.design, Design::Standard);
        for d in Design::ALL {
            let mut c = Config::default();
            c.look.design = d;
            assert_eq!(toml::from_str::<Config>(&toml::to_string(&c).unwrap()).unwrap().look.design, d);
        }
    }
    #[test]
    fn the_second_clock_and_the_shadow_are_kept() {
        let mut c = Config::parse("[weather.town]\nname = \"Oslo\"\nregion = \"\"\nlat = 1.0\nlon = 2.0\n[look]\nshadow_soft = 7.0");
        let town = c.weather.town.clone().expect("a town without a time zone is still one");
        assert!((c.general.clocks, c.look.shadow_soft) == (Clocks::One, 1.0) && town.zone.is_empty());
        c.general.clocks = Clocks::Two;
        c.general.elsewhere = Some(Town { name: "Tokyo".into(), zone: "Asia/Tokyo".into(), ..town });
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }

    #[test]
    fn every_ready_motion_is_nearest_to_itself() {
        for s in [MotionSpeed::Relaxed, MotionSpeed::Normal, MotionSpeed::Snappy] {
            assert_eq!(MotionSpeed::near(s.pace()), s);
        }
        for s in [MotionStyle::Springy, MotionStyle::Calm] {
            assert_eq!(MotionStyle::near(s.bounce()), s);
        }
        assert_eq!((MotionSpeed::near(0.5), MotionSpeed::near(2.0), MotionSpeed::near(1.1)), (MotionSpeed::Relaxed, MotionSpeed::Snappy, MotionSpeed::Normal));
        assert_eq!(MotionStyle::near(1.5), MotionStyle::Springy);
    }
    #[test]
    fn sizes_and_motion_begin_as_they_were_and_stay_within_reason() {
        let c = Config::parse("[look]\nspeed = \"snappy\"\nstyle = \"calm\"\n[bar]\nmagnify = false");
        assert_eq!((c.look.pace(), c.look.bounce(), c.look.round, c.bar.scale, c.bar.gap), (1.4, 0.0, 1.0, 1.0, 8.0));
        let mut c = Config::parse("[look]\nround = -3.0\npace = 9.0\nbounce = nan\n[bar]\nscale = 0.1\ngap = 400.0");
        assert_eq!((c.look.round, c.look.pace(), c.look.bounce, c.bar.scale, c.bar.gap), (0.0, 2.0, None, 0.6, 30.0));
        (c.look.pace, c.look.bounce, c.bar.scale) = (Some(0.85), Some(1.25), 1.35);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        // Chosen in the settings while something else was done on the bar: only that is taken over.
        let (was, mut now) = (Config::default(), Config::default());
        now.look.pace = Some(1.5);
        let mut kept = c.clone();
        kept.also(&now, &was);
        assert_eq!((kept.look.pace, kept.look.bounce), (None, c.look.bounce));
    }

    #[test]
    fn who_switched_the_hop_off_keeps_still_icons() {
        assert_eq!(Config::parse("[bar]\nmagnify = false").bar.press, Press::Hop);
        assert_eq!(Config::parse("[bar]\nhops = true").bar.press, Press::Hop);
        let mut c = Config::parse("[bar]\nhops = false");
        assert_eq!(c.bar.press, Press::Still);
        c.bar.press = Press::Grow;
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()).bar.press, Press::Grow);
    }

    #[test]
    fn download_ring_defaults_on_and_preserves_old_bar_preferences() {
        let mut c = Config::parse("[bar]\nlabels = false\npeek = false\nfolder = 'D:\\Games'");
        assert!(c.bar.show_downloads && !c.bar.labels && !c.bar.peek);
        assert_eq!(c.bar.folder, r"D:\Games");
        c.bar.show_downloads = false;
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }

    #[test]
    fn device_battery_defaults_on_and_preserves_old_config() {
        let mut c = Config::parse("[bar]\nlabels = false\nshow_downloads = false\n");
        assert!(c.bar.device_battery && !c.bar.labels && !c.bar.show_downloads);
        c.bar.device_battery = false;
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        let file = crate::backup::write(&c, &Default::default()).unwrap();
        let (restored, _) = crate::backup::read(&file).unwrap();
        assert!(!restored.bar.device_battery);
    }

    #[test]
    fn peek_defaults_on_and_preserves_old_bar_preferences() {
        let mut c = Config::parse("[bar]\nlabels = false\nmiddle_click_closes = true");
        assert!(c.bar.peek && !c.bar.labels && c.bar.middle_click_closes);
        c.bar.peek = false;
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }

    #[test]
    fn marks_default_on_and_preserve_old_bar_preferences() {
        let mut c = Config::parse("[bar]\nlabels = false\npeek = false\nmiddle_click_closes = true");
        assert!(c.bar.marks && !c.bar.labels && !c.bar.peek && c.bar.middle_click_closes);
        c.bar.marks = false;
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        let file = crate::backup::write(&c, &Default::default()).unwrap();
        let (restored, _) = crate::backup::read(&file).unwrap();
        assert!(!restored.bar.marks && restored.bar.counts);
        // Whoever had turned both off with the one switch keeps both off.
        assert!(!Config::parse("[bar]\nmarks = false").bar.counts);
        assert!(Config::parse("[bar]\nmarks = false\ncounts = true").bar.counts);
    }

    #[test]
    fn middle_click_keeps_the_old_default_and_remembers_the_choice() {
        let mut c = Config::parse("[bar]\nmagnify = false");
        assert!(!c.bar.middle_click_closes);
        c.bar.middle_click_closes = true;
        let saved = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert!(saved.bar.middle_click_closes);
        assert!(!saved.bar.magnify);
    }

    #[test]
    fn round_trip() {
        let mut c = Config::default();
        c.bar.icons.insert("app".into(), "C:\\x.png".into());
        c.weather.town = Some(Town { name: "Łódź".into(), region: "PL".into(), lat: 51.7, lon: 19.4, zone: "Europe/Warsaw".into() });
        c.bar.pins = Some(vec!["a".into()]);
        assert!(!Config::parse("[bar]\nall_screens = false").bar.floating_panels);
        c.bar.floating_panels = true;
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }

    #[test]
    fn what_was_not_tried_out_stays() {
        // Tint and the clock are tried out in the settings, an app is pinned on the bar in the meantime.
        let mut kept = Config::default();
        kept.bar.icons.insert("a".into(), "a.png".into());
        let mut now = kept.clone();
        (now.look.tint, now.bar.hidden) = (0.5, vec![Island::Status]);
        let was = now.clone();
        now.bar.pins = Some(vec!["x".into()]);
        now.bar.icons.clear();
        let before = kept.clone();
        kept.also(&was, &now);
        assert_eq!((kept.bar.pins.clone(), kept.bar.icons.len()), (Some(vec!["x".to_string()]), 0));
        assert_eq!((&kept.look, &kept.bar.hidden), (&before.look, &before.bar.hidden));
        // And gone again: a value that is not there is not there here either.
        let was = now.clone();
        now.bar.pins = None;
        kept.also(&was, &now);
        assert_eq!(kept.bar.pins, None);
        let same = kept.clone();
        kept.also(&now, &now);
        assert_eq!(kept, same);
    }

    #[test]
    fn tray_pins_keep_their_order_and_their_place_on_the_bar() {
        let mut c = Config::parse("[bar]\norder = [\"status\", \"pill\", \"apps\"]");
        assert!(c.bar.tray_pins.is_empty() && !c.bar.order.contains(&Island::Tray));
        c.bar.toggle_tray_pin("app:chat:1");
        c.bar.toggle_tray_pin("guid:2222");
        assert_eq!(c.bar.tray_pins, ["app:chat:1", "guid:2222"]);
        assert!(c.bar.order.windows(2).any(|pair| pair == [Island::Tray, Island::Status]));
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.tray_pins, ["guid:2222"]);
        // Just before the clock; now at the end.
        let at = c.bar.order.iter().position(|i| *i == Island::Tray).unwrap();
        c.bar.order.rotate_left(at + 1);
        c.bar.toggle_tray_pin("guid:2222");
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.order.last(), Some(&Island::Tray));
        assert_eq!(c.bar.order.iter().filter(|i| **i == Island::Tray).count(), 1);
    }
    #[test]
    fn an_island_comes_back_to_where_it_was() {
        let mut c = Config::parse("[bar]\norder = [\"disk\", \"status\", \"pill\", \"apps\", \"ai\"]");
        let all = c.bar.shown();
        for i in all.clone() {
            c.bar.show(i, false);
            assert_eq!(c.bar.shown().len(), all.len() - (i != Island::Apps) as usize);
            assert_eq!(c.bar.shows(i), i == Island::Apps);
            assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
            c.bar.show(i, true);
            assert_eq!(c.bar.shown(), all);
        }
        // One that was never there comes last.
        c.bar.show(Island::Cpu, true);
        assert_eq!(c.bar.shown().last(), Some(&Island::Cpu));
    }
    #[test]
    fn the_language_comes_by_itself_and_goes_for_good() {
        let mut c = Config::parse("[bar]\norder = [\"disk\", \"apps\", \"pill\", \"status\"]");
        assert_eq!(c.bar.shown(), [Island::Disk, Island::Apps, Island::Pill, Island::Language, Island::Sound, Island::Discord, Island::Status, Island::Notes]);
        c.bar.show(Island::Language, false);
        c.bar.show(Island::Sound, false);
        let again = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert_eq!(again.bar.shown(), [Island::Disk, Island::Apps, Island::Pill, Island::Discord, Island::Status, Island::Notes]);
    }
    #[test]
    fn notes_migrate_once_and_can_be_hidden() {
        use Island::*;
        let mut c = Config::parse(r#"[bar]
order = ["apps", "folder", "sound", "discord", "disk", "pill", "status", "language"]"#);
        c.repair();
        assert_eq!(c.bar.order, [Apps, Folder, Notes, Sound, Discord, Disk, Pill, Status, Language]);
        assert_eq!(c.bar.quick_tiles, QuickTile::DEFAULT);
        c.bar.show(Notes, false);
        c.bar.order.rotate_left(2);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn discord_migrates_beside_sound_once_and_respects_the_saved_order() {
        use Island::*;
        let mut c = Config::parse(r#"[bar]
order = ["apps", "sound", "disk", "pill", "status", "language"]
hidden = ["disk"]"#);
        assert_eq!(c.bar.order, [Apps, Sound, Discord, Disk, Pill, Status, Language, Notes]);
        assert_eq!(c.bar.hidden, [Disk]);
        c.bar.order.rotate_left(3);
        c.bar.show(Discord, false);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn the_apps_always_stay() {
        let mut c = Config::default();
        c.bar.toggle_tray_pin("app:chat:1");
        for i in c.bar.shown() {
            c.bar.show(i, false);
        }
        assert_eq!(c.bar.shown(), [Island::Tray, Island::Apps]);
        // Not even by hand, and nothing that is gone is in the middle.
        let mut c = Config::parse("[bar]\norder = [\"pill\"]\nhidden = [\"pill\", \"pill\", \"apps\", \"status\", \"cpu\", \"language\", \"sound\", \"discord\"]");
        assert_eq!((c.bar.shown(), c.bar.hidden.clone()), (vec![Island::Apps, Island::Notes], vec![Island::Pill, Island::Status, Island::Language, Island::Sound, Island::Discord]));
        for (centre, now) in [(Centre::Pill, Centre::Row), (Centre::Status, Centre::Row), (Centre::Apps, Centre::Apps)] {
            c.bar.centre = centre;
            assert_eq!(c.bar.centred(), now);
        }
    }
    #[test]
    fn one_bad_value_costs_one_value() {
        let c = Config::parse("[look]\ntint = \"lots\"\nglass = \"solid\"\n[general]\nname = \"Ola\"\nsize = \"gigantic\"\n[bar]\norder = [\"cpu\", \"cpu\"]\n");
        assert_eq!((c.look.glass, c.look.tint, c.general.name.as_str(), c.general.size), (Glass::Solid, 0.62, "Ola", Size::Normal));
        for must in [Island::Pill, Island::Apps, Island::Status] {
            assert_eq!(c.bar.order.iter().filter(|i| **i == must).count(), 1);
        }
        assert_eq!(Config::parse("not toml ["), Config::default());
    }
    #[test]
    fn limits_count_down_unless_told_otherwise() {
        let ai = |s: &str| Config::parse(s).ai;
        assert_eq!((ai("").shown(0.25), ai("[ai]\ncount = \"used\"\n").shown(0.25)), (0.75, 0.25));
    }
    #[test]
    fn a_broken_file_is_kept() {
        let p = std::env::temp_dir().join(format!("smooth-{}.toml", std::process::id()));
        std::fs::write(&p, "[look\ntint = 0.5").unwrap();
        assert_eq!(Config::load(&p), Config::default());
        let copy = p.with_extension("broken.toml");
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "[look\ntint = 0.5");
        let _ = (std::fs::remove_file(p), std::fs::remove_file(copy));
    }
    #[test]
    fn values_are_clamped() {
        let c = Config::parse("[look]\ntint = 9.0\naccent = \"red\"\n[alerts]\nseconds = 0\n");
        assert_eq!((c.look.tint, c.look.accent.as_str(), c.alerts.seconds), (0.95, "", 2));
        assert_eq!(Config::parse("[look]\naccent = \"windows\"\n").look.accent, "windows");
    }
    #[test]
    fn desktop_island_can_be_hidden_reordered_and_loaded_from_old_config() {
        let mut c = Config::default();
        assert!(c.bar.shows(Island::Desktop));
        c.bar.show(Island::Desktop, false);
        assert!(!c.bar.shows(Island::Desktop));
        let round = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert!(!round.bar.shows(Island::Desktop));
        let mut old = Config::parse("[bar]\norder = [\"status\", \"pill\", \"apps\"]");
        assert!(!old.bar.shows(Island::Desktop));
        old.bar.show(Island::Desktop, true);
        assert!(old.bar.shows(Island::Desktop));
        assert_eq!(Config::parse(&toml::to_string_pretty(&old).unwrap()).bar.shown(), old.bar.shown());
    }

    #[test]
    fn folder_island_defaults_persists_and_keeps_old_config_intact() {
        let mut c = Config::default();
        assert!(c.bar.shows(Island::Folder));
        assert!(c.bar.folder.is_empty());
        assert_eq!(c.bar.folder_sort, FolderSort::Newest);
        c.bar.folder = r"D:\Files\Projects".into();
        c.bar.folder_sort = FolderSort::Name;
        let round = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert_eq!(round.bar.folder, r"D:\Files\Projects");
        assert_eq!(round.bar.folder_sort, FolderSort::Name);
        c.bar.show(Island::Folder, false);
        assert!(!c.bar.shows(Island::Folder));

        let mut old = Config::parse("[bar]\norder = [\"status\", \"pill\", \"apps\"]");
        assert!(!old.bar.shows(Island::Folder));
        assert!(old.bar.folder.is_empty());
        assert_eq!(old.bar.folder_sort, FolderSort::Newest);
        old.bar.show(Island::Folder, true);
        assert!(old.bar.shows(Island::Folder));
        assert_eq!(Config::parse(&toml::to_string_pretty(&old).unwrap()).bar.shown(), old.bar.shown());
    }

    #[test]
    fn reply_defaults_on_and_respects_existing_alerts() {
        let mut cfg = Config::parse("[alerts]\nin_pill = false\nmuted = ['App']\n");
        assert!(cfg.alerts.reply && cfg.alerts.dot && !cfg.alerts.in_pill);
        assert_eq!(cfg.alerts.muted, ["App"]);
        cfg.alerts.reply = false;
        cfg.alerts.dot = false;
        assert_eq!(Config::parse(&toml::to_string(&cfg).unwrap()).alerts, cfg.alerts);
        let file = crate::backup::write(&cfg, &Default::default()).unwrap();
        let (restored, _) = crate::backup::read(&file).unwrap();
        assert_eq!(restored.alerts, cfg.alerts);
    }

    #[test]
    fn search_remember_defaults_on_for_old_config_and_persists() {
        let old = Config::parse("[search]\nfiles = false\n");
        assert!(old.search.remember && old.search.added);
        assert!(!old.search.files);

        let mut cfg = old;
        cfg.search.remember = false;
        cfg.search.added = false;
        let round = Config::parse(&toml::to_string_pretty(&cfg).unwrap());
        assert!(!round.search.remember && !round.search.added);
        let file = crate::backup::write(&cfg, &Default::default()).unwrap();
        let (restored, _) = crate::backup::read(&file).unwrap();
        assert!(!restored.search.remember && !restored.search.added);
    }

    #[test]
    fn per_screen_settings_default_persist_clamp_and_survive_backup() {
        // Old config without [screens] behaves identically to before.
        let old = Config::parse("[bar]\nedge = \"top\"\nscale = 1.1\n[look]\ndesign = \"liquid\"\ntheme = \"dark\"\n");
        assert!(old.screens.is_empty());
        assert_eq!(old.edge_for("DISPLAY#DELA1D1#5&1"), Edge::Top);
        assert_eq!(old.scale_for("DISPLAY#DELA1D1#5&1"), 1.1);
        assert_eq!(old.look_for("DISPLAY#DELA1D1#5&1"), old.look);

        let mut cfg = old.clone();
        cfg.bar.per_screen = true;
        cfg.look.design = Design::Silver;
        cfg.look.theme = Theme::Light;
        cfg.look.round = 0.4;
        assert!(cfg.save_theme("Ice"));
        cfg.look = old.look.clone();

        let mon1 = "DISPLAY#DELA1D1#5&1";
        let mon2 = "DISPLAY#GSM5B7F#4&2";
        for edge in Edge::ALL {
            cfg.edit_screen(mon1, "DELL U2723QE", |s| {
                s.edge = Some(*edge);
                s.scale = Some(1.35);
                s.design = Some(Design::Aurora);
                s.theme = Some(Theme::Light);
            });
            assert_eq!(cfg.edge_for(mon1), *edge);
            assert_eq!(cfg.scale_for(mon1), 1.35);
            assert_eq!(cfg.look_for(mon1).design, Design::Aurora);
            assert_eq!(cfg.look_for(mon1).theme, Theme::Light);
        }
        cfg.edit_screen(mon2, "LG UltraGear", |s| {
            s.edge = Some(Edge::Left);
            s.scale = Some(0.85);
            s.preset = Some("Ice".into());
        });
        assert_eq!(cfg.edge_for(mon2), Edge::Left);
        assert_eq!(cfg.scale_for(mon2), 0.85);
        assert_eq!(cfg.look_for(mon2).design, Design::Silver);
        assert_eq!(cfg.look_for(mon2).theme, Theme::Light);
        assert_eq!(cfg.look_for(mon2).round, 0.4);

        // Switching to "Same everywhere" immediately applies global defaults to every monitor while keeping saved overrides.
        cfg.bar.per_screen = false;
        assert_eq!((cfg.edge_for(mon1), cfg.scale_for(mon1), cfg.look_for(mon1)), (cfg.bar.edge, cfg.bar.scale, cfg.look.clone()));
        assert_eq!((cfg.edge_for(mon2), cfg.scale_for(mon2), cfg.look_for(mon2)), (cfg.bar.edge, cfg.bar.scale, cfg.look.clone()));
        assert_eq!(cfg.screens.len(), 2);
        cfg.bar.per_screen = true;
        assert_eq!((cfg.edge_for(mon2), cfg.scale_for(mon2), cfg.look_for(mon2).design), (Edge::Left, 0.85, Design::Silver));

        // Round-trip through TOML and backup/restore preserves disconnected monitor keys verbatim.
        let text = toml::to_string_pretty(&cfg).unwrap();
        assert_eq!(Config::parse(&text), cfg);
        let file = crate::backup::write(&cfg, &Default::default()).unwrap();
        let (restored, _) = crate::backup::read(&file).unwrap();
        assert_eq!(restored.screens, cfg.screens);
        assert!(restored.bar.per_screen);

        // Out-of-range scales are clamped, empty entries are pruned, and legacy [screens] without per_screen stays active.
        let clamped = Config::parse("[screens.\"DISPLAY#X#1\"]\nscale = 9.0\n[screens.\"DISPLAY#EMPTY#2\"]\nname = \"Ghost\"\n");
        assert!(clamped.bar.per_screen);
        assert_eq!(clamped.scale_for("DISPLAY#X#1"), Bar::SCALE.1);
        assert!(!clamped.screens.contains_key("DISPLAY#EMPTY#2"));

        // Dropping a saved theme keeps the monitor's design and theme.
        cfg.drop_theme("Ice");
        assert_eq!(cfg.look_for(mon2).design, Design::Silver);
        assert_eq!(cfg.look_for(mon2).theme, Theme::Light);
        assert_eq!(cfg.screens[mon2].preset, None);

        // Config::also merges independent per-screen changes cleanly.
        let mut kept = cfg.clone();
        let was = cfg.clone();
        cfg.edit_screen(mon1, "DELL U2723QE", |s| s.edge = Some(Edge::Top));
        kept.edit_screen(mon2, "LG UltraGear", |s| s.scale = Some(1.2));
        kept.also(&was, &cfg);
        assert_eq!(kept.edge_for(mon1), Edge::Top);
        assert_eq!(kept.scale_for(mon2), 1.2);

        // Resetting a monitor clears it back to global defaults.
        cfg.reset_screen(mon1);
        assert!(!cfg.screens.contains_key(mon1));
        assert_eq!(cfg.edge_for(mon1), cfg.bar.edge);
        assert_eq!(cfg.scale_for(mon1), cfg.bar.scale);
        assert_eq!(cfg.look_for(mon1), cfg.look);
    }

    #[test]
    fn app_sets_persist_deduplicate_merge_and_keep_old_config_intact() {
        // Old config without [sets] loads cleanly.
        let old = Config::parse("[bar]\nedge = \"top\"\n[look]\ntint = 0.7\n");
        assert!(old.sets.is_empty());
        assert!(old.general.remember_windows);

        let mut cfg = old.clone();
        assert!(cfg.add_set("  Работа  ", vec![]));
        assert!(!cfg.add_set("РАБОТА", vec![]));
        assert!(!cfg.add_set("   ", vec![]));
        assert!(cfg.add_set("Игры.2", vec![]));

        let work_hk = Hotkey::parse("Ctrl+Alt+1").unwrap();
        let game_hk = Hotkey::parse("Ctrl+Alt+2").unwrap();
        assert_eq!(cfg.set_hotkey("Работа", Some(work_hk)), Ok(()));
        assert_eq!(cfg.set_hotkey("Игры.2", Some(work_hk)), Err(HotkeyError::Taken("Работа".into())));
        assert_eq!(cfg.set_hotkey("Игры.2", Some(game_hk)), Ok(()));
        assert_eq!(cfg.set_by_hotkey(work_hk), Some("Работа"));

        cfg.add_set_app("Работа", "MSEdge", SetPlace { screen: "DISPLAY#1".into(), screen_name: "DELL".into(), snap: Snap::Left, box_: None });
        cfg.add_set_app("Работа", "msedge", SetPlace::default()); // case-insensitive dedup
        cfg.add_set_app("Работа", "Terminal", SetPlace { screen: String::new(), screen_name: String::new(), snap: Snap::Custom, box_: Some([0.5, 0.0, 0.5, 1.0]) });
        assert_eq!(cfg.sets["Работа"].apps.len(), 2);

        // Round-trip TOML and backup/restore.
        let text = toml::to_string_pretty(&cfg).unwrap();
        let parsed = Config::parse(&text);
        assert_eq!(parsed, cfg);
        let file = crate::backup::write(&cfg, &Default::default()).unwrap();
        let (restored, _) = crate::backup::read(&file).unwrap();
        assert_eq!(restored.sets, cfg.sets);

        // Config::also merges independent set edits cleanly.
        let mut kept = cfg.clone();
        let was = cfg.clone();
        cfg.add_set_app("Игры.2", "Steam", SetPlace { snap: Snap::Full, ..Default::default() });
        kept.edit_set_app("Работа", "MSEdge", |p| p.snap = Snap::Right);
        kept.also(&was, &cfg);
        assert_eq!(kept.sets["Работа"].apps[0].place.snap, Snap::Right);
        assert_eq!(kept.sets["Игры.2"].apps.len(), 1);

        // Repair drops duplicate hotkeys and invalid snap boxes.
        let broken = Config::parse(
            "[sets.\"A\"]\nhotkey = \"Ctrl+Alt+1\"\n[[sets.\"A\".apps]]\nid = \"One\"\n[sets.\"A\".apps.place]\nsnap = \"custom\"\n[sets.\"B\"]\nhotkey = \"Ctrl+Alt+1\"\n",
        );
        assert_eq!(broken.sets["A"].hotkey, "Ctrl+Alt+1");
        assert_eq!(broken.sets["B"].hotkey, "");
        assert_eq!(broken.sets["A"].apps[0].place.snap, Snap::Auto);
    }

    #[test]
    fn confirmation_toggles_default_on_persist_and_merge() {
        // Old config without [confirm] enables every confirmation by default.
        let old = Config::parse("[bar]\nedge = \"top\"\n");
        assert_eq!(old.confirm, Confirm::default());
        assert!(old.confirm.lock && old.confirm.sleep && old.confirm.sign_out && old.confirm.restart && old.confirm.shut_down);
        assert!(old.confirm.explorer && old.confirm.quit && old.confirm.uninstall && old.confirm.theme && old.confirm.set && old.confirm.restore && old.confirm.stash_clear && old.confirm.notes_clear);

        // Partial [confirm] turns off only what was specified.
        let mut cfg = Config::parse("[confirm]\nlock = false\nquit = false\n");
        assert!(!cfg.confirm.lock && !cfg.confirm.quit && cfg.confirm.shut_down && cfg.confirm.restart && cfg.confirm.set && cfg.confirm.stash_clear && cfg.confirm.notes_clear);

        // Round-trip TOML and restore file.
        let text = toml::to_string_pretty(&cfg).unwrap();
        assert_eq!(Config::parse(&text), cfg);
        let file = crate::backup::write(&cfg, &Default::default()).unwrap();
        let (restored, _) = crate::backup::read(&file).unwrap();
        assert_eq!(restored.confirm, cfg.confirm);

        // Config::also merges independent confirmation changes cleanly.
        let mut kept = cfg.clone();
        let was = cfg.clone();
        cfg.confirm.sleep = false;
        kept.confirm.explorer = false;
        kept.confirm.notes_clear = false;
        kept.also(&was, &cfg);
        assert!(!kept.confirm.sleep && !kept.confirm.explorer && !kept.confirm.notes_clear && kept.confirm.shut_down);
    }

    #[test]
    fn the_tile_of_the_notes_comes_once() {
        let mut c = Config::parse(r#"[bar]
order = ["apps", "pill", "status"]
quick_tiles = ["clipboard", "display"]"#);
        assert_eq!(c.bar.quick_tiles, [QuickTile::Clipboard, QuickTile::Display, QuickTile::Notes]);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        c.bar.toggle_quick_tile(QuickTile::Notes);
        c.bar.show(Island::Notes, false);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()).bar.quick_tiles, [QuickTile::Clipboard, QuickTile::Display]);
    }

    #[test]
    fn quick_tiles_defaults_persists_and_keeps_old_config_intact() {
        let old = Config::parse("[bar]\nedge = \"top\"\n");
        assert_eq!(old.bar.quick_tiles, QuickTile::DEFAULT);

        let mut cfg = old.clone();
        cfg.bar.toggle_quick_tile(QuickTile::Cast);
        cfg.bar.toggle_quick_tile(QuickTile::Clipboard);
        cfg.bar.toggle_quick_tile(QuickTile::TaskManager);
        assert!(!cfg.bar.has_quick_tile(QuickTile::Cast));
        assert!(cfg.bar.has_quick_tile(QuickTile::Clipboard));
        assert!(cfg.bar.has_quick_tile(QuickTile::TaskManager));

        // Dragging reorders tiles, and toggling another tile keeps the custom order intact.
        let last = cfg.bar.quick_tiles.len() - 1;
        cfg.bar.move_quick_tile(last, 0);
        assert_eq!(cfg.bar.quick_tiles[0], QuickTile::TaskManager);
        cfg.bar.toggle_quick_tile(QuickTile::Calculator);
        assert_eq!(cfg.bar.quick_tiles[0], QuickTile::TaskManager);
        assert_eq!(*cfg.bar.quick_tiles.last().unwrap(), QuickTile::Calculator);

        let text = toml::to_string_pretty(&cfg).unwrap();
        let back = Config::parse(&text);
        assert_eq!(back.bar.quick_tiles, cfg.bar.quick_tiles);

        // Duplicates in hand-edited TOML are cleaned up cleanly.
        let dup = Config::parse("[bar]\nquick_tiles = [\"quiet\", \"quiet\", \"clipboard\"]\n");
        assert_eq!(dup.bar.quick_tiles, vec![QuickTile::Quiet, QuickTile::Clipboard]);
    }

    #[test]
    fn game_hold_repairs_and_merges_without_losing_old_settings() {
        let old = Config::parse("[games]\nfullscreen = 'hold-edge'\nstep_aside = false\nexes = ['game.exe']");
        assert_eq!(old.games.hold, 0.3);
        assert_eq!(old.games.fullscreen, FullscreenBar::HoldEdge);
        assert!(!old.games.step_aside);
        assert_eq!(old.games.exes, ["game.exe"]);
        let mut cfg = old.clone();
        for (raw, expected) in [(-1.0, 0.1), (2.1, 2.0), (f32::NAN, 0.3)] {
            cfg.games.hold = raw;
            cfg.repair();
            assert_eq!(cfg.games.hold, expected);
        }
        cfg.games.hold = 1.7;
        let mut kept = Config::default();
        kept.also(&old, &cfg);
        assert_eq!(kept.games.hold, 1.7);
        assert_eq!(kept.games.fullscreen, FullscreenBar::AsNow);
        cfg.also(&old, &Config::default());
        assert_eq!(cfg.games.hold, 1.7);
    }

    #[test]
    fn fullscreen_game_bar_defaults_to_as_now_and_persists() {
        // Old configs with step_aside either true or false keep exact existing defaults.
        let old_off = Config::parse("[games]\nstep_aside = false\nexes = [\"game.exe\"]\n");
        assert!(!old_off.games.step_aside);
        assert_eq!(old_off.games.fullscreen, FullscreenBar::AsNow);
        assert_eq!(old_off.games.exes, vec!["game.exe"]);

        let old_on = Config::parse("[games]\nstep_aside = true\n");
        assert!(old_on.games.step_aside);
        assert_eq!(old_on.games.fullscreen, FullscreenBar::AsNow);

        let mut cfg = old_off.clone();
        cfg.games.fullscreen = FullscreenBar::HoldEdge;
        cfg.games.hold = 1.2;
        let round = Config::parse(&toml::to_string_pretty(&cfg).unwrap());
        assert_eq!(round.games, cfg.games);

        let file = crate::backup::write(&cfg, &Default::default()).unwrap();
        let (restored, _) = crate::backup::read(&file).unwrap();
        assert_eq!(restored.games, cfg.games);

        let mut kept = Config::default();
        let was = cfg.clone();
        cfg.games.step_aside = true;
        kept.also(&was, &cfg);
        assert!(kept.games.step_aside);
        assert_eq!(kept.games.fullscreen, FullscreenBar::AsNow);
    }

    #[test]
    fn music_record_and_album_glass_default_off_and_load_old_config() {
        let old = Config::parse("[bar]\nmusic = \"cover\"\n");
        assert_eq!(old.bar.music, Music::Cover);
        assert!(!old.bar.music_record);
        assert!(!old.bar.music_glass);

        let mut cfg = old;
        cfg.bar.music_record = true;
        cfg.bar.music_glass = true;
        let round = Config::parse(&toml::to_string_pretty(&cfg).unwrap());
        assert!(round.bar.music_record);
        assert!(round.bar.music_glass);
    }

    #[test]
    fn start_menu_hidden_defaults_round_trips_ignores_unknown_and_resets() {
        // Old config without start_menu_hidden enables all 17 Windows items.
        let old = Config::parse("[search]\nfiles = false\nrecent = true\n");
        assert!(!old.search.files);
        assert!(old.search.start_menu_hidden.is_empty());
        assert!(!old.search.has_hidden_start_menu());
        for item in StartMenuItem::ALL {
            assert!(old.search.shows_start_menu(item), "{item:?}");
        }

        // Hiding items, saving, reading back, and backup/restore preserve choices.
        let mut cfg = old;
        cfg.search.set_start_menu(StartMenuItem::EventViewer, false);
        cfg.search.toggle_start_menu(StartMenuItem::Run);
        assert!(cfg.search.has_hidden_start_menu());
        assert!(!cfg.search.shows_start_menu(StartMenuItem::EventViewer));
        assert!(!cfg.search.shows_start_menu(StartMenuItem::Run));
        assert!(cfg.search.shows_start_menu(StartMenuItem::Desktop));

        let round = Config::parse(&toml::to_string_pretty(&cfg).unwrap());
        assert_eq!(round.search.start_menu_hidden, cfg.search.start_menu_hidden);
        let file = crate::backup::write(&cfg, &Default::default()).unwrap();
        let (restored, _) = crate::backup::read(&file).unwrap();
        assert_eq!(restored.search.start_menu_hidden, cfg.search.start_menu_hidden);

        // Unknown names and duplicates in config.toml do not break loading.
        let with_unknown = Config::parse(
            "[search]\nfiles = false\nstart_menu_hidden = [\"run\", \"future-unknown-item\", \"run\", \"\"]\n",
        );
        assert!(!with_unknown.search.files);
        assert!(!with_unknown.search.shows_start_menu(StartMenuItem::Run));
        assert!(with_unknown.search.shows_start_menu(StartMenuItem::Desktop));
        assert_eq!(with_unknown.search.start_menu_hidden, vec!["run", "future-unknown-item"]);

        // Reset restores all 17 items.
        cfg.search.reset_start_menu();
        assert!(!cfg.search.has_hidden_start_menu());
        assert!(StartMenuItem::ALL.iter().all(|&i| cfg.search.shows_start_menu(i)));
    }

    #[test]
    fn gpu_island_defaults_off_preserves_old_configs_and_persists() {
        use Island::*;
        // Fresh default config has Gpu in order next to Cpu, hidden by default, and bar.gpu = "both".
        let mut fresh = Config::default();
        assert!(!fresh.bar.shows(Gpu));
        assert_eq!(fresh.bar.gpu, GpuShows::Both);
        assert!(fresh.bar.order.windows(2).any(|w| w == [Cpu, Gpu]));
        assert_eq!(Config::parse(&toml::to_string_pretty(&fresh).unwrap()), fresh);

        // Old config with explicit order: Gpu does NOT appear on its own, order and hidden stay untouched.
        let mut old = Config::parse(r#"[bar]
order = ["disk", "memory", "cpu", "language", "sound", "discord", "status", "pill", "apps", "notes"]
hidden = ["disk"]"#);
        assert!(!old.bar.shows(Gpu));
        assert!(!old.bar.order.contains(&Gpu));
        assert_eq!(old.bar.hidden, [Disk]);
        assert_eq!(old.bar.gpu, GpuShows::Both);

        // Old config with hidden only (no order) also keeps Gpu hidden.
        let hidden_only = Config::parse("[bar]\nhidden = [\"disk\"]\n");
        assert!(!hidden_only.bar.shows(Gpu));
        assert!(!hidden_only.bar.shows(Disk));

        // Enabling Gpu on fresh config restores it right after Cpu; enabling on old config turns it on.
        fresh.bar.show(Gpu, true);
        assert!(fresh.bar.shows(Gpu));
        assert!(fresh.bar.shown().windows(2).any(|w| w == [Cpu, Gpu]));

        old.bar.show(Gpu, true);
        assert!(old.bar.shows(Gpu));
        old.bar.gpu = GpuShows::Load;
        let text = toml::to_string_pretty(&old).unwrap();
        assert!(text.contains("gpu = \"load\""));
        let round = Config::parse(&text);
        assert!(round.bar.shows(Gpu));
        assert_eq!(round.bar.gpu, GpuShows::Load);

        // Backup/restore file keeps Island::Gpu and bar.gpu.
        old.bar.gpu = GpuShows::Heat;
        let file = crate::backup::write(&old, &Default::default()).unwrap();
        let (restored, _) = crate::backup::read(&file).unwrap();
        assert_eq!(restored.bar.gpu, GpuShows::Heat);
        assert!(restored.bar.shows(Gpu));
        assert_eq!(restored.bar.order, old.bar.order);

        // Config::also merges bar.gpu cleanly.
        let mut kept = Config::default();
        let was = old.clone();
        old.bar.gpu = GpuShows::Load;
        kept.also(&was, &old);
        assert_eq!(kept.bar.gpu, GpuShows::Load);
        assert!(!kept.bar.shows(Gpu));
    }
}
