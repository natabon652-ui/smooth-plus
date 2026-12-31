//! Draws any view into a file, without touching the screen: `smooth --render home out.png`.
//! Used to look at the interface while working on it, and for the pictures in the docs.
use crate::state::*;
use crate::ui::*;
use crate::{layout, views};
use smooth_compose::{Bitmap, Gfx, Painter};
use smooth_core::agents::{Agent, Phase};
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::config::{Agents, Config, Design, Edge, Hide, Island};
use smooth_core::date::Date;
use smooth_core::edit::TextBox;
use smooth_core::feeds::{Sky, Town, Weather};
use smooth_core::i18n::tr;
use smooth_core::ics::Event;
use smooth_core::release::{Note, Release, Version};
use smooth_core::removal::{Entry, Remove};
use smooth_core::stash::{Picture, Sort, StashKind};
use smooth_core::store::{OwnEvent, Todo};
use smooth_core::tasks::Task;
use smooth_core::usage::{Plan, Window};
use smooth_core::{rect, Rect};
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::WinRT::*;

/// `what out.png [light] [ru] [edge=left] [zoom=1.2] [gap=8] [round=1] [music=small|cover|dots] [record] [album-glass] [scale=1.5] [design=liquid] [skin=frosted] [wall=picture.jpg] [accent=#rrggbb]`; with an accent the
/// picture is used as it is, so that several views can be put back into one scene.
/// Add `colour=1` to colour the glass with the accent.
/// For settings-colors, `own-colour` expands the custom accent editor.
/// For settings-bar, `taskbar-gap` shows the Windows taskbar hint and defaults to `hide=always`.
/// Add `tip` to show a hover hint in settings.
/// Use `hide=always|covered|never` to choose the hide mode explicitly.
pub fn run(args: &[String]) -> Result<()> {
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let has = |f: &str| args.iter().any(|a| a == f);
        let val = |f: &str| args.iter().find_map(|a| a.strip_prefix(f)?.strip_prefix('='));
        smooth_core::i18n::set_russian(has("ru"));
        let gfx = Gfx::new()?;
        let scale: f32 = val("scale").and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let colours = args.first().is_some_and(|s| s == "settings-colors");
        let accent = val("accent").and_then(Color::parse);
        let mut st = demo(!has("light"), val("wall"), accent.filter(|_| !colours));
        if has("friend-layout") {
            st.cfg.bar = crate::first_settings().bar;
        }
        st.taskbar_gap = has("taskbar-gap");
        if st.taskbar_gap {
            st.cfg.general.replace_taskbar = true;
            st.cfg.bar.hide = Hide::Always;
        }
        st.cfg.bar.hide = match val("hide") {
            Some("always") => Hide::Always,
            Some("covered") => Hide::Covered,
            Some("never") => Hide::Never,
            _ => st.cfg.bar.hide,
        };
        // An accent without a bitmap can also model a monochrome wallpaper.
        if !colours && args.first().is_some_and(|s| s.starts_with("settings-")) && val("wall").is_none() && val("accent").is_some() {
            st.wall = [st.accent; 2];
        }
        if let Some(mode) = val("discord") {
            st.discord.preview(mode, has("discord-long"));
            if has("discord-over") {
                st.cfg.bar.discord = smooth_core::config::DiscordPlace::Preview;
            }
        }
        st.language_choices = has("language-choices");
        st.settings_from = val("nav-from").and_then(|v| v.parse().ok());
        if has("no-recent") {
            st.cfg.search.recent = false;
        }
        if has("no-added") {
            st.cfg.search.added = false;
        }
        if has("no-all") {
            st.cfg.search.all_apps = false;
        }
        if has("no-wt") {
            st.has_wt = false;
        }
        if has("system-hidden") {
            use smooth_core::config::StartMenuItem as S;
            for item in [S::Run, S::ComputerManagement, S::DiskManagement, S::EventViewer, S::PowerOptions] {
                st.cfg.search.set_start_menu(item, false);
            }
        }
        if has("ocr-off") {
            st.cfg.feeds.screenshot_ocr = false;
        }
        match val("helper") {
            Some("on") => st.helper = crate::helper::Status::Running,
            Some("failed") => st.helper = crate::helper::Status::Failed,
            Some("none") => st.rights = os::helper::Rights::Whole,
            Some("raised") => st.rights = os::helper::Rights::Raised,
            Some("trial") => st.trial = true,
            _ => {}
        }
        if has("fullscreen-hold") {
            st.cfg.games.fullscreen = smooth_core::config::FullscreenBar::HoldEdge;
        }
        st.cfg.bar.edge = match val("edge") {
            Some("left") => Edge::Left,
            Some("right") => Edge::Right,
            Some("top") => Edge::Top,
            Some("bottom") => Edge::Bottom,
            _ => st.cfg.bar.edge,
        };
        let number = |f: &str, usual: f32| val(f).and_then(|v| v.parse().ok()).unwrap_or(usual);
        if has("music=full") {
            st.cfg.bar.music = smooth_core::config::Music::Full;
            st.code = None;
        }
        if args.iter().any(|a| a == "music=small") {
            st.cfg.bar.music = smooth_core::config::Music::Small;
        }
        if has("music=dots") {
            st.cfg.bar.music = smooth_core::config::Music::Dots;
        }
        if has("pins-demo") {
            st.cfg.bar.start_pins = Some(["Notes", "folder:Work|Notes|Terminal", "Terminal", "folder:Tools"].map(String::from).to_vec());
        }
        if has("make-folder") {
            let pins = views::start::saved_pinned(&st);
            let apps: Vec<String> = pins.into_iter().filter(|p| views::start::folder(p).is_none()).collect();
            if apps.len() >= 2 {
                st.lifted = Some(apps[0].clone());
                st.folder_preview = Some(apps[1].clone());
            }
        }
        if has("make-folder-name") {
            let pins = views::start::saved_pinned(&st);
            let apps: Vec<String> = pins.iter().filter(|p| views::start::folder(p).is_none()).cloned().collect();
            let name = if apps.len() >= 2 {
                let candidate = views::start::next_folder_name(&pins);
                if let Some((next, created)) = views::start::make_folder(pins, &apps[1], &apps[0], &candidate) {
                    st.cfg.bar.start_pins = Some(next);
                    Some(created)
                } else {
                    None
                }
            } else {
                views::start::folders(&pins).first().map(|s| (*s).to_string())
            };
            if let Some(name) = name {
                let mut tb = TextBox::new(&name);
                tb.select_all();
                st.drafts.insert(Field::FolderName, tb);
                st.renaming_folder = Some(name);
                st.field = Some(Field::FolderName);
            }
        }
        if has("marks-demo") {
            apply_marks_demo(&gfx, &mut st);
            // The same badge as a dot without a number.
            if let Some(b) = val("badge").and_then(|f| os::image::load(f, 64).ok()) {
                if let Some(m) = st.marks.first_mut() {
                    m.badge = Some(Arc::new(b));
                }
            }
            if has("dot") {
                if let Some(m) = st.marks.first_mut() {
                    m.badge = demo_badge(&gfx, "");
                }
            }
        }
        if has("gpu-demo") {
            if !st.cfg.bar.order.contains(&Island::Gpu) {
                let at = st.cfg.bar.order.iter().position(|i| *i == Island::Memory).map_or(0, |i| i + 1);
                st.cfg.bar.order.insert(at, Island::Gpu);
            }
            st.cfg.bar.show(Island::Gpu, true);
        }
        if has("no-heat") {
            if let Some(g) = &mut st.gpu {
                g.heat = None;
            }
        }
        if has("gpu-hot") {
            if let Some(g) = &mut st.gpu {
                g.load = 0.94;
                g.heat = Some(87.0);
            }
        }
        if has("no-gpu") {
            st.gpu = None;
            st.gpu_load.clear();
        }
        match val("gpu") {
            Some("load") => st.cfg.bar.gpu = smooth_core::config::GpuShows::Load,
            Some("heat") => st.cfg.bar.gpu = smooth_core::config::GpuShows::Heat,
            Some("both") => st.cfg.bar.gpu = smooth_core::config::GpuShows::Both,
            _ => {}
        }
        if has("downloads-demo") || args.first().is_some_and(|s| s == "downloads") {
            let folder = st.downloads.clone();
            st.transfers = vec![
                os::downloads::Download {
                    name: "Deep Rock Galactic".into(), source: Some("Steam"), folder: r"D:\Games\steamapps".into(),
                    received: 1288490189, total: Some(4 << 30),
                },
                os::downloads::Download {
                    name: "Mountain trails.zip".into(), source: Some("Edge"), folder: folder.clone(),
                    received: 372 << 20, total: Some(480 << 20),
                },
                os::downloads::Download {
                    name: "Concert.flac".into(), source: None, folder,
                    received: 18 << 20, total: None,
                },
            ];
        }
        if has("devices-demo") {
            use smooth_core::devices::{Device, Kind, Level, Source};
            st.devices = vec![
                Device {
                    id: "xbox wireless controller".into(),
                    name: "Xbox Wireless Controller".into(),
                    kind: Kind::Gamepad,
                    level: Level::Medium,
                    charging: false,
                    source: Source::XInput,
                },
                Device {
                    id: "mx master 3s".into(),
                    name: "MX Master 3S".into(),
                    kind: Kind::Mouse,
                    level: Level::Percent(84),
                    charging: false,
                    source: Source::Bluetooth,
                },
                Device {
                    id: "wh 1000xm5".into(),
                    name: "WH-1000XM5".into(),
                    kind: Kind::Headphones,
                    level: Level::Percent(14),
                    charging: false,
                    source: Source::Bluetooth,
                },
            ];
        }
        if has("limits-demo") {
            st.cfg.ai.count = smooth_core::config::Count::Used;
            // Installed on this computer or not: only their pictures are borrowed.
            for (id, name) in [("OpenAI.Codex_2p2nqsd0c76g0!App", "ChatGPT"), ("Claude_pzs8sxrjxfjjc!Claude", "Claude")] {
                st.apps.push(os::apps::App { id: id.into(), name: name.into(), ..Default::default() });
            }
            for (window, used) in st.accounts.iter_mut().flat_map(|p| &mut p.windows).zip([4.0, 93.0, 100.0, 74.0]) {
                window.used = used;
            }
        }
        if has("music=cover") {
            st.cfg.bar.music = smooth_core::config::Music::Cover;
        } else if has("music=small") {
            st.cfg.bar.music = smooth_core::config::Music::Small;
        } else if has("music=dots") {
            st.cfg.bar.music = smooth_core::config::Music::Dots;
        }
        if has("no-cover") {
            st.cover = None;
        }
        if has("record") {
            st.cfg.bar.music_record = true;
            if !matches!(args.first().map(String::as_str), Some("code" | "pill-code")) {
                st.code = None;
            }
        }
        if has("album-glass") {
            st.cfg.bar.music_glass = true;
            if !matches!(args.first().map(String::as_str), Some("code" | "pill-code")) {
                st.code = None;
            }
        }
        if has("unseen") {
            if !matches!(args.first().map(String::as_str), Some("code" | "pill-code")) {
                st.code = None;
            }
            for id in st.notes.iter().map(|n| n.id).collect::<Vec<_>>() {
                st.unseen.arrive(id);
            }
        }
        if has("no-pill") {
            st.cfg.bar.show(Island::Pill, false);
        }
        if has("no-room") {
            if let Some(m) = st.monitors.first_mut() {
                m.w = 960;
                m.h = 640;
            }
        }
        if has("shadow-demo") { st.cfg.look.shadow = true; }
        st.cfg.bar.scale = number("zoom", st.cfg.bar.scale);
        st.cfg.bar.gap = number("gap", st.cfg.bar.gap);
        st.cfg.look.round = number("round", st.cfg.look.round);
        st.cfg.look.colour_glass = has("colour=1");
        gfx.shared.set_corners(st.cfg.look.round);
        st.cfg.look.design = val("design").and_then(|d| Design::ALL.into_iter().find(|x| format!("{x:?}").to_lowercase() == d)).unwrap_or_default();
        if let Some(skin) = val("skin").and_then(smooth_core::config::SettingsSkin::parse) {
            st.cfg.look.settings_skin = skin;
        }
        if colours {
            if let Some(c) = accent {
                st.cfg.look.accent = c.hex();
            }
            if has("own-colour") && !st.cfg.look.accent_locked() {
                let look = &st.cfg.look;
                let hsv = crate::colour::Hsv::open(look, st.accent_of(look));
                st.cfg.look.use_colour(hsv.colour());
                st.show_colour(hsv);
            }
        }
        st.pal = st.palette_of(&st.cfg.look);
        if has("themes-demo") {
            use smooth_core::config::Theme;
            let original = st.cfg.look.clone();
            for (name, d, theme, accent) in [
                ("Ice", Design::Silver, Theme::Light, "#4574d8"),
                ("Mint", Design::Aurora, Theme::Dark, "#52eac4"),
                ("Sunset", Design::Liquid, Theme::Dark, "#ffa45c"),
            ] {
                st.cfg.look.design = d;
                st.cfg.look.theme = theme;
                st.cfg.look.accent = accent.into();
                st.cfg.save_theme(name);
            }
            st.cfg.look = original;
            st.cfg.save_theme("Winter");
            st.drafts.insert(Field::ThemeName, TextBox::new("Mint"));
        }
        if has("screens-demo") {
            use smooth_core::config::Theme;
            let original = st.cfg.look.clone();
            st.cfg.look.design = Design::Silver;
            st.cfg.look.theme = Theme::Light;
            st.cfg.look.accent = "#4574d8".into();
            st.cfg.save_theme("Ice");
            st.cfg.look = original;
            st.cfg.bar.per_screen = !has("same-screens");
            st.monitors.push(os::util::Monitor {
                id: 2,
                name: r"\\.\DISPLAY2".into(),
                key: "DISPLAY#GSM5B7F#4&2".into(),
                label: "LG UltraGear".into(),
                x: 1920,
                y: 0,
                w: 2560,
                h: 1440,
                scale: 1.0,
                primary: false,
            });
            st.cfg.edit_screen("DISPLAY#GSM5B7F#4&2", "LG UltraGear", |s| {
                s.edge = Some(Edge::Left);
                s.scale = Some(1.2);
                s.design = Some(Design::Liquid);
                s.theme = Some(Theme::Light);
            });
            st.cfg.edit_screen("DISPLAY#LEN40A9#4&3", "ThinkVision", |s| {
                s.edge = Some(Edge::Top);
                s.design = Some(Design::Obsidian);
            });
            st.edit_screen = Some("DISPLAY#GSM5B7F#4&2".into());
        }
        if has("sets-demo") {
            use smooth_core::config::{Hotkey, SetApp, SetPlace, Snap};
            st.monitors.push(os::util::Monitor {
                id: 2,
                name: r"\\.\DISPLAY2".into(),
                key: "DISPLAY#GSM5B7F#4&2".into(),
                label: "LG UltraGear".into(),
                x: 1920,
                y: 0,
                w: 2560,
                h: 1440,
                scale: 1.0,
                primary: false,
            });
            st.cfg.add_set(
                "Работа",
                vec![
                    SetApp { id: "MSEdge".into(), place: SetPlace { screen: String::new(), screen_name: String::new(), snap: Snap::Left, box_: None } },
                    SetApp { id: "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App".into(), place: SetPlace { screen: String::new(), screen_name: String::new(), snap: Snap::Right, box_: None } },
                    SetApp { id: "Notes".into(), place: SetPlace { screen: "DISPLAY#GSM5B7F#4&2".into(), screen_name: "LG UltraGear".into(), snap: Snap::Custom, box_: Some([0.1, 0.1, 0.8, 0.8]) } },
                ],
            );
            let _ = st.cfg.set_hotkey("Работа", Hotkey::parse("Ctrl+Alt+1"));
            st.cfg.add_set(
                "Игры",
                vec![
                    SetApp { id: "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into(), place: SetPlace { snap: Snap::Full, ..Default::default() } },
                ],
            );
            let _ = st.cfg.set_hotkey("Игры", Hotkey::parse("Ctrl+Alt+2"));
            st.edit_set = Some("Работа".into());
            st.pick_set_app = has("sets-pick");
        }
        if has("session-demo") {
            use smooth_core::config::{SetPlace, Snap};
            use smooth_core::session::{SavedWin, Snapshot};
            if st.monitors.len() < 2 {
                st.monitors.push(os::util::Monitor {
                    id: 2,
                    name: r"\\.\DISPLAY2".into(),
                    key: "DISPLAY#GSM5B7F#4&2".into(),
                    label: "LG UltraGear".into(),
                    x: 1920,
                    y: 0,
                    w: 2560,
                    h: 1440,
                    scale: 1.0,
                    primary: false,
                });
            }
            let yesterday = st.today().add(-1).at(23 * 60 + 40);
            st.history.previous = Some(Snapshot {
                session: 42,
                at: yesterday,
                windows: vec![
                    SavedWin {
                        id: "MSEdge".into(),
                        title: "Smooth Plus — GitHub".into(),
                        place: SetPlace { screen: "DISPLAY#DELA1D1#5&1".into(), screen_name: "DELL U2723QE".into(), snap: Snap::Left, box_: None },
                        minimized: false,
                    },
                    SavedWin {
                        id: "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App".into(),
                        title: "cargo build".into(),
                        place: SetPlace { screen: "DISPLAY#DELA1D1#5&1".into(), screen_name: "DELL U2723QE".into(), snap: Snap::Right, box_: None },
                        minimized: false,
                    },
                    SavedWin {
                        id: "Notes".into(),
                        title: "План на завтра".into(),
                        place: SetPlace { screen: "DISPLAY#GSM5B7F#4&2".into(), screen_name: "LG UltraGear".into(), snap: Snap::Full, box_: None },
                        minimized: false,
                    },
                ],
            });
        }
        if let Some(screen_id) = val("screen").and_then(|s| s.parse::<isize>().ok()) {
            st.monitor = screen_id;
        }
        for m in &st.monitors {
            let look = st.cfg.look_for(&m.key);
            st.pals.insert(m.id, st.palette_of(&look));
        }
        let name = args.first().map_or("bar", |s| s.as_str());
        if name == "sky-icons" {
            let icons = [
                (Sky::Clear, true), (Sky::Clear, false), (Sky::Partly, true), (Sky::Partly, false),
                (Sky::Cloudy, true), (Sky::Fog, true), (Sky::Rain, true), (Sky::Snow, true), (Sky::Storm, true),
            ];
            let (w, h) = ((608. * scale).ceil() as u32, (288. * scale).ceil() as u32);
            let bgra = gfx.offscreen(w, h, scale, |p| {
                for (y, dark) in [(0., true), (144., false)] {
                    p.fill(rect(0., y, 608., 144.), 0., rgb(if dark { 0x222b3c } else { 0xedf2f8 }));
                    for (i, (sky, day)) in icons.into_iter().enumerate() {
                        for (top, size) in [(16., 42.), (76., 17.), (110., 15.)] {
                            let r = rect(16. + i as f32 * 64., y + top, 64., size);
                            views::sky::sky_icon(p, sky, day, r.center(size, size), dark);
                        }
                    }
                }
            })?;
            return os::image::save_png(std::path::Path::new(args.get(1).map_or("out.png", String::as_str)), &Pixels { w, h, bgra });
        }
        if name == "note-area" {
            let text = match val("text") {
                Some(path) => std::fs::read_to_string(path).map_err(|_| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?,
                None if has("ru") => "На выходные\nПозвонить друзьям 👩‍👩‍👧\n\n☑ Купить билеты\n☐ Собрать рюкзак\n☐ Взять воду".into(),
                None => "Weekend plans\nCall friends 👩‍👩‍👧\n\n☑ Buy tickets\n☐ Pack a bag\n☐ Bring water".into(),
            };
            st.field = Some(Field::Note);
            st.area.edit = smooth_core::edit::TextArea::new(text.trim_start_matches('\u{feff}'));
            if let Some((a, b)) = val("mark").and_then(|v| v.split_once('-')) {
                st.area.edit.place(a.parse().unwrap_or(0), false);
                st.area.edit.place(b.parse().unwrap_or(0), true);
            } else {
                st.area.edit.place(val("caret").and_then(|v| v.parse().ok()).unwrap_or(0), false);
            }
            if let Some(y) = val("scroll").and_then(|s| s.parse().ok()) {
                st.area.scroll.set(smooth_motion::Animated::new(y));
                st.area.follow.set(false);
            }
            let ctx = Ctx { apps: 0, monitor: st.monitor, w: number("width", 500.).clamp(150., 4096.), h: number("height", 360.).clamp(100., 4096.), zoom: 1. };
            let (w, h) = ((ctx.w * scale).ceil() as u32, (ctx.h * scale).ceil() as u32);
            let bgra = gfx.offscreen(w, h, scale, |p| {
                let mut ui = Ui::new(p, &st, ctx);
                let r = rect(0., 0., ctx.w, ctx.h);
                ui.p.fill(r, 0., ui.c.solid);
                ui.area(r.inset(16., 16.), Field::Note, tr("Start writing…"));
                if let Some(c) = ui.out.caret {
                    ui.p.fill(c, 0.8, ui.c.accent);
                }
            })?;
            return os::image::save_png(std::path::Path::new(args.get(1).map_or("out.png", String::as_str)), &Pixels { w, h, bgra });
        }
        if name == "layers" {
            let dir = std::path::PathBuf::from(args.get(1).map_or(".", |s| s.as_str()));
            let names: Vec<_> = args[2.min(args.len())..].iter().filter(|a| *a != "light" && *a != "ru" && !a.contains('=')).collect();
            // Sharp enough to be seen from up close.
            crate::icons::SIZE.store(256, std::sync::atomic::Ordering::Relaxed);
            let picture = |f: &str| val(f).and_then(|p| os::image::load(p, 512).ok()).map(|p| Bitmap::new(p.w, p.h, p.bgra));
            let mut icons = std::collections::HashMap::from([("Notes".to_string(), picture("icon"))]);
            icons.insert(format!("{}{}", crate::icons::FACE, val("face").unwrap_or("")), picture("face"));
            let edge = st.cfg.bar.edge;
            let staged = || {
                let mut st = demo(!has("light"), None, val("accent").and_then(Color::parse));
                st.cfg.bar.edge = edge;
                st.notes[0].face = val("face").map(|f| smooth_core::toast::Face { path: f.into(), round: true });
                if let Some(p) = val("cover").and_then(|p| os::image::load(p, 640).ok()) {
                    let tint = smooth_core::color::accent(&p.rgba());
                    st.cover = Some((Arc::new(p.clone()), Bitmap::new(p.w, p.h, p.bgra), tint));
                }
                st
            };
            return layers(&gfx, staged, icons, &dir, &names, scale);
        }
        let Some(mut list) = pick(&mut st, name) else {
            eprintln!("unknown view: {name}");
            std::process::exit(2);
        };
        if has("tip") && matches!(list.as_slice(), [What::Settings(_)]) {
            list.push(What::SettingsTip(String::new(), st.monitor));
        }
        if name == "bar" {
            for mode in [
                ("pill-toast-reply", "pill-toast-reply"),
                ("pill-event", "pill-event"),
                ("pill-toast", "pill-toast"),
                ("pill-device-low", "pill-device-low"),
                ("pill-reply-empty", "pill-reply-empty"),
                ("reply-empty", "pill-reply-empty"),
                ("pill-reply-sending", "pill-reply-sending"),
                ("reply-sending", "pill-reply-sending"),
                ("pill-reply-failed", "pill-reply-failed"),
                ("reply-failed", "pill-reply-failed"),
                ("pill-reply-sent", "pill-reply-sent"),
                ("reply-sent", "pill-reply-sent"),
                ("pill-reply", "pill-reply"),
            ] {
                if has(mode.0) {
                    let _ = pick(&mut st, mode.1);
                    break;
                }
            }
        }
        if let Some(frac) = val("ring").and_then(|v| v.parse::<f32>().ok()) {
            if let Some(t) = &mut st.toast {
                t.timer = Countdown::fixed(frac);
            }
        }
        if name == "clips-qr" && has("long") {
            let long = format!("https://example.com/very-long-link/{}", "a".repeat(1300));
            st.stash.push(StashKind::Text(long), os::util::now(), None);
            st.clips = st.stash.find(st.draft(Field::Clips), st.sort);
            st.selected = st.newest();
            st.qr_item = None;
        }
        // Off-screen check with a local PNG, without reading the user's clipboard or history.
        if let ("clips" | "clips-pictures", Some(sample)) = (name, val("ocr-sample")) {
            let path = std::path::PathBuf::from(sample);
            let enabled = st.cfg.feeds.recognizes_shots();
            let text = if enabled {
                std::thread::spawn(move || {
                    let mut answer = None;
                    os::ocr::background(|ready| {
                        if let (true, Some(root)) = (ready, path.parent()) {
                            answer = os::ocr::read(root, &path, || false);
                        }
                    });
                    answer
                }).join().ok().flatten()
            } else {
                None
            };
            let p = os::image::load(sample, 2048)?;
            let info = Picture { w: p.w, h: p.h, bytes: std::fs::metadata(sample).map_or(0, |m| m.len()), shot: true };
            st.stash.push(StashKind::Image(sample.into()), os::util::now(), Some(info));
            st.stash.items[0].ocr = text;
            st.drafts.insert(Field::Clips, TextBox::new(val("query").unwrap_or("")));
            st.clips = st.stash.find_with_ocr(st.draft(Field::Clips), st.sort, enabled);
            st.selected = st.newest();
        }
        if let Some(stage) = val("text").and_then(|v| {
            use crate::jobs::ocr::TextStage;
            match v {
                "busy" => Some(TextStage::Busy),
                "done" => Some(TextStage::Done),
                "none" => Some(TextStage::Empty),
                "failed" => Some(TextStage::Failed),
                "changed" => Some(TextStage::Changed),
                "nolang" => Some(TextStage::NoLanguage),
                _ => None,
            }
        }) {
            if name == "shot" {
                if let Some(id) = st.shot.map(|s| s.id) {
                    st.text_copy = Some(crate::jobs::ocr::TextCopy::preview(id, stage));
                }
            } else if matches!(name, "clips" | "clips-pictures") {
                if name == "clips-pictures" {
                    st.sort = Sort::All;
                    st.clips = st.stash.find(st.draft(Field::Clips), st.sort);
                }
                if let Some((idx, &id)) = st.clips.iter().enumerate().find(|(_, id)| {
                    st.stash.get(**id).is_some_and(|i| matches!(i.kind, StashKind::Image(_)))
                }) {
                    st.selected = idx;
                    st.text_copy = Some(crate::jobs::ocr::TextCopy::preview(id, stage));
                }
            }
        }
        if let Some(What::Settings(p)) = list.first_mut() {
            if has("expanded") {
                for key in ["more", "keys", "start", "online"] {
                    st.settings_view.toggle(*p, key);
                }
            }
            if let Some(q) = val("find") {
                st.drafts.insert(Field::FindSetting, TextBox::new(q));
                st.field = Some(Field::FindSetting);
            } else if let Some(hit) = val("found").and_then(|q| views::settings::matches(&st, q).first().cloned()) {
                *p = hit.page;
                st.find.target.set(Some((*p, hit.row)));
            }
            if has("undo-demo") {
                let mut before = st.cfg.clone();
                before.look.shadow = !before.look.shadow;
                st.undo.record(*p, None, before, st.cfg.clone(), Instant::now());
            }
        }
        // Settings further down.
        st.jump.set(val("scroll").and_then(|s| s.parse().ok()));
        let out = args.get(1).cloned().unwrap_or("out.png".into());
        // The first pass finds out which pictures are needed.
        for _ in 0..2 {
            let viewport = (number("width", 1920.0).clamp(480.0, 7680.0), number("height", 1080.0).clamp(360.0, 4320.0));
            let (w, h, px) = paint(&gfx, &st, &list, scale, viewport,
                number("nav-progress", if has("nav-open") { 1.0 } else { -1.0 }),
                val("nav-hover").and_then(|v| v.parse().ok()),
                val("nav-press").and_then(|v| v.parse().ok()),
                (number("popup-ms", 500.0), has("popup-out")), has("drop-demo"))?;
            let wanted: Vec<String> = st.wanted.borrow_mut().drain().collect();
            for k in wanted {
                let i = crate::icons::load(&k).map(|p| Bitmap::new(p.w, p.h, p.bgra));
                st.icons.borrow_mut().insert(k, i);
            }
            os::image::save_png(std::path::Path::new(&out), &Pixels { w, h, bgra: px })?;
        }
        Ok(())
    }
}

fn sample_notes(st: &mut State, name: &str) {
    use crate::notes::Shelf;
    let data = &mut st.notebook;
    *data = Default::default();
    if name == "notes-empty" { return }
    let books = [data.books[0].id, data.add_book(tr("Work").into()), data.add_book(tr("Travel").into())];
    let titles = [tr("Weekend in the mountains"), tr("Shopping list"), tr("Design meeting"),
        tr("Places to visit"), tr("Books to read"), tr("Packing list"), tr("Next week"),
        tr("Birthday ideas"), tr("Coffee shops"), tr("Kitchen shelves"), tr("Train tickets"), tr("Recipe ideas")];
    let bin = matches!(name, "notes-bin" | "notes-ask");
    for i in 0..if name == "notes-many" { 2000 } else { 12 } {
        let id = data.add(books[(i + 2) % 3], st.now - i as i64 * 32900 - 240);
        let n = data.get_mut(id).unwrap();
        n.text = titles[i % titles.len()].into();
        if i >= titles.len() { n.text.push_str(&format!(" · {}", i + 1)); }
        n.text.push('\n');
        n.text.push_str(match i % 12 {
            0 => tr("Meet at the station at 8:30."),
            1 => tr("Milk, coffee and fresh bread"),
            2 => tr("Review the new sketches on Friday"),
            3 => tr("The old town and the botanical garden"),
            4 => tr("The Little Prince"),
            5 => tr("A jacket and comfortable shoes"),
            6 => tr("Call the dentist on Monday"),
            7 => tr("A photo album"),
            8 => tr("Try the new place by the station"),
            9 => tr("Measure the wall by the window"),
            10 => tr("Meet at the station at 8:30."),
            _ => tr("Pear and cinnamon pie"),
        });
        if i == 0 {
            n.text.push_str(&format!("\n{}\n\n☑ {}\n☑ {}\n☐ {}\n☐ {}\n\n{}\n{}", tr("Take the trail along the river and stop for lunch by the lake."), tr("Buy tickets"), tr("Book a room"), tr("Charge the camera"), tr("Pack a thermos"), tr("Sunday"), tr("Walk to the waterfall before the train home.")));
        } else if i == 1 || i == 5 {
            n.text.push_str(&format!("\n☐ {}\n☑ {}", tr("Water"), tr("Fruit")));
        } else if i == 4 {
            n.text.push_str(&format!("\n{}\n", tr("A chapter every night")).repeat(50));
        }
        n.pinned = i == 0;
        if i == 2 { n.remind = Some(st.now + 3600); }
        if bin && i < 4 { n.removed = Some(st.now); }
    }
    st.pad.shelf = if bin { Shelf::Bin } else { Shelf::All };
    st.pad.narrow = name == "notes-narrow";
    if name == "notes-search" {
        st.drafts.insert(Field::NoteSearch, TextBox::new(tr("station")));
        st.field = Some(Field::NoteSearch);
    }
    st.note_rows();
}

fn pick(st: &mut State, name: &str) -> Option<Vec<What>> {
    if matches!(
        name,
        "pill-toast-reply"
            | "pill-reply"
            | "pill-reply-empty"
            | "pill-reply-sending"
            | "pill-reply-failed"
            | "pill-reply-sent"
            | "notes-reply"
            | "reply"
            | "reply-failed"
            | "reply-sending"
    ) {
        st.notes[0].reply = Some(smooth_core::toast::Reply { input: "answer".into(), placeholder: String::new(), arguments: "demo".into() });
    }
    // --render settings-{general,games,clocks,keys,islands,bar,icons,quicktiles,monitors,
    // look,colors,motion,search,clipboard,windows,previous,alerts,home,timers,notes,
    // feeds,ai,backup,confirm,about} or settings-island-{status,pill,discord,memory,
    // gpu,disk,folder,ai,github,notes}.
    let page = |s: &str| Page::ALL.into_iter().find(|p| match p {
        Page::Island(i) => format!("island-{i:?}").to_lowercase() == s,
        _ => format!("{p:?}").to_lowercase() == s,
    });
    let island = |s: &str| Island::ALL.iter().copied().find(|i| format!("{i:?}").to_lowercase() == s);
    Some(vec![match name {
        "bar" => return Some(vec![]),
        "home" => What::Home,
        "home-stopwatch" => {
            st.clock_tool = ClockTool::Stopwatch;
            st.stopwatch = Stopwatch { elapsed_ms: 83_000, started: Some(Instant::now()) };
            What::Home
        }
        "home-alarms" => {
            st.clock_tool = ClockTool::Alarm;
            st.alarms.add(7, 30, if smooth_core::i18n::russian() { "Подъём".into() } else { "Wake up".into() }, 0);
            st.alarms.add(18, 0, if smooth_core::i18n::russian() { "Тренировка".into() } else { "Workout".into() }, 0);
            st.alarms.items[1].enabled = false;
            if std::env::args().any(|a| a == "alarms=many") {
                for h in [9, 12, 21] {
                    st.alarms.add(h, 15, String::new(), 0);
                }
            }
            st.ringing = Some(Ringing {
                id: 1,
                hour: 7,
                minute: 30,
                label: if smooth_core::i18n::russian() { "Подъём".into() } else { "Wake up".into() },
                since: Instant::now(),
            });
            What::Home
        }
        "pill-stopwatch" => {
            st.code = None;
            st.stopwatch = Stopwatch { elapsed_ms: 125_000, started: Some(Instant::now()) };
            What::Island(Island::Pill)
        }
        "pill-alarm" => {
            st.code = None;
            st.ringing = Some(Ringing {
                id: 1,
                hour: 7,
                minute: 30,
                label: if smooth_core::i18n::russian() { "Подъём".into() } else { "Wake up".into() },
                since: Instant::now(),
            });
            What::Island(Island::Pill)
        }
        "pill-event" => {
            st.code = None;
            let mut note = st.notes[0].clone();
            note.id = 0;
            note.title = tr("Team meeting").into();
            note.body = smooth_core::event_reminders::body(st.today().at(870), 600, false, tr("Room 2"), st.h24());
            let to = To::Event(st.today(), Some("https://meet.example.org".into()));
            st.toast = Some(Toast::new(note, Instant::now(), Duration::from_secs(60), to));
            What::Island(Island::Pill)
        }
        "pill-device-low" => {
            st.code = None;
            st.toast = Some(Toast::new(
                os::notify::Note {
                    id: 0,
                    app: smooth_core::NAME.into(),
                    aumid: String::new(),
                    program: String::new(),
                    title: "WH-1000XM5".into(),
                    body: format!("{} · 14%", tr("Low battery")),
                    at: os::util::now(),
                    face: None,
                    link: None,
                    reply: None,
                },
                Instant::now(),
                Duration::from_secs(10),
                To::Devices(smooth_core::devices::Kind::Headphones),
            ));
            What::Island(Island::Pill)
        }
        "pill-reply" | "pill-reply-empty" | "pill-reply-sending" | "pill-reply-failed" | "pill-reply-sent" => {
            st.code = None;
            st.toast = None;
            let stage = match name {
                "pill-reply-sending" => ReplyStage::Sending,
                "pill-reply-failed" => ReplyStage::Failed,
                "pill-reply-sent" => ReplyStage::Sent(Instant::now() + Duration::from_secs(2)),
                _ => ReplyStage::Editing,
            };
            st.replying = Some(Replying { note: st.notes[0].clone(), stage, where_: ReplyWhere::Island(st.monitor) });
            st.field = matches!(stage, ReplyStage::Editing | ReplyStage::Failed).then_some(Field::Reply);
            let text = match name {
                "pill-reply-empty" | "pill-reply-sent" => "",
                _ if smooth_core::i18n::russian() => "Да, до завтра!",
                _ => "Yes, see you tomorrow!",
            };
            st.drafts.insert(Field::Reply, TextBox::new(text));
            What::Island(Island::Pill)
        }
        "month" => {
            st.month = true;
            st.tab = Tab::Todo;
            What::Home
        }
        "reply" | "reply-failed" | "reply-sending" => {
            st.tab = Tab::Notes;
            let stage = match name {
                "reply-failed" => ReplyStage::Failed,
                "reply-sending" => ReplyStage::Sending,
                _ => ReplyStage::Editing,
            };
            st.replying = Some(Replying { note: st.notes[0].clone(), stage, where_: ReplyWhere::Home });
            st.field = (stage != ReplyStage::Sending).then_some(Field::Reply);
            st.drafts.insert(Field::Reply, TextBox::new(if smooth_core::i18n::russian() { "Да, до завтра!" } else { "Yes, see you tomorrow!" }));
            What::Home
        }
        "notes" | "notes-empty" | "notes-search" | "notes-bin" | "notes-many" | "notes-narrow" | "notes-ask" => {
            sample_notes(st, name);
            if name == "notes-ask" {
                return Some(vec![What::Notes, What::Menu(Menu::EmptyBin)]);
            }
            What::Notes
        }
        "notifications" | "notes-reply" | "reply-sent" => {
            if name == "reply-sent" {
                st.notes.retain(|n| n.id != 1);
                st.sent_until = Some(Instant::now() + Duration::from_secs(2));
            }
            st.tab = Tab::Notes;
            What::Home
        }
        "start" => What::Start,
        "start-recents" | "start-recents-empty" => {
            st.field = Some(Field::Search);
            st.search_recents = true;
            st.search_history.clear();
            if name == "start-recents" {
                for key in [
                    "page:ms-settings:display",
                    "cmd:Task Manager",
                    "web:Windows 11 keyboard shortcuts",
                    r"file:C:\Users\Ada\Documents",
                    r"file:C:\Users\Ada\Documents\North Coast — photographs, maps and a very long list of places to visit this summer.pdf",
                    "app:Microsoft.WindowsTerminal_8wekyb3d8bbwe!App",
                ] {
                    st.search_history.remember(key, key.ends_with("Documents"));
                }
            }
            st.results = crate::search::recents(st);
            st.selected = usize::MAX;
            What::Start
        }
        "search" => {
            st.drafts.insert(Field::Search, TextBox::new("no"));
            st.field = Some(Field::Search);
            st.results = crate::search::results(st, "no");
            What::Start
        }
        "code" => What::Code,
        "update" | "updating" | "updated" | "stuck" => {
            st.update = new_version(name != "updated");
            match name {
                "updating" => st.update.stage = Stage::Fetching(0.46),
                "stuck" => st.update.stage = Stage::Failed(tr("What arrived is not what was published").into()),
                _ => {}
            }
            What::Update
        }
        "clips" | "clips-qr" | "clips-pictures" | "clips-search" | "clips-empty" | "clips-pinned" | "clips-emoji" | "clips-emoji-search" | "shot" | "pill-shot" => {
            copy(st);
            if name.ends_with("pictures") {
                st.sort = Sort::Pictures;
            }
            if name.starts_with("clips-emoji") {
                st.sort = Sort::Emoji;
                for g in ["🔥", "😂", "👍", "❤️", "→", "₽", "✓", "—"] {
                    st.recent_emojis.record(g);
                }
                if name.ends_with("search") {
                    st.drafts.insert(Field::Clips, TextBox::new(if smooth_core::i18n::russian() { "стрелка" } else { "arrow" }));
                }
            }
            if name == "clips-search" {
                st.drafts.insert(Field::Clips, TextBox::new("the"));
            }
            if name.ends_with("empty") {
                st.stash = Default::default();
            }
            if name.ends_with("pinned") {
                st.stash.clear();
            }
            st.field = Some(Field::Clips);
            if st.sort == Sort::Emoji {
                st.emoji_sections = smooth_core::emoji::sections(st.draft(Field::Clips), &st.recent_emojis);
                st.selected = 0;
            } else {
                st.clips = st.stash.find(st.draft(Field::Clips), st.sort);
                st.selected = st.newest();
                if name == "clips-qr" {
                    if let Some((idx, &id)) = st.clips.iter().enumerate().find(|(_, id)| {
                        st.stash.get(**id).is_some_and(|i| i.link().is_some())
                    }) {
                        st.selected = idx;
                        st.qr_item = Some(id);
                    }
                }
            }
            match name {
                "shot" => What::Shot,
                "pill-shot" => {
                    (st.track, st.code) = (None, None);
                    What::Island(Island::Pill)
                }
                _ => What::Clips,
            }
        }
        "about" => {
            st.update = new_version(true);
            What::Settings(Page::About)
        }
        "newer" => {
            st.update = new_version(true);
            What::Home
        }
        "switcher" => What::Switcher,
        "windows" => What::Windows("Notes".into()),
        "media-preview" | "media-paused" => {
            let id = "MSEdge";
            st.players.push(os::media::Player { key: 1, app: id.into(), playing: name == "media-preview", can_play_pause: true, can_prev: true, can_next: true });
            st.owner.insert(401, id.into());
            st.wins.push(os::wins::Win { hwnd: 401, title: "Northern Lights – The Quiet Hours".into(), aumid: id.into(), exe: String::new(), pid: 1, class: String::new(), minimized: true, monitor: 1 });
            What::Windows(id.into())
        }
        // `discord-tray` is Discord with only its tray icon.
        "discord-windows" | "discord-tray" | "discord-many" => {
            let id = "Discord";
            st.cfg.bar.discord = smooth_core::config::DiscordPlace::Preview;
            st.apps.push(os::apps::App { id: id.into(), name: id.into(), target: crate::discord::PREVIEW.into(), ..Default::default() });
            for n in 0..match name { "discord-tray" => 0, "discord-many" => 3, _ => 1 } {
                st.owner.insert(410 + n, id.into());
                st.wins.push(os::wins::Win { hwnd: 410 + n, title: "general | Friends - Discord".into(), aumid: id.into(), exe: crate::discord::PREVIEW.into(), pid: 1, class: String::new(), minimized: n == 0, monitor: 1 });
            }
            What::Windows(id.into())
        }
        "carried" => What::Carried(61),
        "quick" => What::Quick(Quick::Main),
        "quick-custom" => {
            use smooth_core::config::QuickTile as Q;
            st.cfg.bar.quick_tiles = vec![
                Q::Quiet, Q::Focus, Q::Theme, Q::Screenshot,
                Q::ColorPicker, Q::NightLight, Q::Clipboard, Q::Desktop,
                Q::TaskManager, Q::Calculator, Q::Settings, Q::BarSettings,
            ];
            What::Quick(Quick::Main)
        }
        "quick-lock-tip" | "quick-settings-tip" | "quick-power-tip" => {
            let label = match name {
                "quick-lock-tip" => tr("Lock"),
                "quick-settings-tip" => tr("Windows settings"),
                _ => tr("Power"),
            };
            return Some(vec![What::Quick(Quick::Main), What::Tip(label.into())]);
        }
        "quick-power" => return Some(vec![What::Quick(Quick::Main), What::Menu(Menu::Power)]),
        "start-power" => return Some(vec![What::Start, What::Menu(Menu::Power)]),
        "notes-clear" => {
            st.tab = Tab::Notes;
            return Some(vec![What::Home, What::Menu(Menu::NotesClear)]);
        }
        "menu-power" => What::Menu(Menu::Power),
        "menu-system" => What::Menu(Menu::System),
        "tray-quick" | "tray-pins" | "tray-bar" => {
            for (id, label) in [
                ("Microsoft.Windows.Explorer", "Explorer"),
                (r"C:\Windows\System32\notepad.exe", "Notepad"),
                (r"C:\Windows\System32\Taskmgr.exe", "Task Manager"),
                ("MSEdge", "Microsoft Edge"),
                (r"C:\Windows\System32\SnippingTool.exe", "Snipping Tool"),
                (r"C:\Windows\System32\mstsc.exe", "Remote Desktop"),
            ] {
                let Some(p) = crate::icons::load(id) else { continue };
                let i = st.tray.len();
                // Some come in a single shade, made for a taskbar of the other kind.
                let p = if i == 2 { crate::tile::shade(&p, 0) } else { p };
                st.keep_tray(i, Some(&p));
                let mut icon = os::tray::Icon::default();
                icon.tip = label.into();
                icon.pin_key = id.into();
                icon.image = Some(Arc::new(p));
                st.tray.push(icon);
                if matches!(i, 0 | 2 | 3) {
                    st.cfg.bar.toggle_tray_pin(id);
                }
            }
            match name {
                "tray-bar" => {
                    st.cfg.bar.order.retain(|i| !matches!(i, Island::Wallpaper | Island::Github | Island::Ai));
                    st.tasks.retain(|t| matches!(t.id.as_str(), "Microsoft.Windows.Explorer" | "MSEdge" | "Notes"));
                    st.code = None;
                    return Some(vec![]);
                }
                "tray-quick" => What::Quick(Quick::Main),
                _ => What::Quick(Quick::Tray),
            }
        }
        "wifi" | "wifi-scanning" | "wifi-empty" => {
            if name == "wifi-scanning" {
                st.net.scanning = true;
            }
            if name == "wifi-empty" {
                st.net.networks.clear();
            }
            What::Quick(Quick::Wifi)
        }
        "bluetooth" => What::Quick(Quick::Bluetooth),
        "mixer" | "mixer-empty" => {
            st.mixer = true;
            if name == "mixer-empty" {
                st.sound.sessions.clear();
            }
            What::Quick(Quick::Main)
        }
        "sound" => What::Quick(Quick::Sound),
        "power" => What::Quick(Quick::Power),
        "weather" => What::Weather,
        "weather-tip" => {
            let &(_, low, high, sky) = st.weather.as_ref()?.days.iter().find(|d| d.3 == Sky::Snow)?;
            return Some(vec![What::Weather, What::Tip(views::widgets::day_tip(st, low, high, sky))]);
        }
        "downloads" => What::Downloads,
        "menu" => What::Menu(Menu::App("Notes".into())),
        "menu-start" => What::Menu(Menu::StartApp("Notes".into())),
        "menu-folder" => What::Menu(Menu::StartFolder(tr("Folder").into())),
        "menu-bar" => What::Menu(Menu::Bar),
        "menu-tray" => What::Menu(Menu::Tray(None, "icon".into())),
        "menu-quit" => What::Menu(Menu::Quit),
        "menu-unsaved" => What::Menu(Menu::Unsaved),
        "menu-explorer" => What::Menu(Menu::Explorer),
        "menu-theme" => What::Menu(Menu::Theme("Winter".into())),
        "menu-set" => What::Menu(Menu::Set("Работа".into())),
        "menu-restore" => What::Menu(Menu::RestoreSession),
        "menu-lock" => What::Menu(Menu::Session(Session::Lock)),
        "menu-sleep" => What::Menu(Menu::Session(Session::Sleep)),
        "menu-signout" => What::Menu(Menu::Session(Session::SignOut)),
        "menu-restart" => What::Menu(Menu::Session(Session::Restart)),
        "menu-shutdown" => What::Menu(Menu::Session(Session::ShutDown)),
        "menu-stash-clear" => What::Menu(Menu::StashClear),
        "menu-stash" => {
            copy(st);
            let id = st.stash.items.iter().find(|i| matches!(i.kind, StashKind::Image(_))).map_or(1, |i| i.id);
            What::Menu(Menu::Stash(id))
        }
        "menu-notes-clear" => What::Menu(Menu::NotesClear),
        "menu-uninstall" => What::Menu(Menu::Uninstall("Notes".into())),
        "menu-bluetooth" => {
            if let Some(d) = st.sound.devices.first_mut() {
                d.container = "a".into();
            }
            st.sound.device = "b".into();
            What::Menu(Menu::Bluetooth("a".into()))
        }
        "menu-bluetooth-forget" => What::Menu(Menu::BluetoothForget("a".into())),
        "tip" => What::Tip("Visual Studio Code".into()),
        "app-volume" | "app-volume-muted" => {
            let muted = name.ends_with("muted");
            st.app_volume = Some(AppVolume {
                id: "MSEdge".into(),
                volume: if muted { 0.0 } else { 0.62 },
                muted,
                until: Instant::now() + Duration::from_secs(60),
            });
            What::AppVolume
        }
        "welcome-try" => {
            st.trial = true;
            st.first_launch = true;
            What::Welcome(0)
        }
        "home-try" => {
            st.trial = true;
            st.first_launch = true;
            What::Home
        }
        "welcome1-try" | "welcome2-try" => {
            st.trial = true;
            st.first_launch = true;
            What::Welcome(if name.contains('1') { 1 } else { 2 })
        }
        "welcome0" => What::Welcome(0),
        "welcome1" => What::Welcome(1),
        "welcome2" => What::Welcome(2),
        _ => match name.split_once('-') {
            Some(("settings", p)) => What::Settings(page(p)?),
            Some(("widget", i)) => What::Widget(island(i)?),
            Some(("pill", mode)) => {
                if mode != "music" {
                    st.track = None;
                }
                let soon = Instant::now() + Duration::from_secs(60);
                match mode {
                    "toast" | "toast-reply" => st.toast = st.notes.first().map(|n| Toast::new(n.clone(), Instant::now(), Duration::from_secs(60), To::Sender)),
                    "agent" => st.agents = Some(vec![agent("Dark theme for the settings", Phase::Question)]),
                    "agents" => st.agents = Some(vec![agent("Dark theme for the settings", Phase::Working), agent("Release notes", Phase::Working)]),
                    "code" => {}
                    "volume" => st.volume_until = Some(soon),
                    "timer" => st.timer = Some(Timer { total: 1500, ends: Instant::now() + Duration::from_secs(1112), paused: None, focus: true }),
                    _ => {}
                }
                st.cfg.alerts.agents = Agents::All;
                if mode != "code" {
                    st.code = None;
                }
                if mode == "next" {
                    st.events[0].start = st.now + 720;
                }
                What::Island(Island::Pill)
            }
            _ => return None,
        },
    }])
}

/// Somebody has been copying for a while; the pictures are the ones Windows comes with.
fn copy(st: &mut State) {
    let utc = os::util::now();
    let mut put = |k, ago, p| {
        st.stash.push(k, utc - ago, p);
    };
    let mut at = 86400 * 3;
    for (i, name) in [
        "Screen\\img105",
        "Wallpaper\\ThemeB\\img25",
        "Wallpaper\\ThemeC\\img30",
        "Screen\\img104",
        "Wallpaper\\ThemeD\\img33",
        "Wallpaper\\ThemeA\\img21",
        "Wallpaper\\Windows\\img19",
        "Screen\\img101",
    ]
    .into_iter()
    .enumerate()
    {
        let path = format!("C:\\Windows\\Web\\{name}.jpg");
        if let Ok(Pixels { w, h, .. }) = os::image::load(&path, 4096) {
            let bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
            put(StashKind::Image(path), at, Some(Picture { w, h, bytes, shot: i % 2 == 1 }));
            at /= 3;
        }
    }
    put(StashKind::Text("#2f7cf6".into()), 400, None);
    put(
        StashKind::Text("The harbour office opens at eight. Bring the blue folder and both sets of keys, and ask for the tide table at the desk.\n\nThe boat leaves from the second pier.".into()),
        200,
        None,
    );
    put(StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), r"C:\Windows\win.ini".into()]), 120, None);
    put(StashKind::Text("https://www.rust-lang.org/learn".into()), 50, None);
    if let Some(i) = st.stash.items.iter().find(|i| i.shot()) {
        st.shot = Some(Shot { id: i.id, until: Instant::now() + Duration::from_secs(60), away: false });
    }
}

