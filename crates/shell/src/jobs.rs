//! Work done away from the interface: files, network, pictures. Each job sends its result back.
use smooth_core::agents::Agent;
use smooth_core::color::Color;
use smooth_core::date::{self, Date};
use smooth_core::feeds::{self, Town, Weather};
use smooth_core::i18n::tr;
use smooth_core::ics::{self, Event};
use smooth_core::removal::Remove;
use smooth_core::stash::{is_shot, Picture, StashKind};
use smooth_core::usage::{self, Plan};
use smooth_platform as os;
use smooth_platform::image::Pixels;
use smooth_platform::util::{data_dir, hwnd, thread, to_local};
use smooth_platform::Post;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub mod ocr;

/// Everything that arrives from other threads.
pub enum Msg {
    /// A mouse button went down somewhere while something of ours is open.
    Click(crate::clicks::Click),
    Key(os::keys::Key),
    RemoteKey((os::keys::Key, u64)),
    Helper(Arc<AtomicBool>, crate::helper::Event),
    Track(Option<os::media::Track>),
    Players(Vec<os::media::Player>),
    Levels([f32; os::audio::BANDS]),
    Sound(os::audio::Sound),
    AppVolume(os::audio::Stepped),
    Net(os::net::Net),
    Screens(Vec<os::power::Screen>),
    Power(Option<os::power::Mode>, Vec<os::power::Plan>),
    InUse(os::privacy::InUse),
    Notes(os::notify::Event),
    Tray(os::tray::Event),
    TaskbarGap(bool),
    Discord(crate::discord::Event),
    Windows(os::wins::Change),
    Placed(Option<u64>, isize, Option<bool>),
    Stats(os::stats::Stats, Option<Vec<os::stats::Process>>, Option<Option<os::gpu::Gpu>>),
    Copied(Copied),
    Recognized(ocr::Answer),
    CopiedText(ocr::TextReply),
    /// The pointer moves with something dragged out of the stash.
    Dragged,
    DropFailed,
    /// It has been let go; `true` when somebody took it.
    Taken(bool),
    Icon(String, Option<Pixels>),
    /// The id and the name of an app that is gone, or what went wrong.
    Uninstalled(String, String, Result<(), String>),
    Apps(Vec<os::apps::App>),
    /// Installed apps changed on this computer.
    AppsChanged,
    /// What is pinned to the Windows taskbar.
    Pins(Vec<smooth_core::tasks::Shortcut>),
    Name(String, String),
    Recent(Vec<(String, String)>),
    Files(String, Vec<os::files::Hit>),
    RecentFiles(Vec<(String, Option<os::files::Hit>)>),
    Folder(String, bool, Vec<os::files::Entry>),
    Weather(Option<Weather>),
    Downloads(Vec<os::downloads::Download>),
    Devices(os::devices::Snapshot),
    Towns(Vec<Town>),
    /// Places with a time zone.
    Places(Vec<Town>),
    Events(u64, Vec<Event>),
    Github(Vec<(Date, u8, u32)>),
    Limits(Vec<Plan>, Found),
    Release(crate::update::Answer),
    /// How much of the new version is here, 0–1.
    Fetched(f32),
    /// It is in place, or what went wrong.
    Updated(Result<(), String>),
    /// The threads of T3 Code, if they could be read.
    Agents(Option<Vec<Agent>>),
    /// A small picture of the desktop, its colour, and blurred ones for glass, by screen.
    /// Small, its accent, the two colours it has most of, and blurred for each screen.
    Wallpaper(Pixels, Option<Color>, [Color; 2], Vec<(isize, Pixels)>),
    Wallpapers(Vec<String>),
    ChosenIcon(String, String),
    ChosenFolder(Option<String>),
    SettingsFile(SettingsFile),
    /// Colour under the pointer while picking; `true` when it was clicked.
    Picked(crate::pick::Target, Option<(Color, i32, i32, bool)>),
}

