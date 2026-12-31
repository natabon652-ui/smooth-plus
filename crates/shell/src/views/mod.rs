//! What each piece of glass shows. Views only read the state; clicking returns an `Act`.
pub mod bar;
pub mod clips;
pub mod notes;
pub mod home;
pub mod menu;
pub mod quick;
pub mod settings;
pub mod sky;
pub mod start;
pub mod switcher;
pub mod update;
pub mod welcome;
pub mod widgets;

use crate::state::*;
use crate::ui::{Ctx, Ui};
use smooth_compose::painter::Shared;

/// Parts of the state. A view is painted again only when one of its parts changed.
pub mod topic {
    pub const CLOCK: u32 = 1;
    pub const MEDIA: u32 = 1 << 1;
    pub const SOUND: u32 = 1 << 2;
    pub const NET: u32 = 1 << 3;
    pub const POWER: u32 = 1 << 4;
    pub const STATS: u32 = 1 << 5;
    pub const APPS: u32 = 1 << 6;
    pub const ICONS: u32 = 1 << 7;
    pub const NOTES: u32 = 1 << 8;
    pub const TRAY: u32 = 1 << 9;
    pub const WEATHER: u32 = 1 << 10;
    pub const AGENDA: u32 = 1 << 11;
    pub const LISTS: u32 = 1 << 12;
    pub const TIMER: u32 = 1 << 13;
    pub const SEARCH: u32 = 1 << 14;
    pub const LIMITS: u32 = 1 << 15;
    pub const GITHUB: u32 = 1 << 16;
    pub const SCREEN: u32 = 1 << 17;
    pub const WALL: u32 = 1 << 18;
    pub const EDIT: u32 = 1 << 19;
    pub const PRIVACY: u32 = 1 << 20;
    pub const PILL: u32 = 1 << 21;
    pub const VIEW: u32 = 1 << 22;
    pub const UPDATE: u32 = 1 << 23;
    pub const PLAYERS: u32 = 1 << 24;
    pub const TYPING: u32 = 1 << 25;
    /// Change the floating hint without repainting the settings window.
    pub const SETTINGS_TIP: u32 = 1 << 26;
    pub const DOWNLOADS: u32 = 1 << 27;
    pub const DISCORD: u32 = 1 << 29;
    pub const DISCORD_TIME: u32 = 1 << 30;
    pub const MARKS: u32 = 1 << 31;
    pub const DEVICES: u32 = 1 << 28;
    /// What comes in by itself now and then, not many times a second.
    pub const NEWS: u32 = NET | POWER | NOTES | WEATHER | AGENDA | LISTS | LIMITS | GITHUB | PLAYERS | DOWNLOADS | DEVICES | DISCORD;
    pub const ALL: u32 = u32::MAX;
}

/// What a surface is called, for those who cannot see it.
pub fn title(st: &State, w: &What) -> String {
    use smooth_core::i18n::tr;
    match w {
        What::Home => tr("Home").into(),
        What::Start => tr("Start").into(),
        What::Code => tr("Login code").into(),
        What::Notes => tr("Notes").into(),
        What::Clips => tr("Clipboard").into(),
        What::Shot => tr("Screenshot").into(),
        What::Update => tr("New version").into(),
        What::Quick(_) => tr("Quick settings").into(),
        What::Weather => tr("Weather").into(),
        What::Downloads => tr("Downloads").into(),
        What::Windows(id) => st.app_name(id),
        What::Carried(w) => st.wins.iter().find(|x| x.hwnd == *w).map_or(String::new(), |x| x.title.clone()),
        What::Lifted => st.lifted.as_deref().map_or(String::new(), |id| st.app_name(id)),
        What::Settings(_) => tr("Settings").into(),
        What::Welcome(_) => smooth_core::NAME.into(),
        What::Switcher => tr("Switch windows").into(),
        What::Menu(Menu::Uninstall(id)) => menu::question(st, id),
        What::Menu(Menu::Bluetooth(id)) => st.net.devices.iter().find(|d| d.id == *id).map_or_else(|| tr("Menu").into(), |d| d.name.clone()),
        What::Menu(Menu::BluetoothForget(id)) => menu::bluetooth_question(st, id),
        What::Menu(Menu::Theme(name)) => menu::theme_question(name),
        What::Menu(Menu::Set(name)) => menu::set_question(name),
        What::Menu(Menu::RestoreSession) => tr("Restore previous windows").into(),
        What::Menu(Menu::Session(s)) => menu::session_question(*s).into(),
        What::Menu(Menu::StashClear) => tr("Clear clipboard?").into(),
        What::Menu(Menu::RemoveBook(_)) => tr("Delete notebook?").into(),
        What::Menu(Menu::EmptyBin) => tr("Empty the bin?").into(),
        What::Menu(Menu::EraseNote(_)) => tr("Delete permanently?").into(),
        What::Menu(Menu::Remind(_)) => tr("Remind me").into(),
        What::Menu(Menu::NotesClear) => tr("Clear notifications?").into(),
        What::Menu(_) => tr("Menu").into(),
        What::Tip(t) | What::SettingsTip(t, _) => t.clone(),
        What::AppVolume => st.app_volume.as_ref().map_or_else(
            || tr("Volume").into(),
            |v| format!("{}: {}", st.app_name(&v.id), if v.muted { tr("Muted").into() } else { bar::percent(v.volume) }),
        ),
        What::Island(i) | What::Widget(i) => settings::island_name(*i).into(),
    }
}