/// The parts of views, each in a file of its own and without the glass, for putting them together elsewhere.
/// `layers.json` says where everything goes. A view can have a value: `pill-volume:0.4`, `search:timer 10`.
fn layers(gfx: &Rc<Gfx>, demo: impl Fn() -> State, mut icons: std::collections::HashMap<String, Option<Rc<Bitmap>>>, dir: &std::path::Path, names: &[&String], scale: f32) -> Result<()> {
    let _ = std::fs::create_dir_all(dir);
    let sh = &gfx.shared;
    let four = |r: Rect| serde_json::json!([r.x, r.y, r.w, r.h]);
    let hex = |c: Color| serde_json::json!([c.r, c.g, c.b, c.a]);
    let mut all = serde_json::Map::new();
    for (n, full) in names.iter().enumerate() {
        let (name, value) = full.split_once(':').unwrap_or((full, ""));
        let mut st = demo();
        let Some(list) = pick(&mut st, name) else {
            eprintln!("unknown view: {name}");
            continue;
        };
        let number = value.parse::<f32>().ok();
        match (name, number) {
            ("pill-volume", Some(v)) => st.sound.volume = v,
            ("pill-timer", Some(v)) => st.timer = Some(Timer { total: 600, ends: Instant::now(), paused: None, focus: false }).map(|t| Timer { ends: t.ends + Duration::from_secs_f32(v), ..t }),
            ("switcher", Some(v)) => {
                st.selected = v as usize;
                st.switch.truncate(6);
            }
            ("search", _) if !value.is_empty() => {
                st.drafts.insert(Field::Search, TextBox::new(value));
                st.results = crate::search::results(&st, value);
                st.selected = 0;
            }
            _ => {}
        }
        let mut ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0, zoom: 1.0 };
        let whole = list.is_empty();
        let parts: Vec<(What, Rect)> = if whole {
            layout::islands(&st, sh, &mut ctx, None).into_iter().map(|(i, r)| (What::Island(i), r)).collect()
        } else {
            let s = views::size(&st, sh, ctx, &list[0]);
            vec![(list[0].clone(), rect(0.0, 0.0, s.0, s.1))]
        };
        for (what, r) in parts {
            let key = match &what {
                What::Island(i) if whole => format!("{full}/{}", format!("{i:?}").to_lowercase()),
                _ => full.to_string(),
            };
            let file = |k: &str| format!("{n}{}{k}.png", if whole { key.rsplit('/').next().unwrap_or("") } else { "" });
            let mut out = Out::default();
            // Twice: the first time finds out which pictures are needed.
            for _ in 0..2 {
                st.icons.borrow_mut().extend(icons.clone());
                let (w, h) = ((r.w * scale).ceil() as u32, (r.h * scale).ceil() as u32);
                let bgra = gfx.offscreen(w, h, scale, |p| {
                    let pal = st.pal_for(ctx.monitor, &what);
                    p.inner(rect(0.0, 0.0, r.w, r.h), |p| {
                        let mut ui = Ui::with_pal(p, &st, ctx, pal);
                        views::draw(&mut ui, &what);
                        out = ui.out;
                        out.parts.iter().for_each(|x| draw_part(p, &pal, x));
                        if let Some((rr, bmp)) = &out.record {
                            draw_record(p, &pal, bmp, *rr);
                        }
                        if let Some(spec) = &out.countdown {
                            p.ring(spec.r.cx(), spec.r.cy(), spec.radius, spec.width, spec.fraction, spec.color, spec.track);
                        }
                    });
                    if let Some((a, h)) = out.body {
                        p.clip(a);
                        p.inner(rect(a.x, a.y, a.w, h), |p| {
                            let mut ui = Ui::with_pal(p, &st, ctx, pal);
                            views::body(&mut ui, &what);
                            let parts = ui.out.parts;
                            parts.iter().for_each(|x| draw_part(p, &pal, x));
                        });
                        p.unclip();
                    }
                })?;
                os::image::save_png(&dir.join(file("")), &Pixels { w, h, bgra })?;
                for k in st.wanted.borrow_mut().drain() {
                    icons.entry(k.clone()).or_insert_with(|| crate::icons::load(&k).map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                }
            }
            let mut sprites = vec![];
            for (i, s) in out.sprites.iter().enumerate() {
                let mark = out.marks.get(&s.key);
                let edge = st.edge_on(ctx.monitor);
                let dot = mark.and_then(|m| m.badge.as_deref()).is_some_and(badge_is_dot);
                let badge = mark_badge_rect(s.r, scale, 1.0, dot, Some((edge, edge.along(r.w, r.h))));
                let bounds = if mark.is_some_and(|m| m.badge.is_some()) {
                    let (x, y) = (s.r.x.min(badge.x), s.r.y.min(badge.y));
                    rect(x, y, s.r.right().max(badge.right()) - x, s.r.bottom().max(badge.bottom()) - y)
                } else { s.r };
                let (w, h) = ((bounds.w * scale * 1.5).ceil() as u32, (bounds.h * scale * 1.5).ceil() as u32);
                let bgra = gfx.offscreen(w, h, scale * 1.5, |p| {
                    let a = if bounds == s.r { p.area() } else { s.r.offset(-bounds.x, -bounds.y) };
                    draw_sprite(p, &st.pal, &s.draw, a);
                    if let Some(m) = mark {
                        draw_icon_mark(p, &st.pal, m, a, badge.offset(-bounds.x, -bounds.y));
                    }
                })?;
                let name = file(&format!("-{i}"));
                os::image::save_png(&dir.join(&name), &Pixels { w, h, bgra })?;
                sprites.push(serde_json::json!({ "key": s.key, "at": four(bounds), "file": name }));
            }
            let view = serde_json::json!({
                "file": file(""), "at": four(r), "radius": views::radius(&st, &what, r.h, 1.0), "sprites": sprites,
                "ring": out.ring.map(|(r, q)| serde_json::json!([r.x, r.y, r.w, r.h, q])),
                "wave": out.wave.map(|(r, c)| serde_json::json!({ "at": four(r), "colour": hex(c) })),
                "caret": out.caret.map(four),
                "windows": out.thumbs.iter().map(|(h, r)| serde_json::json!({ "id": h, "at": four(*r) })).collect::<Vec<_>>(),
                "spots": out.spots.iter().map(|s| serde_json::json!({ "name": s.label, "at": four(s.r) })).collect::<Vec<_>>(),
            });
            all.insert(key, view);
        }
        let p = &st.pal;
        all.insert("palette".into(), serde_json::json!({ "accent": hex(p.accent), "text": hex(p.text), "dim": hex(p.dim), "rim": hex(p.rim), "top": hex(p.tint.0), "bottom": hex(p.tint.1) }));
    }
    let _ = std::fs::write(dir.join("layers.json"), serde_json::Value::Object(all).to_string());
    Ok(())
}