/// A way back to the interface's thread, which it wakes up.
#[derive(Clone)]
pub struct Link {
    tx: Sender<Msg>,
    host: isize,
    woken: Arc<AtomicBool>,
}
impl Link {
    pub fn new(host: isize) -> (Link, Receiver<Msg>) {
        let (tx, rx) = channel();
        (Link { tx, host, woken: Default::default() }, rx)
    }
    pub fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
        // One wake-up is enough for any number of messages.
        if !self.woken.swap(true, SeqCst) {
            unsafe {
                let _ = PostMessageW(Some(hwnd(self.host)), crate::win::WAKE, WPARAM(0), LPARAM(0));
            }
        }
    }
    /// Call before reading the messages.
    pub fn awake(&self) {
        self.woken.store(false, SeqCst);
    }
    pub fn post<T: 'static>(&self, wrap: fn(T) -> Msg) -> Post<T> {
        let me = Mutex::new(self.clone());
        Arc::new(move |v| me.lock().unwrap().send(wrap(v)))
    }
}

/// One detached worker per window. Keep all synchronous placement steps on that worker.
pub fn place(link: &Link, run: Option<u64>, hwnd: isize, target: Option<(isize, [f32; 4], bool)>) {
    use windows::Win32::UI::HiDpi::*;
    // Release the HWND even if the worker could not start.
    struct Reply(Link, Option<u64>, isize, Option<bool>);
    impl Drop for Reply {
        fn drop(&mut self) {
            self.0.send(Msg::Placed(self.1, self.2, self.3));
        }
    }
    let reply = Reply(link.clone(), run, hwnd, None);
    let dpi = unsafe { GetThreadDpiAwarenessContext() }.0 as isize;
    thread("place-window", move || {
        let mut reply = reply;
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT(dpi as _)) };
        reply.3 = Some(match target {
            Some((monitor, frac, maximized)) => os::wins::place_on(hwnd, monitor, frac, maximized, false),
            None => {
                os::wins::restore(hwnd);
                true
            }
        });
    });
}

/// Loads pictures. Windows takes some 35 ms for one icon of a store app, hence several threads.
pub struct Loader(Sender<String>);
impl Loader {
    pub fn new(link: &Link) -> Loader {
        let (tx, rx) = channel::<String>();
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..4 {
            let (rx, link) = (rx.clone(), link.clone());
            thread("pictures", move || loop {
                let Ok(key) = rx.lock().unwrap().recv() else { return };
                let p = crate::icons::load(&key);
                link.send(Msg::Icon(key, p));
            });
        }
        Loader(tx)
    }
    #[cfg(test)]
    pub fn dummy() -> Loader {
        Loader(channel().0)
    }
    pub fn load(&self, key: String) {
        let _ = self.0.send(key);
    }
}

pub struct Copied {
    pub kind: StashKind,
    pub picture: Option<Picture>,
    /// A small version of a screenshot, to show at once.
    pub small: Option<Pixels>,
}