pub fn topics(w: &What) -> u32 {
    use smooth_core::config::Island as I;
    use topic::*;
    match w {
        What::Island(I::Pill) => PILL | MEDIA | TIMER | NOTES | ICONS | AGENDA | CLOCK | SOUND | LISTS | EDIT,
        What::Island(I::Status) => CLOCK | NET | SOUND | POWER | WEATHER | PRIVACY | DOWNLOADS | NOTES,
        What::Island(I::Tray) => TRAY | ICONS,
        What::Island(I::Language) => TYPING,
        What::Island(I::Desktop) => APPS,
        What::Island(I::Discord) => DISCORD | DISCORD_TIME,
        What::Island(I::Sound) => SOUND,
        What::Widget(I::Sound) => SOUND | ICONS,
        What::Island(I::Apps) | What::Widget(I::Apps) => APPS | ICONS | MARKS,
        What::Island(I::Memory | I::Cpu | I::Gpu | I::Disk | I::Network) => STATS,
        What::Widget(I::Memory | I::Cpu | I::Gpu | I::Disk | I::Network) => STATS | ICONS,
        What::Island(I::Ai) | What::Widget(I::Ai) => LIMITS | CLOCK,
        What::Island(I::Github) | What::Widget(I::Github) => GITHUB,
        What::Island(I::ScreenTime) | What::Widget(I::ScreenTime) => SCREEN | ICONS | VIEW,
        What::Island(I::Wallpaper) | What::Widget(I::Wallpaper) => WALL | ICONS,
        What::Island(I::Folder | I::Notes) => VIEW,
        What::Widget(I::Folder) => VIEW | ICONS | CLOCK,
        What::Widget(_) => VIEW,
        What::Home => MEDIA | TIMER | NOTES | ICONS | AGENDA | CLOCK | LISTS | EDIT | VIEW | UPDATE,
        What::Start => SEARCH | ICONS | APPS | EDIT | VIEW,
        What::Code => PILL | VIEW,
        What::Notes => EDIT | VIEW | CLOCK,
        What::Clips => LISTS | ICONS | EDIT | VIEW | CLOCK,
        What::Shot => PILL | LISTS | ICONS | VIEW,
        What::Update => UPDATE | VIEW,
        What::Switcher => VIEW | ICONS | EDIT,
        What::Quick(_) => SOUND | NET | POWER | DEVICES | TRAY | ICONS | VIEW | EDIT | TIMER,
        What::Weather => WEATHER,
        What::Downloads => DOWNLOADS,
        What::Windows(_) => APPS | ICONS | PLAYERS | MEDIA | DISCORD | DISCORD_TIME,
        What::Carried(_) | What::Lifted => APPS | ICONS,
        What::Menu(Menu::Bluetooth(_) | Menu::BluetoothForget(_)) => VIEW | NET | SOUND,
        What::Menu(_) => VIEW,
        What::Tip(_) | What::SettingsTip(..) => 0,
        What::AppVolume => SOUND | ICONS | VIEW,
        What::Settings(_) | What::Welcome(_) => VIEW | EDIT | ICONS | UPDATE,
    }
}

/// What a surface is, in two parts: the panel around the list, and the list in it. The month
/// in Home is in neither: opening it only makes the panel taller, painted in place.
#[derive(PartialEq, Eq)]
pub struct Key {
    shell: String,
    pub(crate) content: String,
}

/// How much of a surface a change replaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// The same list: paint in place.
    InPlace,
    /// The same panel, another list in it: the chrome stays, only the list cross-fades.
    Content,
    /// Another panel: the whole page cross-fades.
    Page,
}

pub fn change(old: &Key, new: &Key) -> Change {
    if old.shell != new.shell {
        Change::Page
    } else if old.content != new.content {
        Change::Content
    } else {
        Change::InPlace
    }
}

pub fn key(st: &State, w: &What) -> Key {
    use smooth_core::config::Island as I;
    let (shell, content) = match w {
        // Keep the spinning visual alive when only the title or disc artwork changes.
        What::Island(I::Pill) if st.cfg.bar.music_record && st.has_record_art() && st.pill() == Pill::Media => (
            "record".into(),
            format!("{:?}:{}", st.cfg.bar.music, st.track.as_ref().map_or("", |t| t.title.as_str())),
        ),
        What::Island(I::Pill) => (
            match st.pill() {
                Pill::Alarm => format!("a{}", st.ringing.as_ref().map_or(0, |r| r.id)),
                Pill::Reply => format!("r{}", st.replying.as_ref().map_or(0, |r| r.note.id)),
                Pill::Media => format!("m{}", st.track.as_ref().map_or("", |t| t.title.as_str())),
                Pill::Shot => format!("s{}", st.shot.map_or(0, |s| s.id)),
                Pill::Toast => st.toast.as_ref().map_or(String::new(), |t| format!("t{}", t.seq)),
                p => format!("{p:?}"),
            } + if st.small() { " small" } else { "" },
            String::new(),
        ),
        // One language makes way for the other.
        What::Island(I::Language) => (format!("language{}", st.language), String::new()),
        What::Island(i) => (format!("{i:?}"), String::new()),
        What::Home if st.tab == Tab::Notes && st.home_replying() => ("home".into(), "reply".into()),
        What::Home => ("home".into(), format!("{:?}", st.tab)),
        What::Clips => ("clips".into(), format!("{:?}", st.sort)),
        // The results are chrome, not a list, and the panel changes size: a page change.
        What::Start => (format!("start{}", st.draft(Field::Search).trim().is_empty()), format!("{:?}{}{}", st.folder, st.letters, st.search_recents)),
        What::Update => (format!("update{:?}", std::mem::discriminant(&st.update.stage)), String::new()),
        What::Settings(_) if !st.draft(Field::FindSetting).is_empty() => ("settings".into(), "find".into()),
        What::Settings(p) => ("settings".into(), format!("{p:?}")),
        What::Widget(I::Sound) => ("mixer".into(), st.outputs.to_string()),
        What::Downloads => ("downloads".into(), st.transfers.iter().map(|d| d.name.as_str()).collect::<Vec<_>>().join("\n")),
        What::Widget(I::Folder) => ("folder".into(), format!("{}|{:?}", st.folder_path, st.cfg.bar.folder_sort)),
        What::AppVolume => (format!("app-volume:{}", st.app_volume.as_ref().map_or("", |v| v.id.as_str())), String::new()),
        What::SettingsTip(..) => ("settings-tip".into(), String::new()),
        w => (format!("{w:?}"), String::new()),
    };
    Key { shell, content }
}