fn new_version(newer: bool) -> Update {
    let own = Version::own();
    let item = |t: &str| Note::Item(t.into());
    let notes = vec![
        Note::Head("New".into()),
        item("Smooth updates itself: the pill tells when there is a new version, one click brings it."),
        item("Windows can be moved to another screen by dragging their preview."),
        Note::Head("Better".into()),
        item("Alt+Tab lays windows out wider than tall."),
        item("Notifications show the picture of whoever wrote."),
    ];
    let version = if newer { Version(own.0, own.1 + 1, 0) } else { own };
    let release = Release { version, notes, url: String::new(), api: String::new(), size: 1, sum: String::new(), page: String::new() };
    Update { release: Some(release), stage: Stage::Rest, looked: Some(Date::new(2026, 5, 14).at(16 * 60)) }
}

fn agent(title: &str, phase: Phase) -> Agent {
    Agent { id: title.into(), title: title.into(), project: "Notes".into(), run: String::new(), phase }
}

fn saturate_bgra(bgra: &mut [u8], amount: f32) {
    if (amount - 1.0).abs() < 0.001 {
        return;
    }
    for px in bgra.chunks_exact_mut(4) {
        let a = px[3] as f32;
        if a == 0.0 {
            continue;
        }
        let (b, g, r) = (px[0] as f32, px[1] as f32, px[2] as f32);
        let luma = 0.0722 * b + 0.7152 * g + 0.2126 * r;
        px[0] = (luma + (b - luma) * amount).clamp(0.0, a).round() as u8;
        px[1] = (luma + (g - luma) * amount).clamp(0.0, a).round() as u8;
        px[2] = (luma + (r - luma) * amount).clamp(0.0, a).round() as u8;
    }
}