/// Reads what was copied, when told that something was. Programs may take their time to hand it over,
/// and a big picture takes a while to save.
pub fn clips(link: &Link) -> Sender<()> {
    let (tx, rx) = channel::<()>();
    let link = link.clone();
    thread("clipboard", move || {
        let mut sequence = 0;
        while rx.recv().is_ok() {
            // Of several in a row only the last is still there.
            while rx.try_recv().is_ok() {}
            // What we copied ourselves is already where it belongs.
            if os::clipboard::owner() == link.host {
                continue;
            }
            // Asked first: the program may be gone once its picture has been read.
            let from = os::clipboard::owner_program().unwrap_or_default();
            let plain = |kind| Some(Copied { kind, picture: None, small: None });
            let c = os::clipboard::read_changed(0, &mut sequence).and_then(|c| match c {
                os::clipboard::Clip::Text(t) => plain(StashKind::Text(t)),
                os::clipboard::Clip::Files(f) => plain(StashKind::Files(f)),
                os::clipboard::Clip::Image(p) => keep_picture(&p, None, &from),
                os::clipboard::Clip::Png(b) => keep_picture(&os::image::decode(&b, 0).ok()?, Some(&b), &from),
            });
            if let Some(c) = c {
                link.send(Msg::Copied(c));
            }
        }
    });
    tx
}
/// The longer side of a picture that is looked at closely.
pub const BIG: u32 = 720;
/// Save a picture that was copied. It gets a name that says something wherever it is dragged to, in a
/// folder of its own.
fn keep_picture(p: &Pixels, png: Option<&[u8]>, from: &str) -> Option<Copied> {
    let shot = is_shot(from, os::keys::since_snip());
    let dir = data_dir().join("stash");
    // The same picture gets the same name, so copying it twice keeps it once.
    let sum = p.bgra.as_chunks::<8>().0.iter().fold(p.w as u64 * 31 + p.h as u64, |h, c| (h.rotate_left(5) ^ u64::from_le_bytes(*c)).wrapping_mul(0x517c_c1b7_2722_0a95));
    let own = dir.join(format!("{sum:016x}"));
    // Versions before 0.4 had no folders.
    let old = own.with_extension("png");
    let there = || std::fs::read_dir(&own).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "png"));
    let path = match Some(old).filter(|o| o.exists()).or_else(there) {
        Some(p) => p,
        None => {
            std::fs::create_dir_all(&own).ok()?;
            let what = if shot { tr("Screenshot") } else { tr("Picture") };
            let path = own.join(format!("{what} {}.png", date::stamp(os::util::local_now())));
            match png {
                Some(b) => smooth_core::store::write_atomic(&path, b).ok()?,
                None => os::image::save_png(&path, p).ok()?,
            }
            path
        }
    };
    let k = (BIG as f32 / p.w.max(p.h) as f32).min(1.0);
    Some(Copied {
        picture: Some(Picture { w: p.w, h: p.h, bytes: path.metadata().map_or(0, |m| m.len()), shot }),
        small: shot.then(|| p.shrink((p.w as f32 * k) as u32, (p.h as f32 * k) as u32)),
        kind: StashKind::Image(path.to_string_lossy().into_owned()),
    })
}

pub fn downloads(link: &Link, folder: String) -> Sender<()> {
    let (tx, rx) = channel();
    let link = link.clone();
    thread("downloads", move || {
        let mut sampler = os::downloads::Sampler::default();
        while rx.recv().is_ok() {
            link.send(Msg::Downloads(sampler.sample(&folder)));
        }
    });
    tx
}

/// Reads peripheral battery levels on a worker thread when requested (at most once per minute).
pub fn devices(link: &Link) -> Sender<()> {
    let (tx, rx) = channel();
    let link = link.clone();
    thread("devices", move || {
        while rx.recv().is_ok() {
            while rx.try_recv().is_ok() {}
            link.send(Msg::Devices(os::devices::sample()));
        }
    });
    tx
}

/// What the stats worker should measure on this tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StatsAsk {
    pub top: Option<os::stats::Top>,
    pub gpu: bool,
}

/// Measures the computer when asked, and which programs take the most of it.
pub fn stats(link: &Link) -> Sender<StatsAsk> {
    let (tx, rx) = channel::<StatsAsk>();
    let link = link.clone();
    thread("stats", move || {
        let mut s = os::stats::Sampler::default();
        let mut g = os::gpu::Sampler::default();
        while let Ok(mut ask) = rx.recv() {
            while let Ok(next) = rx.try_recv() {
                ask = next;
            }
            let now = s.sample();
            let gpu = ask.gpu.then(|| g.read());
            link.send(Msg::Stats(now, ask.top.map(|by| s.top(6, by)), gpu));
        }
    });
    tx
}