/// Size in units of the interface, before scaling.
pub fn size(st: &State, sh: &Shared, ctx: Ctx, w: &What) -> (f32, f32) {
    match w {
        What::Island(i) => bar::size(st, sh, ctx, *i),
        What::Home => home::size(st, ctx),
        What::Start => start::size(st, ctx),
        What::Code => bar::CODE_SIZE,
        What::Notes => notes::size(st, ctx),
        What::Clips => clips::size(ctx),
        What::Shot => clips::shot_size(st),
        What::Update => update::size(st, sh, ctx),
        What::Switcher => switcher::size(st, ctx),
        What::Quick(q) => quick::size(st, ctx, *q),
        What::Widget(_) | What::Weather | What::Downloads | What::Windows(_) => widgets::size(st, ctx, w),
        What::Carried(_) => widgets::PREVIEW,
        What::Lifted => start::LIFTED,
        What::Menu(m) => menu::size(st, sh, ctx, m),
        What::Tip(t) | What::SettingsTip(t, _) => (sh.measure(t, 11.5, 400, None).0.min(420.0).ceil() + 22.0 + if swatch(t).is_some() { 20.0 } else { 0.0 }, 25.0),
        What::AppVolume => bar::APP_VOLUME_SIZE,
        What::Settings(_) => {
            let (w, h, _) = settings::fit(st, ctx);
            (w, h)
        }
        What::Welcome(_) => welcome::SIZE,
    }
}

/// The parts that stand under one another, each with its name and where it begins, if the page tells.
pub fn stack(st: &State, w: &What) -> Vec<(u8, f32)> {
    if *w == What::Home { home::stack(st).0 } else { vec![] }
}
/// Where a page comes apart: what is below only moves, all of it by as much. The place before and now.
pub fn seam(old: &[(u8, f32)], new: &[(u8, f32)]) -> Option<(f32, f32)> {
    let by = new.last()?.1 - old.last()?.1;
    let moves = |(a, b): &(&(u8, f32), &(u8, f32))| a.0 == b.0 && (b.1 - a.1 - by).abs() < 0.5;
    old.iter().rev().zip(new.iter().rev()).take_while(moves).last().map(|(a, b)| (a.1, b.1)).filter(|_| by.abs() >= 1.0)
}

/// Whether one simply takes the place of the other, as colours under a moving pointer do.
pub fn flows(a: &What, b: &What) -> bool {
    a.is_settings_tip() && b.is_settings_tip()
        || matches!((a, b), (What::Tip(a), What::Tip(b)) if swatch(a).is_some() && swatch(b).is_some())
}
/// A tip that names a colour shows it too.
fn swatch(t: &str) -> Option<smooth_core::color::Color> {
    t.starts_with('#').then(|| smooth_core::color::Color::parse(t)).flatten()
}

/// Corner radius of the glass, as round as the settings say. An island is `zoom` times its usual size.
pub fn radius(st: &State, w: &What, h: f32, zoom: f32) -> f32 {
    radius_on(st, st.cur_monitor(), w, h, zoom)
}
pub fn radius_on(st: &State, monitor: isize, w: &What, h: f32, zoom: f32) -> f32 {
    if matches!(w, What::Settings(_)) {
        return st.skin_for(monitor).window_radius * zoom * st.look_on(monitor).round;
    }
    usual_radius(w, h, zoom) * st.look_on(monitor).round
}
fn usual_radius(w: &What, h: f32, zoom: f32) -> f32 {
    match w {
        What::Island(_) => (h / 2.0).min(24.0 * zoom),
        What::Settings(_) => 22.0 * zoom,
        What::Menu(_) => 18.0,
        What::Carried(_) | What::Lifted => 15.0,
        What::Tip(_) | What::SettingsTip(..) => h / 2.0,
        What::AppVolume => 18.0,
        What::Widget(_) | What::Weather | What::Downloads | What::Windows(_) => 24.0,
        _ => 28.0,
    }
}

pub fn draw(ui: &mut Ui, w: &What) {
    match w {
        What::Island(i) => bar::draw(ui, *i),
        What::Home => home::draw(ui),
        What::Start => start::draw(ui),
        What::Lifted => start::lifted(ui),
        What::Code => bar::code(ui),
        What::Notes => notes::draw(ui),
        What::Clips => clips::draw(ui),
        What::Shot => clips::shot(ui),
        What::Update => update::draw(ui),
        What::Switcher => switcher::draw(ui),
        What::Quick(q) => quick::draw(ui, *q),
        What::Widget(_) | What::Weather | What::Downloads | What::Windows(_) | What::Carried(_) => widgets::draw(ui, w),
        What::Menu(m) => menu::draw(ui, m),
        What::Tip(t) | What::SettingsTip(t, _) => {
            let mut a = ui.p.area();
            if let Some(c) = swatch(t) {
                a.cut_left(9.0);
                ui.p.fill(a.cut_left(14.0).center(14.0, 14.0), 7.0, c);
            }
            ui.center(t, a.inset(6.0, 0.0), 11.5, 400, ui.c.text)
        }
        What::AppVolume => bar::app_volume(ui),
        What::Settings(p) => settings::draw(ui, *p),
        What::Welcome(n) => welcome::draw(ui, *n),
    }
}