fn make_backdrop(w: u32, h: u32, bgra: &[u8], scale: f32, vivid: f32) -> Rc<Bitmap> {
    let src = Pixels { w, h, bgra: bgra.to_vec() };
    let mut small = src.shrink((w / 4).max(1), (h / 4).max(1));
    small.blur((10.0 * scale).round().clamp(6.0, 24.0) as usize);
    saturate_bgra(&mut small.bgra, vivid);
    Bitmap::new(small.w, small.h, small.bgra)
}

fn glass(p: &mut Painter, pal: &Palette, r: Rect, radius: f32) {
    shadow(p, pal, r, radius);
    smooth_compose::pane::draw(p, pal, r, radius);
}
fn shadow(p: &Painter, pal: &Palette, r: Rect, radius: f32) {
    p.exactly(|p| {
        for i in (1..=14).rev() {
            let g = i as f32 * 1.6;
            p.fill(rect(r.x - g, r.y - g + 5.0, r.w + 2.0 * g, r.h + 2.0 * g), radius + g, Color::BLACK.alpha(if pal.dark { 0.018 } else { 0.007 }));
        }
    });
}

/// One view the way the compositor would show it.
pub fn view(p: &mut Painter, st: &State, ctx: Ctx, w: &What, r: Rect) -> Out {
    view_with_spots(p, st, ctx, w, r, false, false)
}

fn view_with_spots(p: &mut Painter, st: &State, ctx: Ctx, w: &What, r: Rect, drop_demo: bool, body_spots: bool) -> Out {
    let _scr = st.on_screen(ctx.monitor);
    let pal = st.pal_for(ctx.monitor, w);
    let mut out = Out::default();
    p.inner(r, |p| {
        let mut ui = Ui::with_pal(p, st, ctx, pal);
        views::draw(&mut ui, w);
        out = ui.out;
        if let Some((r, q)) = out.ring {
            match w {
                What::Switcher => p.fill(r, q, pal.glow.alpha(0.17)),
                What::Start => p.fill(r, q, pal.glow.alpha(if pal.dark { 0.13 } else { 0.10 })),
                _ => p.stroke(r, q, 2.0, pal.accent),
            }
        }
        out.parts.iter().for_each(|x| draw_part(p, &pal, x));
        let edge = st.edge_on(ctx.monitor);
        let target = drop_demo.then(|| out.sprites.iter().filter(|s| s.magnify).nth(2)).flatten();
        // Under the dot that lies on it, as on the bar.
        if let Some((r, bmp)) = &out.record {
            draw_record(p, &pal, bmp, *r);
        }
        for s in &out.sprites {
            let mut r = s.r;
            if let Some(t) = target.filter(|_| s.magnify) {
                let d = edge.along(r.cx() - t.r.cx(), r.cy() - t.r.cy()).abs();
                let near = (1.0 - d / 92.0).max(0.0);
                let k = 1.0 + (crate::surface::GROWTH - 1.0) * near * near * (3.0 - 2.0 * near);
                r = r.center(r.w * k, r.h * k);
            }
            draw_sprite_in(p, &pal, out.skin.as_deref(), &s.draw, r);
            if let Some(m) = out.marks.get(&s.key) {
                let area = p.area();
                let dot = m.badge.as_deref().is_some_and(badge_is_dot);
                let badge = mark_badge_rect(s.r, p.scale, r.w / s.r.w, dot, Some((edge, edge.along(area.w, area.h))));
                draw_icon_mark(p, &pal, m, r, badge);
            }
        }
        if let Some(t) = target {
            let text = tr("Open with %1").replace("%1", &st.app_name(&t.key));
            let width = p.measure(&text, 12.0, 500).ceil() + 42.0;
            let distance = if edge.vertical() { width / 2.0 + 29.0 } else { 43.0 };
            let (dx, dy) = edge.xy(0.0, if edge.far() { -distance } else { distance });
            let r = t.r.center(width, 28.0).offset(dx, dy);
            p.fill(r, 7.0, pal.solid);
            p.icon(g::FILE, rect(r.x + 6.0, r.y, 22.0, r.h), 16.0, pal.accent);
            p.text(&text, rect(r.x + 31.0, r.y, width - 36.0, r.h), Ui::style(12.0, 500, pal.text, smooth_compose::Align::Left));
        }
        if let Some((r, c)) = out.wave {
            for i in 0..5 {
                let h = r.h * [0.45, 0.8, 1.0, 0.6, 0.3][i];
                p.fill(rect(r.x + i as f32 * 5.6, r.cy() - h / 2.0, 3.4, h), 1.7, c);
            }
        }
        if let Some(spec) = &out.countdown {
            p.ring(spec.r.cx(), spec.r.cy(), spec.radius, spec.width, spec.fraction, spec.color, spec.track);
        }
        if let Some((r, t, s)) = &out.marquee {
            p.text(t, *r, *s);
        }
        if let Some(r) = out.caret {
            p.fill(r, 0.8, pal.accent);
        }
        for (_, r) in &out.thumbs {
            p.fill_gradient(*r, 9.0, &[(0.0, rgb(0x2b3350)), (1.0, rgb(0x10131f))], false);
        }
        if let Some((r, h)) = out.body {
            p.clip(r);
            let mut scroll = st.jump.get().unwrap_or(0.0);
            if matches!(w, What::Settings(_)) {
                if matches!(w, What::Settings(Page::Colors)) && st.settings_view.own_colour.is_some() && st.jump.get().is_none() {
                    if let Some(&(_, _, end)) = out.folds.iter().find(|f| f.0 == "own-colour") {
                        scroll = (end + views::settings::LIST_BOTTOM - r.h).max(0.0);
                    }
                }
                if let Some(row) = out.found { scroll = row.cy() - r.h * 0.5; }
                scroll = scroll.clamp(0.0, (h - r.h).max(0.0));
            }
            p.inner(rect(r.x, r.y - scroll, r.w, h), |p| {
                let mut ui = Ui::with_pal(p, st, ctx, pal);
                views::body(&mut ui, w);
                let mut o = ui.out;
                if body_spots {
                    out.spots.extend(o.spots.drain(..).filter_map(|mut spot| {
                        spot.r = spot.r.offset(r.x, r.y - scroll);
                        r.contains(spot.r.cx(), spot.r.cy()).then_some(spot)
                    }));
                }
                if let Some((r, open)) = o.fold_arrow {
                    p.icon(if open { crate::ui::g::UP } else { crate::ui::g::DOWN }, r, 14.0, pal.dim);
                }
                o.parts.iter().for_each(|x| draw_part(p, &pal, x));
                for s in &o.sprites {
                    draw_sprite_in(p, &pal, o.skin.as_deref(), &s.draw, s.r);
                }
                if let Some(row) = out.found {
                    let q = o.skin.as_deref().map_or(12.0, |s| s.card_radius);
                    p.fill(row, q, pal.accent.alpha(0.25));
                }
                if let Some((r, q)) = o.ring {
                    p.fill(r, q, pal.glow.alpha(if pal.dark { 0.13 } else { 0.10 }));
                }
                if let Some(c) = o.caret {
                    p.fill(c, 0.8, pal.accent);
                }
            });
            p.unclip();
        }
    });
    out
}
fn paint(gfx: &Rc<Gfx>, st: &State, list: &[What], scale: f32, viewport: (f32, f32), _nav_progress: f32, nav_hover: Option<usize>, nav_press: Option<usize>, popup: (f32, bool), drop_demo: bool) -> Result<(u32, u32, Vec<u8>)> {
    let sh = &gfx.shared;
    let monitor = st.monitor;
    let _scr = st.on_screen(monitor);
    let edge = st.edge_on(monitor);
    let round = st.look_on(monitor).round;
    let mut ctx = Ctx { apps: 10, monitor, w: viewport.0, h: viewport.1, zoom: st.scale_on(monitor) };
    sh.with_corners(round, || {
        if let [owner, child @ (What::Menu(_) | What::Tip(_))] = list {
            return popup_sample(gfx, st, ctx, scale, owner, child, popup);
        }
        let islands = if list.is_empty() { layout::islands(st, sh, &mut ctx, None) } else { Vec::new() };
        let desk_zoom = if matches!(list.first(), Some(What::Settings(_))) {
            views::settings::fit(st, ctx).2
        } else { 1.0 };
        let (w, h) = match list.first() {
            // A notification or a code can extend farther into the screen than the resting column.
            None if edge.vertical() => (islands.iter().map(|(_, r)| r.w + 40.0).fold(if drop_demo { 280.0 * ctx.zoom } else { 130.0 }, f32::max), ctx.h),
            None => (ctx.w, 130.0 * ctx.zoom.max(1.0)),
            Some(x) => {
                let s = views::size(st, sh, ctx, x);
                (s.0 + 80.0, s.1 + 80.0)
            }
        };
        let (pw, ph) = ((w * scale) as u32, (h * scale) as u32);
        let draw_bg = |p: &Painter| match &st.wallpaper {
            Some(b) => p.image(b, p.area(), 0.0, 1.0),
            None => p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x3a4a7a)), (1.0, rgb(0xb0688c))], true),
        };
        let settings_skin = matches!(list.first(), Some(What::Settings(_))).then(|| st.skin_for(monitor));
        let backdrop = match &settings_skin {
            Some(skin) if skin.translucent => {
                let bg = gfx.offscreen(pw, ph, scale, |p| draw_bg(p))?;
                Some(make_backdrop(pw, ph, &bg, scale, skin.window.finish.vivid))
            }
            _ => None,
        };
        let px = gfx.offscreen(pw, ph, scale, |p| {
            draw_bg(p);
            match list.first() {
                None => {
                    for (i, r) in islands {
                        let r = if edge.far() { r.offset(w - ctx.w, h - ctx.h) } else { r };
                        let what = What::Island(i);
                        let radius = views::radius_on(st, monitor, &what, r.w.min(r.h), ctx.zoom);
                        let px = smooth_compose::pane::island_pixels(r, scale, st.cfg.bar.gap * ctx.zoom * scale < 1.0);
                        let r = rect(px.x / scale, px.y / scale, px.w / scale, px.h / scale);
                        let ipal = st.pal_for(monitor, &what);
                        shadow(p, &ipal, r, radius);
                        smooth_compose::pane::draw_island(p, &ipal, r, radius);
                        p.zoomed(r, ctx.zoom, |p| {
                            let own = p.area();
                            view_with_spots(p, st, ctx.inside(ctx.zoom), &what, own, drop_demo && i == Island::Apps, false);
                        });
                    }
                }
                Some(x) => {
                    let r = rect(40.0, 40.0, w - 80.0, h - 80.0);
                    if let What::Settings(page) = x {
                        use views::settings;
                        let skin = settings_skin.clone().unwrap_or_else(|| st.skin_for(monitor));
                        let win_pal = st.pal_for(monitor, x);
                        let nav_pal = skin.sidebar;
                        let show_tip = list.get(1).is_some_and(What::is_settings_tip);
                        let mut tip = None;
                        p.zoomed(r, desk_zoom, |p| {
                            let ctx = ctx.inside(desk_zoom);
                            let r = p.area();
                            let mut main = r;
                            main.cut_left(settings::inset(r.w, r.h));
                            let scene = skin.scene(r.w, r.h, p.scale);
                            let picture = scene.and_then(|key| key.image(p.gfx()).ok());
                            let main_rad = views::radius_on(st, monitor, x, r.h, 1.0);
                            shadow(p, &win_pal, main, main_rad);
                            if let Some(bd) = &backdrop {
                                p.exactly(|p| p.backdrop(bd, (pw, ph), main, main_rad));
                            }
                            smooth_compose::pane::draw(p, &win_pal, main, main_rad);
                            if let Some(b) = &picture {
                                p.exactly(|p| p.image_pane(b, r, main, main_rad));
                            }
                            let out = view_with_spots(p, st, ctx, x, r, false, show_tip);
                            if show_tip {
                                let off = format!("{} — {}", tr("Default setting"), tr("Off"));
                                tip = out.spots.into_iter().filter(|s| s.tip.is_some())
                                    .min_by_key(|s| s.tip.as_ref() != Some(&off));
                            }
                            let width = settings::nav_width(r.w, r.h);
                            let nav = rect(0.0, 0.0, width, r.h);
                            let radius = settings::nav_radius(st, monitor);
                            shadow(p, &nav_pal, nav, radius);
                            if let Some(bd) = &backdrop {
                                p.exactly(|p| p.backdrop(bd, (pw, ph), nav, radius));
                            }
                            smooth_compose::pane::draw(p, &nav_pal, nav, radius);
                            if let Some(b) = picture.as_ref().filter(|_| scene.is_some_and(|k| k.in_sidebar())) {
                                p.exactly(|p| p.image_pane(b, r, nav, radius));
                            }
                            p.clip(nav);
                            p.inner(nav, |p| {
                                let mut ui = Ui::with_pal(p, st, ctx, nav_pal);
                                ui.use_skin(Rc::new(skin.clone()));
                                settings::sidebar(&mut ui, r.w, *page, true);
                                if let Some(spot) = nav_hover.and_then(|i| ui.out.spots.get(i)) {
                                    let row = settings::nav_light(&skin, spot.r);
                                    let q = skin.cap(skin.nav_row_radius, row.h);
                                    ui.p.fill(row, q, nav_pal.glow);
                                }
                                // Peak of a click near the icon, clipped to the same moving row.
                                if let Some(spot) = nav_press.and_then(|i| ui.out.spots.get(i)) {
                                    let row = settings::nav_light(&skin, spot.r);
                                    let q = skin.cap(skin.nav_row_radius, row.h);
                                    let light = nav_pal.glow.alpha((nav_pal.glow.a * 3.2).min(0.5));
                                    let reach = width * 0.5;
                                    let bulb = rect(0.0, row.cy() - reach, reach * 2.0, reach * 2.0);
                                    let stops = [(0.0, 1.0), (0.35, 0.62), (0.7, 0.18), (1.0, 0.0)].map(|(t, a)| (t, light.alpha(light.a * a)));
                                    ui.p.fill_light(row, sh.corner(row.w, row.h, q), bulb, &stops);
                                }
                            });
                            p.unclip();
                        });
                        if let Some(spot) = tip {
                            let what = What::SettingsTip(spot.tip.unwrap(), monitor);
                            let (w, h) = views::size(st, sh, ctx, &what);
                            let from = spot.r;
                            let from = rect(r.x + from.x * desk_zoom, r.y + from.y * desk_zoom,
                                from.w * desk_zoom, from.h * desk_zoom);
                            let to = layout::by_button(st, Ctx { w: p.area().w, h: p.area().h, ..ctx }, from, (w, h), 9.0);
                            let pal = st.pal_for(monitor, &what);
                            let radius = views::radius_on(st, monitor, &what, h, 1.0);
                            shadow(p, &pal, to, radius);
                            smooth_compose::pane::draw(p, &pal, to, radius);
                            view(p, st, ctx, &what, to);
                        }
                    } else {
                        let vpal = st.pal_for(monitor, x);
                        glass(p, &vpal, r, views::radius_on(st, monitor, x, r.h, 1.0));
                        view(p, st, ctx, x, r);
                    }
                }
            }
        })?;
        Ok((pw, ph, px))
    })
}