static APPS: AtomicU64 = AtomicU64::new(0);
pub fn apps(link: &Link) {
    let link = link.clone();
    let turn = APPS.fetch_add(1, SeqCst) + 1;
    thread("apps", move || {
        // Quick to read, so the bar does not wait for the list of apps to have its pins.
        link.send(Msg::Pins(os::apps::taskbar_pins()));
        let mut v = os::apps::installed();
        for g in os::apps::steam() {
            // Steam puts shortcuts of its own into the Start menu.
            let title = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
            if !v.iter().any(|a| a.id == g.id || a.target == g.id || title(&a.name) == title(&g.name)) {
                v.push(g);
            }
        }
        v.sort_by_key(|a| a.name.chars().flat_map(|c| smooth_core::search::fold(c).to_lowercase()).collect::<String>());
        // A newer scan has started in the meantime.
        if APPS.load(SeqCst) == turn {
            link.send(Msg::Apps(v));
        }
    });
}
/// Remove an app, and tell when it is gone. An uninstaller asks questions and starts others to do the
/// work, so what counts is the list of Windows. After ten minutes nobody waits any more.
pub fn uninstall(link: &Link, a: os::apps::App) {
    let link = link.clone();
    thread("uninstall", move || {
        let there = || match &a.remove {
            Remove::Entry(e) => os::apps::listed(e),
            Remove::Steam(_) => os::apps::steam().iter().any(|g| g.id == a.id),
            _ => false,
        };
        let done = match os::apps::uninstall(&a.remove) {
            Ok(false) => return,
            Ok(true) => {
                let mut turns = 0;
                while there() {
                    turns += 1;
                    if turns > 300 {
                        return;
                    }
                    std::thread::sleep(Duration::from_secs(2));
                }
                Ok(())
            }
            Err(e) => Err(e),
        };
        link.send(Msg::Uninstalled(a.id, a.name, done));
    });
}
pub fn describe(link: &Link, exe: String) {
    let link = link.clone();
    thread("name", move || {
        let name = os::wins::describe(&exe);
        link.send(Msg::Name(exe, name));
    });
}
pub fn recent(link: &Link) {
    let link = link.clone();
    thread("recent", move || link.send(Msg::Recent(os::apps::recent(6))));
}
pub fn wallpapers(link: &Link) {
    let link = link.clone();
    thread("wallpapers", move || link.send(Msg::Wallpapers(os::wallpaper::choices(60))));
}

static FOLDER_TURN: AtomicU64 = AtomicU64::new(0);
/// Reads the contents of a folder for the bar's folder popup away from the UI thread.
pub fn folder(link: &Link, path: String) {
    let link = link.clone();
    let turn = FOLDER_TURN.fetch_add(1, SeqCst) + 1;
    thread("folder", move || {
        let (exists, items) = os::files::list_dir(&path, 120);
        if FOLDER_TURN.load(SeqCst) == turn {
            link.send(Msg::Folder(path, exists, items));
        }
    });
}

static RECENT_TURN: AtomicU64 = AtomicU64::new(0);
pub fn recent_files(link: &Link, history: &smooth_core::search::SearchHistory) {
    let turn = RECENT_TURN.fetch_add(1, SeqCst) + 1;
    let paths: Vec<_> = history.recent().iter().filter_map(|r| r.key.strip_prefix("file:").map(str::to_owned)).collect();
    if paths.is_empty() {
        return;
    }
    let link = link.clone();
    thread("recent-files", move || {
        let mut checked = Vec::new();
        for path in paths {
            if RECENT_TURN.load(SeqCst) != turn {
                return;
            }
            if let Ok(file) = os::files::recent_file(&path) {
                checked.push((format!("file:{path}"), file));
            }
        }
        if RECENT_TURN.load(SeqCst) == turn {
            link.send(Msg::RecentFiles(checked));
        }
    });
}

static QUERY: AtomicU64 = AtomicU64::new(0);
pub fn files(link: &Link, query: String) {
    let link = link.clone();
    let turn = QUERY.fetch_add(1, SeqCst) + 1;
    thread("files", move || {
        const MAX: usize = 8;
        // Something else may be typed in the meantime.
        let current = || QUERY.load(SeqCst) == turn;
        let mut hits = os::files::search(&query, MAX).unwrap_or_default();
        if current() {
            link.send(Msg::Files(query.clone(), hits.clone()));
        }
        if hits.len() < MAX && current() {
            let more = os::files::elsewhere(&query, MAX - hits.len());
            if !more.is_empty() && current() {
                hits.extend(more);
                link.send(Msg::Files(query, hits));
            }
        }
    });
}