/// The scrolled part, if `draw` declared one. The area is as wide as the window onto it.
pub fn body(ui: &mut Ui, w: &What) {
    match w {
        What::Home => home::body(ui),
        What::Start => start::body(ui),
        What::Notes => notes::body(ui),
        What::Clips => clips::body(ui),
        What::Quick(q) => quick::body(ui, *q),
        What::Settings(p) => settings::body(ui, *p),
        What::Update => update::body(ui),
        What::Menu(m) => menu::body(ui, m),
        What::Widget(_) | What::Weather | What::Downloads | What::Windows(_) => widgets::body(ui, w),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_list_changes_under_the_same_chrome() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = State::new(Default::default(), look);
        let home = key(&st, &What::Home);
        st.tab = Tab::Todo;
        let todo = key(&st, &What::Home);
        assert_eq!(change(&home, &todo), Change::Content);
        st.month = true;
        assert_eq!(change(&todo, &key(&st, &What::Home)), Change::InPlace);
        assert_eq!(change(&key(&st, &What::Settings(Page::General)), &key(&st, &What::Settings(Page::Look))), Change::Content);
        let clips = key(&st, &What::Clips);
        st.sort = smooth_core::stash::Sort::Pictures;
        assert_eq!(change(&clips, &key(&st, &What::Clips)), Change::Content);
        assert_eq!(change(&key(&st, &What::Quick(Quick::Main)), &key(&st, &What::Quick(Quick::Wifi))), Change::Page);
        assert_eq!(change(&key(&st, &What::Welcome(0)), &key(&st, &What::Welcome(1))), Change::Page);
        assert_eq!(change(&home, &key(&st, &What::Settings(Page::General))), Change::Page);
    }

    #[test]
    fn app_volume_updates_in_place_for_the_same_app_and_cross_fades_for_another() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = State::new(Default::default(), look);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(1);
        st.app_volume = Some(AppVolume { id: "Spotify".into(), volume: 0.6, muted: false, until });
        let first = key(&st, &What::AppVolume);
        st.app_volume = Some(AppVolume { id: "Spotify".into(), volume: 0.64, muted: false, until });
        assert_eq!(change(&first, &key(&st, &What::AppVolume)), Change::InPlace);
        st.app_volume = Some(AppVolume { id: "Discord".into(), volume: 0.4, muted: false, until });
        assert_eq!(change(&first, &key(&st, &What::AppVolume)), Change::Page);
    }

    #[test]
    fn hover_plates_glide_across_neighbours_in_every_view() {
        use crate::surface::Place;
        use crate::ui::{Is, Out, Role};
        use smooth_compose::parts::nearby;
        use smooth_core::alarms::Alarm;
        use smooth_core::config::Island;
        use smooth_core::devices::{Device, Kind as DevKind, Level, Source as DevSource};
        use smooth_core::feeds::{Sky, Weather};
        use smooth_core::notes::{Book, Note};
        use smooth_core::session::{SavedWin, Snapshot};
        use smooth_core::stash::{Picture, Sort, StashKind};
        use smooth_core::store::Todo;
        use smooth_core::tasks::Task;
        use smooth_core::{rect, Rect};
        use smooth_platform::audio::{Device as AudioDevice, Session as AudioSession};
        use smooth_platform::downloads::Download;
        use smooth_platform::files::Entry;
        use smooth_platform::image::Pixels;
        use smooth_platform::media::{Repeat, Track};
        use smooth_platform::net::Wifi;
        use smooth_platform::notify::Note as NotifyNote;
        use smooth_platform::power::{Mode, Plan as PowerPlan};
        use smooth_platform::stats::{Disk, Process};
        use smooth_platform::tray::Icon as TrayIcon;
        use smooth_platform::wins::Win;
        use std::sync::Arc;
        use std::time::{Duration, Instant};
        use windows::Win32::System::WinRT::*;

        let _ = unsafe { RoInitialize(RO_INIT_SINGLETHREADED) };
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })
            .unwrap()
        };
        let gfx = smooth_compose::Gfx::new().unwrap();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 4, monitor: 1, w: 1920.0, h: 1080.0, zoom: 1.0 };

        // Populate representative state across all views.
        let now = st.now;
        let dot = Arc::new(Pixels { w: 1, h: 1, bgra: vec![0, 0, 0, 255] });
        st.stats.mem_total = 32 << 30;
        st.stats.mem_used = 12 << 30;
        st.stats.cpu = 0.35;
        st.stats.disks = vec![
            Disk { letter: 'C', label: "System".into(), free: 120 << 30, total: 500 << 30, busy: 0.1 },
            Disk { letter: 'D', label: "Data".into(), free: 400 << 30, total: 1000 << 30, busy: 0.2 },
            Disk { letter: 'E', label: "Games".into(), free: 250 << 30, total: 1000 << 30, busy: 0.05 },
        ];
        st.top = (0..4).map(|i| Process { exe: format!(r"C:\Apps\App{i}.exe"), cpu: 0.12, memory: 400 << 20 }).collect();
        st.sound.device = "d1".into();
        st.sound.devices = (1..=3).map(|i| AudioDevice { id: format!("d{i}"), name: format!("Output {i}"), headphones: i == 1, ..Default::default() }).collect();
        st.sound.sessions = (0..3).map(|i| AudioSession { exe: format!(r"C:\Apps\App{i}.exe"), volume: 0.6, muted: false, playing: true }).collect();
        st.weather = Some(Weather { temp: 18.0, feels: 17.0, wind: 8.0, humidity: 50.0, sky: Sky::Clear, day: true, hours: vec![], days: vec![] });
        st.transfers = (0..3).map(|i| Download { name: format!("file{i}.zip"), source: Some("Browser"), folder: r"C:\Downloads".into(), received: 50 << 20, total: Some(100 << 20) }).collect();
        st.folder_path = r"C:\Downloads".into();
        st.folder_exists = true;
        st.folder_items = (0..4).map(|i| Entry { name: format!("item{i}.txt"), path: format!(r"C:\Downloads\item{i}.txt"), folder: i == 0, size: 1024, modified: now }).collect();
        st.wallpapers = (0..6).map(|i| format!(r"C:\Walls\w{i}.jpg")).collect();
        st.tray = (0..8).map(|i| {
            let mut t = TrayIcon::default();
            t.hwnd = 10 + i as isize;
            t.uid = i as u32;
            t.pin_key = format!("tray{i}");
            t.tip = format!("Tray {i}");
            t.image = Some(dot.clone());
            t
        }).collect();
        st.cfg.bar.tray_pins = (0..4).map(|i| format!("tray{i}")).collect();
        st.devices = (0..4).map(|i| Device { id: format!("dev{i}"), name: format!("Device {i}"), kind: DevKind::Mouse, level: Level::Percent(80), charging: false, source: DevSource::Bluetooth }).collect();
        st.net.wifi = Some(true);
        st.net.bluetooth = Some(true);
        st.net.networks = (0..3).map(|i| Wifi { ssid: format!("Net {i}"), signal: 80, secure: true, known: true, connected: i == 0, ..Default::default() }).collect();
        st.mode = Some(Mode::Balanced);
        st.plans = (0..3).map(|i| PowerPlan { id: i as u128 + 1, name: format!("Plan {i}"), active: i == 0 }).collect();

        // Apps, windows, Start pins, recently added, recent files.
        let now_u64 = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        st.apps = (0..10).map(|i| smooth_platform::apps::App { id: format!("app{i}"), name: format!("{}App{i}", (b'A' + i as u8) as char), ..Default::default() }).collect();
        st.tasks = (0..10).map(|i| Task { id: format!("app{i}"), windows: vec![100 + i as isize], pinned: i < 4 }).collect();
        st.wins = (0..3).map(|i| Win { hwnd: 200 + i as isize, title: format!("Window {i}"), aumid: "app0".into(), exe: r"C:\Apps\App0.exe".into(), pid: 1, class: String::new(), minimized: false, monitor: 1 }).collect();
        for w in &st.wins {
            st.owner.insert(w.hwnd, "app0".into());
        }
        st.cfg.bar.start_pins = Some(vec!["app0".into(), "app1".into(), "app2".into(), "folder:Work|app3|app4|app5|app6".into(), "app7".into(), "app8".into(), "app9".into()]);
        st.added = (0..4).map(|i| (format!("app{i}"), now_u64)).collect();
        st.recent = (0..4).map(|i| (format!("doc{i}.txt"), format!(r"C:\Docs\doc{i}.txt"))).collect();

        // Home: media, alarms, stash, todo, notifications, calendar.
        st.track = Some(Track {
            app: "app0".into(),
            title: "Track".into(),
            artist: "Artist".into(),
            cover: None,
            playing: true,
            position: 20.0,
            duration: 180.0,
            at: Instant::now(),
            can_next: true,
            can_prev: true,
            can_seek: true,
            shuffle: Some(false),
            repeat: Some(Repeat::List),
            can_shuffle: true,
            can_repeat: true,
            sources: 2,
        });
        st.alarms.items = (1..=3).map(|i| Alarm { id: i, hour: 7 + i as u8, minute: 30, label: format!("Alarm {i}"), enabled: true, ..Default::default() }).collect();
        st.todos = (0..3).map(|i| Todo { text: format!("Task {i}"), done: false, day: st.day }).collect();
        st.notes = (1..=3).map(|i| NotifyNote { id: i, app: "Mail".into(), aumid: String::new(), program: String::new(), title: format!("Note {i}"), body: "Body".into(), at: now, face: None, link: None, reply: None }).collect();
        for i in 0..4 {
            st.stash.push(StashKind::Text(format!("https://example.com/{i}")), now, None);
        }
        st.stash.push(StashKind::Image(r"C:\stash\shot.png".into()), now, Some(Picture { w: 1280, h: 720, bytes: 2048, shot: true }));
        let shot_id = st.stash.items[0].id;
        st.shot = Some(Shot { id: shot_id, until: Instant::now() + Duration::from_secs(60), away: false });
        st.clips = st.stash.items.iter().map(|i| i.id).collect();
        st.selected = 0;

        // Notes: 3 notebooks + 3 active notes + 2 binned notes.
        st.notebook.books.push(Book { id: 2, name: "Work".into(), ..Book::default() });
        st.notebook.books.push(Book { id: 3, name: "Home".into(), ..Book::default() });
        for i in 1..=3u64 {
            st.notebook.notes.push(Note { id: i, book: 1, text: format!("Note {i}\nBody"), made: now, changed: now, ..Note::default() });
        }
        for i in 4..=5u64 {
            st.notebook.notes.push(Note { id: i, book: 1, text: format!("Deleted {i}"), made: now, changed: now, removed: Some(now), ..Note::default() });
        }
        st.note_rows();

        // Previous windows in Settings.
        st.history.previous = Some(Snapshot {
            session: 1,
            at: now,
            windows: (0..3).map(|i| SavedWin { id: format!("app{i}"), title: format!("Win {i}"), ..SavedWin::default() }).collect(),
        });

        let paint = |st: &State, w: &What| -> (Out, Out) {
            let (pw, ph) = size(st, &gfx.shared, ctx, w);
            let mut chrome = Out::default();
            let mut body_out = Out::default();
            let _ = gfx.offscreen(pw.ceil().max(1.0) as u32, ph.ceil().max(1.0) as u32, 1.0, |p| {
                let mut ui = Ui::new(p, st, ctx);
                draw(&mut ui, w);
                chrome = ui.out;
                if let Some((r, bh)) = chrome.body {
                    if bh > 0.0 {
                        p.inner(rect(0.0, 0.0, r.w, bh), |p| {
                            let mut ui = Ui::new(p, st, ctx);
                            body(&mut ui, w);
                            body_out = ui.out;
                        });
                    }
                }
            }).unwrap();
            (chrome, body_out)
        };

        let check_no_moving_glow = |out: &Out, name: &str| {
            for s in &out.spots {
                if s.role == Role::Slider {
                    assert!(s.glow.is_none(), "{name}: slider {:?} must not glow", s.label);
                }
            }
            for part in &out.parts {
                if matches!(part.is, Is::Choice(..)) {
                    for s in &out.spots {
                        if matches!(s.role, Role::Radio(_)) && part.r.contains(s.r.cx(), s.r.cy()) {
                            assert!(s.glow.is_none(), "{name}: segment {:?} must not glow", s.label);
                        }
                    }
                }
            }
        };

        let gliding = |out: &Out, is_body: bool| -> Vec<(Rect, f32)> {
            out.spots.iter().enumerate().filter_map(|(i, s)| {
                if start::result_row(&s.act, s.role).is_some() {
                    return None;
                }
                let place = if is_body { Place::Body(i) } else { Place::Chrome(i) };
                Some((s.hover_rect(), place.hover_radius(&s.act, s.glow)?))
            }).collect()
        };

        let check_chain = |rects: &[Rect], name: &str| {
            assert!(rects.len() >= 2, "{name}: expected at least 2 glowing neighbours");
            for w in rects.windows(2) {
                assert!(nearby(w[0], w[1]) && nearby(w[1], w[0]), "{name}: neighbours not nearby: {:?} vs {:?}", w[0], w[1]);
            }
        };

        let check_grid = |rects: &[Rect], cols: usize, name: &str| {
            assert!(rects.len() >= 2, "{name}: expected at least 2 grid items");
            for i in 0..rects.len() {
                if i % cols + 1 < cols && i + 1 < rects.len() {
                    assert!(nearby(rects[i], rects[i + 1]), "{name}: horizontal neighbours {i} and {} not nearby", i + 1);
                }
                if i + cols < rects.len() {
                    assert!(nearby(rects[i], rects[i + cols]), "{name}: vertical neighbours {i} and {} not nearby", i + cols);
                }
            }
        };

        // 1. Bar islands: Status, Tray, Apps (without magnify), Toast radius <= 24.
        let (status, _) = paint(&st, &What::Island(Island::Status));
        check_chain(&gliding(&status, false).into_iter().map(|x| x.0).collect::<Vec<_>>(), "bar status");
        let (tray_bar, _) = paint(&st, &What::Island(Island::Tray));
        check_chain(&gliding(&tray_bar, false).into_iter().map(|x| x.0).collect::<Vec<_>>(), "bar tray");
        st.cfg.bar.magnify = false;
        let (apps_bar, _) = paint(&st, &What::Island(Island::Apps));
        check_chain(&gliding(&apps_bar, false).into_iter().map(|x| x.0).collect::<Vec<_>>(), "bar apps");
        st.cfg.bar.magnify = true;
        st.toast = Some(Toast::new(st.notes[0].clone(), Instant::now(), Duration::from_secs(6), To::Sender));
        let (toast_bar, _) = paint(&st, &What::Island(Island::Pill));
        for (_, r) in gliding(&toast_bar, false) {
            assert!(r <= 24.0, "toast hover radius {r} exceeds island glass radius 24");
        }
        st.toast = None;

        // 2. Island widgets: Disk, Memory, Cpu, Sound (outputs & sessions), Downloads, Folder, Wallpaper, More apps, Window previews, ScreenTime.
        for (what, name) in [
            (What::Widget(Island::Disk), "disk"),
            (What::Widget(Island::Memory), "memory"),
            (What::Widget(Island::Cpu), "cpu"),
        ] {
            let (ch, _) = paint(&st, &what);
            check_no_moving_glow(&ch, name);
            check_chain(&gliding(&ch, false).into_iter().map(|x| x.0).collect::<Vec<_>>(), name);
        }
        st.outputs = true;
        let (snd_ch, snd_out) = paint(&st, &What::Widget(Island::Sound));
        check_no_moving_glow(&snd_ch, "sound chrome");
        check_chain(&gliding(&snd_ch, false).into_iter().map(|x| x.0).collect::<Vec<_>>(), "sound chrome");
        check_chain(&gliding(&snd_out, true).into_iter().map(|x| x.0).collect::<Vec<_>>(), "sound outputs");
        st.outputs = false;
        let (_, snd_sess) = paint(&st, &What::Widget(Island::Sound));
        check_no_moving_glow(&snd_sess, "sound sessions");
        check_chain(&gliding(&snd_sess, true).into_iter().map(|x| x.0).collect::<Vec<_>>(), "sound sessions");

        let (_, dl_body) = paint(&st, &What::Downloads);
        check_chain(&gliding(&dl_body, true).into_iter().map(|x| x.0).collect::<Vec<_>>(), "downloads");
        let (fld_ch, fld_body) = paint(&st, &What::Widget(Island::Folder));
        check_no_moving_glow(&fld_ch, "folder chrome");
        check_chain(&gliding(&fld_body, true).into_iter().map(|x| x.0).collect::<Vec<_>>(), "folder body");
        let (_, wall_body) = paint(&st, &What::Widget(Island::Wallpaper));
        check_grid(&gliding(&wall_body, true).into_iter().map(|x| x.0).collect::<Vec<_>>(), 3, "wallpaper grid");
        let (more_ch, _) = paint(&st, &What::Widget(Island::Apps));
        check_grid(&gliding(&more_ch, false).into_iter().map(|x| x.0).collect::<Vec<_>>(), 5, "more apps grid");
        let (win_ch, _) = paint(&st, &What::Windows("app0".into()));
        let previews: Vec<Rect> = win_ch.spots.iter().filter(|s| matches!(s.act, Act::Window(_))).map(|s| s.r).collect();
        check_chain(&previews, "window previews");
        let (st_ch, _) = paint(&st, &What::Widget(Island::ScreenTime));
        let days: Vec<Rect> = st_ch.spots.iter().filter(|s| matches!(s.act, Act::ScreenDay(_)) && s.r.h > 50.0).map(|s| s.r).collect();
        if days.len() >= 2 {
            check_chain(&days, "screen time days");
        }

        // 3. Quick settings and sub-pages.
        let (qm, _) = paint(&st, &What::Quick(Quick::Main));
        check_no_moving_glow(&qm, "quick main");
        let wides: Vec<Rect> = qm.spots.iter().filter(|s| s.glow.is_some() && (s.r.h - 62.0).abs() < 1.0).map(|s| s.r).collect();
        check_grid(&wides, 2, "quick main wide tiles");
        let smalls: Vec<Rect> = qm.spots.iter().filter(|s| s.glow.is_some() && (s.r.h - 66.0).abs() < 1.0).map(|s| s.r).collect();
        check_grid(&smalls, 4, "quick main small tiles");
        let trays: Vec<Rect> = qm.spots.iter().filter(|s| matches!(s.act, Act::Tray(_))).map(|s| s.r).collect();
        check_chain(&trays, "quick main tray");
        let devs: Vec<Rect> = qm.spots.iter().filter(|s| s.glow.is_some() && (s.r.h - 34.0).abs() < 1.0).map(|s| s.r).collect();
        check_chain(&devs, "quick main devices");
        let foot: Vec<Rect> = qm.spots.iter().filter(|s| s.glow.is_some() && (s.r.w - 36.0).abs() < 1.0 && (s.r.h - 36.0).abs() < 1.0).map(|s| s.r).collect();
        check_chain(&foot, "quick main footer");
        let (_, qt_body) = paint(&st, &What::Quick(Quick::Tray));
        check_chain(&gliding(&qt_body, true).into_iter().map(|x| x.0).collect::<Vec<_>>(), "quick tray list");
        let (qw_ch, qw_body) = paint(&st, &What::Quick(Quick::Wifi));
        assert!(qw_ch.spots.iter().find(|s| matches!(s.act, Act::Wifi(_))).unwrap().glow.is_none(), "wifi header bare toggle must not glow");
        check_chain(&gliding(&qw_body, true).into_iter().map(|x| x.0).collect::<Vec<_>>(), "quick wifi list");
        let (qb_ch, _) = paint(&st, &What::Quick(Quick::Bluetooth));
        assert!(qb_ch.spots.iter().find(|s| matches!(s.act, Act::Bluetooth(_))).unwrap().glow.is_none(), "bluetooth header bare toggle must not glow");
        let (qp_ch, _) = paint(&st, &What::Quick(Quick::Power));
        check_no_moving_glow(&qp_ch, "quick power");
        let plans: Vec<Rect> = qp_ch.spots.iter().filter(|s| matches!(s.act, Act::Plan(_) | Act::Url(_))).map(|s| s.r).collect();
        check_chain(&plans, "quick power plans");

        // 4. Home: tabs, calendar days, alarms (bare toggle has no glow), notifications, to-do, stash.
        st.month = true;
        st.clock_tool = ClockTool::Alarm;
        for tab in [Tab::Stash, Tab::Todo, Tab::Notes] {
            st.tab = tab;
            let (hc, hb) = paint(&st, &What::Home);
            check_no_moving_glow(&hc, "home chrome");
            for s in hc.spots.iter().filter(|s| matches!(s.act, Act::AlarmToggle(_))) {
                assert!(s.glow.is_none(), "alarm bare toggle must not glow");
            }
            let cal_days: Vec<Rect> = hc.spots.iter().filter(|s| matches!(s.act, Act::Day(_)) && s.r.w == 36.0 && s.r.h == 36.0).map(|s| s.r).collect();
            check_grid(&cal_days, 7, "home calendar");
            let rows: Vec<Rect> = hb.spots.iter().filter(|s| s.glow.is_some() && s.r.w > 200.0).map(|s| s.r).collect();
            check_chain(&rows, &format!("home {tab:?} rows"));
            let del: Vec<Rect> = hb.spots.iter().filter(|s| s.glow.is_some() && s.r.w <= 30.0).map(|s| s.r).collect();
            check_chain(&del, &format!("home {tab:?} row buttons"));
        }

        // 5. Start: pinned grid, open folder, recently added, recent, all apps, letter grid, search results.
        let (sc, sb) = paint(&st, &What::Start);
        let footer_btns: Vec<Rect> = sc.spots.iter().filter(|s| s.r.w == 36.0 && s.r.h == 36.0).map(|s| s.r).collect();
        check_chain(&footer_btns, "start footer icons");
        let pinned_tiles: Vec<Rect> = sb.spots.iter().filter(|s| s.r.h > 80.0).map(|s| s.r).collect();
        check_grid(&pinned_tiles, 6, "start pinned grid");
        let all_apps_rows: Vec<Rect> = sb.spots.iter().filter(|s| matches!(s.act, Act::Launch(_)) && s.r.h < 42.0).map(|s| s.r).collect();
        check_chain(&all_apps_rows, "start all apps");

        st.folder = Some("Work".into());
        let (_, sf) = paint(&st, &What::Start);
        check_chain(&gliding(&sf, true).into_iter().map(|x| x.0).collect::<Vec<_>>(), "start open folder");
        st.folder = None;

        st.letters = true;
        let (_, sl) = paint(&st, &What::Start);
        let letters_row0: Vec<Rect> = sl.spots.iter().filter(|s| matches!(s.act, Act::Letter(_)) && s.r.y < 80.0).map(|s| s.r).collect();
        check_chain(&letters_row0, "start letter grid row 0");
        st.letters = false;

        st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new("AApp0"));
        st.results = crate::search::results(&st, "AApp0");
        let (sr, _) = paint(&st, &What::Start);
        assert!(sr.ring.is_some(), "start search must show selection ring");
        assert!(sr.spots.iter().any(|s| start::result_row(&s.act, s.role).is_some()), "start search must declare result rows");
        let preview_btns: Vec<Rect> = sr.spots.iter().filter_map(|s| {
            if s.role == Role::Field || start::result_row(&s.act, s.role).is_some() {
                return None;
            }
            Some(s.r).filter(|_| Place::Chrome(0).hover_radius(&s.act, s.glow).is_some())
        }).collect();
        check_chain(&preview_btns, "start search preview actions");
        st.drafts.remove(&Field::Search);

        // 6. Win+V: entries/emoji have only selection plate; preview buttons & shot card buttons glide.
        st.sort = Sort::All;
        let (cc, cb) = paint(&st, &What::Clips);
        check_no_moving_glow(&cc, "clips chrome");
        assert!(cb.ring.is_some(), "clips list must show selection ring");
        assert!(gliding(&cb, true).is_empty(), "clips body entries must not show a second hover plate");
        let closer_btns: Vec<Rect> = cc.spots.iter().filter(|s| s.glow.is_some() && s.r.y > 200.0).map(|s| s.r).collect();
        check_chain(&closer_btns, "clips preview buttons");

        st.sort = Sort::Emoji;
        st.emoji_sections = smooth_core::emoji::sections("", &st.recent_emojis);
        let (_, eb) = paint(&st, &What::Clips);
        assert!(eb.ring.is_some(), "emoji grid must show selection ring");
        assert!(gliding(&eb, true).is_empty(), "emoji cells must not show a second hover plate");

        let (sh_ch, _) = paint(&st, &What::Shot);
        check_chain(&gliding(&sh_ch, false).into_iter().map(|x| x.0).collect::<Vec<_>>(), "screenshot card buttons");

        // 7. Notes: rows have only selection plate; sidebar, toolbar, and Bin buttons glide.
        let (nc, nb) = paint(&st, &What::Notes);
        assert!(nb.ring.is_some(), "notes list must show selection ring");
        assert!(gliding(&nb, true).is_empty(), "active note rows must not show a second hover plate");
        let books: Vec<Rect> = nc.spots.iter().filter(|s| matches!(s.act, Act::Memo(crate::notes::Action::Browse(sh)) if sh != crate::notes::Shelf::Bin)).map(|s| s.r).collect();
        check_chain(&books, "notes books sidebar");
        let bin_spot = nc.spots.iter().find(|s| matches!(s.act, Act::Memo(crate::notes::Action::Browse(crate::notes::Shelf::Bin)))).unwrap().r;
        let new_book = nc.spots.iter().find(|s| matches!(s.act, Act::Memo(crate::notes::Action::Name(None)))).unwrap().r;
        assert!(nearby(bin_spot, new_book), "notes bin and new notebook must be nearby");
        st.pad.shelf = crate::notes::Shelf::Bin;
        st.note_rows();
        let (_, nbin) = paint(&st, &What::Notes);
        check_chain(&gliding(&nbin, true).into_iter().map(|x| x.0).collect::<Vec<_>>(), "notes bin buttons");
        st.pad.shelf = crate::notes::Shelf::All;
        st.note_rows();

        // 8. Settings: capsule buttons match 18.5 radius (37 px tall); switches match card radius; inner lists glide.
        let save_radius = st.skin_for(0).cap(st.skin_for(0).btn_radius, 37.0);
        for page in [Page::General, Page::Islands, Page::QuickTiles, Page::Colors, Page::Confirm, Page::Backup, Page::Previous] {
            let (sc, sb) = paint(&st, &What::Settings(page));
            check_no_moving_glow(&sc, &format!("settings {page:?} chrome"));
            check_no_moving_glow(&sb, &format!("settings {page:?} body"));
            if page == Page::General {
                let head_btns: Vec<Rect> = sc.spots.iter().filter(|s| s.glow.is_some() && s.r.y < settings::HEAD).map(|s| s.r).collect();
                check_chain(&head_btns, "settings header");
                let tabs: Vec<Rect> = sc.spots.iter().filter(|s| matches!(s.act, Act::Open(What::Settings(_)))).map(|s| s.r).collect();
                assert_eq!(tabs.len(), 4);
                check_chain(&tabs, "settings general tabs");
                let save = sc.spots.iter().find(|s| matches!(s.act, Act::Save)).unwrap();
                assert_eq!(save.glow, Some(save_radius), "skinned settings button radius must match capsule");
            }
            if page == Page::Confirm {
                check_chain(&gliding(&sb, true).into_iter().map(|x| x.0).collect::<Vec<_>>(), "settings confirm toggles");
            }
            if page == Page::Backup {
                // The data folder is now in a separate group below two explanatory notes.
                let buttons: Vec<_> = sb.spots.iter().filter(|s| matches!(s.act, Act::SaveFile | Act::LoadFile | Act::BeforeFile))
                    .map(|s| { assert!(s.glow.is_some()); s.r }).collect();
                check_chain(&buttons, "settings backup buttons");
                assert!(sb.spots.iter().any(|s| matches!(s.act, Act::Url(_)) && s.r.y > buttons.last().unwrap().bottom()));
            }
            if page == Page::Previous {
                let btns: Vec<Rect> = sb.spots.iter().filter(|s| matches!(s.act, Act::RestoreWindow(_))).map(|s| s.r).collect();
                check_chain(&btns, "settings previous windows");
            }
            if page == Page::Colors {
                let swatches: Vec<Rect> = sb.spots.iter().filter(|s| s.r.w == 26.0 && s.r.h == 26.0).map(|s| s.r).collect();
                check_chain(&swatches, "settings accent swatches");
            }
            if matches!(page, Page::Islands | Page::QuickTiles) {
                let (height, radius) = if page == Page::Islands { (98.0, 14.0) } else { (88.0, 13.0) };
                let cards: Vec<Rect> = sb.spots.iter().filter(|s| (s.r.h - height).abs() < 1.0).map(|s| {
                    assert_eq!(s.glow, Some(radius), "card glow radius must match card");
                    s.r
                }).collect();
                assert!(cards.len() >= 4, "{page:?}: expected switch cards");
                check_chain(&cards[..3], &format!("settings {page:?} switch row"));
            }
        }

        // 9. Welcome & Questions.
        let (w2, _) = paint(&st, &What::Welcome(2));
        let cards: Vec<Rect> = w2.spots.iter().filter(|s| matches!(s.role, Role::Toggle(_))).map(|s| s.r).collect();
        check_chain(&cards, "welcome step 2 cards");
        let (q_menu, _) = paint(&st, &What::Menu(Menu::Quit));
        check_chain(&gliding(&q_menu, false).into_iter().map(|x| x.0).collect::<Vec<_>>(), "quit question");
        let (p_menu, _) = paint(&st, &What::Menu(Menu::Power));
        check_chain(&gliding(&p_menu, false).into_iter().map(|x| x.0).collect::<Vec<_>>(), "power menu");
    }
}