/// Offscreen geometry sample using the real button spot and motion spring.
/// The live fade and backdrop are composed by Windows.
fn popup_sample(gfx: &Rc<Gfx>, st: &State, mut ctx: Ctx, scale: f32, owner: &What, child: &What, (ms, closing): (f32, bool)) -> Result<(u32, u32, Vec<u8>)> {
    let pal = st.pal_on(ctx.monitor);
    let edge = st.edge_on(ctx.monitor);
    ctx.w = ctx.w.min(960.0);
    ctx.h = ctx.h.min(900.0);
    let (w, h) = views::size(st, &gfx.shared, ctx, owner);
    let mut r = layout::middle(ctx, (w, h));
    match edge {
        Edge::Top => r.y = 24.0,
        Edge::Bottom => r.y = ctx.h - h - 24.0,
        Edge::Left => r.x = 24.0,
        Edge::Right => r.x = ctx.w - w - 24.0,
    }
    let size = views::size(st, &gfx.shared, ctx, child);
    let (pw, ph) = ((ctx.w * scale) as u32, (ctx.h * scale) as u32);
    let motion = smooth_motion::Motion::default();
    let t = ms.max(0.0) / 1000.0;
    let (start, end) = if closing { (1.0, 0.0) } else { (0.0, 1.0) };
    let k = if closing && t >= motion.popover().as_secs_f32() { 0.0 } else {
        motion.feedback().map_or(end, |s| s.sample(start, 0.0, end, t).0)
    };
    let pixels = gfx.offscreen(pw, ph, scale, |p| {
        p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x415584)), (1.0, rgb(0xb0688c))], true);
        glass(p, &pal, r, views::radius_on(st, ctx.monitor, owner, r.h, 1.0));
        let out = view(p, st, ctx, owner, r);
        let source = out.spots.iter().find(|s| match child {
            What::Tip(text) => s.tip.as_ref() == Some(text),
            _ => matches!(&s.act, Act::Open(w) if w == child),
        }).expect("popup source");
        let from = source.r.offset(r.x, r.y);
        if !source.tip_only() { p.fill(from, 12.0, pal.glow); }
        let gap = if matches!(child, What::Tip(_)) { 9.0 } else { 7.0 };
        let to = if source.tip_only() {
            layout::by_row(st, ctx, r, from, size, gap)
        } else {
            layout::by_button(st, ctx, from, size, gap)
        };
        if k > 0.001 {
            let frame = rect(from.cx() + (to.x - from.cx()) * k, from.cy() + (to.y - from.cy()) * k, to.w * k, to.h * k);
            p.zoomed(frame, k, |p| {
                let area = p.area();
                let radius = views::radius_on(st, ctx.monitor, child, area.h, 1.0);
                p.fill(area, radius, pal.solid);
                glass(p, &pal, area, radius);
                view(p, st, ctx, child, area);
            });
        }
    })?;
    Ok((pw, ph, pixels))
}

/// A made-up day, so that every view has something to show.
fn demo(dark: bool, wall: Option<&str>, accent: Option<Color>) -> State {
    let mut cfg = Config::default();
    cfg.general.name = "Ada".into();
    cfg.bar.order = vec![Island::Wallpaper, Island::Github, Island::Cpu, Island::Memory, Island::Language, Island::Sound, Island::Discord, Island::Status, Island::Pill, Island::Apps, Island::Ai, Island::Disk, Island::Folder, Island::Notes, Island::Desktop];
    cfg.weather.town = Some(Town { name: "Kraków".into(), region: "Małopolskie, Polska".into(), lat: 50.0, lon: 20.0, zone: "Europe/Warsaw".into() });
    cfg.feeds.github = "ada".into();
    cfg.bar.hidden_apps = vec!["Hidden".into()];
    let mut st = State::new(cfg, os::util::SystemLook { dark, transparency: true, animations: true, h24: true, russian: false, accent: None });
    let day = Date::new(2026, 5, 14);
    (st.now, st.day) = (day.at(16 * 60 + 29), day);
    st.user = "Ada Nowak".into();
    st.has_wt = true;
    st.languages = [0x0419_0419, 0x0409_0409].map(os::lang::Language::new).to_vec();
    let picture = match wall {
        Some(f) => os::image::load(f, if accent.is_some() { 4096 } else { 480 }).ok(),
        None => None,
    };
    if let (None, Some(a)) = (&picture, accent) {
        st.accent = a;
        st.cfg.bar.order.retain(|i| *i != Island::Wallpaper);
    }
    if let Some(mut p) = picture {
        st.wall = smooth_core::color::pair(&p.rgba());
        match accent {
            Some(a) => {
                st.accent = a;
                st.cfg.bar.order.retain(|i| *i != Island::Wallpaper);
            }
            None => {
                st.accent = smooth_core::color::accent(&p.rgba()).unwrap_or(st.accent);
                p.blur(9);
            }
        }
        st.wallpaper = Some(Bitmap::new(p.w, p.h, p.bgra));
    }
    st.pal = Palette::new(dark, st.accent, st.cfg.look.tint);
    st.monitor = 1;
    st.main = 1;
    st.monitors = vec![os::util::Monitor {
        id: 1,
        name: r"\\.\DISPLAY1".into(),
        key: "DISPLAY#DELA1D1#5&1".into(),
        label: "DELL U2723QE".into(),
        x: 0,
        y: 0,
        w: 1920,
        h: 1080,
        scale: 1.0,
        primary: true,
    }];
    let app = |id: &str, name: &str, t: &str| os::apps::App { id: id.into(), name: name.into(), target: t.into(), ..Default::default() };
    st.apps = vec![
        app("Microsoft.Windows.Explorer", "Explorer", ""),
        app("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Notepad", ""),
        app("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "Calculator", ""),
        app("Microsoft.Paint_8wekyb3d8bbwe!App", "Paint", ""),
        app("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "Terminal", ""),
        app("MSEdge", "Microsoft Edge", ""),
        app("Notes", "Notes", ""),
        app("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel", "Settings", ""),
    ];
    let notes = &mut st.apps[6];
    (notes.target, notes.remove) = (r"C:\Program Files\Notes\notes.exe".into(), Remove::Entry(Entry { name: "Notes".into(), ..Default::default() }));
    let ids: Vec<String> = st.apps.iter().map(|a| a.id.clone()).collect();
    st.taskbar_pins = ids[..5].to_vec();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    st.added = vec![(ids[6].clone(), now), (ids[3].clone(), now)];
    st.tasks = ids
        .iter()
        .enumerate()
        .map(|(i, id)| Task { id: id.clone(), windows: if i % 2 == 0 { (0..1 + i as isize / 3).map(|k| (i * 10) as isize + k + 1).collect() } else { vec![] }, pinned: i < 5 })
        .collect();
    for t in &st.tasks {
        for w in &t.windows {
            st.owner.insert(*w, t.id.clone());
            let title = match w {
                1 => "Pictures",
                21 => "Calculator",
                41 => "cargo build",
                42 => "~/projects",
                61 => "Packing list",
                62 => "Recipes",
                _ => "Ideas for the garden",
            };
            st.wins.push(os::wins::Win { hwnd: *w, title: title.into(), aumid: t.id.clone(), exe: String::new(), pid: 1, class: String::new(), minimized: w % 4 == 3, monitor: 1 });
        }
    }
    st.active = 21;
    st.attention.insert(61);
    st.switch = st.wins.iter().map(|w| w.hwnd).collect();
    st.selected = 1;
    let mut cover = vec![];
    for y in 0..96u32 {
        for x in 0..96u32 {
            let d = ((x as f32 - 60.0).hypot(y as f32 - 38.0) / 26.0).min(1.0);
            cover.extend_from_slice(&[(150.0 - 70.0 * d) as u8, (120.0 + 60.0 * (1.0 - d)) as u8, (240.0 - 60.0 * d - y as f32 * 0.6) as u8, 255]);
        }
    }
    let cover = Arc::new(Pixels { w: 96, h: 96, bgra: cover });
    let tint = smooth_core::color::accent(&cover.rgba());
    st.cover = Some((cover.clone(), Bitmap::new(96, 96, cover.bgra.clone()), tint));
    st.track = Some(os::media::Track {
        app: "MSEdge".into(),
        title: "Northern Lights".into(),
        artist: "The Quiet Hours".into(),
        cover: Some(cover),
        playing: true,
        position: 83.0,
        duration: 214.0,
        at: Instant::now(),
        can_next: true,
        can_prev: true,
        can_seek: true,
        shuffle: Some(false),
        repeat: Some(os::media::Repeat::Track),
        can_shuffle: true,
        can_repeat: true,
        sources: 2,
    });
    let dev = |id: &str, name: &str, h| os::audio::Device { id: id.into(), name: name.into(), headphones: h, ..Default::default() };
    let ses = |exe: &str, volume, muted| os::audio::Session { exe: exe.into(), volume, muted, playing: true };
    st.sound = os::audio::Sound {
        volume: 0.62,
        muted: false,
        device: "a".into(),
        devices: vec![dev("a", "Headphones", true), dev("b", "Desk speakers", false)],
        sessions: vec![ses(r"C:\Windows\explorer.exe", 0.8, false), ses(r"C:\Windows\notepad.exe", 0.4, true), ses("", 0.5, false)],
    };
    let wifi = |s: &str, signal, secure, known, connected| os::net::Wifi { ssid: s.into(), signal, secure, known, connected, profile: String::new(), ..Default::default() };
    use os::net::BtLink;
    let bt = |id: &str, n: &str, connected, battery, audio, link| os::net::Bluetooth {
        id: id.into(),
        audio,
        link,
        name: n.into(),
        connected,
        battery,
        kind: smooth_core::devices::classify(n, ""),
    };
    st.net = os::net::Net {
        online: true,
        name: "Lighthouse".into(),
        wireless: true,
        bars: 3,
        wifi: Some(true),
        bluetooth: Some(true),
        networks: vec![wifi("Lighthouse", 90, true, true, true), wifi("Harbour Guest", 70, false, false, false), wifi("Library", 40, true, false, false)],
        blocked: false,
        scanning: false,
        failed: Some("Harbour Guest".into()),
        bt_seq: 2,
        devices: vec![
            bt("a", "Headphones", true, Some(80), true, None),
            bt("b", "Studio Wireless Headphones Limited Edition Midnight Blue", true, Some(100), true, Some(BtLink::Disconnecting(1))),
            bt("c", "Desk speaker", false, None, true, None),
            bt("d", "Galaxy Buds", false, None, true, Some(BtLink::Connecting(2))),
            bt("e", "AirPods Pro", false, None, true, Some(BtLink::Failed)),
            bt("f", "Keyboard", false, None, false, None),
        ],
    };
    st.wifi_ask = Some("Library".into());
    st.battery = Some(os::power::Battery { percent: 78, charging: false, plugged: false, saver: false, minutes: Some(312) });
    st.screens = vec![os::power::Screen { monitor: 1, level: 0.7 }];
    st.mode = Some(os::power::Mode::Balanced);
    st.plans = vec![os::power::Plan { id: 1, name: "Balanced".into(), active: true }, os::power::Plan { id: 2, name: "High performance".into(), active: false }];
    const GB: u64 = 1 << 30;
    let disk = |letter, label: &str, free, total, busy| os::stats::Disk { letter, label: label.into(), free: free * GB, total: total * GB, busy };
    st.stats = os::stats::Stats { cpu: 0.41, mem_used: 27 * GB, mem_total: 32 * GB, disks: vec![disk('C', "", 296, 953, 0.23), disk('D', "Games", 120, 1862, 0.04)], down: 1.4e6, up: 9.2e4 };
    st.cpu = (0..60).map(|i| 0.25 + 0.2 * (i as f32 * 0.35).sin().abs() + if i % 13 == 0 { 0.25 } else { 0.0 }).collect();
    st.gpu = Some(os::gpu::Gpu { name: "NVIDIA GeForce RTX 4070".into(), load: 0.42, used: (2.8 * GB as f64) as u64, total: 8 * GB, heat: Some(68.0) });
    st.gpu_load = (0..60).map(|i| 0.28 + 0.22 * (i as f32 * 0.28).sin().abs() + if i % 11 == 0 { 0.18 } else { 0.0 }).collect();
    st.traffic = (0..60).map(|i| (6e5 + 5e5 * (i as f32 * 0.3).sin(), 1e5 + 8e4 * (i as f32 * 0.5).cos())).collect();
    st.top = [("explorer", 0.12, 900), ("notepad", 0.06, 420), ("regedit", 0.02, 300), ("write", 0.01, 210), ("hh", 0.01, 120), ("splwow64", 0.0, 80)]
        .iter()
        .map(|p| os::stats::Process { exe: format!(r"C:\Windows\{}.exe", p.0), cpu: p.1, memory: p.2 << 20 })
        .collect();
    let utc = os::util::now();
    let note = |id, app: &str, aumid: &str, title: &str, body: &str, ago| os::notify::Note {
        id,
        app: app.into(),
        aumid: aumid.into(),
        program: String::new(),
        title: title.into(),
        body: body.into(),
        at: utc - ago,
        face: None,
        link: None,
        reply: None,
    };
    st.notes = vec![
        note(1, "Mail", "MSEdge", "Olek Kowal", "Are we still on for tomorrow? I can bring the prints.", 240),
        note(2, "Calendar", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Design review", "Starts in 15 minutes in the small room", 3000),
    ];
    st.code = Some(Code { digits: "482913".into(), from: "Messages".into(), copied: false, until: Instant::now() + Duration::from_secs(60) });
    for (t, k) in [
        (500, StashKind::Text("https://www.rust-lang.org/learn".into())),
        (90, StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), "b".into()])),
        (40, StashKind::Text("Meet at the north entrance, 13:00".into())),
        (5, StashKind::Code { code: "482913".into(), from: "Messages".into() }),
    ] {
        st.stash.push(k, utc - t, None);
    }
    st.stash.items[1].pinned = true;
    st.todos = [("Send the invoice", false), ("Water the plants", false), ("Book train tickets", true)].iter().map(|t| Todo { text: t.0.into(), done: t.1, day }).collect();
    let ev = |t: &str, place: &str, d: i64, m: i64, len: i64| Event { reminder: Default::default(), title: t.into(), place: place.into(), start: day.add(d).at(m), end: day.add(d).at(m + len), all_day: false };
    st.events = vec![ev("Design review", "Small room", 0, 990, 45), ev("Dinner with Ola", "", 0, 1140, 90), ev("Dentist", "", 2, 600, 30), ev("Release day", "", 4, 540, 60)];
    st.own = vec![OwnEvent { all_day: None, title: "Call the bank".into(), start: day.at(17 * 60 + 30) }];
    st.weather = Some(Weather {
        temp: 17.0,
        feels: 15.4,
        wind: 14.0,
        humidity: 62.0,
        sky: Sky::Partly,
        day: true,
        hours: (0..24).map(|i| (((16 + i) % 24) as u8, 17.0 - i as f32 * 0.4, if i % 5 == 3 { Sky::Rain } else { Sky::Partly }, i as f32 * 7.0 % 60.0)).collect(),
        days: (0..7).map(|i| {
            let (lo, hi, sky) = match i {
                0 => (6., 17., Sky::Partly),
                1 => (3., 12., Sky::Rain),
                2 => (-4., 1., Sky::Snow),
                3 => (-6., 2., Sky::Cloudy),
                _ => (-3., 5., Sky::Clear),
            };
            (day.add(i), lo, hi, sky)
        }).collect(),
    });
    let win = |label: &str, used, left, length| Window { label: label.into(), used, resets_at: utc + left, length };
    let plan = |id: &str, name: &str, maker: &str, windows, ago| Plan { id: id.into(), name: name.into(), maker: maker.into(), windows, seen: utc - ago, spare: 0 };
    st.accounts = vec![
        plan("claude", "Claude", "Claude", vec![win("", 58.0, 7200, 18000), win("", 34.0, 4 * 86400, 7 * 86400)], 0),
        plan("codex", "Codex", "Codex", vec![win("", 81.0, 9000, 18000), win("", 61.0, 2 * 86400, 7 * 86400)], 4000),
    ];
    st.found = crate::jobs::Found { t3: Some(2), own: vec![] };
    st.github = (0..200).map(|i| (day.add(i - 199), [0, 2, 1, 3, 4, 0, 1][(i * i) as usize % 7], (i * i) as u32 % 7 * 2)).map(|(d, l, n)| (d, l, if l == 0 { 0 } else { n.max(1) })).collect();
    for d in 0..7 {
        for (i, a) in ids.iter().enumerate().take(5) {
            st.screen.add(day.add(-d), a, 900 * (5 - i as i64) + d * 700);
        }
    }
    st.recent = vec![("notepad.exe".into(), r"C:\Windows\notepad.exe".into()), ("win.ini".into(), r"C:\Windows\win.ini".into())];
    st.search_history.record("no", "app:Notes", st.now - 120);
    st.search_history.record("term", "app:Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", st.now - 300);
    st.search_history.record("calc", "app:Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", st.now - 900);
    st.downloads = r"C:\Users\Ada\Downloads".into();
    st.desktop_dir = r"C:\Users\Ada\Desktop".into();
    st.documents_dir = r"C:\Users\Ada\Documents".into();
    st.folder_path = st.downloads.clone();
    st.folder_exists = true;
    st.folder_items = vec![
        os::files::Entry { name: "Invoice-2026.pdf".into(), path: r"C:\Windows\win.ini".into(), folder: false, size: 420_000, modified: utc - 180 },
        os::files::Entry { name: "Wallpaper.jpg".into(), path: r"C:\Windows\Web\Wallpaper\Windows\img19.jpg".into(), folder: false, size: 2_840_000, modified: utc - 1200 },
        os::files::Entry { name: "Projects".into(), path: r"C:\Windows\System32".into(), folder: true, size: 0, modified: utc - 3600 },
        os::files::Entry { name: "smooth-setup.exe".into(), path: r"C:\Windows\notepad.exe".into(), folder: false, size: 5_150_000, modified: utc - 9600 },
        os::files::Entry { name: "Archive.zip".into(), path: r"C:\Windows\explorer.exe".into(), folder: false, size: 18_400_000, modified: utc - 86400 },
    ];
    st.wallpapers = os::wallpaper::choices(12);
    st.towns = vec![];
    st
}