pub fn weather(link: &Link, t: &Town) {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.3}&longitude={:.3}&current=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code,is_day&hourly=temperature_2m,weather_code,precipitation_probability&daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=7",
        t.lat, t.lon
    );
    let link = link.clone();
    thread("weather", move || link.send(Msg::Weather(os::web::get(&url).ok().and_then(|j| feeds::weather(&j)))));
}
pub fn towns(link: &Link, name: &str) {
    find(link, name, 6, Msg::Towns);
}
/// Countries and towns, for the second clock.
pub fn places(link: &Link, name: &str) {
    find(link, name, 10, |v| Msg::Places(feeds::places(v)));
}
fn find(link: &Link, name: &str, count: usize, msg: fn(Vec<Town>) -> Msg) {
    let lang = if smooth_core::i18n::russian() { "ru" } else { "en" };
    let url = format!("https://geocoding-api.open-meteo.com/v1/search?count={count}&language={lang}&name={}", smooth_core::search::encode(name));
    let link = link.clone();
    thread("towns", move || link.send(msg(os::web::get(&url).map(|j| feeds::towns(&j)).unwrap_or_default())));
}
/// Calendars from last year to next year; a calendar that cannot be fetched keeps its last copy.
pub fn calendars(link: &Link, urls: Vec<String>, generation: u64) {
    let link = link.clone();
    thread("calendars", move || {
        let today = Date::of(os::util::local_now());
        let dir = data_dir().join("calendars");
        let _ = std::fs::create_dir_all(&dir);
        let mut all = vec![];
        for u in &urls {
            let copy = dir.join(format!("{:016x}.ics", hash(u)));
            let text = match os::web::get(u) {
                Ok(t) if t.contains("BEGIN:VCALENDAR") => {
                    let _ = smooth_core::store::write_atomic(&copy, t.as_bytes());
                    t
                }
                _ => std::fs::read_to_string(&copy).unwrap_or_default(),
            };
            all.extend(ics::events(&text, today.add(-60), today.add(370), &to_local));
        }
        all.sort_by_key(|e| e.start);
        link.send(Msg::Events(generation, all));
    });
}
fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}
pub enum Change {
    Mode(os::power::Mode),
    Plan(u128),
}
/// How the computer uses power, after changing it if there is something to change. Windows takes a sixth of
/// a second to name the mode, and nobody should wait for that with a panel half open.
pub fn power(link: &Link, change: Option<Change>) {
    // One after the other, so that an old answer never comes last.
    static TURN: Mutex<()> = Mutex::new(());
    let link = link.clone();
    thread("power", move || {
        let _turn = TURN.lock();
        match change {
            Some(Change::Mode(m)) => {
                os::power::set_mode(m);
            }
            Some(Change::Plan(id)) => {
                os::power::set_plan(id);
            }
            None => {}
        }
        link.send(Msg::Power(os::power::mode(), os::power::plans()));
    });
}

pub fn github(link: &Link, user: &str) {
    if user.is_empty() || !user.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return;
    }
    let url = format!("https://github.com/users/{user}/contributions");
    let link = link.clone();
    thread("github", move || {
        if let Ok(t) = os::web::get(&url) {
            link.send(Msg::Github(feeds::contributions(&t)));
        }
    });
}

/// Where the status line command leaves what Claude Code told it.
pub fn claude_file() -> PathBuf {
    data_dir().join("claude.json")
}
fn age(p: &std::path::Path) -> Option<i64> {
    Some(p.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64)
}
/// What the search for limits came upon.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// Accounts T3 Code knows; `None` when it is not on this PC.
    pub t3: Option<usize>,
    /// Accounts in each source of one's own.
    pub own: Vec<usize>,
}

