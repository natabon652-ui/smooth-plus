//! What each piece of glass shows. Views only read the state; clicking returns an `Act`.
pub mod bar;
pub mod clips;
pub mod notes;
pub mod home;
pub mod menu;
pub mod quick;
pub mod settings;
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
        What::Tip(t) => t.clone(),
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
        What::Island(I::Apps) | What::Widget(I::Apps) => APPS | ICONS,
        What::Island(I::Memory | I::Cpu | I::Disk | I::Network) => STATS,
        What::Widget(I::Memory | I::Cpu | I::Disk | I::Network) => STATS | ICONS,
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
        What::Menu(_) => VIEW,
        What::Tip(_) => 0,
        What::AppVolume => SOUND | ICONS | VIEW,
        What::Settings(_) | What::Welcome(_) => VIEW | EDIT | ICONS | UPDATE,
    }
}

/// What a surface is, in two parts: the panel around the list, and the list in it. The month
/// in Home is in neither: opening it only makes the panel taller, painted in place.
pub struct Key {
    shell: String,
    content: String,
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
        What::Start => (format!("start{}", st.draft(Field::Search).is_empty()), format!("{:?}{}", st.folder, st.letters)),
        What::Update => (format!("update{:?}", std::mem::discriminant(&st.update.stage)), String::new()),
        What::Settings(p) => ("settings".into(), format!("{p:?}")),
        What::Widget(I::Sound) => ("mixer".into(), st.outputs.to_string()),
        What::Downloads => ("downloads".into(), st.transfers.iter().map(|d| d.name.as_str()).collect::<Vec<_>>().join("\n")),
        What::Widget(I::Folder) => ("folder".into(), format!("{}|{:?}", st.folder_path, st.cfg.bar.folder_sort)),
        What::AppVolume => (format!("app-volume:{}", st.app_volume.as_ref().map_or("", |v| v.id.as_str())), String::new()),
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
        What::Tip(t) => (sh.measure(t, 12.5, 400, None).0.min(420.0).ceil() + 22.0 + if swatch(t).is_some() { 22.0 } else { 0.0 }, 30.0),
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
    matches!((a, b), (What::Tip(a), What::Tip(b)) if swatch(a).is_some() && swatch(b).is_some())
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
    usual_radius(w, h, zoom) * st.look_on(monitor).round
}
fn usual_radius(w: &What, h: f32, zoom: f32) -> f32 {
    match w {
        What::Island(_) => (h / 2.0).min(24.0 * zoom),
        What::Settings(_) => 22.0 * zoom,
        What::Menu(_) => 18.0,
        What::Carried(_) | What::Lifted => 15.0,
        What::Tip(_) => 11.0,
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
        What::Tip(t) => {
            let mut a = ui.p.area();
            if let Some(c) = swatch(t) {
                a.cut_left(9.0);
                ui.p.fill(a.cut_left(16.0).center(16.0, 16.0), 5.0, c);
            }
            ui.center(t, a.inset(6.0, 0.0), 12.5, 400, ui.c.text)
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
}