#[test]
fn sky_icons_draw_inside_their_boxes() -> Result<()> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)?; }
    let _queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let skies = [Sky::Clear, Sky::Partly, Sky::Cloudy, Sky::Fog, Sky::Rain, Sky::Snow, Sky::Storm];
    for scale in [1., 1.25, 1.5, 2.] {
        let cell = (56. * scale) as usize;
        for size in [14., 15., 17., 42.] {
            let a = rect(0., 0., 56., 56.).center(size, size);
            let mut ink = [[false; 7]; 4];
            let pixels = gfx.offscreen((cell * 7) as u32, (cell * 4) as u32, scale, |p| {
                for row in 0..4 {
                    for (i, sky) in skies.into_iter().enumerate() {
                        views::sky::sky_icon(p, sky, row % 2 == 0, a.offset(i as f32 * 56., row as f32 * 56.), row < 2);
                    }
                }
            })?;
            let lo = (a.x * scale).floor() as usize;
            let hi = (a.right() * scale).ceil() as usize;
            for (i, pixel) in pixels.chunks_exact(4).enumerate() {
                if pixel[3] == 0 { continue; }
                let (x, y) = (i % (cell * 7), i / (cell * 7));
                assert!((lo..hi).contains(&(x % cell)) && (lo..hi).contains(&(y % cell)), "{:?} {size} at {scale}", skies[x / cell]);
                ink[y / cell][x / cell] = true;
            }
            assert!(ink.into_iter().flatten().all(|drawn| drawn));
        }
    }
    Ok(())
}

#[test]
fn bluetooth_rows_only_operate_idle_audio_devices() -> Result<()> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)?; }
    let _queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let st = demo(true, None, None);
    let ctx = Ctx { apps: 0, monitor: st.monitor, w: 1920., h: 1080., zoom: 1. };
    gfx.offscreen(384, 440, 1., |p| {
        let area = p.area();
        let out = view_with_spots(p, &st, ctx, &What::Quick(Quick::Bluetooth), area, false, true);
        let row = |i: usize| out.spots.iter().find(|s| s.label == st.net.devices[i].name);
        let on = row(0).unwrap();
        assert!(matches!(&on.act, Act::BluetoothAudio(id, false) if id == "a"));
        assert_eq!((on.role, on.glow, on.tip.as_deref()), (Role::Toggle(true), Some(12.), Some(tr("Disconnect"))));
        assert!(matches!(&row(2).unwrap().act, Act::BluetoothAudio(id, true) if id == "c"));
        assert_eq!(row(2).unwrap().tip.as_deref(), Some(tr("Connect")));
        assert!(matches!(row(1).unwrap().act, Act::None));
        assert!(matches!(row(3).unwrap().act, Act::None));
        let failed = row(4).unwrap();
        assert!(matches!(&failed.act, Act::BluetoothAudio(id, true) if id == "e"));
        assert!(failed.tip.as_deref().unwrap().starts_with(tr("Connect")));
        assert!(matches!(&on.alt, Act::Open(What::Menu(Menu::Bluetooth(id))) if id == "a"));
        let non_audio = row(5).unwrap();
        assert!(matches!(non_audio.act, Act::None));
        assert!(non_audio.glow.is_none());
        assert!(non_audio.tip.is_none());
        assert!(matches!(&non_audio.alt, Act::Open(What::Menu(Menu::Bluetooth(id))) if id == "f"));
    })?;
    Ok(())
}

#[test]
fn bluetooth_body_sprites_and_render_menus_reflect_remove_and_output_state() -> Result<()> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)?; }
    let _queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let mut st = demo(true, None, None);
    let ctx = Ctx { apps: 0, monitor: st.monitor, w: 1920., h: 1080., zoom: 1. };

    st.net.devices[0].link = Some(os::net::BtLink::Removing(7));
    st.net.devices[5].link = Some(os::net::BtLink::RemoveFailed);
    gfx.offscreen(384, 440, 1., |p| {
        let mut ui = Ui::new(p, &st, ctx);
        views::body(&mut ui, &What::Quick(Quick::Bluetooth));
        assert!(ui.out.sprites.iter().any(|s| s.key == "bt-row:a"
            && matches!(&s.draw, Drawn::BluetoothRow { status, warn: false, .. } if status == tr("Removing…"))));
        assert!(ui.out.sprites.iter().any(|s| s.key == "bt-row:f"
            && matches!(&s.draw, Drawn::BluetoothRow { status, warn: true, .. } if status == tr("Could not remove"))));
        // Busy Removing device disables left-click action while keeping the sprite identity stable.
        let on = ui.out.spots.iter().find(|s| s.label == st.net.devices[0].name).unwrap();
        assert!(matches!(on.act, Act::None));
    })?;

    for name in ["menu-bluetooth", "menu-bluetooth-forget"] {
        let mut s = demo(true, None, None);
        let list = pick(&mut s, name).expect(name);
        let sh = &gfx.shared;
        let (w, h) = views::size(&s, sh, ctx, &list[0]);
        assert!(w > 120.0 && h > 40.0, "{name}: {w}x{h}");
        gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1., |p| {
            let out = view_with_spots(p, &s, ctx, &list[0], p.area(), false, false);
            if name == "menu-bluetooth" {
                assert!(out.spots.iter().any(|sp| matches!(&sp.act, Act::Output(ep) if ep == "a")));
                assert!(out.spots.iter().any(|sp| matches!(&sp.act, Act::Url(u) if u.starts_with("ms-settings:sound-properties?endpointId="))));
                assert!(out.spots.iter().any(|sp| matches!(&sp.act, Act::Open(What::Menu(Menu::BluetoothForget(id))) if id == "a")));
                assert!(out.spots.iter().all(|sp| !matches!(&sp.act, Act::BluetoothRemove(_))));
            } else {
                assert!(out.spots.iter().any(|sp| matches!(&sp.act, Act::BluetoothRemove(id) if id == "a")));
            }
        })?;
    }
    Ok(())
}

#[test]
fn five_passive_forecast_rows_use_the_selected_units() -> Result<()> {
    use smooth_core::config::Units;
    use smooth_core::i18n::set_russian_here;
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)?; }
    let _queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let mut st = demo(true, None, None);
    let ctx = Ctx { apps: 0, monitor: st.monitor, w: 1920., h: 1080., zoom: 1. };
    for ru in [false, true] {
        set_russian_here(Some(ru));
        for (units, ranges) in [
            (Units::Celsius, [(6, 17), (3, 12), (-4, 1), (-6, 2), (-3, 5)]),
            (Units::Fahrenheit, [(43, 63), (37, 54), (25, 34), (21, 36), (27, 41)]),
        ] {
            st.cfg.weather.units = units;
            gfx.offscreen(400, 376, 1., |p| {
                let area = p.area();
                let out = view(p, &st, ctx, &What::Weather, area);
                assert_eq!(out.spots.len(), 5);
                let skies = if ru { ["Переменная облачность", "Дождь", "Снег", "Облачно", "Ясно"] } else { ["Partly cloudy", "Rain", "Snow", "Cloudy", "Clear"] };
                for (i, s) in out.spots.iter().enumerate() {
                    assert!(s.tip_only());
                    assert_eq!(s.r, rect(18., 226. + 27. * i as f32, 364., if i == 4 { 24. } else { 27. }));
                    let (lo, hi) = ranges[i];
                    let text = if ru { format!("Самое холодное {lo}°, самое тёплое {hi}°. {}", skies[i]) } else { format!("Lowest {lo}°, highest {hi}°. {}", skies[i]) };
                    assert_eq!(s.tip.as_ref(), Some(&text));
                    let size = views::size(&st, &gfx.shared, ctx, &What::Tip(text));
                    for &edge in Edge::ALL {
                        st.cfg.bar.edge = edge;
                        for x in [80., 1440.] {
                            let panel = rect(x, 240., 400., 376.);
                            let row = s.r.offset(x, panel.y);
                            let tip = layout::by_row(&st, ctx, panel, row, size, 9.);
                            assert_eq!(tip.cy(), row.cy());
                            if x < ctx.w / 2. {
                                assert_eq!(tip.x, panel.right() + 9.);
                            } else {
                                assert_eq!(tip.right(), panel.x - 9.);
                            }
                        }
                        let narrow = Ctx { w: 560., ..ctx };
                        let panel = rect(80., 240., 400., 376.);
                        let row = s.r.offset(panel.x, panel.y);
                        assert_eq!(layout::by_row(&st, narrow, panel, row, size, 9.), layout::by_button(&st, narrow, row, size, 9.));
                    }
                }
            })?;
        }
    }
    set_russian_here(None);
    Ok(())
}

// Exercise the real --render path from a test build, without installing a shell.
#[test]
#[ignore = "explicit offscreen render only"]
fn render_discord_sample() -> Result<()> {
    let args = std::env::var("SMOOTH_DISCORD_RENDER").unwrap();
    let args = args.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(args[0], "--render");
    run(&args[1..])
}

#[test]
fn reply_controls_require_an_eligible_note_and_keep_the_target() -> Result<()> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)?; }
    let _queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = Gfx::new()?;
    let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None });
    st.notes.push(os::notify::Note {
        id: 1, title: "Test".into(), body: "Hello".into(), app: String::new(), aumid: String::new(),
        program: String::new(), at: 0, face: None, link: None, reply: None,
    });
    let probe = |st: &State, w: What, body: bool| -> Result<Vec<Spot>> {
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0, zoom: 1.0 };
        let mut spots = vec![];
        gfx.offscreen(456, 840, 1.0, |p| {
            let mut ui = Ui::new(p, st, ctx);
            if body { views::body(&mut ui, &w); } else { views::draw(&mut ui, &w); }
            spots = ui.out.spots;
        })?;
        Ok(spots)
    };
    pick(&mut st, "notifications");
    let button = |spots: Vec<Spot>| spots.iter().any(|s| matches!(s.act, Act::Reply(1)));
    assert!(!button(probe(&st, What::Home, true)?));
    pick(&mut st, "pill-toast-reply");
    for on in [true, false, true] {
        st.cfg.alerts.reply = on;
        assert_eq!(button(probe(&st, What::Home, true)?), on);
        assert_eq!(button(probe(&st, What::Island(Island::Pill), false)?), on);
    }
    // Answering directly on the island exposes field, send and cancel controls, and hides the countdown ring.
    pick(&mut st, "pill-reply");
    let pill_spots = probe(&st, What::Island(Island::Pill), false)?;
    assert!(pill_spots.iter().any(|s| matches!(s.act, Act::Field(Field::Reply))));
    assert!(pill_spots.iter().any(|s| matches!(s.act, Act::Submit(Field::Reply))));
    assert!(pill_spots.iter().any(|s| matches!(s.act, Act::CancelReply)));
    assert!(!pill_spots.iter().any(|s| matches!(s.act, Act::Toggle(What::Home))));
    pick(&mut st, "pill-reply-empty");
    let empty_spots = probe(&st, What::Island(Island::Pill), false)?;
    assert!(empty_spots.iter().any(|s| matches!(s.act, Act::Field(Field::Reply))));
    assert!(!empty_spots.iter().any(|s| matches!(s.act, Act::Submit(Field::Reply))));
    assert!(empty_spots.iter().any(|s| matches!(s.act, Act::CancelReply)));
    pick(&mut st, "pill-reply-sending");
    assert!(!probe(&st, What::Island(Island::Pill), false)?.iter().any(|s| matches!(s.act, Act::Submit(Field::Reply))));
    pick(&mut st, "reply-failed");
    st.notes.clear();
    st.cfg.home.notifications = false;
    let spots = probe(&st, What::Home, false)?;
    assert!(spots.iter().any(|s| matches!(s.act, Act::Field(Field::Reply))));
    assert!(spots.iter().any(|s| matches!(s.act, Act::Submit(Field::Reply))));
    assert!(spots.iter().any(|s| matches!(s.act, Act::CancelReply)));
    st.replying.as_mut().unwrap().stage = ReplyStage::Sending;
    assert!(!probe(&st, What::Home, false)?.iter().any(|s| matches!(s.act, Act::Submit(Field::Reply))));
    Ok(())
}

#[test]
fn toast_countdown_ring_and_island_reply_render_across_edges_music_modes_and_themes() -> Result<()> {
    use smooth_compose::parts::{Lens, RingWant};
    use smooth_compose::{Backdrop, GlassStyle};
    use smooth_compose::glass::Shade;
    use crate::surface::{Cx, Surface};
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)?; }
    let _queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = &Gfx::new()?;
    let sh = &gfx.shared;
    let lens = Lens::new(gfx)?;
    let style = GlassStyle::new(gfx, Backdrop::Solid, 1.0, Shade { on: false, strength: 1.0, soft: 0.5 })?;

    for dark in [true, false] {
        for edge in Edge::ALL {
            for music in smooth_core::config::Music::ALL {
                let mut st = demo(dark, None, None);
                st.cfg.bar.edge = *edge;
                st.cfg.bar.music = *music;
                st.code = None;
                let ctx = Ctx { apps: 10, monitor: st.monitor, w: 1920.0, h: 1080.0, zoom: 1.0 };

                // Ordinary toast and device-low notice both carry a countdown ring at the given fraction.
                for name in ["pill-toast", "pill-device-low"] {
                    let _ = pick(&mut st, name);
                    st.toast.as_mut().unwrap().timer = Countdown::fixed(0.6);
                    let (w, h) = views::bar::size(&st, sh, ctx, Island::Pill);
                    assert_eq!(h, 62.0);
                    let mut out = Out::default();
                    gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
                        let mut ui = Ui::new(p, &st, ctx);
                        views::bar::draw(&mut ui, Island::Pill);
                        out = ui.out;
                    })?;
                    let spec = out.countdown.expect("toast must declare countdown ring");
                    assert!((spec.fraction - 0.6).abs() < 0.01);
                    assert!(out.spots.iter().any(|s| matches!(s.act, Act::NoteDismiss(_))));
                }

                // Island reply widens from Full/Cover/Small/Dots, keeps thickness <= 62, has caret, and omits countdown ring.
                let _ = pick(&mut st, "pill-reply");
                let (w, h) = views::bar::size(&st, sh, ctx, Island::Pill);
                assert!(w >= 260.0 && h <= 62.0, "{edge:?} {music:?}: {w}x{h}");
                let mut out = Out::default();
                gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
                    let mut ui = Ui::new(p, &st, ctx);
                    views::bar::draw(&mut ui, Island::Pill);
                    out = ui.out;
                })?;
                assert!(out.countdown.is_none());
                assert!(out.caret.is_some());
                assert!(out.edits.iter().any(|e| e.0 == Field::Reply));
            }
        }
    }

    // Live compositor Surface creates CountdownRing for Pill::Toast, animates/holds it, and removes it on Pill::Reply.
    let mut st = demo(true, None, None);
    let _ = pick(&mut st, "pill-toast");
    let ctx = Ctx { apps: 10, monitor: st.monitor, w: 1920.0, h: 1080.0, zoom: 1.0 };
    let (w, h) = views::bar::size(&st, sh, ctx, Island::Pill);
    let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
    let mut surf = Surface::new(&cx, &style, (1920.0, 1080.0), &What::Island(Island::Pill), rect(500.0, 8.0, w, h), (0.5, 0.0), 0.0)?;
    surf.glass.show()?;
    assert!(surf.page.out.countdown.is_some());
    let now = Instant::now();
    surf.page.sync_countdown(RingWant::Run { id: 1, fraction: 1.0, left: Duration::from_secs(6), deadline: now + Duration::from_secs(6) });
    surf.page.sync_countdown(RingWant::Hold { id: 1, fraction: 0.6 });
    surf.page.sync_countdown(RingWant::Run { id: 1, fraction: 0.6, left: Duration::from_secs(3), deadline: now + Duration::from_secs(9) });

    let _ = pick(&mut st, "pill-reply");
    let (rw, rh) = views::bar::size(&st, sh, ctx, Island::Pill);
    let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
    surf.update(&cx, &style, &What::Island(Island::Pill), rect(500.0, 8.0, rw, rh), views::topic::NOTES | views::topic::EDIT, cx.motion.follow())?;
    assert!(surf.page.out.countdown.is_none());
    assert!(surf.page.caret().is_some());
    assert!(surf.page.edit(Field::Reply).is_some());
    Ok(())
}