/// Where T3 Code keeps the state of its providers, one file for each.
fn t3_files() -> Option<Vec<PathBuf>> {
    let dir = std::fs::read_dir(os::agents::root()?.join("caches")).ok()?;
    let mut v: Vec<_> = dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    v.sort();
    Some(v)
}
pub fn agents(link: &Link) {
    let link = link.clone();
    thread("agents", move || {
        let rows = os::agents::root().and_then(|r| os::agents::read(&r));
        link.send(Msg::Agents(rows.map(|r| smooth_core::agents::agents(&r))));
    });
}
/// Reads the limits the tools left on this computer, and whatever else the settings name.
pub fn limits(link: &Link, cfg: &smooth_core::config::Ai) {
    let (link, cfg) = (link.clone(), cfg.clone());
    thread("limits", move || {
        let f = claude_file();
        let mut all: Vec<Plan> = std::fs::read_to_string(&f).ok().and_then(|t| usage::claude(&t, age(&f)?)).into_iter().collect();
        all.extend(claude_usage());
        if cfg.codex {
            all.extend(codex_live().or_else(codex));
        }
        let files = t3_files();
        let mut t3: Vec<Plan> = files.iter().flatten().filter_map(|f| usage::t3(&std::fs::read_to_string(f).ok()?)).collect();
        // It reads all accounts together, so one that stayed behind was removed there.
        let newest = t3.iter().map(|p| p.seen).max().unwrap_or(0);
        t3.retain(|p| p.seen > newest - 86400);
        let mut found = Found { t3: files.map(|_| t3.len()), own: vec![] };
        if cfg.t3 {
            all.extend(t3);
        }
        for s in &cfg.sources {
            let own = match s.starts_with("https://") {
                true => usage::own(&fetched(s), s, os::util::now()),
                false => std::fs::read_to_string(s).map(|t| usage::own(&t, s, age(s.as_ref()).unwrap_or(0))).unwrap_or_default(),
            };
            found.own.push(own.len());
            all.extend(own);
        }
        all = usage::merge(all);
        // Claude and Codex first, accounts of one service together.
        let maker: Vec<String> = all.iter().map(|p| p.maker.clone()).collect();
        all.sort_by_key(|p| match p.id.as_str() {
            "claude" => 0,
            "codex" => 1,
            _ => 2 + maker.iter().position(|m| *m == p.maker).unwrap_or(0),
        });
        link.send(Msg::Limits(all, found));
    });
}
/// A page, asked for at most every five minutes.
fn fetched(url: &str) -> String {
    static KEPT: Mutex<Vec<(String, Instant, String)>> = Mutex::new(vec![]);
    let mut kept = KEPT.lock().unwrap();
    if let Some(k) = kept.iter().find(|k| k.0 == url && k.1.elapsed().as_secs() < 290) {
        return k.2.clone();
    }
    let text = os::web::get(url).unwrap_or_default();
    kept.retain(|k| k.0 != url);
    kept.push((url.into(), Instant::now(), text.clone()));
    text
}
/// Claude Code on this computer, if it is installed where its installer puts it.
pub fn claude_exe() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(r".local\bin\claude.exe")).filter(|p| p.is_file())
}
/// Uses Claude Code's cache first, then asks Claude itself at most every five minutes.
fn claude_usage() -> Option<Plan> {
    static KEPT: Mutex<(Option<Instant>, Option<Plan>)> = Mutex::new((None, None));
    let mut kept = KEPT.lock().unwrap();
    let cache = std::env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|dir| !dir.is_empty())
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(|dir| PathBuf::from(dir).join(".claude.json"))
        .and_then(|path| std::fs::File::open(path).ok())
        .and_then(|file| usage::claude_cache(std::io::BufReader::new(file)));
    if let Some(p) = cache.as_ref().and_then(|cache| cache.fresh(unix_ms())) {
        return Some(p);
    }
    if !kept.0.is_some_and(|t| t.elapsed().as_secs() < 290) {
        kept.0 = Some(Instant::now());
        if let Some(p) = claude_exe().and_then(run_usage).and_then(|t| {
            let now = os::util::local_now();
            usage::claude_report(&t, now, now - os::util::now())
        }) {
            kept.1 = Some(p.clone());
            return Some(p);
        }
    }
    match cache {
        Some(cache) => cache.fallback(unix_ms(), kept.1.clone()),
        None => kept.1.clone(),
    }
}
fn unix_ms() -> i64 {
    std::time::UNIX_EPOCH.elapsed().map_or(0, |t| t.as_millis() as i64)
}
fn run_usage(exe: PathBuf) -> Option<String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const NO_WINDOW: u32 = 0x0800_0000;
    let mut c = Command::new(exe);
    c.args(["-p", "/usage", "--strict-mcp-config", "--no-session-persistence"]).current_dir(data_dir()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(NO_WINDOW);
    // Started from inside another Claude it would take that one's place for its own.
    for (k, _) in std::env::vars_os() {
        let name = k.to_string_lossy().to_uppercase();
        if (name.starts_with("CLAUDE") || name.starts_with("ANTHROPIC")) && name != "CLAUDE_CONFIG_DIR" {
            c.env_remove(k);
        }
    }
    let mut child = c.spawn().ok()?;
    let start = Instant::now();
    while child.try_wait().ok()?.is_none() {
        if start.elapsed().as_secs() > 40 {
            let _ = child.kill();
            return None;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let out = child.wait_with_output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}
/// Asks Codex itself, at most every five minutes: what its session files hold can be old.
fn codex_live() -> Option<Plan> {
    static KEPT: Mutex<(Option<Instant>, Option<Plan>, Option<(PathBuf, i64)>)> = Mutex::new((None, None, None));
    let identity = codex_home().map(|dir| (dir.clone(), age(&dir.join("auth.json")).unwrap_or_default()));
    let mut kept = KEPT.lock().unwrap();
    if kept.2 == identity && kept.0.is_some_and(|t| t.elapsed().as_secs() < 290) {
        return kept.1.clone();
    }
    kept.0 = Some(Instant::now());
    // No answer this time: what the same account had is still better than nothing.
    if kept.2 != identity {
        kept.1 = None;
    }
    kept.2 = identity;
    if let Some(p) = ask_codex().and_then(|limits| usage::codex(&format!("{{\"rate_limits\":{limits}}}"), os::util::now())) {
        kept.1 = Some(p);
    }
    kept.1.clone()
}
/// The `rateLimits` of the account, as the app server of the npm installation tells them.
fn ask_codex() -> Option<serde_json::Value> {
    use std::io::{BufRead, BufReader, Write};
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const NO_WINDOW: u32 = 0x0800_0000;
    let exe = PathBuf::from(std::env::var_os("APPDATA")?).join(r"npm\node_modules\@openai\codex\node_modules\@openai\codex-win32-x64\vendor\x86_64-pc-windows-msvc\bin\codex.exe");
    let mut c = Command::new(exe);
    c.arg("app-server").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(NO_WINDOW);
    // It does not look at the proxy of Windows, and started from the desktop it has none of its own.
    if let Some(p) = ai_proxy() {
        c.env("HTTPS_PROXY", &p).env("HTTP_PROXY", &p);
    }
    let mut child = c.spawn().ok()?;
    let ask = |child: &mut std::process::Child| {
        let (tx, rx) = std::sync::mpsc::channel();
        let out = child.stdout.take()?;
        std::thread::spawn(move || BufReader::new(out).lines().map_while(Result::ok).try_for_each(|l| tx.send(l)));
        let input = child.stdin.as_mut()?;
        let answer = |id: u64| loop {
            let line = rx.recv_timeout(Duration::from_secs(30)).ok()?;
            let v: serde_json::Value = serde_json::from_str(&line).ok()?;
            if v.get("id").and_then(serde_json::Value::as_u64) == Some(id) {
                return Some(v);
            }
        };
        writeln!(input, r#"{{"id":1,"method":"initialize","params":{{"clientInfo":{{"name":"smooth","title":"Smooth","version":"1"}}}}}}"#).ok()?;
        answer(1)?;
        writeln!(input, r#"{{"method":"initialized"}}"#).ok()?;
        writeln!(input, r#"{{"id":2,"method":"account/rateLimits/read"}}"#).ok()?;
        let response = answer(2)?;
        response.pointer("/result/rateLimitsByLimitId/codex").filter(|v| v.is_object()).or_else(|| response.pointer("/result/rateLimits")).cloned()
    };
    let limits = ask(&mut child);
    let _ = child.kill();
    let _ = child.wait();
    limits
}
/// The proxy Claude Code is told to use, if any.
fn ai_proxy() -> Option<String> {
    let f = PathBuf::from(std::env::var_os("USERPROFILE")?).join(r".claude\settings.json");
    let v: serde_json::Value = serde_json::from_str(std::fs::read_to_string(f).ok()?.trim_start_matches('\u{feff}')).ok()?;
    v.pointer("/env/HTTPS_PROXY")?.as_str().map(String::from)
}
fn codex_home() -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME").map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".codex")))
}
fn codex() -> Option<Plan> {
    use std::io::{Read, Seek, SeekFrom};
    let home = codex_home()?;
    let root = home.join("sessions");
    // Only metadata, never credentials. Do not mix in sessions from before the last sign-in.
    let login = age(&home.join("auth.json")).unwrap_or_default();
    // Year, month, day: the newest folders are the last ones by name.
    let newest = |p: &PathBuf| {
        let mut v: Vec<PathBuf> = std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect();
        v.sort();
        v.reverse();
        v
    };
    let days = newest(&root).into_iter().take(2).flat_map(|y| newest(&y).into_iter().take(2)).flat_map(|m| newest(&m).into_iter().take(4));
    let mut files: Vec<_> = days.take(6).flat_map(|d| newest(&d)).filter_map(|f| Some((age(&f)?, f))).collect();
    files.retain(|(at, p)| *at >= login && p.extension().is_some_and(|e| e == "jsonl"));
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    files.iter().take(20).find_map(|(at, f)| {
        // The limits are repeated all the time, so the end of the file is enough.
        let mut f = std::fs::File::open(f).ok()?;
        let len = f.metadata().ok()?.len();
        f.seek(SeekFrom::Start(len.saturating_sub(512 << 10))).ok()?;
        let mut b = vec![];
        f.read_to_end(&mut b).ok()?;
        usage::codex(&String::from_utf8_lossy(&b), *at)
    })
}

/// `screens`: the ones that need a blurred picture, as id, x, y, width, height.
pub fn wallpaper(link: &Link, main: (i32, i32), screens: Vec<(isize, i32, i32, i32, i32)>) {
    let link = link.clone();
    thread("wallpaper", move || {
        let small = os::wallpaper::pixels(&os::wallpaper::current(main.0, main.1), 320, 180);
        let rgba = small.rgba();
        let (accent, pair) = (smooth_core::color::accent(&rgba), smooth_core::color::pair(&rgba));
        let blurred = screens
            .into_iter()
            .map(|(id, x, y, w, h)| {
                let mut p = os::wallpaper::pixels(&os::wallpaper::current(x + w / 2, y + h / 2), (w / 8).max(1) as u32, (h / 8).max(1) as u32);
                p.blur(9);
                (id, p)
            })
            .collect();
        link.send(Msg::Wallpaper(small, accent, pair, blurred));
    });
}

/// What has become of the file with all settings.
pub enum SettingsFile {
    /// None was chosen.
    Left,
    /// Where it is now, or `None` if it could not be written.
    Saved(Option<String>),
    /// What is in it, or `None` if it could not be read.
    Loaded(Option<String>),
}
/// Let the user choose where `text` goes, or without one which file to load.
pub fn settings_file(link: &Link, text: Option<(String, String)>) {
    let link = link.clone();
    thread("settings file", move || {
        let path = crate::pick::settings(text.as_ref().map(|t| t.0.as_str()));
        link.send(Msg::SettingsFile(match (path, text) {
            (None, _) => SettingsFile::Left,
            (Some(p), Some((_, text))) => SettingsFile::Saved(write_settings(&p, &text).then_some(p)),
            (Some(p), None) => SettingsFile::Loaded(read_settings(&p)),
        }));
    });
}
/// Whether all of it is on the disk now.
pub fn write_settings(path: &str, text: &str) -> bool {
    std::fs::write(path, text).is_ok() && std::fs::read(path).is_ok_and(|b| b == text.as_bytes())
}
pub fn read_settings(path: &str) -> Option<String> {
    // Somebody may choose a film.
    (std::fs::metadata(path).ok()?.len() < 64 << 20).then_some(())?;
    String::from_utf8(std::fs::read(path).ok()?).ok()
}

/// Let the user choose a picture for an app.
pub fn choose_icon(link: &Link, id: String) {
    let link = link.clone();
    thread("icon", move || {
        if let Some(p) = crate::pick::file() {
            link.send(Msg::ChosenIcon(id, p));
        }
    });
}

/// Let the user choose a folder to show on the bar.
pub fn choose_folder(link: &Link) {
    let link = link.clone();
    thread("folder pick", move || {
        link.send(Msg::ChosenFolder(crate::pick::folder()));
    });
}