#[test]
fn unseen_dot_appears_in_every_state_without_resizing_and_updates_detail_and_tip() -> Result<()> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)?; }
    let _queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = &Gfx::new()?;
    let sh = &gfx.shared;

    let probe = |st: &State, i: Island| -> Result<((f32, f32), Out)> {
        let ctx = Ctx { apps: 10, monitor: st.monitor, w: 1920.0, h: 1080.0, zoom: 1.0 };
        let sz = views::bar::size(st, sh, ctx, i);
        let mut out = Out::default();
        gfx.offscreen(sz.0.ceil() as u32, sz.1.ceil() as u32, 1.0, |p| {
            let mut ui = Ui::new(p, st, ctx);
            views::bar::draw(&mut ui, i);
            out = ui.out;
        })?;
        Ok((sz, out))
    };

    for dark in [true, false] {
        for edge in Edge::ALL {
            for music in smooth_core::config::Music::ALL {
                let mut st = demo(dark, None, None);
                st.cfg.bar.edge = *edge;
                st.cfg.bar.music = *music;
                st.code = None;
                let (base_pill, out_pill_0) = probe(&st, Island::Pill)?;
                let (base_status, out_status_0) = probe(&st, Island::Status)?;
                assert!(!out_pill_0.sprites.iter().any(|s| s.key == "unseen"));
                assert!(!out_status_0.sprites.iter().any(|s| s.key == "unseen"));

                st.unseen.arrive(1);
                st.unseen.arrive(2);
                let (pill_sz, out_pill) = probe(&st, Island::Pill)?;
                let (status_sz, out_status) = probe(&st, Island::Status)?;
                assert_eq!(pill_sz, base_pill, "Pill resized for {edge:?} {music:?}");
                assert_eq!(status_sz, base_status, "Status resized for {edge:?} {music:?}");
                let dot = out_pill.sprites.iter().find(|s| s.key == "unseen").expect("unseen dot on Pill");
                let c = st.pal_on(st.monitor);
                let on_picture = matches!(music, smooth_core::config::Music::Cover | smooth_core::config::Music::Small);
                assert!(dot.draw == if on_picture { Drawn::Sign(c.accent) } else { Drawn::Dot(c.accent) });
                // Never cut off by the edge of the island.
                assert!(dot.r.x >= 1.0 && dot.r.y >= 1.0 && dot.r.right() <= pill_sz.0 - 1.0 && dot.r.bottom() <= pill_sz.1 - 1.0, "{edge:?} {music:?} {:?} in {pill_sz:?}", dot.r);
                assert!(!out_status.sprites.iter().any(|s| s.key == "unseen"), "dot must be in exactly one place");
                let spot = out_pill.spots.first().expect("pill spot");
                assert!(spot.detail.contains("2 new notifications"), "missing detail: {}", spot.detail);
                assert!(spot.tip.as_deref().is_some_and(|t| t.contains("2 new notifications")), "missing tip: {:?}", spot.tip);

                // Taking Pill off the bar moves the dot and tooltip to Status beside the clock, without resizing.
                st.cfg.bar.show(Island::Pill, false);
                let (status_sz2, out_status2) = probe(&st, Island::Status)?;
                let (_, out_pill2) = probe(&st, Island::Pill)?;
                assert_eq!(status_sz2, base_status);
                assert!(!out_pill2.sprites.iter().any(|s| s.key == "unseen"));
                let sdot = out_status2.sprites.iter().find(|s| s.key == "unseen").expect("unseen dot on Status");
                assert!(sdot.draw == Drawn::Dot(st.pal_on(st.monitor).accent));
                let home = out_status2.spots.iter().find(|s| matches!(s.act, Act::Toggle(What::Home))).expect("clock spot");
                assert!(home.detail.contains("2 new notifications"), "missing clock detail: {}", home.detail);
                assert!(home.tip.as_deref().is_some_and(|t| t.contains("2 new notifications")), "missing clock tip: {:?}", home.tip);
            }
        }
    }

    // Exercise the real compositor surface: dot fades in on arrival and fades out cleanly when cleared.
    use crate::surface::{Cx, Surface};
    use smooth_compose::{glass::Shade, parts::Lens, Backdrop, GlassStyle};
    let mut st = demo(true, None, None);
    st.code = None;
    let lens = Lens::new(gfx)?;
    let style = GlassStyle::new(gfx, Backdrop::Solid, 1.0, Shade { on: false, strength: 1.0, soft: 0.5 })?;
    let ctx = Ctx { w: 1920.0, h: 1080.0, monitor: st.monitor, apps: 10, zoom: 1.0 };
    let what = What::Island(Island::Pill);
    let sz = views::bar::size(&st, sh, ctx, Island::Pill);
    let r = rect(500.0, 8.0, sz.0, sz.1);
    let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
    let mut surf = Surface::new(&cx, &style, (1920.0, 1080.0), &what, r, (0.5, 0.0), 0.0)?;
    assert!(!surf.page.out.sprites.iter().any(|s| s.key == "unseen"));

    st.unseen.arrive(1);
    let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
    surf.update(&cx, &style, &what, r, views::topic::NOTES, cx.motion.follow())?;
    assert!(surf.page.out.sprites.iter().any(|s| s.key == "unseen"));

    st.unseen.clear();
    let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
    surf.update(&cx, &style, &what, r, views::topic::NOTES, cx.motion.follow())?;
    assert!(!surf.page.out.sprites.iter().any(|s| s.key == "unseen"));
    assert!(surf.tick(Instant::now() + Duration::from_secs(2)).is_none());
    Ok(())
}

/// Exercise the actual composition layers without an HWND, user data or a live panel.
#[test]
fn settings_layers_react_to_pointer_and_keyboard_and_settle() -> Result<()> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)?; }
    let _queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = &Gfx::new()?;
    let look = os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
    let st = &State::new(Config::default(), look);
    let scale = 1.25;
    use crate::surface::{Cx, Surface};
    use smooth_compose::{glass::Shade, parts::Lens, Backdrop, GlassStyle};
    use views::settings::{inset, nav_width};
    let lens = Lens::new(gfx)?;
    let style = GlassStyle::new(gfx, Backdrop::Solid, scale, Shade { on: false, strength: 1.0, soft: 0.5 })?;
    // Exercise the island-specific compositor path, which PNGs cannot run.
    for k in [1.0, 1.25, 1.5, 2.0] {
        let ctx = Ctx { w: 1920.0, h: 1080.0, monitor: st.monitor, apps: 10, zoom: 0.95 };
        let cx = Cx { gfx, st, motion: Default::default(), ctx, scale: k, base: k, lens: &lens, changing_theme: false, pal: None };
        let what = What::Island(Island::Desktop);
        let r = rect(47.25, 8.5, 44.6, 38.0);
        let mut tile = Surface::new(&cx, &style, (1920.0 * k, 1080.0 * k), &what, r, (0.5, 0.0), 0.0)?;
        let before = tile.glass.target();
        tile.update(&cx, &style, &what, r.offset(31.5, 0.0), 0, cx.motion.follow())?;
        let after = tile.glass.target();
        assert_eq!((before.rect.w, before.rect.h, before.radius), (after.rect.w, after.rect.h, after.radius));
        assert!(after.rect.x > before.rect.x);
    }
    // Exercise the real compositor offscreen, including immediate reversal.
    {
        let ctx = Ctx { w: 1419.0, h: 993.0, monitor: st.monitor, apps: 10, zoom: 1.0 };
        let mut cx = Cx { gfx, st, motion: Default::default(), ctx, scale, base: scale, lens: &lens, changing_theme: false, pal: None };
        let owner = What::Quick(Quick::Main);
        let menu = What::Menu(Menu::Power);
        let (w, h) = views::size(st, &gfx.shared, ctx, &owner);
        let screen = (ctx.w * scale, ctx.h * scale);
        let parent = Surface::new(&cx, &style, screen, &owner, rect(700.0, 30.0, w, h), (0.5, 0.0), 0.0)?;
        let gear = parent.page.out.spots.iter().find(|s| s.label == tr("Windows settings")).expect("quick settings gear");
        assert!(matches!(&gear.act, Act::Url(uri) if uri == "ms-settings:"));
        assert_eq!(gear.tip.as_deref(), Some(tr("Windows settings")));
        let button = parent.page.out.spots.iter().find(|s| matches!(&s.act, Act::Open(w) if w == &menu)).unwrap();
        assert_eq!(button.tip.as_deref(), Some(tr("Power")));
        let lock = parent.page.out.spots.iter().find(|s| s.label == tr("Lock")).expect("quick lock");
        assert_eq!(lock.tip.as_deref(), Some(tr("Lock")));
        let source = parent.outer(button.r);
        let target = layout::by_button(st, ctx, source, views::size(st, &gfx.shared, ctx, &menu), 7.0);
        let origin = (source.cx() * scale, source.cy() * scale);
        for reduced in [false, true] {
            cx.motion.reduced = reduced;
            let mut child = Surface::new(&cx, &style, screen, &menu, target, (0.0, 0.0), 0.0)?;
            child.popup_origin = Some(origin);
            child.show_popup(cx.motion, (0.0, 0.0))?;
            assert!(child.glass.visible());
            if !reduced {
                let centre = child.glass.root.CenterPoint()?;
                assert_eq!((centre.X, centre.Y), origin);
            }
            child.hide_popup(cx.motion)?;
            assert_eq!(child.glass.leaving(), !reduced);
            assert!(child.tick(Instant::now() + Duration::from_secs(2)).is_none());
            assert!(!child.glass.visible() && !child.glass.leaving());
        }
    }
    for (w, h) in [(1920.0, 1080.0), (800.0, 600.0)] {
        let ctx = Ctx { w, h, monitor: st.monitor, apps: 10, zoom: 1.0 };
        let mut cx = Cx { gfx, st, motion: Default::default(), ctx, scale, base: scale, lens: &lens, changing_theme: false, pal: None };
        let start = What::Settings(Page::General);
        let size = views::size(st, &gfx.shared, ctx, &start);
        let r = layout::settings_desk(st, ctx, size, (0.0, 0.0));
        let mut desk = Surface::new(&cx, &style, (w * scale, h * scale), &start, r, (0.5, 0.5), 0.0)?;
        // Re-target without waiting for any spring. The next click must
        // follow the pointer, even while the highlight is between two rows.
        let mut trace = Vec::new();
        for place in desk.page.order() {
            let at = desk.page.place(place).unwrap();
            let spot = desk.page.spot(place).unwrap();
            if at.cy() < r.h && spot.glow.is_some()
                && desk.page.hit(at.cx(), at.cy()) == Some(place) {
                trace.push((place, at));
            }
        }
        assert!(trace.len() >= 5);
        let before = desk.glass.target().rect;
        for (place, at) in trace.iter().chain(trace.iter().rev()).cycle().take(256) {
            let pos = desk.outer(*at);
            let (x, y) = desk.local(pos.cx(), pos.cy()).expect("visible row");
            assert_eq!(desk.page.hit(x, y), Some(*place));
            desk.page.hover(&cx, Some(*place))?;
            assert_eq!(desk.page.hit(x, y), Some(*place));
            assert_eq!(desk.page.place(*place), Some(*at));
            assert_eq!(desk.glass.target().rect, before);
        }
        desk.page.hover(&cx, None)?;
        let gap = r.x + (nav_width(r.w, r.h) + inset(r.w, r.h)) * 0.5;
        let main = desk.glass.target();
        assert!((main.rect.x - (r.x + inset(r.w, r.h)) * scale).abs() <= 1.0);
        assert!(desk.local(gap, r.cy()).is_none());
        let target = desk.page.order().into_iter().find(|&p| {
            matches!(desk.page.spot(p).map(|s| &s.act), Some(Act::Open(What::Settings(Page::General))))
        }).expect("active section");
        let y = desk.page.place(target).unwrap().cy();
        assert_eq!(desk.page.hit(30.0, y), Some(target));
        desk.page.hover(&cx, Some(target))?;
        let second = desk.page.order().into_iter().find(|&p| {
            matches!(desk.page.spot(p).map(|s| &s.act), Some(Act::Open(What::Settings(Page::Islands))))
        }).expect("next section");
        desk.page.hover(&cx, None)?;
        desk.page.hover(&cx, Some(second))?;
        let appearance = desk.page.order().into_iter().find(|&p| {
            matches!(desk.page.spot(p).map(|s| &s.act), Some(Act::Open(What::Settings(Page::Look))))
        }).expect("appearance settings");
        let inner = cx.inside(desk.zoom);
        let nav = desk.page.nav_glass().unwrap().content.clone();
        let count = nav.Children()?.Count()?;
        for place in [appearance, second, appearance] {
            let row = desk.page.place(place).unwrap();
            desk.page.hover(&inner, Some(place))?;
            desk.page.press(&inner, place, Some((row.right() - 10.0, row.cy())))?;
            desk.page.press(&inner, place, None)?;
        }
        assert_eq!(nav.Children()?.Count()?, count + 3);
        desk.tick(Instant::now() + Duration::from_secs(2));
        assert_eq!(nav.Children()?.Count()?, count);
        assert_eq!(desk.page.nav_width(), nav_width(r.w, r.h));
        assert_eq!(desk.page.nav_glass().unwrap().target().rect.w, (nav_width(r.w, r.h) * scale).round());
        desk.page.focus(&cx, &start, Some(target))?;
        assert_eq!(desk.page.nav_width(), nav_width(r.w, r.h));
        assert_eq!(desk.glass.target().rect, main.rect);
        desk.page.focus(&cx, &start, None)?;
        desk.page.hover(&cx, None)?;
        assert!(desk.local(gap, r.cy()).is_none());
        cx.motion.reduced = true;
        // Icon and label always hit the same section without shifting the main pane.
        let label = nav_width(r.w, r.h) - 30.0;
        assert_eq!(desk.page.hit(label, y), Some(target));
        assert_eq!(desk.page.hit(30.0, y), Some(target));
        assert_ne!(desk.page.hit(-1.0, y), Some(target));
        assert!(desk.local(gap, r.cy()).is_none());
        assert!(desk.local(r.x + label, r.y + y).is_some());
        assert!(desk.page.place(target).unwrap().contains(label, y));
        assert!(desk.page.place(target).unwrap().right() < nav_width(r.w, r.h));
        assert_eq!(desk.glass.target().rect, main.rect);
        assert_eq!(views::topics(&start) & views::topic::SETTINGS_TIP, 0);
        assert!(desk.local(r.x - 1.0, r.y + y).is_none());
        assert_eq!(desk.page.hit(-1.0, y), None);
        for p in Page::ALL {
            let view = What::Settings(p);
            desk.update(&cx, &style, &view, r, 0, None)?;
            for place in desk.page.order() {
                let s = desk.page.spot(place).unwrap();
                if matches!(s.role, Role::Toggle(_) | Role::Slider) {
                    assert!(s.tip.as_ref().is_some_and(|t| !t.is_empty()), "missing default for {}", s.label);
                }
            }
            let (body, total) = desk.page.out.body.expect("settings list");
            assert!(body.x >= inset(r.w, r.h) && body.h > 0.0 && total > 0.0);
            desk.page.scroll_to(&cx, &view, total)?;
            assert!((desk.page.scrolled() - (total - body.h).max(0.0)).abs() <= 1.0);
            desk.tick(Instant::now() + Duration::from_secs(5));
        }
        assert!(desk.tick(Instant::now() + Duration::from_secs(10)).is_none());
    }
    Ok(())
}

#[test]
fn record_and_album_glass_work_across_edges_modes_and_transitions() -> Result<()> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)?; }
    let _queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = &Gfx::new()?;
    let sh = &gfx.shared;
    use crate::surface::{Cx, Surface};
    use smooth_compose::{glass::Shade, parts::{Lens, SpinWant}, Backdrop, GlassStyle};
    use smooth_core::config::Music;

    let probe = |st: &State| -> Result<Out> {
        let ctx = Ctx { apps: 10, monitor: st.monitor, w: 1920.0, h: 1080.0, zoom: 1.0 };
        let sz = views::bar::size(st, sh, ctx, Island::Pill);
        let mut out = Out::default();
        gfx.offscreen(sz.0.ceil() as u32, sz.1.ceil() as u32, 1.0, |p| {
            let pal = st.pal_for(ctx.monitor, &What::Island(Island::Pill));
            let mut ui = Ui::with_pal(p, st, ctx, pal);
            views::bar::draw(&mut ui, Island::Pill);
            out = ui.out;
        })?;
        Ok(out)
    };

    // Only dots have no disc. The note works without a cover.
    for edge in Edge::ALL {
        for music in Music::ALL {
            let mut st = demo(false, None, None);
            st.code = None;
            st.cfg.bar.edge = *edge;
            st.cfg.bar.music = *music;
            st.cfg.bar.music_record = true;
            let out = probe(&st)?;
            let want = *music != Music::Dots;
            assert_eq!(out.record.is_some(), want, "{edge:?} {music:?}");
            assert_eq!(matches!(out.record, Some((_, RecordArt::Note))), *music == Music::Small);
            use smooth_compose::parts::{record_spin_want, SpinContext};
            let spin = |st: &State| record_spin_want(SpinContext {
                enabled: st.cfg.bar.music_record, record_view: st.cfg.bar.music != Music::Dots,
                has_art: st.has_record_art(), media_pill: st.pill() == Pill::Media,
                playing: st.track.as_ref().is_some_and(|t| t.playing),
                visible: true, game: false, covered: false, pill_shown: true, animations: true,
            });
            assert_eq!(spin(&st), if want { SpinWant::Spin } else { SpinWant::Freeze });
            st.cfg.bar.music_record = false;
            assert!(probe(&st)?.record.is_none());
            assert_eq!(spin(&st), SpinWant::Freeze);
            st.cfg.bar.music_record = true;
            st.cover = None;
            assert_eq!(matches!(probe(&st)?.record, Some((_, RecordArt::Note))), want);
            assert_eq!(spin(&st), if want { SpinWant::Spin } else { SpinWant::Freeze });
            st.track = None;
            assert!(probe(&st)?.record.is_none());
            assert_eq!(spin(&st), SpinWant::Freeze);
        }
    }

    let mut settings = demo(false, None, None);
    settings.cfg.bar.music_record = true;
    for music in [Music::Full, Music::Dots, Music::Small, Music::Cover] {
        settings.cfg.bar.music = music;
        let ctx = Ctx { apps: 10, monitor: settings.monitor, w: 1920.0, h: 1080.0, zoom: 1.0 };
        gfx.offscreen(840, 960, 1.0, |p| {
            let mut ui = Ui::new(p, &settings, ctx);
            views::settings::body(&mut ui, Page::Island(Island::Pill));
            let toggle = ui.out.spots.iter().find(|s| s.label == tr("Cover spins like a record") || s.label == tr("Icon spins like a record"));
            assert_eq!(toggle.is_some(), music != Music::Dots);
            if let Some(s) = toggle {
                assert!(matches!(s.role, Role::Toggle(true)));
            }
        })?;
        assert!(settings.cfg.bar.music_record);
    }

    // Exercise the real compositor surface through play -> pause -> resume -> album switch -> idle -> freeze.
    let mut st = demo(false, None, None);
    st.code = None;
    st.cfg.bar.music_record = true;
    st.cfg.bar.music_glass = true;
    let lens = Lens::new(gfx)?;
    let style = GlassStyle::new(gfx, Backdrop::Solid, 1.0, Shade { on: false, strength: 1.0, soft: 0.5 })?;
    let ctx = Ctx { w: 1920.0, h: 1080.0, monitor: st.monitor, apps: 10, zoom: 1.0 };
    let what = What::Island(Island::Pill);
    let sz = views::bar::size(&st, sh, ctx, Island::Pill);
    let r = rect(500.0, 8.0, sz.0, sz.1);
    let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
    let mut surf = Surface::new(&cx, &style, (1920.0, 1080.0), &what, r, (0.5, 0.0), 0.0)?;
    surf.glass.show()?;
    assert!(surf.page.out.record.is_some());
    surf.page.spin_record(SpinWant::Spin, cx.motion);
    surf.page.spin_record(SpinWant::EaseStop, cx.motion);
    surf.page.spin_record(SpinWant::Spin, cx.motion);
    surf.page.spin_record(SpinWant::Freeze, cx.motion);

    // Switch to a second album and verify smooth recolor + page update, then back to Idle.
    let px2 = Arc::new(Pixels { w: 16, h: 16, bgra: [210, 60, 40, 255].repeat(256) });
    st.cover = Some((px2.clone(), Bitmap::new(16, 16, px2.bgra.clone()), Some(rgb(0x283cd2))));
    st.track.as_mut().unwrap().title = "Second Song".into();
    let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
    surf.update(&cx, &style, &what, r, views::topic::MEDIA, cx.motion.follow())?;
    assert!(surf.page.out.record.is_some());

    // A compact note survives a missing cover and returns at its paused angle after volume.
    st.cfg.bar.music = Music::Small;
    st.cover = None;
    for volume in [false, true, false] {
        st.volume_until = volume.then(|| Instant::now() + Duration::from_secs(60));
        let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
        let (w, h) = views::bar::size(&st, sh, ctx, Island::Pill);
        let angle = surf.page.record_angle();
        surf.update(&cx, &style, &what, rect(r.x, r.y, w, h), views::topic::MEDIA, cx.motion.follow())?;
        assert_eq!(surf.page.record_angle(), angle);
        assert_eq!(matches!(surf.page.out.record, Some((_, RecordArt::Note))), !volume);
    }

    // Nothing played -> back to normal light glass and no record.
    st.track = None;
    st.cover = None;
    let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
    surf.update(&cx, &style, &what, r, views::topic::MEDIA, cx.motion.follow())?;
    assert!(surf.page.out.record.is_none());
    assert!(surf.tick(Instant::now() + Duration::from_secs(5)).is_none());
    assert!(smooth_core::i18n::known("Cover spins like a record"));
    assert!(smooth_core::i18n::known("Island takes the colour of the album"));
    Ok(())
}

#[test]
fn compact_music_record_matches_full_disc_size_across_edges() -> Result<()> {
    use smooth_core::config::Music;
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)?; }
    let _queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = &Gfx::new()?;
    let sh = &gfx.shared;
    let probe = |st: &State| -> Result<((f32, f32), Out)> {
        let ctx = Ctx { apps: 10, monitor: st.monitor, w: 1920.0, h: 1080.0, zoom: 1.0 };
        let sz = views::bar::size(st, sh, ctx, Island::Pill);
        let mut out = Out::default();
        gfx.offscreen(sz.0.ceil() as u32, sz.1.ceil() as u32, 1.0, |p| {
            let pal = st.pal_for(ctx.monitor, &What::Island(Island::Pill));
            let mut ui = Ui::with_pal(p, st, ctx, pal);
            views::bar::draw(&mut ui, Island::Pill);
            out = ui.out;
        })?;
        Ok((sz, out))
    };

    for edge in Edge::ALL {
        let mut full = demo(false, None, None);
        full.code = None;
        full.cfg.bar.edge = *edge;
        full.cfg.bar.music = Music::Full;
        full.cfg.bar.music_record = true;
        let (_, full_out) = probe(&full)?;
        let (full_r, _) = full_out.record.expect("full media pill should draw record disc");

        for icon_size in [16.0, 26.0, 32.0] {
            for music in [Music::Cover, Music::Small] {
                let mut st = demo(false, None, None);
                st.code = None;
                st.cfg.bar.edge = *edge;
                st.cfg.bar.music = music;
                st.cfg.bar.icon_size = icon_size;
                st.cfg.bar.music_record = true;
                let (sz, out) = probe(&st)?;
                let (r, art) = out.record.expect("compact media pill should draw record disc");
                assert_eq!(matches!(art, RecordArt::Note), music == Music::Small);
                assert_eq!(r.w, r.h, "{edge:?} {music:?} icon={icon_size}");
                assert!(r.w >= full_r.w && r.h >= full_r.h, "{edge:?} {music:?} icon={icon_size}: {r:?} < {full_r:?}");
                assert_eq!(r.w, icon_size.max(full_r.w), "{edge:?} {music:?} icon={icon_size}");
                let thickness = if edge.vertical() { sz.0 } else { sz.1 };
                assert_eq!(thickness, views::bar::H, "{edge:?} {music:?} icon={icon_size}");
                assert!((r.cx() - sz.0 / 2.0).abs() < 0.01 && (r.cy() - sz.1 / 2.0).abs() < 0.01, "{edge:?} {music:?} not centred: {r:?} in {sz:?}");

                // Non-spinning icon keeps icon_size unchanged.
                st.cfg.bar.music_record = false;
                let (plain_sz, plain_out) = probe(&st)?;
                assert!(plain_out.record.is_none());
                let along = if edge.vertical() { plain_sz.1 } else { plain_sz.0 };
                assert_eq!(along, icon_size + 22.0, "{edge:?} {music:?} plain icon={icon_size}");
            }
        }

        // Without album art the note is on a record of the same size, so the island keeps its shape and width.
        let mut no_cover = demo(false, None, None);
        no_cover.code = None;
        no_cover.cover = None;
        no_cover.cfg.bar.edge = *edge;
        no_cover.cfg.bar.music = Music::Cover;
        no_cover.cfg.bar.icon_size = 26.0;
        no_cover.cfg.bar.music_record = true;
        let (nc_sz, nc_out) = probe(&no_cover)?;
        let (nc_r, nc_art) = nc_out.record.expect("the note should be a disc as well");
        assert!(matches!(nc_art, RecordArt::Note) && nc_r.w == full_r.w.max(26.0));
        assert_eq!(if edge.vertical() { nc_sz.1 } else { nc_sz.0 }, full_r.w.max(26.0) + 22.0);

        // Dots mode stays unchanged.
        let mut dots = demo(false, None, None);
        dots.code = None;
        dots.cfg.bar.edge = *edge;
        dots.cfg.bar.music = Music::Dots;
        dots.cfg.bar.music_record = true;
        let (dots_sz, dots_out) = probe(&dots)?;
        assert!(dots_out.record.is_none() && dots_out.wave.is_some());
        assert_eq!(if edge.vertical() { dots_sz.1 } else { dots_sz.0 }, 48.0);
    }
    Ok(())
}

#[test]
fn shot_pill_has_dismiss_button_clear_of_picture_on_all_edges() -> Result<()> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)?; }
    let _queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = &Gfx::new()?;
    let sh = &gfx.shared;

    for dark in [true, false] {
        for edge in Edge::ALL {
            let mut st = demo(dark, None, None);
            let _ = pick(&mut st, "pill-shot");
            st.cfg.bar.edge = *edge;
            assert_eq!(st.pill(), Pill::Shot);
            let ctx = Ctx { apps: 10, monitor: st.monitor, w: 1920.0, h: 1080.0, zoom: 1.0 };
            let (w, h) = views::bar::size(&st, sh, ctx, Island::Pill);
            let mut out = Out::default();
            gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
                let mut ui = Ui::new(p, &st, ctx);
                views::bar::draw(&mut ui, Island::Pill);
                out = ui.out;
            })?;
            assert!(out.countdown.is_none(), "{edge:?} shot dismiss must not show a countdown ring");
            let dismiss = out.spots.iter().find(|s| matches!(s.act, Act::ShotDismiss)).expect("shot pill must have ShotDismiss spot");
            assert_eq!(dismiss.tip.as_deref(), Some(tr("Dismiss")));
            assert!(dismiss.take.is_none());
            assert!(
                dismiss.r.x >= 0.0 && dismiss.r.y >= 0.0 && dismiss.r.right() <= w && dismiss.r.bottom() <= h,
                "{edge:?}: dismiss {:?} outside {w}x{h}",
                dismiss.r
            );
            let pic = {
                let _scr = st.on_screen(ctx.monitor);
                views::bar::shot_place(&st).expect("shot pill must have picture rect")
            };
            assert!(
                dismiss.r.right() <= pic.x || pic.right() <= dismiss.r.x || dismiss.r.bottom() <= pic.y || pic.bottom() <= dismiss.r.y,
                "{edge:?}: dismiss {:?} overlaps picture {pic:?}",
                dismiss.r
            );
            let hit = |x: f32, y: f32| out.spots.iter().rposition(|s| s.r.contains(x, y)).map(|i| &out.spots[i]);
            assert!(matches!(hit(dismiss.r.cx(), dismiss.r.cy()).map(|s| &s.act), Some(Act::ShotDismiss)));
            let pic_spot = hit(pic.cx(), pic.cy()).expect("picture must remain clickable and draggable");
            assert!(matches!(pic_spot.act, Act::Open(What::Shot)));
            assert_eq!(pic_spot.take, st.shot.map(|s| s.id));
        }
    }
    Ok(())
}

/// Draw a small unread-count badge picture (like Discord's red circle with a number).
fn demo_badge(gfx: &Gfx, text: &str) -> Option<Arc<Pixels>> {
    let bgra = gfx
        .offscreen(32, 32, 2.0, |p| {
            p.exactly(|p| {
                p.circle(8.0, 8.0, 6.0, rgb(0xf23f42));
                p.text(text, rect(0.0, -0.5, 16.0, 16.0), Ui::style(7.5, 700, Color::WHITE, smooth_compose::Align::Center));
            });
        })
        .ok()?;
    Some(Arc::new(Pixels { w: 32, h: 32, bgra }))
}

fn apply_marks_demo(gfx: &Gfx, st: &mut State) {
    use os::tray::{Mark, Progress::*};
    for (i, t) in st.tasks.iter_mut().take(5).enumerate() {
        if t.windows.is_empty() {
            let h = (i * 10) as isize + 1;
            t.windows.push(h);
            st.owner.insert(h, t.id.clone());
            st.wins.push(os::wins::Win {
                hwnd: h,
                title: t.id.clone(),
                aumid: t.id.clone(),
                exe: String::new(),
                pid: 1,
                class: String::new(),
                minimized: false,
                monitor: 1,
            });
        }
    }
    let hwnds: Vec<isize> = st.tasks.iter().take(5).filter_map(|t| t.windows.first().copied()).collect();
    if hwnds.len() >= 5 {
        st.marks = vec![
            Mark { hwnd: hwnds[0], progress: None, badge: demo_badge(gfx, "9+") },
            Mark { hwnd: hwnds[1], progress: Some(Going(0.45)), badge: None },
            Mark { hwnd: hwnds[2], progress: Some(Paused(0.7)), badge: None },
            Mark { hwnd: hwnds[3], progress: Some(Failed(0.3)), badge: None },
            Mark { hwnd: hwnds[4], progress: Some(Busy), badge: None },
        ];
    }
}

#[test]
fn app_marks_render_respect_setting_update_tips_and_animate_in_compositor() -> Result<()> {
    use crate::surface::{Cx, Surface};
    use os::tray::{Mark, Progress::*};
    use smooth_compose::{glass::Shade, parts::Lens, Backdrop, GlassStyle};
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)?; }
    let _queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    let gfx = &Gfx::new()?;
    let sh = &gfx.shared;

    // 1. Turning bar.marks off yields a pixel-for-pixel identical bar image to having no marks,
    // and removes progress percentages from tooltips.
    for edge in Edge::ALL {
        let mut clean = demo(true, None, None);
        clean.cfg.bar.edge = *edge;
        let mut marked = demo(true, None, None);
        marked.cfg.bar.edge = *edge;
        apply_marks_demo(gfx, &mut marked);
        // Keep the same window list in `clean` so only marks differ.
        clean.tasks = marked.tasks.clone();
        clean.owner = marked.owner.clone();
        clean.wins = marked.wins.clone();
        let (_, _, px_clean) = paint(gfx, &clean, &[], 1.0, (1920.0, 1080.0), -1.0, None, None, (500.0, false), false)?;
        let (_, _, px_on) = paint(gfx, &marked, &[], 1.0, (1920.0, 1080.0), -1.0, None, None, (500.0, false), false)?;
        assert_ne!(px_clean, px_on, "{edge:?}: marks-demo must visibly draw marks");
        (marked.cfg.bar.marks, marked.cfg.bar.counts) = (false, false);
        let (_, _, px_off) = paint(gfx, &marked, &[], 1.0, (1920.0, 1080.0), -1.0, None, None, (500.0, false), false)?;
        assert_eq!(px_clean, px_off, "{edge:?}: bar.marks = false must match clean bar pixel-for-pixel");
    }

    // 2. Verify tooltips and More apps (Widget(Island::Apps)) across themes, edges and icon styles.
    for dark in [true, false] {
        for one_shape in [true, false] {
            for edge in Edge::ALL {
                let mut st = demo(dark, None, None);
                st.cfg.bar.edge = *edge;
                st.cfg.bar.one_shape = one_shape;
                apply_marks_demo(gfx, &mut st);
                let ctx = Ctx { apps: 10, monitor: st.monitor, w: 1920.0, h: 1080.0, zoom: 1.0 };
                let (w, h) = views::bar::size(&st, sh, ctx, Island::Apps);
                let mut out = Out::default();
                gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
                    let mut ui = Ui::new(p, &st, ctx);
                    views::bar::draw(&mut ui, Island::Apps);
                    out = ui.out;
                })?;
                assert_eq!(out.marks.len(), 5, "{edge:?} dark={dark} one_shape={one_shape}");
                let tip_for = |i: usize| {
                    let id = &st.tasks[i].id;
                    out.spots.iter().find(|s| s.drag.as_deref() == Some(id.as_str())).and_then(|s| s.tip.clone()).unwrap()
                };
                assert_eq!(tip_for(0), "Explorer");
                assert_eq!(tip_for(1), "Notepad · 45%");
                assert_eq!(tip_for(2), "Calculator · 70%");
                assert_eq!(tip_for(3), "Paint · 30%");
                assert_eq!(tip_for(4), "Terminal");
                // Progress stays inside the icon. The badge extends into the island padding.
                for s in &out.sprites {
                    if let Some(m) = out.marks.get(&s.key) {
                        if m.progress.is_some() {
                            let b = mark_bar_rect(s.r);
                            assert!(b.x >= s.r.x && b.right() <= s.r.right() && b.y >= s.r.y && b.bottom() <= s.r.bottom());
                        }
                        if m.badge.is_some() {
                            let dot = m.badge.as_deref().is_some_and(badge_is_dot);
                            let b = mark_badge_rect(s.r, 1.0, 1.0, dot, Some((*edge, edge.along(w, h))));
                            assert!(b.x >= 0.0 && b.right() <= w && b.y >= 0.0 && b.bottom() <= h);
                            assert!(b.y < s.r.y);
                        }
                    }
                }
            }
        }
    }

    // 3. More apps popup (Widget(Island::Apps)) draws marks and exposes progress tooltip when known.
    {
        let mut st = demo(true, None, None);
        apply_marks_demo(gfx, &mut st);
        st.marks[1].badge = demo_badge(gfx, "9+");
        // Force apps 1.. into the overflow popup (`ctx.apps = 1`).
        let ctx = Ctx { apps: 1, monitor: st.monitor, w: 1920.0, h: 1080.0, zoom: 1.0 };
        let what = What::Widget(Island::Apps);
        let (w, h) = views::size(&st, sh, ctx, &what);
        let mut out = Out::default();
        let px_on = gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
            let mut ui = Ui::new(p, &st, ctx);
            views::draw(&mut ui, &what);
            out = ui.out;
        })?;
        assert!(out.spots.iter().any(|s| s.tip.as_deref() == Some("Notepad · 45%")));
        assert!(out.spots.iter().any(|s| s.tip.as_deref() == Some("Calculator · 70%")));
        (st.cfg.bar.marks, st.cfg.bar.counts) = (false, false);
        let mut out_off = Out::default();
        let px_off = gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
            let mut ui = Ui::new(p, &st, ctx);
            views::draw(&mut ui, &what);
            out_off = ui.out;
        })?;
        assert_ne!(px_on, px_off);
        assert!(out_off.spots.iter().all(|s| s.tip.is_none()));
    }

    // 4. Exercise live compositor Surface: fast-path topic::MARKS updates, Busy pause/resume, smooth removal, and settings toggle.
    let mut st = demo(true, None, None);
    apply_marks_demo(gfx, &mut st);
    let lens = Lens::new(gfx)?;
    let style = GlassStyle::new(gfx, Backdrop::Solid, 1.0, Shade { on: false, strength: 1.0, soft: 0.5 })?;
    let ctx = Ctx { apps: 10, monitor: st.monitor, w: 1920.0, h: 1080.0, zoom: 1.0 };
    let what = What::Island(Island::Apps);
    let sz = views::bar::size(&st, sh, ctx, Island::Apps);
    let r = rect(400.0, 8.0, sz.0, sz.1);
    let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
    let mut surf = Surface::new(&cx, &style, (1920.0, 1080.0), &what, r, (0.5, 0.0), 0.0)?;
    assert_eq!(surf.page.out.marks.len(), 5);
    assert_eq!(views::topics(&what) & views::topic::MARKS, views::topic::MARKS);
    assert_eq!(views::topics(&What::Island(Island::Status)) & views::topic::MARKS, 0);
    assert_eq!(views::topics(&What::Island(Island::Pill)) & views::topic::MARKS, 0);

    // Pause and resume Busy compositor animations cleanly.
    surf.page.sync_marks(false, cx.motion);
    surf.page.sync_marks(true, cx.motion);

    // Fast-path topic::MARKS update transitions progress smoothly and updates tooltip.
    let h1 = st.tasks[1].windows[0];
    st.marks[1] = Mark { hwnd: h1, progress: Some(Going(0.82)), badge: None };
    let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
    surf.update(&cx, &style, &what, r, views::topic::MARKS, cx.motion.follow())?;
    let tip = surf.page.out.spots.iter().find(|s| s.drag.as_deref() == Some(st.tasks[1].id.as_str())).and_then(|s| s.tip.clone());
    assert_eq!(tip.as_deref(), Some("Notepad · 82%"));

    // Switching from numbered badge to dot badge recomputes layout using half visible dot limits.
    st.marks[0] = Mark { hwnd: st.tasks[0].windows[0], progress: None, badge: demo_badge(gfx, "") };
    let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
    surf.update(&cx, &style, &what, r, views::topic::MARKS, cx.motion.follow())?;
    assert!(surf.page.out.marks.get(&st.tasks[0].id).and_then(|m| m.badge.as_deref()).is_some_and(badge_is_dot));

    // Turning bar.marks off removes every mark smoothly and settles cleanly.
    (st.cfg.bar.marks, st.cfg.bar.counts) = (false, false);
    let cx = Cx { gfx, st: &st, motion: Default::default(), ctx, scale: 1.0, base: 1.0, lens: &lens, changing_theme: false, pal: None };
    surf.update(&cx, &style, &what, r, views::topic::MARKS, cx.motion.follow())?;
    assert!(surf.page.out.marks.is_empty());
    assert!(surf.tick(Instant::now() + Duration::from_secs(2)).is_none());

    // 5. Icons: counts and progress precede the two hover options.
    assert!(smooth_core::i18n::known("Message counts on icons"));
    let settings_st = demo(true, None, None);
    for term in ["уведомления", "счётчик", "кружок", "сообщения", "badge", "notifications"] {
        assert!(views::settings::matches(&settings_st, term).iter().any(|s| s.title == tr("Message counts on icons")), "{term}");
    }
    let mut settings_spots = vec![];
    gfx.offscreen(840, 960, 1.0, |p| {
        let mut ui = Ui::new(p, &settings_st, ctx);
        views::settings::body(&mut ui, Page::Icons);
        settings_spots = ui.out.spots;
    })?;
    let peek_pos = settings_spots.iter().position(|s| s.label == tr("Show the whole window when pointing at its picture")).expect("peek toggle");
    let marks_pos = settings_spots.iter().position(|s| s.label == tr("Message counts on icons")).expect("marks toggle");
    assert_eq!(peek_pos, marks_pos + 3);
    assert_eq!(settings_spots[marks_pos + 2].label, tr("Show names while pointing"));
    assert_eq!(settings_spots[marks_pos + 1].label, tr("Copy and download progress on icons"));
    assert!(matches!(settings_spots[marks_pos].role, Role::Toggle(true)));
    Ok(())
}

